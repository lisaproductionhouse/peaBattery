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
    chip_with_cells(gauge, 4)
}

fn chip_with_cells(gauge: Bq40z50Gauge, cell_count: u8) -> Bq40z50Chip<BusHandle, BlockingDelay> {
    Bq40z50Chip::new(bus(gauge), BlockingDelay, cell_count)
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

/// Phát hiện khi đọc một pack 3-cell thật (HP HT03XL / BQ40Z551): trước đây
/// `poll()` luôn đọc đúng 4 thanh ghi CellVoltage bất kể `cell_count` khai lúc
/// mở (một lỗi riêng, không liên quan tới việc lọc 0 mV bên dưới) — và cell
/// chưa gắn (đọc về 0 mV, đúng hành vi thật của chip) bị hiện như một cell
/// thật đang ở 0 V, làm "chênh lệch cell" báo động giả.
#[test]
fn respects_configured_cell_count_and_drops_unpopulated_zero_volt_cells() {
    // cell_count=3, không có cell thứ 4 nào để đọc.
    let mut chip3 = chip_with_cells(Bq40z50Gauge::default(), 3);
    assert_eq!(chip3.identify().unwrap().pack.cell_count, 3);
    assert_eq!(
        chip3.poll().unwrap().readings.cell_voltages_mv,
        [3712, 3700, 3705]
    );

    // cell_count=4 trên cùng một pack 3-cell (CellVoltage4 đọc về 0, giống
    // thật): cell thứ 4 phải bị lọc, không hiện như "cell thật ở 0 V".
    let gauge = Bq40z50Gauge::default().with_word(0x3C, 0); // CellVoltage4 = 0
    let mut chip4 = chip_with_cells(gauge, 4);
    let telemetry = chip4.poll().unwrap();
    assert_eq!(
        telemetry.readings.cell_voltages_mv,
        [3712, 3700, 3705],
        "0 mV reading for an unpopulated slot must be dropped, not shown as a real cell"
    );
    assert!(
        telemetry.readings.cell_stats().unwrap().delta_mv() < 100,
        "no false imbalance alarm"
    );
}

/// Cả BatteryStatus chuẩn (SBS) lẫn OperationStatus mở rộng của BQ40Z50 đều
/// có bit "đang xả" riêng; gộp ngây thơ sẽ có lúc hiện hai viên "DSG" cùng lúc
/// với hai mô tả khác nhau. Bật cả hai bit cùng lúc để bắt đúng trường hợp đó.
#[test]
fn does_not_show_duplicate_dsg_when_both_status_registers_report_it() {
    let gauge = Bq40z50Gauge::default()
        .with_word(0x16, 0x0040) // BatteryStatus: chỉ bit DSG
        .with_operation_status(1 << 1); // OperationStatus: chỉ bit DSG (bit 1)
    let telemetry = chip(gauge).poll().unwrap();
    let ids: Vec<_> = telemetry.flags.iter().map(|f| f.id).collect();
    assert_eq!(
        ids.iter().filter(|&&id| id == "DSG").count(),
        1,
        "flags: {ids:?}"
    );
}

/// Cờ của SafetyStatus/PfStatus (qua thanh ghi mở rộng, không phải SBS chuẩn)
/// phải tới được `telemetry.flags`, đúng mức nghiêm trọng.
#[test]
fn safety_and_permanent_fail_flags_reach_telemetry() {
    use peabattery_core::Severity;

    let gauge = Bq40z50Gauge::default()
        .with_word(0x16, 0) // không đặt DSG ở BatteryStatus, đỡ lẫn với test trên
        .with_safety_status(1 << 1) // COV (bit 1 theo device_r5.yaml)
        .with_pf_status(1 << 2); // SOCC (bit 2 theo device_r5.yaml)
    let telemetry = chip(gauge).poll().unwrap();
    let ids: Vec<_> = telemetry.flags.iter().map(|f| f.id).collect();
    assert!(ids.contains(&"COV"), "flags: {ids:?}");
    assert!(ids.contains(&"SOCC"), "flags: {ids:?}");
    assert_eq!(
        telemetry.worst_severity(),
        Some(Severity::Fault),
        "SOCC is a permanent fail"
    );
}
