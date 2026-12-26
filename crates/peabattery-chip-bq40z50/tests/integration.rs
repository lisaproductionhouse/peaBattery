//! Xuyên suốt: driver `bq40z50-rx` thật → `Bq40z50Chip` → đồng hồ pin mô phỏng
//! mức bus (`peabattery_sim::i2c::Bq40z50Gauge`), gồm cả luồng bảo mật và dây
//! nối qua `session` giống như UI sẽ dùng.

use std::time::Duration;

use peabattery_adapters::BlockingDelay;
use peabattery_chip_bq40z50::Bq40z50Chip;
use peabattery_core::{
    AccessMode, BusHandle, Chip, ChipFactory, ControlError, SecurityCommand, SecurityControl,
    SecurityState, SessionConfig, SessionEvent, session,
};
use peabattery_sim::i2c::{Bq40z50Gauge, SimI2cBus};
use peabattery_sim::{DEMO_FULL_ACCESS_KEY, DEMO_UNSEAL_KEY};

fn bus(gauge: Bq40z50Gauge) -> BusHandle {
    BusHandle::new(SimI2cBus::default().with_device(Bq40z50Gauge::ADDRESS, gauge))
}

fn chip(gauge: Bq40z50Gauge) -> Bq40z50Chip<BusHandle, BlockingDelay> {
    Bq40z50Chip::new(bus(gauge), BlockingDelay, 4)
}

#[test]
fn reads_identity_cell_voltages_and_extended_flags() {
    let mut chip = chip(Bq40z50Gauge::default());
    let info = chip.identify().unwrap();
    assert_eq!(
        info.pack.manufacturer.as_deref(),
        Some(Bq40z50Gauge::MANUFACTURER)
    );
    assert_eq!(info.pack.cell_count, 4);

    let telemetry = chip.poll().unwrap();
    // CellVoltage1..4 mô phỏng ở peabattery-sim::i2c, đọc theo đúng thứ tự 1..4.
    assert_eq!(
        telemetry.readings.cell_voltages_mv,
        [3712, 3700, 3705, 3695]
    );
    assert_eq!(telemetry.security, Some(SecurityState::Sealed));
    // BatteryStatus giả lập đặt DSG; OperationStatus mặc định không thêm cờ nào.
    assert_eq!(
        telemetry.flags.iter().map(|f| f.id).collect::<Vec<_>>(),
        ["DSG"]
    );
}

#[test]
fn security_ladder_wrong_key_then_unseal_then_full_access_then_reseal() {
    let mut chip = chip(Bq40z50Gauge::default());
    assert_eq!(chip.security_state().unwrap(), SecurityState::Sealed);

    chip.send_access_key([0, 0]).unwrap();
    assert_eq!(
        chip.security_state().unwrap(),
        SecurityState::Sealed,
        "wrong key, no change"
    );

    chip.send_access_key(DEMO_UNSEAL_KEY).unwrap();
    assert_eq!(chip.security_state().unwrap(), SecurityState::Unsealed);

    chip.send_access_key(DEMO_FULL_ACCESS_KEY).unwrap();
    assert_eq!(chip.security_state().unwrap(), SecurityState::FullAccess);

    chip.seal().unwrap();
    assert_eq!(chip.security_state().unwrap(), SecurityState::Sealed);

    // Mức bảo mật đọc được ngay trong telemetry thường, không cần lệnh riêng.
    assert_eq!(chip.poll().unwrap().security, Some(SecurityState::Sealed));
}

#[test]
fn session_rejects_security_commands_outside_control_mode_then_unseals() {
    let factory: ChipFactory = Box::new(|| Ok(Box::new(chip(Bq40z50Gauge::default()))));
    let config = SessionConfig {
        poll_interval: Duration::from_millis(10),
        ..SessionConfig::default()
    };
    let (handle, events) = session::spawn(factory, config).unwrap();

    fn next_outcome(
        events: &async_channel::Receiver<SessionEvent>,
    ) -> Result<SecurityState, ControlError> {
        loop {
            match events.recv_blocking().unwrap() {
                SessionEvent::SecurityResult { outcome, .. } => return outcome,
                SessionEvent::Disconnected(reason) => panic!("disconnected: {reason}"),
                _ => {}
            }
        }
    }

    handle.send_security_command(SecurityCommand::SendAccessKey(DEMO_UNSEAL_KEY));
    assert_eq!(next_outcome(&events), Err(ControlError::NotInControlMode));

    handle.set_access_mode(AccessMode::Control);
    handle.send_security_command(SecurityCommand::SendAccessKey(DEMO_UNSEAL_KEY));
    assert_eq!(next_outcome(&events), Ok(SecurityState::Unsealed));
    handle.stop_and_join();
}
