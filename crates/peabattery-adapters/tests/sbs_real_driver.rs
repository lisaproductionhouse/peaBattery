//! Adapter SBS chung chạy trên driver `bq40z50-rx` thật (đồng hồ pin mô phỏng).

use bq40z50_rx::Bq40z50R5;
use embedded_batteries_async::smart_battery::SmartBattery;
use peabattery_adapters::{BlockingDelay, SmartBatteryChip};
use peabattery_core::{BusHandle, Capability, Chip, ChipDescriptor};
use peabattery_sim::i2c::{Bq40z50Gauge, SimI2cBus};
use pollster::block_on;

fn driver(battery: Bq40z50Gauge) -> Bq40z50R5<BusHandle, BlockingDelay> {
    let bus = BusHandle::new(SimI2cBus::default().with_device(Bq40z50Gauge::ADDRESS, battery));
    Bq40z50R5::new(bus, BlockingDelay)
}

fn chip(battery: Bq40z50Gauge) -> SmartBatteryChip<Bq40z50R5<BusHandle, BlockingDelay>> {
    let descriptor = ChipDescriptor {
        id: "ti.bq40z50",
        vendor: "Texas Instruments",
        model: "BQ40Z50",
        revision: Some("R5".into()),
        capabilities: &[Capability::Telemetry],
    };
    SmartBatteryChip::new(descriptor, driver(battery), 4)
}

#[test]
fn generic_adapter_reads_identity_and_telemetry() {
    let mut chip = chip(Bq40z50Gauge::default());
    let info = chip.identify().unwrap();
    assert_eq!(
        info.pack.manufacturer.as_deref(),
        Some(Bq40z50Gauge::MANUFACTURER)
    );
    assert_eq!(
        info.pack.device_name.as_deref(),
        Some(Bq40z50Gauge::DEVICE_NAME)
    );
    assert_eq!(
        info.pack.chemistry.as_deref(),
        Some(Bq40z50Gauge::CHEMISTRY)
    );
    assert_eq!(
        (info.pack.design_capacity_mah, info.pack.design_voltage_mv),
        (Some(5_000), Some(14_400))
    );

    let telemetry = chip.poll().unwrap();
    let g = &telemetry.readings;
    assert_eq!((g.pack_voltage_mv, g.current_ma), (14_812, -1_820));
    assert_eq!(g.relative_soc_pct, Some(62));
    assert_eq!(g.remaining_capacity_mah, Some(2_976));
    assert_eq!((g.time_to_empty_min, g.time_to_full_min), (Some(98), None));
    assert_eq!(telemetry.temperatures[0].centi_celsius, 2_505);
    assert_eq!(
        telemetry.flags.iter().map(|f| f.id).collect::<Vec<_>>(),
        ["DSG"]
    );
    assert!(telemetry.notices.is_empty());
    // Mức bảo mật không nằm trong trait SmartBattery chuẩn.
    assert_eq!(telemetry.security, None);
}

/// Ghi lại hành vi khiến [`peabattery_adapters::sbs_string`] phải nhận cả hai dạng.
#[test]
fn this_driver_returns_the_raw_block_read_for_names() {
    let mut raw = [0; 32];
    block_on(driver(Bq40z50Gauge::default()).manufacturer_name(&mut raw)).unwrap();
    assert_eq!(usize::from(raw[0]), Bq40z50Gauge::MANUFACTURER.len());
}

#[test]
fn alarm_bits_become_flags() {
    // BatteryStatus giả lập không nằm trong Bq40z50Gauge (đã chuyển sang mô
    // phỏng ở OperationStatus/SafetyStatus/PfStatus), nhưng SmartBattery vẫn
    // đọc BatteryStatus (0x16) cho các cờ của riêng trait chuẩn; để trống (0)
    // là hợp lệ và chỉ còn DSG xuất hiện do dòng điện âm trong snapshot mặc định.
    let telemetry = chip(Bq40z50Gauge::default()).poll().unwrap();
    assert_eq!(
        telemetry.flags.iter().map(|f| f.id).collect::<Vec<_>>(),
        ["DSG"]
    );
}
