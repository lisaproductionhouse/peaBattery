//! Backend CP2112 cho peaBattery.
//!
//! Khác với [`peabattery_link`] (firmware riêng của peaBattery chạy trên board
//! lập trình được, qua giao thức chung của peaBattery), CP2112 là một chip cầu
//! nối *có sẵn*, hãng đã nạp cố định một giao thức HID riêng
//! (Silicon Labs AN495). peaBattery nói chuyện trực tiếp với giao thức đó, qua
//! `hidapi`, không cần nạp gì cho board.
//!
//! - [`protocol`]: mã hoá/giải mã report HID — hàm thuần, test được không cần
//!   phần cứng (xem test trong file đó).
//! - [`bus`]: [`Cp2112Bus`], cài [`peabattery_core::I2cTransport`] trên một
//!   `hidapi::HidDevice` đã mở.
//! - [`backend`]: [`Cp2112Backend`], cài [`peabattery_core::Backend`]
//!   (`enumerate`/`open`) để UI liệt kê và mở thiết bị CP2112.
//!
//! **Chưa thử trên phần cứng thật.** Phần mã hoá/giải mã report (`protocol`)
//! được test đối chiếu với bố cục byte của tài liệu AN495 và driver nhân Linux,
//! nhưng `bus`/`backend` (gọi `hidapi` thật) mới chỉ biên dịch được, chưa chạy
//! với một CP2112 thật.

pub mod backend;
pub mod bus;
pub mod protocol;

pub use backend::{CP2112_BACKEND_ID, Cp2112Backend};
pub use bus::Cp2112Bus;
