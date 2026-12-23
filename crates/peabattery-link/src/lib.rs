//! Đường truyền từ PC tới **board cầu nối** chạy firmware peaBattery, qua giao
//! thức [`peabattery_proto`]. Một backend này phục vụ mọi board lập trình được
//! (ESP32, Arduino Uno, RP2040...); board tự báo giới hạn khi bắt tay.
//!
//! Thiết bị cầu nối có giao thức riêng (CP2112, FT232H...) sẽ là backend khác,
//! cùng cài [`peabattery_core::Backend`].

mod client;
mod device;
mod link;
#[cfg(feature = "serial")]
mod serial;

pub use client::{BridgeClient, BridgeError, BridgeInfo};
pub use device::serve;
pub use link::{Link, MemoryLink};
#[cfg(feature = "serial")]
pub use serial::{SERIAL_BACKEND_ID, SerialBridgeBackend, SerialLink};
