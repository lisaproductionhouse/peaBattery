//! Đồng hồ đo pin giả lập.

use std::time::{Duration, SystemTime};

use peabattery_core::{
    Capability, Chip, ChipDescriptor, ChipInfo, ControlError, DeviceError, Direction,
    GaugeReadings, InfoItem, PackInfo, SecurityControl, SecurityState, Severity, StatusFlag,
    Telemetry, TemperatureReading,
};

use crate::control::{GaugeScenario, SimControl};
use crate::physics::{Rng, SimClock, TimeMode, cc_cv_current_ma, ocv_mv};

const EMPTY_SOC: f32 = 0.03;
const FULL_SOC: f32 = 0.995;
const LOW_SOC: f32 = 0.15;
const DISCHARGE_MA: f32 = 1_800.0;
const HEAVY_DISCHARGE_MA: f32 = 3_500.0;
const CHARGE_MA: f32 = 2_000.0;
const CV_START_SOC: f32 = 0.90;
const MIN_CHARGE_MA: f32 = 100.0;
const CELL_RESISTANCE_MOHM: f32 = 35.0;
const AMBIENT_C: f32 = 25.0;
const HEATING_C_PER_A2: f32 = 1.6;
const OVERHEAT_C: f32 = 72.0;
const THERMAL_TAU_S: f32 = 240.0;
const OVER_TEMP_ALARM_C: f32 = 55.0;
const OVER_TEMP_FAULT_C: f32 = 65.0;
const IMBALANCE_SLEW_MV: f32 = 20.0;

const FLAG_DSG: StatusFlag = StatusFlag {
    id: "DSG",
    description: "Discharging",
    severity: Severity::Info,
};
const FLAG_FC: StatusFlag = StatusFlag {
    id: "FC",
    description: "Fully charged",
    severity: Severity::Info,
};
const FLAG_FD: StatusFlag = StatusFlag {
    id: "FD",
    description: "Fully discharged",
    severity: Severity::Warning,
};
const FLAG_RCA: StatusFlag = StatusFlag {
    id: "RCA",
    description: "Remaining capacity alarm",
    severity: Severity::Warning,
};
const FLAG_OTA: StatusFlag = StatusFlag {
    id: "OTA",
    description: "Over-temperature alarm",
    severity: Severity::Alarm,
};
const FLAG_OTD: StatusFlag = StatusFlag {
    id: "OTD",
    description: "Over-temperature in discharge",
    severity: Severity::Fault,
};

static CAPABILITIES: [Capability; 2] = [Capability::Telemetry, Capability::SecurityModes];

/// Khoá bảo mật mặc định của bộ mô phỏng. Đây **không phải** giá trị mặc định
/// thật của TI — mỗi pack có khoá riêng do nhà sản xuất đặt — chỉ để tiện bấm
/// thử luồng unseal/full access mà không phải gõ tay lúc phát triển.
pub const DEMO_UNSEAL_KEY: [u16; 2] = [0x1234, 0x5678];
pub const DEMO_FULL_ACCESS_KEY: [u16; 2] = [0x8765, 0x4321];

/// Cấu hình pack giả lập.
#[derive(Debug, Clone, PartialEq)]
pub struct SimGaugeConfig {
    /// Số cell nối tiếp, 1–4 (giống dải của BQ40Z50).
    pub cell_count: u8,
    pub design_capacity_mah: u32,
    pub health_pct: u8,
    pub cycle_count: u16,
    /// Mức pin ban đầu, 0.0–1.0.
    pub initial_soc: f32,
    pub time: TimeMode,
    /// Hạt giống cho nhiễu đo; cùng hạt giống → cùng kết quả.
    pub seed: u64,
    pub unseal_key: [u16; 2],
    pub full_access_key: [u16; 2],
}

impl Default for SimGaugeConfig {
    fn default() -> Self {
        Self {
            cell_count: 4,
            design_capacity_mah: 5_000,
            health_pct: 96,
            cycle_count: 112,
            initial_soc: 0.62,
            time: TimeMode::Realtime { speed: 60.0 },
            seed: 0x9E37_79B9_7F4A_7C15,
            unseal_key: DEMO_UNSEAL_KEY,
            full_access_key: DEMO_FULL_ACCESS_KEY,
        }
    }
}

fn imbalance_target_mv(index: usize, cells: usize) -> f32 {
    if cells < 2 {
        0.0
    } else if index == 0 {
        25.0
    } else if index == cells - 1 {
        -75.0
    } else {
        0.0
    }
}

fn centi(celsius: f32) -> i16 {
    (celsius * 100.0).round() as i16
}

fn active_flags(soc: f32, temperature_c: f32, direction: Direction) -> Vec<StatusFlag> {
    let mut flags = Vec::new();
    if direction == Direction::Discharging {
        flags.push(FLAG_DSG);
    }
    if soc >= FULL_SOC {
        flags.push(FLAG_FC);
    }
    if soc <= EMPTY_SOC {
        flags.push(FLAG_FD);
    } else if soc < LOW_SOC {
        flags.push(FLAG_RCA);
    }
    if temperature_c >= OVER_TEMP_ALARM_C {
        flags.push(FLAG_OTA);
    }
    if temperature_c >= OVER_TEMP_FAULT_C && direction == Direction::Discharging {
        flags.push(FLAG_OTD);
    }
    flags
}

/// Đồng hồ pin giả lập.
pub struct SimGauge {
    descriptor: ChipDescriptor,
    config: SimGaugeConfig,
    control: SimControl,
    rng: Rng,
    clock: SimClock,
    soc: f32,
    current_ma: f32,
    temperature_c: f32,
    cell_offsets_mv: Vec<f32>,
    security: SecurityState,
}

impl SimGauge {
    pub fn new(config: SimGaugeConfig) -> Self {
        Self::with_control(config, SimControl::default())
    }

    pub fn with_control(mut config: SimGaugeConfig, control: SimControl) -> Self {
        config.cell_count = config.cell_count.clamp(1, 4);
        config.initial_soc = config.initial_soc.clamp(0.0, 1.0);
        let cells = usize::from(config.cell_count);
        Self {
            descriptor: ChipDescriptor {
                id: crate::registry::GAUGE_ID,
                vendor: "peaBattery",
                model: "Gauge (sim)",
                revision: None,
                capabilities: &CAPABILITIES,
            },
            rng: Rng::new(config.seed),
            clock: SimClock::new(config.time),
            soc: config.initial_soc,
            current_ma: 0.0,
            temperature_c: AMBIENT_C,
            cell_offsets_mv: vec![0.0; cells],
            security: SecurityState::Sealed,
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

    /// Tiến trạng thái mô phỏng `dt` thời gian ảo.
    pub fn step(&mut self, dt: Duration) {
        let scenario = self.control.gauge_scenario();
        let dt_s = dt.as_secs_f32();

        let target_ma = match scenario {
            GaugeScenario::Idle => 0.0,
            GaugeScenario::Discharge | GaugeScenario::CellImbalance => {
                if self.soc <= EMPTY_SOC {
                    0.0
                } else {
                    -DISCHARGE_MA
                }
            }
            GaugeScenario::OverTemperature => {
                if self.soc <= EMPTY_SOC {
                    0.0
                } else {
                    -HEAVY_DISCHARGE_MA
                }
            }
            GaugeScenario::Charge => {
                cc_cv_current_ma(self.soc, CHARGE_MA, CV_START_SOC, FULL_SOC, MIN_CHARGE_MA)
            }
        };
        let noise = if target_ma == 0.0 { 3.0 } else { 12.0 };
        self.current_ma = target_ma + self.rng.symmetric(noise);

        // mA × s / 3600 = mAh.
        let delta_mah = self.current_ma * dt_s / 3600.0;
        self.soc = (self.soc + delta_mah / self.full_charge_capacity_mah()).clamp(0.0, 1.0);
        if scenario == GaugeScenario::Charge && self.soc >= FULL_SOC {
            // Bộ sạc đã ngắt: cùng một mẫu vừa báo FC vừa có dòng ≈ 0.
            self.current_ma = self.rng.symmetric(3.0);
        }

        let amps = self.current_ma / 1000.0;
        let target_c = if scenario == GaugeScenario::OverTemperature {
            OVERHEAT_C
        } else {
            AMBIENT_C + HEATING_C_PER_A2 * amps * amps
        };
        let alpha = 1.0 - (-dt_s / THERMAL_TAU_S).exp();
        self.temperature_c += (target_c - self.temperature_c) * alpha;

        let cells = self.cell_offsets_mv.len();
        for (index, offset) in self.cell_offsets_mv.iter_mut().enumerate() {
            let target = if scenario == GaugeScenario::CellImbalance {
                imbalance_target_mv(index, cells)
            } else {
                0.0
            };
            *offset += (target - *offset).clamp(-IMBALANCE_SLEW_MV, IMBALANCE_SLEW_MV);
        }
    }

    fn telemetry(&mut self) -> Telemetry {
        let amps = self.current_ma / 1000.0;
        let ocv = ocv_mv(self.soc);
        let mut cells = Vec::with_capacity(self.cell_offsets_mv.len());
        for offset in &self.cell_offsets_mv {
            // V = OCV + I·R  (I > 0 khi sạc → điện áp tăng, khi xả → sụt).
            let mv = ocv + amps * CELL_RESISTANCE_MOHM + offset + self.rng.symmetric(1.5);
            cells.push(mv.round().clamp(2_500.0, 4_400.0) as u16);
        }
        let current_ma = self.current_ma.round() as i32;
        let full_charge = self.full_charge_capacity_mah();
        let remaining = self.soc * full_charge;
        let idle_band = Direction::IDLE_BAND_MA;

        let readings = GaugeReadings {
            pack_voltage_mv: cells.iter().map(|&c| u32::from(c)).sum(),
            current_ma,
            cell_voltages_mv: cells,
            relative_soc_pct: Some((self.soc * 100.0).round() as u8),
            state_of_health_pct: Some(self.config.health_pct),
            remaining_capacity_mah: Some(remaining.round() as u32),
            full_charge_capacity_mah: Some(full_charge.round() as u32),
            cycle_count: Some(self.config.cycle_count),
            time_to_empty_min: (current_ma <= -idle_band)
                .then(|| (remaining / -(current_ma as f32) * 60.0).round() as u32),
            time_to_full_min: (current_ma >= idle_band && self.soc < 1.0)
                .then(|| ((full_charge - remaining) / current_ma as f32 * 60.0).round() as u32),
        };
        let flags = active_flags(
            self.soc,
            self.temperature_c,
            Direction::of_current_ma(current_ma),
        );
        Telemetry {
            taken_at: SystemTime::now(),
            readings,
            temperatures: vec![
                TemperatureReading {
                    label: "Pack",
                    centi_celsius: centi(self.temperature_c),
                },
                TemperatureReading {
                    label: "FET",
                    centi_celsius: centi(self.temperature_c + 2.0 * amps.abs()),
                },
            ],
            flags,
            notices: Vec::new(),
            security: Some(self.security),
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

impl Chip for SimGauge {
    fn descriptor(&self) -> &ChipDescriptor {
        &self.descriptor
    }

    fn identify(&mut self) -> Result<ChipInfo, DeviceError> {
        self.ensure_link()?;
        let cells = self.config.cell_count;
        let pack = PackInfo {
            manufacturer: Some("peaBattery".into()),
            device_name: Some(format!("SIM-{cells}S")),
            chemistry: Some("LION".into()),
            serial_number: Some("0001".into()),
            cell_count: cells,
            design_capacity_mah: Some(self.config.design_capacity_mah),
            design_voltage_mv: Some(u32::from(cells) * 3_600),
        };
        let item = |label, value: String| InfoItem { label, value };
        Ok(ChipInfo {
            identity: vec![
                item("Manufacturer", "peaBattery".into()),
                item("Device name", format!("SIM-{cells}S")),
                item("Chemistry", "LION".into()),
                item(
                    "Design capacity",
                    format!("{} mAh", self.config.design_capacity_mah),
                ),
            ],
            pack,
        })
    }

    fn poll(&mut self) -> Result<Telemetry, DeviceError> {
        self.ensure_link()?;
        let dt = self.clock.next_step();
        self.step(dt);
        Ok(self.telemetry())
    }

    fn security_control(&mut self) -> Option<&mut dyn SecurityControl> {
        Some(self)
    }
}

/// Giống BQ40Z50: khoá sai không gây lỗi bus, chỉ không đổi mức; Seal luôn về
/// Sealed bất kể đang ở mức nào.
impl SecurityControl for SimGauge {
    fn security_state(&mut self) -> Result<SecurityState, DeviceError> {
        self.ensure_link()?;
        Ok(self.security)
    }

    fn send_access_key(&mut self, key: [u16; 2]) -> Result<(), DeviceError> {
        self.ensure_link()?;
        self.security = match self.security {
            SecurityState::Sealed if key == self.config.unseal_key => SecurityState::Unsealed,
            SecurityState::Unsealed if key == self.config.full_access_key => {
                SecurityState::FullAccess
            }
            other => other,
        };
        Ok(())
    }

    fn seal(&mut self) -> Result<(), DeviceError> {
        self.ensure_link()?;
        self.security = SecurityState::Sealed;
        Ok(())
    }
}

/// Nhỏ gọn cho UI/test: xin quyền rồi gửi khoá, bỏ qua các lỗi không áp dụng
/// được cho chip mô phỏng (không có bus thật nên không có [`ControlError::Device`]).
pub fn try_send_access_key(
    chip: &mut dyn Chip,
    key: [u16; 2],
) -> Result<SecurityState, ControlError> {
    let target = chip.security_control().ok_or(ControlError::Unsupported)?;
    target.send_access_key(key).map_err(ControlError::Device)?;
    target.security_state().map_err(ControlError::Device)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gauge(scenario: GaugeScenario) -> SimGauge {
        let control = SimControl::default();
        control.set_gauge_scenario(scenario);
        let config = SimGaugeConfig {
            time: TimeMode::Fixed(Duration::from_secs(60)),
            ..Default::default()
        };
        SimGauge::with_control(config, control)
    }

    fn flag_ids(telemetry: &Telemetry) -> Vec<&'static str> {
        telemetry.flags.iter().map(|f| f.id).collect()
    }

    #[test]
    fn discharge_lowers_soc_and_voltage() {
        let mut chip = gauge(GaugeScenario::Discharge);
        let first = chip.poll().unwrap();
        for _ in 0..30 {
            chip.poll().unwrap();
        }
        let later = chip.poll().unwrap();
        assert!(later.readings.relative_soc_pct < first.readings.relative_soc_pct);
        assert!(later.readings.pack_voltage_mv < first.readings.pack_voltage_mv);
        assert_eq!(later.readings.direction(), Direction::Discharging);
        assert_eq!(later.readings.cell_voltages_mv.len(), 4);
        assert!(flag_ids(&later).contains(&"DSG"));
        assert!(later.readings.time_to_empty_min.is_some());
        assert_eq!(later.security, Some(SecurityState::Sealed));
    }

    #[test]
    fn charge_reaches_full_then_stops() {
        let control = SimControl::default();
        control.set_gauge_scenario(GaugeScenario::Charge);
        let config = SimGaugeConfig {
            initial_soc: 0.5,
            time: TimeMode::Fixed(Duration::from_secs(60)),
            ..Default::default()
        };
        let mut chip = SimGauge::with_control(config, control);
        let mut last = chip.poll().unwrap();
        assert_eq!(last.readings.direction(), Direction::Charging);
        for _ in 0..400 {
            last = chip.poll().unwrap();
            if flag_ids(&last).contains(&"FC") {
                break;
            }
        }
        assert!(flag_ids(&last).contains(&"FC"), "never reached full");
        assert_eq!(last.readings.direction(), Direction::Idle);
        assert!(last.readings.cell_voltages_mv.iter().all(|&mv| mv <= 4_250));
    }

    #[test]
    fn over_temperature_raises_alarm_and_fault() {
        let mut chip = gauge(GaugeScenario::OverTemperature);
        let mut last = chip.poll().unwrap();
        for _ in 0..15 {
            last = chip.poll().unwrap();
        }
        let ids = flag_ids(&last);
        assert!(
            ids.contains(&"OTA") && ids.contains(&"OTD"),
            "flags: {ids:?}"
        );
        assert!(last.hottest().unwrap().celsius() >= 65.0);
        assert_eq!(last.worst_severity(), Some(Severity::Fault));
    }

    #[test]
    fn imbalance_spreads_cells_and_recovers() {
        let control = SimControl::default();
        control.set_gauge_scenario(GaugeScenario::CellImbalance);
        let config = SimGaugeConfig {
            time: TimeMode::Fixed(Duration::from_secs(60)),
            ..Default::default()
        };
        let mut chip = SimGauge::with_control(config, control.clone());
        let mut last = chip.poll().unwrap();
        for _ in 0..10 {
            last = chip.poll().unwrap();
        }
        assert!(last.readings.cell_stats().unwrap().delta_mv() >= 85);

        control.set_gauge_scenario(GaugeScenario::Idle);
        for _ in 0..10 {
            last = chip.poll().unwrap();
        }
        assert!(last.readings.cell_stats().unwrap().delta_mv() < 15);
    }

    #[test]
    fn link_loss_times_out_and_recovers() {
        let mut chip = gauge(GaugeScenario::Idle);
        let control = chip.control();
        assert!(chip.poll().is_ok());
        control.set_link_up(false);
        assert_eq!(chip.poll().unwrap_err(), DeviceError::Timeout);
        assert_eq!(chip.identify().unwrap_err(), DeviceError::Timeout);
        control.set_link_up(true);
        assert!(chip.poll().is_ok());
    }

    #[test]
    fn same_seed_gives_same_samples() {
        let (mut a, mut b) = (
            gauge(GaugeScenario::Discharge),
            gauge(GaugeScenario::Discharge),
        );
        for _ in 0..10 {
            let mut x = a.poll().unwrap();
            let y = b.poll().unwrap();
            x.taken_at = y.taken_at;
            assert_eq!(x, y);
        }
    }

    #[test]
    fn cell_count_is_clamped_to_chip_range() {
        let mut chip = SimGauge::new(SimGaugeConfig {
            cell_count: 9,
            ..Default::default()
        });
        assert_eq!(chip.identify().unwrap().pack.cell_count, 4);
    }

    #[test]
    fn wrong_key_does_not_change_state_right_key_unseals_then_full_access_then_reseal() {
        let mut chip = gauge(GaugeScenario::Idle);
        assert_eq!(chip.security_state().unwrap(), SecurityState::Sealed);

        chip.send_access_key([0, 0]).unwrap();
        assert_eq!(
            chip.security_state().unwrap(),
            SecurityState::Sealed,
            "wrong key, no change"
        );

        chip.send_access_key(DEMO_UNSEAL_KEY).unwrap();
        assert_eq!(chip.security_state().unwrap(), SecurityState::Unsealed);

        chip.send_access_key(DEMO_UNSEAL_KEY).unwrap(); // không phải khoá full access
        assert_eq!(chip.security_state().unwrap(), SecurityState::Unsealed);

        chip.send_access_key(DEMO_FULL_ACCESS_KEY).unwrap();
        assert_eq!(chip.security_state().unwrap(), SecurityState::FullAccess);

        chip.seal().unwrap();
        assert_eq!(chip.security_state().unwrap(), SecurityState::Sealed);
    }

    #[test]
    fn try_send_access_key_helper_goes_through_the_chip_trait() {
        let mut chip: Box<dyn Chip> = Box::new(gauge(GaugeScenario::Idle));
        assert_eq!(
            try_send_access_key(&mut *chip, DEMO_UNSEAL_KEY),
            Ok(SecurityState::Unsealed)
        );
    }
}
