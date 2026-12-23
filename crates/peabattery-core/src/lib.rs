//! Lõi miền (domain) của peaBattery.
//!
//! Crate này **không** biết gì về UI, cổng nối tiếp hay driver của một chip cụ
//! thể. Mỗi dòng chip (bộ sạc, đồng hồ pin...) cắm vào ứng dụng bằng cách cài
//! [`Chip`] và đăng ký một [`ChipSpec`] vào [`Registry`]; UI chỉ làm việc với các
//! kiểu dữ liệu ở đây.
//!
//! - [`chip`]: [`Chip`], [`ChipDescriptor`], [`DeviceClass`], [`Capability`].
//! - [`control`]: điều khiển sạc (khớp trait `Charger` chuẩn) và cổng kiểm soát ghi.
//! - [`telemetry`]: phong bì số đo [`Telemetry`] + mô tả chip [`ChipInfo`].
//! - [`charger`], [`gauge`]: mô hình số đo theo lớp thiết bị.
//! - [`bus`]: ranh giới giữa adapter chip và đường truyền (cầu ESP32-C3, mô phỏng).
//! - [`registry`]: danh mục chip có thể mở.
//! - [`backend`]: danh mục cách kết nối phần cứng (board/cầu nối), độc lập với chip.
//! - [`session`]: luồng nền đọc chip định kỳ, phát [`SessionEvent`] cho UI.
//! - [`fmt`]: định dạng số đo thành chuỗi (thuần số nguyên, dễ test).

pub mod backend;
pub mod bus;
pub mod charger;
pub mod chip;
pub mod control;
pub mod error;
pub mod fmt;
pub mod gauge;
pub mod registry;
pub mod session;
pub mod telemetry;

pub use backend::{Backend, BackendError, BackendRegistry, DuplicateBackend, Endpoint, OpenedBus};
pub use bus::{BusError, BusHandle, I2cTransport, TransportCaps};
pub use charger::{ChargePhase, ChargerInfo, ChargerReadings, InputRegulation};
pub use chip::{Capability, Chip, ChipDescriptor, ChipFactory, DeviceClass};
pub use control::{ChargeControl, ChargeLimits, ChargeSetting, ControlError};
pub use error::DeviceError;
pub use gauge::{CellStats, GaugeReadings, PackInfo};
pub use registry::{Attachment, ChipSpec, DuplicateChip, OpenRequest, Registry};
pub use session::{AccessMode, DisconnectReason, SessionConfig, SessionEvent, SessionHandle};
pub use telemetry::{
    ChipInfo, ClassInfo, Direction, InfoItem, Measurement, Notice, Severity, StatusFlag, Telemetry,
    TelemetryBody, TemperatureReading,
};
