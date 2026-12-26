//! Lõi miền (domain) của peaBattery.
//!
//! Crate này **không** biết gì về UI, cổng nối tiếp hay driver của một chip cụ
//! thể. Mỗi dòng chip (đồng hồ pin...) cắm vào ứng dụng bằng cách cài [`Chip`] và
//! đăng ký một [`ChipSpec`] vào [`Registry`]; UI chỉ làm việc với các kiểu dữ
//! liệu ở đây.
//!
//! - [`chip`]: [`Chip`], [`ChipDescriptor`], [`Capability`].
//! - [`control`]: bề mặt bảo mật (Sealed/Unsealed/Full Access) và cổng kiểm soát ghi.
//! - [`telemetry`]: phong bì số đo [`Telemetry`] + mô tả chip [`ChipInfo`].
//! - [`gauge`]: mô hình số đo của đồng hồ pin.
//! - [`bus`]: ranh giới giữa adapter chip và đường truyền (cầu nối, mô phỏng).
//! - [`registry`]: danh mục chip có thể mở.
//! - [`backend`]: danh mục cách kết nối phần cứng (board/cầu nối), độc lập với chip.
//! - [`session`]: luồng nền đọc chip định kỳ, phát [`SessionEvent`] cho UI.
//! - [`fmt`]: định dạng số đo thành chuỗi (thuần số nguyên, dễ test).

pub mod backend;
pub mod bus;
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
pub use chip::{Capability, Chip, ChipDescriptor, ChipFactory};
pub use control::{ControlError, SecurityCommand, SecurityControl, SecurityState};
pub use error::DeviceError;
pub use gauge::{CellStats, GaugeReadings, PackInfo};
pub use registry::{Attachment, ChipSpec, DuplicateChip, OpenRequest, Registry};
pub use session::{AccessMode, DisconnectReason, SessionConfig, SessionEvent, SessionHandle};
pub use telemetry::{
    ChipInfo, Direction, InfoItem, Notice, Severity, StatusFlag, Telemetry, TemperatureReading,
};
