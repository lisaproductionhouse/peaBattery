//! Đồng hồ pin giả lập cho peaBattery.
//!
//! Dùng để phát triển UI khi chưa cắm mạch và để test tất định toàn bộ luồng
//! `chip → session → UI`, bảo mật (seal/unseal/full access) bao gồm:
//!
//! - [`SimGauge`]: đồng hồ pin 1–4 cell ([`Chip`](peabattery_core::Chip) mức cao,
//!   có kịch bản SOC/nhiệt độ và bảo mật) — dùng cho UI và test session.
//! - [`SimControl`]: đổi kịch bản và cắt/khôi phục liên lạc khi chip đang chạy.
//! - [`i2c`]: mô phỏng mức thanh ghi/lệnh I²C để chạy driver thật (`bq40z50-rx`)
//!   không cần mạch — gồm cả cơ chế seal/unseal ở mức bus.
//! - [`register_all`]: đăng ký đồng hồ pin mô phỏng vào [`peabattery_core::Registry`].

mod control;
mod gauge;
pub mod i2c;
mod physics;
mod registry;

pub use control::{GaugeScenario, SimControl};
pub use gauge::{
    DEMO_FULL_ACCESS_KEY, DEMO_UNSEAL_KEY, SimGauge, SimGaugeConfig, try_send_access_key,
};
pub use physics::TimeMode;
pub use registry::{GAUGE_ID, register_all};
