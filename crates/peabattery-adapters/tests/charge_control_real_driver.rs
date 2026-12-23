//! Lệnh sạc: session (cổng quyền + giới hạn pack) → trait `Charger` chuẩn → driver
//! `bq25773` thật → BQ25773 mô phỏng mức thanh ghi.

use std::time::{Duration, SystemTime};

use bq25773::Bq25773;
use peabattery_adapters::StandardDriver;
use peabattery_core::{
    AccessMode, BusHandle, Capability, ChargeControl, ChargeLimits, ChargeSetting, ChargerInfo,
    ChargerReadings, Chip, ChipDescriptor, ChipFactory, ChipInfo, ClassInfo, ControlError,
    DeviceClass, DeviceError, SessionConfig, SessionEvent, Telemetry, TelemetryBody, session,
};
use peabattery_sim::i2c::SimI2cBus;
use pollster::block_on;

struct ControlOnlyCharger {
    descriptor: ChipDescriptor,
    driver: StandardDriver<Bq25773<BusHandle>>,
}

impl ControlOnlyCharger {
    fn new(bus: BusHandle) -> Self {
        Self {
            descriptor: ChipDescriptor {
                id: "test.bq25773",
                vendor: "Texas Instruments",
                model: "BQ25773",
                class: DeviceClass::Charger,
                revision: None,
                capabilities: &[Capability::Telemetry, Capability::ChargeControl],
            },
            driver: StandardDriver(Bq25773::new(bus)),
        }
    }
}

impl Chip for ControlOnlyCharger {
    fn descriptor(&self) -> &ChipDescriptor {
        &self.descriptor
    }

    fn identify(&mut self) -> Result<ChipInfo, DeviceError> {
        Ok(ChipInfo {
            identity: vec![],
            class: ClassInfo::Charger(ChargerInfo::default()),
        })
    }

    fn poll(&mut self) -> Result<Telemetry, DeviceError> {
        let fail = |_| DeviceError::Timeout;
        let current = block_on(self.driver.0.get_charging_current()).map_err(fail)?;
        Ok(Telemetry {
            taken_at: SystemTime::now(),
            body: TelemetryBody::Charger(ChargerReadings {
                charge_current_target_ma: Some(current.into()),
                ..ChargerReadings::default()
            }),
            temperatures: vec![],
            flags: vec![],
            notices: vec![],
        })
    }

    fn charge_control(&mut self) -> Option<&mut dyn ChargeControl> {
        Some(&mut self.driver)
    }
}

type Events = async_channel::Receiver<SessionEvent>;

fn start(bus: BusHandle, limits: Option<ChargeLimits>) -> (session::SessionHandle, Events) {
    let factory: ChipFactory = Box::new(move || Ok(Box::new(ControlOnlyCharger::new(bus))));
    let config = SessionConfig {
        poll_interval: Duration::from_millis(20),
        charge_limits: limits,
        ..SessionConfig::default()
    };
    session::spawn(factory, config).unwrap()
}

fn outcome(events: &Events) -> Result<u16, ControlError> {
    loop {
        match events.recv_blocking().unwrap() {
            SessionEvent::ControlResult { outcome, .. } => return outcome,
            SessionEvent::Disconnected(reason) => panic!("disconnected: {reason}"),
            _ => {}
        }
    }
}

fn programmed(bus: &BusHandle) -> (u16, u16) {
    let mut driver = Bq25773::new(bus.clone());
    let current = block_on(driver.get_charging_current()).unwrap();
    (current, block_on(driver.get_charging_voltage()).unwrap())
}

#[test]
fn writes_are_gated_by_mode_and_pack_limits_then_acknowledged_by_the_chip() {
    let bus = BusHandle::new(SimI2cBus::bq25773());
    let limits = ChargeLimits {
        max_current_ma: 3_000,
        max_voltage_mv: 16_800,
    };
    let (handle, events) = start(bus.clone(), Some(limits));

    handle.set_charge(ChargeSetting::CurrentMa(2_000));
    assert_eq!(outcome(&events), Err(ControlError::NotInControlMode));
    assert_eq!(programmed(&bus), (0, 0), "nothing may be written");

    handle.set_access_mode(AccessMode::Control);
    handle.set_charge(ChargeSetting::VoltageMv(16_800));
    assert_eq!(outcome(&events), Ok(16_800));
    handle.set_charge(ChargeSetting::CurrentMa(2_005));
    assert_eq!(
        outcome(&events),
        Ok(2_000),
        "the chip quantizes and acknowledges"
    );
    handle.set_charge(ChargeSetting::CurrentMa(4_000));
    assert_eq!(
        outcome(&events),
        Err(ControlError::AboveLimit { limit: 3_000 })
    );
    assert_eq!(programmed(&bus), (2_000, 16_800));
    handle.stop_and_join();
}

#[test]
fn without_pack_limits_only_turning_charge_off_is_allowed() {
    let (handle, events) = start(BusHandle::new(SimI2cBus::bq25773()), None);
    handle.set_access_mode(AccessMode::Control);
    handle.set_charge(ChargeSetting::CurrentMa(1_000));
    assert_eq!(outcome(&events), Err(ControlError::NoLimits));
    handle.set_charge(ChargeSetting::CurrentMa(0));
    assert_eq!(outcome(&events), Ok(0));
    handle.stop_and_join();
}
