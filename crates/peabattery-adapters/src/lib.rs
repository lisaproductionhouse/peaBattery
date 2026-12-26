//! Lớp chung trên trait chuẩn `embedded-batteries-async::smart_battery::SmartBattery`:
//! driver nào cài trait này là có sẵn [`SmartBatteryChip`], không cần viết lại.
//!
//! Phần đặc thù từng chip (cell riêng lẻ, thanh ghi trạng thái mở rộng, bảo
//! mật Sealed/Unsealed/Full Access) không có trong trait chuẩn, nên vẫn là
//! việc của adapter riêng (ví dụ `peabattery-chip-bq40z50`) — thường bằng cách
//! gọi [`SmartBatteryChip::poll`]/[`identify`](SmartBatteryChip::identify) rồi
//! bổ sung thêm vào kết quả.

mod delay;
mod smart_battery;

pub use delay::BlockingDelay;
pub use smart_battery::{SmartBatteryChip, sbs_string};
