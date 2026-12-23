//! Thiết bị giả lập cho peaBattery.
//!
//! Dùng để phát triển UI khi chưa cắm mạch và để test tất định toàn bộ luồng
//! `chip → session → UI`:
//!
//! - [`SimCharger`]: bộ sạc kiểu BQ25773 (giai đoạn sạc, vòng giới hạn dòng vào,
//!   ADC phải bật, watchdog 175 s) — chính những đặc điểm khiến việc đọc bộ sạc
//!   khác với đọc đồng hồ pin.
//! - [`SimGauge`]: đồng hồ pin 1–4 cell (SOC, điện áp từng cell, nhiệt độ).
//! - [`SimControl`]: đổi kịch bản và cắt/khôi phục liên lạc khi chip đang chạy.
//! - [`register_all`]: đăng ký các chip mô phỏng vào [`peabattery_core::Registry`].
//! - [`i2c`]: mô phỏng mức thanh ghi để chạy driver thật.

mod bq25773_regs;
mod charger;
mod control;
mod gauge;
pub mod i2c;
mod physics;
mod registry;

pub use charger::{SimCharger, SimChargerConfig};
pub use control::{ChargerScenario, GaugeScenario, SimControl};
pub use gauge::{SimGauge, SimGaugeConfig};
pub use physics::TimeMode;
pub use registry::{CHARGER_ID, GAUGE_ID, register_all};
