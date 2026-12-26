//! Hợp đồng giữa ứng dụng và một dòng chip.

use crate::control::SecurityControl;
use crate::error::DeviceError;
use crate::telemetry::{ChipInfo, Telemetry};

/// Khả năng tùy chọn của một dòng chip. UI dựa vào đây để bật/tắt tính năng
/// thay vì `if chip == ...`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Capability {
    /// Đọc số đo định kỳ ([`Chip::poll`]).
    Telemetry,
    /// Duyệt/đọc thanh ghi theo tên.
    Registers,
    /// Đọc/ghi vùng nhớ cấu hình (data flash).
    DataFlash,
    /// Sealed/Unsealed/Full Access ([`Chip::security_control`]).
    SecurityModes,
}

/// Mô tả tĩnh về một dòng chip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChipDescriptor {
    /// Định danh ổn định, ví dụ `"ti.bq40z50"`.
    pub id: &'static str,
    pub vendor: &'static str,
    pub model: &'static str,
    /// Phiên bản silicon/firmware nếu có (BQ40Z50: `"R5"`...).
    pub revision: Option<String>,
    pub capabilities: &'static [Capability],
}

impl ChipDescriptor {
    pub fn supports(&self, capability: Capability) -> bool {
        self.capabilities.contains(&capability)
    }

    /// Tên hiển thị gọn, ví dụ `"BQ40Z50 R5"`.
    pub fn display_name(&self) -> String {
        match &self.revision {
            Some(revision) => format!("{} {revision}", self.model),
            None => self.model.to_owned(),
        }
    }
}

/// Một chip đã mở sẵn, sẵn sàng đọc.
///
/// Trait *đồng bộ* và `Send`: mỗi session sở hữu chip trong một luồng riêng, nên
/// driver async (như `bq40z50-rx`) được bọc bằng `block_on` bên trong adapter.
/// Cách này giữ trait dùng được qua `dyn` mà không cần `async_trait`.
pub trait Chip: Send {
    fn descriptor(&self) -> &ChipDescriptor;

    /// Thông tin tĩnh (đọc một lần khi kết nối).
    fn identify(&mut self) -> Result<ChipInfo, DeviceError>;

    /// Một lần đọc số đo. **Không bao giờ ghi** vào chip.
    fn poll(&mut self) -> Result<Telemetry, DeviceError>;

    /// Bề mặt bảo mật, nếu chip có. Chỉ session gọi, sau khi qua
    /// [`crate::control::authorize`].
    fn security_control(&mut self) -> Option<&mut dyn SecurityControl> {
        None
    }
}

/// Hàm tạo chip, chạy **trong luồng session** để việc mở cổng/dò chip (có thể
/// chặn) không làm đứng UI.
pub type ChipFactory = Box<dyn FnOnce() -> Result<Box<dyn Chip>, DeviceError> + Send + 'static>;
