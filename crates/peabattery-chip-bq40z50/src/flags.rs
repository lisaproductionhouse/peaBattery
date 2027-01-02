//! Chọn lọc cờ từ ba thanh ghi trạng thái mở rộng của BQ40Z50
//! (`OperationStatus` 0x54, `SafetyStatus` 0x51, `PfStatus` 0x53). Không liệt
//! kê hết mọi bit — chỉ những cờ hữu ích để đọc nhanh tình trạng pack; xem mã
//! nguồn `bq40z50-rx` (`device_r5.yaml`) nếu cần bit khác.

use peabattery_core::{Severity, StatusFlag};

// `field_sets` được sinh riêng cho từng revision (dưới `bq40z50_rx::r1`,
// `::r3`, `::r4`, `::r5`), nên đường dẫn phải theo đúng feature đang bật —
// xem ghi chú ở `lib.rs` về việc chọn revision lúc build.
#[cfg(feature = "r1")]
use bq40z50_rx::r1::field_sets::{OperationStatus, PfStatus, SafetyStatus};
#[cfg(feature = "r3")]
use bq40z50_rx::r3::field_sets::{OperationStatus, PfStatus, SafetyStatus};
#[cfg(feature = "r4")]
use bq40z50_rx::r4::field_sets::{OperationStatus, PfStatus, SafetyStatus};
#[cfg(feature = "r5")]
use bq40z50_rx::r5::field_sets::{OperationStatus, PfStatus, SafetyStatus};

macro_rules! flag {
    ($id:literal, $description:literal, $severity:expr) => {
        StatusFlag {
            id: $id,
            description: $description,
            severity: $severity,
        }
    };
}

pub fn operation_flags(status: &OperationStatus) -> Vec<StatusFlag> {
    use Severity::{Fault, Info};
    // Không thêm DSG ở đây: `peabattery_adapters::status_flags` (từ
    // BatteryStatus chuẩn, SmartBattery) đã có một cờ DSG rồi — cùng tên nhưng
    // đọc từ thanh ghi khác (OperationStatus.DSG ở đây), hai bit không luôn
    // trùng nhau (ví dụ DSG của OperationStatus có thể bật dù dòng điện đang
    // bằng 0), nên gộp cả hai sẽ có lúc hiện hai viên "DSG" cùng lúc, mô tả
    // khác nhau — giữ đúng một cái, bỏ cái ở đây.
    [
        (status.chg(), flag!("CHG", "Charge FET enabled", Info)),
        (
            status.init(),
            flag!("INIT", "Gauge still initializing", Info),
        ),
        (status.sleep(), flag!("SLEEP", "Gauge in sleep mode", Info)),
        (status.fuse(), flag!("FUSE", "Fuse blown", Fault)),
    ]
    .into_iter()
    .filter_map(|(active, flag)| active.then_some(flag))
    .collect()
}

pub fn safety_flags(status: &SafetyStatus) -> Vec<StatusFlag> {
    use Severity::Alarm;
    [
        (status.cuv(), flag!("CUV", "Cell undervoltage", Alarm)),
        (status.cov(), flag!("COV", "Cell overvoltage", Alarm)),
        (
            status.occ_1(),
            flag!("OCC1", "Overcurrent in charge, tier 1", Alarm),
        ),
        (
            status.occ_2(),
            flag!("OCC2", "Overcurrent in charge, tier 2", Alarm),
        ),
        (
            status.ocd_1(),
            flag!("OCD1", "Overcurrent in discharge, tier 1", Alarm),
        ),
        (
            status.ocd_2(),
            flag!("OCD2", "Overcurrent in discharge, tier 2", Alarm),
        ),
        (
            status.otc(),
            flag!("OTC", "Over-temperature in charge", Alarm),
        ),
        (
            status.otd(),
            flag!("OTD", "Over-temperature in discharge", Alarm),
        ),
        (
            status.utc(),
            flag!("UTC", "Under-temperature in charge", Alarm),
        ),
        (
            status.utd(),
            flag!("UTD", "Under-temperature in discharge", Alarm),
        ),
    ]
    .into_iter()
    .filter_map(|(active, flag)| active.then_some(flag))
    .collect()
}

/// "Permanent Failure" — TI coi đây là hỏng vĩnh viễn, cần kiểm tra/thay pack.
pub fn permanent_fail_flags(status: &PfStatus) -> Vec<StatusFlag> {
    use Severity::Fault;
    [
        (
            status.suv(),
            flag!("SUV", "Permanent fail: cell undervoltage", Fault),
        ),
        (
            status.sov(),
            flag!("SOV", "Permanent fail: cell overvoltage", Fault),
        ),
        (
            status.socc(),
            flag!("SOCC", "Permanent fail: overcurrent in charge", Fault),
        ),
        (
            status.socd(),
            flag!("SOCD", "Permanent fail: overcurrent in discharge", Fault),
        ),
        (
            status.sot(),
            flag!("SOT", "Permanent fail: overtemperature", Fault),
        ),
        (
            status.cfetf(),
            flag!("CFETF", "Permanent fail: charge FET", Fault),
        ),
        (
            status.dfetf(),
            flag!("DFETF", "Permanent fail: discharge FET", Fault),
        ),
    ]
    .into_iter()
    .filter_map(|(active, flag)| active.then_some(flag))
    .collect()
}

// `OperationStatus`/`SafetyStatus`/`PfStatus` chỉ đọc (`access: RO` trong
// manifest của driver) nên không có hàm dựng tuỳ ý ở đây để unit-test trực
// tiếp — test cho các hàm này nằm ở `peabattery-chip-bq40z50/tests/integration.rs`,
// đi qua `peabattery_sim::i2c::Bq40z50Gauge::with_operation_status`/
// `with_safety_status`/`with_pf_status` rồi đọc bằng driver thật, giống mọi
// test khác trong crate này.
