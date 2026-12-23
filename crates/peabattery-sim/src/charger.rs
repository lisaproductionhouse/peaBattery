//! Bộ sạc giả lập kiểu BQ25773 (lớp `Charger`).
//!
//! Mô phỏng ở mức *hành vi nhìn thấy được*, tập trung vào những điều làm bộ sạc
//! khác đồng hồ pin và là lý do kiến trúc có [`Chip::maintain`]:
//!
//! - ADC **tắt** sau khi cấp nguồn: không có điện áp/dòng cho đến khi host bật.
//! - **Watchdog** 175 s: nếu host không làm mới, dòng sạc bị đưa về 0 và ADC tắt.
//! - Các giai đoạn sạc CC → CV → xong, vòng giới hạn dòng vào (IIN_DPM) khi adapter
//!   quá tải, lỗi quá áp adapter (ACOV).
//!
//! Tên cờ lấy từ bản đồ thanh ghi của BQ25773 (`device.ddsl`).

use std::time::{Duration, SystemTime};

use peabattery_core::{
    Capability, ChargeControl, ChargePhase, ChargerInfo, ChargerReadings, Chip, ChipDescriptor,
    ChipInfo, ClassInfo, DeviceClass, DeviceError, Direction, InfoItem, InputRegulation,
    Measurement, Notice, Severity, StatusFlag, Telemetry, TelemetryBody,
};

use crate::control::{ChargerScenario, SimControl};
use crate::physics::{Rng, SimClock, TimeMode, cc_cv_current_ma, ocv_mv};

const CV_START_SOC: f32 = 0.90;
const FULL_SOC: f32 = 0.995;
const PRECHARGE_SOC: f32 = 0.03;
const PRECHARGE_MA: f32 = 500.0;
const MIN_TAPER_MA: f32 = 100.0;
const CELL_RESISTANCE_MOHM: f32 = 35.0;
const CELL_FULL_MV: u32 = 4_200;
const MIN_SYSTEM_MV_PER_CELL: u32 = 3_200;
const EFFICIENCY: f32 = 0.95;
const OVERVOLTAGE_MV: u32 = 41_000;
const INPUT_LIMITED_LOAD_MW: u32 = 75_000;
const BATTERY_ONLY_LOAD_MW: u32 = 15_000;
/// Gần giống hệ số của chân PSYS: ~10 mV cho mỗi W tải hệ thống.
const PSYS_MV_PER_WATT: f32 = 10.0;
const CMPIN_MV: f32 = 1_650.0;

const FLAG_IIN_DPM: StatusFlag = StatusFlag {
    id: "IN_IIN_DPM",
    description: "Input current regulation active",
    severity: Severity::Info,
};
const FLAG_INHIBIT: StatusFlag = StatusFlag {
    id: "CHRG_INHIBIT",
    description: "Charging inhibited",
    severity: Severity::Info,
};
const FLAG_ACOV: StatusFlag = StatusFlag {
    id: "FAULT_ACOV",
    description: "Adapter over-voltage",
    severity: Severity::Alarm,
};

static CAPABILITIES: [Capability; 3] = [
    Capability::Telemetry,
    Capability::Maintenance,
    Capability::ChargeControl,
];

/// Cấu hình bộ sạc giả lập.
#[derive(Debug, Clone, PartialEq)]
pub struct SimChargerConfig {
    /// Số cell nối tiếp, 2–5 (dải của BQ25773).
    pub cell_count: u8,
    pub design_capacity_mah: u32,
    pub health_pct: u8,
    /// Mức pin ban đầu, 0.0–1.0.
    pub initial_soc: f32,
    pub adapter_mv: u32,
    pub adapter_limit_ma: u32,
    /// Dòng sạc đã lập trình.
    pub charge_current_ma: u32,
    /// Tải hệ thống khi sạc bình thường.
    pub system_load_mw: u32,
    /// `None` = tắt watchdog (WDTMR_ADJ = 00).
    pub watchdog: Option<Duration>,
    pub time: TimeMode,
    pub seed: u64,
}

impl Default for SimChargerConfig {
    fn default() -> Self {
        Self {
            cell_count: 4,
            design_capacity_mah: 5_000,
            health_pct: 96,
            initial_soc: 0.62,
            adapter_mv: 20_000,
            adapter_limit_ma: 3_250,
            charge_current_ma: 3_000,
            system_load_mw: 8_000,
            watchdog: Some(Duration::from_secs(175)),
            time: TimeMode::Realtime { speed: 30.0 },
            seed: 0x5EED_BA77_0000_0001,
        }
    }
}

/// Dòng năng lượng của lần bước mô phỏng gần nhất.
#[derive(Debug, Clone, Copy, Default)]
struct Flow {
    converter_on: bool,
    input_mv: u32,
    input_ma: f32,
    battery_ma: f32,
    load_mw: u32,
    limited: bool,
    inhibit: bool,
    overvoltage: bool,
}

/// Bộ sạc giả lập.
pub struct SimCharger {
    descriptor: ChipDescriptor,
    config: SimChargerConfig,
    control: SimControl,
    rng: Rng,
    clock: SimClock,
    soc: f32,
    flow: Flow,
    last_scenario: ChargerScenario,
    adc_enabled: bool,
    charge_enabled: bool,
    charge_voltage_mv: u16,
    reset_by_watchdog: bool,
    watchdog_elapsed: Duration,
}

impl SimCharger {
    pub fn new(config: SimChargerConfig) -> Self {
        Self::with_control(config, SimControl::default())
    }

    pub fn with_control(mut config: SimChargerConfig, control: SimControl) -> Self {
        config.cell_count = config.cell_count.clamp(2, 5);
        config.initial_soc = config.initial_soc.clamp(0.0, 1.0);
        Self {
            descriptor: ChipDescriptor {
                id: crate::registry::CHARGER_ID,
                vendor: "peaBattery",
                model: "BQ25773 (sim)",
                class: DeviceClass::Charger,
                revision: None,
                capabilities: &CAPABILITIES,
            },
            rng: Rng::new(config.seed),
            clock: SimClock::new(config.time),
            soc: config.initial_soc,
            flow: Flow::default(),
            last_scenario: control.charger_scenario(),
            adc_enabled: false, // giá trị sau khi cấp nguồn: ADC tắt
            charge_enabled: true,
            charge_voltage_mv: u16::from(config.cell_count) * CELL_FULL_MV as u16,
            reset_by_watchdog: false,
            watchdog_elapsed: Duration::ZERO,
            control,
            config,
        }
    }

    pub fn control(&self) -> SimControl {
        self.control.clone()
    }

    fn full_charge_capacity_mah(&self) -> f32 {
        self.config.design_capacity_mah as f32 * f32::from(self.config.health_pct) / 100.0
    }

    fn charge_target_ma(&self) -> f32 {
        let programmed = self.config.charge_current_ma as f32;
        if self.soc < PRECHARGE_SOC {
            programmed.min(PRECHARGE_MA)
        } else {
            cc_cv_current_ma(self.soc, programmed, CV_START_SOC, FULL_SOC, MIN_TAPER_MA)
        }
    }

    /// Tiến trạng thái mô phỏng `dt` thời gian ảo.
    pub fn step(&mut self, dt: Duration) {
        let scenario = self.control.charger_scenario();
        if scenario != self.last_scenario {
            // Đổi kịch bản = host lập trình lại bộ sạc.
            self.last_scenario = scenario;
            self.charge_enabled = true;
            self.reset_by_watchdog = false;
            self.watchdog_elapsed = Duration::ZERO;
        }

        if let Some(timeout) = self.config.watchdog {
            self.watchdog_elapsed += dt;
            if self.watchdog_elapsed >= timeout {
                // Đúng như datasheet: dòng sạc về 0, ADC tắt.
                self.charge_enabled = false;
                self.adc_enabled = false;
                self.reset_by_watchdog = true;
                self.watchdog_elapsed = Duration::ZERO;
            }
        }

        let (input_mv, limit_ma, load_mw, inhibit, overvoltage) = match scenario {
            ChargerScenario::Charge => (
                self.config.adapter_mv,
                self.config.adapter_limit_ma,
                self.config.system_load_mw,
                false,
                false,
            ),
            ChargerScenario::InputLimited => (
                self.config.adapter_mv,
                self.config.adapter_limit_ma,
                INPUT_LIMITED_LOAD_MW.max(self.config.system_load_mw),
                false,
                false,
            ),
            ChargerScenario::BatteryOnly => (0, 0, BATTERY_ONLY_LOAD_MW, false, false),
            ChargerScenario::Inhibited => (
                self.config.adapter_mv,
                self.config.adapter_limit_ma,
                self.config.system_load_mw,
                true,
                false,
            ),
            ChargerScenario::AdapterOvervoltage => {
                (OVERVOLTAGE_MV, 0, self.config.system_load_mw, false, true)
            }
        };

        let converter_on = input_mv > 0 && !overvoltage;
        let pack_v = f32::from(self.config.cell_count) * ocv_mv(self.soc) / 1000.0; // V
        let load = load_mw as f32;

        let (battery_ma, input_ma, limited) = if converter_on {
            let available_mw = input_mv as f32 * limit_ma as f32 / 1000.0 * EFFICIENCY;
            let want_ma = if inhibit || !self.charge_enabled {
                0.0
            } else {
                self.charge_target_ma()
            };
            let needed_mw = load + want_ma * pack_v;
            let (battery_ma, input_mw, limited) = if needed_mw <= available_mw {
                (want_ma, needed_mw / EFFICIENCY, false)
            } else {
                // Adapter không đủ: giữ dòng vào ở mức giới hạn, phần còn lại do pin
                // gánh (battery_ma có thể âm).
                (
                    (available_mw - load) / pack_v,
                    available_mw / EFFICIENCY,
                    true,
                )
            };
            (battery_ma, input_mw / (input_mv as f32 / 1000.0), limited)
        } else {
            (-load / pack_v, 0.0, false)
        };

        let noise = |rng: &mut Rng, amplitude: f32, value: f32| {
            if value == 0.0 {
                0.0
            } else {
                value + rng.symmetric(amplitude)
            }
        };
        let battery_ma = if battery_ma == 0.0 {
            self.rng.symmetric(3.0)
        } else {
            noise(&mut self.rng, 10.0, battery_ma)
        };
        let input_ma = noise(&mut self.rng, 5.0, input_ma);

        // mA × s / 3600 = mAh.
        let delta_mah = battery_ma * dt.as_secs_f32() / 3600.0;
        self.soc = (self.soc + delta_mah / self.full_charge_capacity_mah()).clamp(0.0, 1.0);

        self.flow = Flow {
            converter_on,
            input_mv,
            input_ma,
            battery_ma,
            load_mw,
            limited,
            inhibit,
            overvoltage,
        };
    }

    fn phase(&self) -> ChargePhase {
        let flow = &self.flow;
        if !flow.converter_on || flow.inhibit || !self.charge_enabled {
            ChargePhase::NotCharging
        } else if self.soc >= FULL_SOC {
            ChargePhase::Done
        } else if self.soc < PRECHARGE_SOC {
            ChargePhase::PreCharge
        } else if flow.battery_ma < Direction::IDLE_BAND_MA as f32 {
            ChargePhase::NotCharging // adapter quá tải, pin đang cấp bù
        } else if self.soc < CV_START_SOC {
            ChargePhase::ConstantCurrent
        } else {
            ChargePhase::ConstantVoltage
        }
    }

    fn telemetry(&mut self) -> Telemetry {
        let flow = self.flow;
        let adc = self.adc_enabled;
        let cells = u32::from(self.config.cell_count);
        let battery_mv = (f32::from(self.config.cell_count)
            * (ocv_mv(self.soc) + flow.battery_ma / 1000.0 * CELL_RESISTANCE_MOHM)
            + self.rng.symmetric(3.0))
        .round() as u32;
        let system_mv = if flow.converter_on {
            battery_mv.max(cells * MIN_SYSTEM_MV_PER_CELL)
        } else {
            battery_mv
        };

        // Giá trị đọc từ thanh ghi cấu hình/trạng thái: luôn có, không cần ADC.
        let mut readings = ChargerReadings {
            phase: Some(self.phase()),
            adapter_present: Some(flow.converter_on),
            otg_active: Some(false),
            input_current_limit_ma: Some(self.config.adapter_limit_ma),
            input_regulation: flow.limited.then_some(InputRegulation::Current),
            charge_voltage_target_mv: Some(u32::from(self.charge_voltage_mv)),
            charge_current_target_ma: Some(if self.charge_enabled {
                self.config.charge_current_ma
            } else {
                0
            }),
            ..ChargerReadings::default()
        };
        // Giá trị đo bằng ADC: chỉ có khi ADC đã được bật.
        if adc {
            readings.input_voltage_mv = Some(flow.input_mv);
            readings.input_current_ma = Some(flow.input_ma.round() as i32);
            readings.battery_voltage_mv = Some(battery_mv);
            readings.battery_current_ma = Some(flow.battery_ma.round() as i32);
            readings.system_voltage_mv = Some(system_mv);
            readings.extras = vec![
                Measurement {
                    label: "PSYS pin",
                    value: f64::from(flow.load_mw) / 1000.0 * f64::from(PSYS_MV_PER_WATT),
                    unit: "mV",
                    decimals: 0,
                },
                Measurement {
                    label: "CMPIN pin",
                    value: f64::from(CMPIN_MV + self.rng.symmetric(2.0)),
                    unit: "mV",
                    decimals: 0,
                },
            ];
        }

        let mut flags = Vec::new();
        if flow.limited {
            flags.push(FLAG_IIN_DPM);
        }
        if flow.inhibit {
            flags.push(FLAG_INHIBIT);
        }
        if flow.overvoltage {
            flags.push(FLAG_ACOV);
        }
        let mut notices = Vec::new();
        if !adc {
            notices.push(Notice {
                id: "adc_off",
                text: "ADC is disabled: voltage and current readings are unavailable",
            });
        }
        if self.reset_by_watchdog {
            notices.push(Notice {
                id: "watchdog_expired",
                text: "Watchdog expired: charge current was reset to 0",
            });
        }

        Telemetry {
            taken_at: SystemTime::now(),
            body: TelemetryBody::Charger(readings),
            temperatures: Vec::new(),
            flags,
            notices,
        }
    }

    fn ensure_link(&self) -> Result<(), DeviceError> {
        if self.control.link_up() {
            Ok(())
        } else {
            Err(DeviceError::Timeout)
        }
    }
}

impl Chip for SimCharger {
    fn descriptor(&self) -> &ChipDescriptor {
        &self.descriptor
    }

    fn identify(&mut self) -> Result<ChipInfo, DeviceError> {
        self.ensure_link()?;
        let item = |label, value: String| InfoItem { label, value };
        Ok(ChipInfo {
            identity: vec![
                item("Manufacturer ID", "0x40".into()),
                item("Device ID", "0x09".into()),
                item("I²C address", "0x6B".into()),
                item("Charge sense resistor", "5 mΩ".into()),
                item("Input sense resistor", "10 mΩ".into()),
            ],
            class: ClassInfo::Charger(ChargerInfo {
                cell_count: Some(self.config.cell_count),
                charge_sense_milliohm: Some(5),
                input_sense_milliohm: Some(10),
            }),
        })
    }

    fn poll(&mut self) -> Result<Telemetry, DeviceError> {
        self.ensure_link()?;
        let dt = self.clock.next_step();
        self.step(dt);
        Ok(self.telemetry())
    }

    fn charge_control(&mut self) -> Option<&mut dyn ChargeControl> {
        Some(self)
    }

    fn maintain(&mut self) -> Result<Option<&'static str>, DeviceError> {
        self.ensure_link()?;
        let adc_was_off = !self.adc_enabled;
        let watchdog_due = self
            .config
            .watchdog
            .is_some_and(|timeout| self.watchdog_elapsed >= timeout / 3);
        if !adc_was_off && !watchdog_due {
            return Ok(None);
        }
        // Chỉ làm việc duy trì: bật ADC và làm mới watchdog. Không bật lại dòng sạc
        // (đó là thay đổi cấu hình, thuộc `AccessMode::Control`).
        self.adc_enabled = true;
        self.watchdog_elapsed = Duration::ZERO;
        Ok(Some(if adc_was_off {
            "enable_adc"
        } else {
            "refresh_watchdog"
        }))
    }
}

/// Giống BQ25773: bước 8 mA / 4 mV, kẹp 128–16320 mA và 5000–23000 mV; ghi 0 V tắt
/// dòng sạc mà giữ điện áp; mọi lần ghi cũng làm mới watchdog.
impl ChargeControl for SimCharger {
    fn set_charge_current_ma(&mut self, current_ma: u16) -> Result<u16, DeviceError> {
        self.ensure_link()?;
        let accepted = if current_ma == 0 {
            0
        } else {
            current_ma.clamp(128, 16_320) & !0x7
        };
        self.config.charge_current_ma = u32::from(accepted);
        self.charge_enabled = accepted > 0;
        self.reset_by_watchdog = false;
        self.watchdog_elapsed = Duration::ZERO;
        Ok(accepted)
    }

    fn set_charge_voltage_mv(&mut self, voltage_mv: u16) -> Result<u16, DeviceError> {
        self.ensure_link()?;
        self.watchdog_elapsed = Duration::ZERO;
        if voltage_mv == 0 {
            self.config.charge_current_ma = 0;
            self.charge_enabled = false;
        } else {
            self.charge_voltage_mv = voltage_mv.clamp(5_000, 23_000) & !0x3;
        }
        Ok(self.charge_voltage_mv)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn charger_with(scenario: ChargerScenario, config: SimChargerConfig) -> SimCharger {
        let control = SimControl::default();
        control.set_charger_scenario(scenario);
        SimCharger::with_control(config, control)
    }

    /// Cấu hình tất định, watchdog tắt để các test không bị cắt ngang.
    fn config() -> SimChargerConfig {
        SimChargerConfig {
            watchdog: None,
            time: TimeMode::Fixed(Duration::from_secs(60)),
            ..SimChargerConfig::default()
        }
    }

    fn readings(telemetry: &Telemetry) -> &ChargerReadings {
        match &telemetry.body {
            TelemetryBody::Charger(readings) => readings,
            TelemetryBody::Gauge(_) => panic!("expected charger telemetry"),
        }
    }

    fn flag_ids(telemetry: &Telemetry) -> Vec<&'static str> {
        telemetry.flags.iter().map(|f| f.id).collect()
    }

    fn enabled(mut charger: SimCharger) -> SimCharger {
        assert_eq!(charger.maintain().unwrap(), Some("enable_adc"));
        charger
    }

    #[test]
    fn adc_is_off_until_maintained_and_status_registers_still_read() {
        let mut charger = charger_with(ChargerScenario::Charge, config());
        let t = charger.poll().unwrap();
        let r = readings(&t);
        assert_eq!(r.battery_voltage_mv, None);
        assert_eq!(r.input_current_ma, None);
        assert_eq!(r.adapter_present, Some(true));
        assert_eq!(r.phase, Some(ChargePhase::ConstantCurrent));
        assert_eq!(r.charge_current_target_ma, Some(3_000));
        assert!(t.notices.iter().any(|n| n.id == "adc_off"));

        charger.maintain().unwrap();
        let t = charger.poll().unwrap();
        assert!(readings(&t).battery_voltage_mv.is_some());
        assert!(!t.notices.iter().any(|n| n.id == "adc_off"));
    }

    #[test]
    fn charging_follows_cc_then_cv_then_done() {
        let mut charger = enabled(charger_with(
            ChargerScenario::Charge,
            SimChargerConfig {
                initial_soc: 0.5,
                ..config()
            },
        ));
        let mut seen = Vec::new();
        for _ in 0..400 {
            let t = charger.poll().unwrap();
            let phase = readings(&t).phase.unwrap();
            if seen.last() != Some(&phase) {
                seen.push(phase);
            }
            if phase == ChargePhase::Done {
                break;
            }
        }
        assert_eq!(
            seen,
            [
                ChargePhase::ConstantCurrent,
                ChargePhase::ConstantVoltage,
                ChargePhase::Done
            ]
        );
        let t = charger.poll().unwrap();
        let r = readings(&t);
        assert!(r.battery_current_ma.unwrap().abs() < Direction::IDLE_BAND_MA);
        assert!(r.battery_voltage_mv.unwrap() <= 4 * 4_250);
    }

    #[test]
    fn overloaded_adapter_limits_input_and_battery_supplements() {
        let mut charger = enabled(charger_with(ChargerScenario::InputLimited, config()));
        let t = charger.poll().unwrap();
        let r = readings(&t);
        assert_eq!(r.input_regulation, Some(InputRegulation::Current));
        assert!(flag_ids(&t).contains(&"IN_IIN_DPM"));
        assert!(
            r.battery_current_ma.unwrap() < 0,
            "battery must supply the shortfall"
        );
        assert_eq!(r.phase, Some(ChargePhase::NotCharging));
        let limit = i32::try_from(r.input_current_limit_ma.unwrap()).unwrap();
        assert!(r.input_current_ma.unwrap() <= limit + 50);
    }

    #[test]
    fn battery_only_has_no_adapter_and_discharges() {
        let mut charger = enabled(charger_with(ChargerScenario::BatteryOnly, config()));
        let t = charger.poll().unwrap();
        let r = readings(&t);
        assert_eq!(r.adapter_present, Some(false));
        assert_eq!(r.input_current_ma, Some(0));
        assert!(r.battery_current_ma.unwrap() < 0);
        assert_eq!(r.system_voltage_mv, r.battery_voltage_mv);
    }

    #[test]
    fn overvoltage_and_inhibit_raise_their_flags() {
        let mut charger = enabled(charger_with(ChargerScenario::AdapterOvervoltage, config()));
        let t = charger.poll().unwrap();
        assert!(flag_ids(&t).contains(&"FAULT_ACOV"));
        assert_eq!(t.worst_severity(), Some(Severity::Alarm));
        assert_eq!(readings(&t).adapter_present, Some(false));

        let mut charger = enabled(charger_with(ChargerScenario::Inhibited, config()));
        let t = charger.poll().unwrap();
        assert!(flag_ids(&t).contains(&"CHRG_INHIBIT"));
        assert_eq!(readings(&t).phase, Some(ChargePhase::NotCharging));
    }

    #[test]
    fn watchdog_expiry_stops_charging_and_adc_unless_maintained() {
        let watchdog = SimChargerConfig {
            watchdog: Some(Duration::from_secs(175)),
            ..config()
        };

        // Không duy trì: sau 3 bước 60 s (> 175 s) mọi thứ bị reset.
        let mut idle = enabled(charger_with(ChargerScenario::Charge, watchdog.clone()));
        let mut last = idle.poll().unwrap();
        for _ in 0..3 {
            last = idle.poll().unwrap();
        }
        let r = readings(&last);
        assert_eq!(r.charge_current_target_ma, Some(0));
        assert_eq!(r.battery_voltage_mv, None, "ADC must be off after expiry");
        assert_eq!(r.phase, Some(ChargePhase::NotCharging));
        assert!(last.notices.iter().any(|n| n.id == "watchdog_expired"));

        // Có duy trì: watchdog luôn được làm mới, sạc không bị cắt.
        let mut kept = charger_with(ChargerScenario::Charge, watchdog);
        let mut refreshed = 0;
        for _ in 0..12 {
            if kept.maintain().unwrap() == Some("refresh_watchdog") {
                refreshed += 1;
            }
            last = kept.poll().unwrap();
        }
        assert!(refreshed >= 3, "refreshed only {refreshed} times");
        let r = readings(&last);
        assert_eq!(r.charge_current_target_ma, Some(3_000));
        assert!(r.battery_voltage_mv.is_some());
        assert!(!last.notices.iter().any(|n| n.id == "watchdog_expired"));
    }

    #[test]
    fn maintenance_does_not_revive_charging_but_a_scenario_change_does() {
        let watchdog = SimChargerConfig {
            watchdog: Some(Duration::from_secs(100)),
            ..config()
        };
        let control = SimControl::default();
        let mut charger = SimCharger::with_control(watchdog, control.clone());
        for _ in 0..3 {
            charger.poll().unwrap();
        }
        charger.maintain().unwrap();
        let t = charger.poll().unwrap();
        assert_eq!(
            readings(&t).charge_current_target_ma,
            Some(0),
            "maintain must not write config"
        );

        control.set_charger_scenario(ChargerScenario::Inhibited);
        control.set_charger_scenario(ChargerScenario::Charge);
        // Đổi kịch bản trong lúc chip không được đọc vẫn tính là "lập trình lại".
        control.set_charger_scenario(ChargerScenario::InputLimited);
        let t = charger.poll().unwrap();
        assert_eq!(readings(&t).charge_current_target_ma, Some(3_000));
    }

    #[test]
    fn link_loss_times_out_for_every_operation() {
        let mut charger = charger_with(ChargerScenario::Charge, config());
        charger.control().set_link_up(false);
        assert_eq!(charger.poll().unwrap_err(), DeviceError::Timeout);
        assert_eq!(charger.identify().unwrap_err(), DeviceError::Timeout);
        assert_eq!(charger.maintain().unwrap_err(), DeviceError::Timeout);
    }

    #[test]
    fn identity_matches_the_register_map() {
        let mut charger = charger_with(ChargerScenario::Charge, config());
        let info = charger.identify().unwrap();
        assert!(
            info.identity
                .iter()
                .any(|i| i.label == "Manufacturer ID" && i.value == "0x40")
        );
        assert!(
            info.identity
                .iter()
                .any(|i| i.label == "Device ID" && i.value == "0x09")
        );
        assert!(matches!(
            info.class,
            ClassInfo::Charger(ChargerInfo {
                cell_count: Some(4),
                ..
            })
        ));
    }

    #[test]
    fn charge_control_quantizes_and_follows_the_chip_quirks() {
        let mut charger = charger_with(ChargerScenario::Charge, config());
        let control = charger.charge_control().unwrap();
        assert_eq!(control.set_charge_current_ma(2_005), Ok(2_000));
        assert_eq!(control.set_charge_voltage_mv(16_501), Ok(16_500));
        let t = charger.poll().unwrap();
        assert_eq!(readings(&t).charge_current_target_ma, Some(2_000));
        assert_eq!(readings(&t).charge_voltage_target_mv, Some(16_500));

        assert_eq!(
            charger.set_charge_voltage_mv(0),
            Ok(16_500),
            "0 V keeps the voltage"
        );
        let t = charger.poll().unwrap();
        assert_eq!(readings(&t).charge_current_target_ma, Some(0));
        assert_eq!(readings(&t).phase, Some(ChargePhase::NotCharging));
    }

    #[test]
    fn same_seed_gives_same_samples() {
        let (mut a, mut b) = (
            enabled(charger_with(ChargerScenario::Charge, config())),
            enabled(charger_with(ChargerScenario::Charge, config())),
        );
        for _ in 0..10 {
            let mut x = a.poll().unwrap();
            let y = b.poll().unwrap();
            x.taken_at = y.taken_at;
            assert_eq!(x, y);
        }
    }
}
