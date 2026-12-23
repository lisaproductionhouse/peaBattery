//! Lớp chung trên **trait chuẩn** `embedded-batteries(-async)`: driver nào cài
//! trait thì phần tương ứng của peaBattery có sẵn, không cần viết lại.
//!
//! - [`SmartBatteryChip`]: đồng hồ pin SBS bất kỳ → đầy đủ [`peabattery_core::Chip`].
//! - [`StandardDriver`]: bộ sạc bất kỳ cài `Charger` → [`peabattery_core::ChargeControl`].
//! - [`BlockingDelay`]: `DelayNs` cho driver async chạy trong luồng session.
//!
//! Trait `Charger` chuẩn chỉ có hai lệnh *ghi* (dòng và áp sạc), nên telemetry của
//! bộ sạc vẫn là việc của adapter riêng từng chip.

mod charger;
mod delay;
mod smart_battery;

pub use charger::StandardDriver;
pub use delay::BlockingDelay;
pub use smart_battery::{SmartBatteryChip, sbs_string};
