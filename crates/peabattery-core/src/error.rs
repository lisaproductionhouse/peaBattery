//! Lỗi giao tiếp với thiết bị, độc lập với từng dòng chip.

use thiserror::Error;

use crate::bus::BusError;

/// Lỗi khi nói chuyện với thiết bị.
///
/// Adapter của từng chip đổi lỗi riêng của driver về dạng này (thường qua
/// `Display`) để UI và [`crate::session`] không phụ thuộc kiểu lỗi cụ thể.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DeviceError {
    /// Thiết bị không trả lời trong thời gian cho phép.
    #[error("device did not respond in time")]
    Timeout,
    /// Không có ACK từ địa chỉ I²C (sai địa chỉ, chip chưa cấp nguồn, bus hỏng).
    #[error("no acknowledge from device")]
    Nack,
    /// Lỗi ở tầng bus/cầu nối (mất cổng nối tiếp, sai CRC khung...).
    #[error("bus error: {0}")]
    Bus(String),
    /// Thiết bị trả dữ liệu không hợp lệ hoặc nằm ngoài dải cho phép.
    #[error("invalid data from device: {0}")]
    InvalidData(String),
    /// Chip không hỗ trợ thao tác này.
    #[error("not supported by this chip: {0}")]
    Unsupported(&'static str),
}

impl From<BusError> for DeviceError {
    fn from(error: BusError) -> Self {
        match error {
            BusError::Nack => Self::Nack,
            BusError::Timeout => Self::Timeout,
            other => Self::Bus(other.to_string()),
        }
    }
}
