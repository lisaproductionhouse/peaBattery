//! Hợp đồng giữa ứng dụng và một dòng chip.

use crate::control::ChargeControl;
use crate::error::DeviceError;
use crate::telemetry::{ChipInfo, Telemetry};

/// Lớp thiết bị. Mỗi lớp có mô hình số đo riêng (xem [`crate::charger`],
/// [`crate::gauge`]) và trang tổng quan riêng trên UI. Thêm *chip* mới cùng lớp
/// không cần sửa UI; chỉ thêm *lớp* mới mới cần.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeviceClass {
    Charger,
    FuelGauge,
}

/// Khả năng tùy chọn của một dòng chip. UI dựa vào đây để bật/tắt tính năng
/// thay vì `if chip == ...`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Capability {
    /// Đọc số đo định kỳ ([`Chip::poll`]).
    Telemetry,
    /// Cần việc "duy trì" do host làm để số đo luôn có (BQ25773: làm mới watchdog,
    /// bật ADC). Xem [`Chip::maintain`].
    Maintenance,
    /// Đọc/ghi các tham số cấu hình có tên, có đơn vị và giới hạn.
    Settings,
    /// Duyệt/đọc thanh ghi theo tên.
    Registers,
    /// Đọc/ghi vùng nhớ cấu hình (data flash / data memory).
    DataFlash,
    /// Chế độ bảo mật (seal/unseal...).
    SecurityModes,
    /// Đặt dòng/áp sạc ([`Chip::charge_control`]).
    ChargeControl,
}

/// Mô tả tĩnh về một dòng chip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChipDescriptor {
    /// Định danh ổn định, ví dụ `"ti.bq25773"`.
    pub id: &'static str,
    pub vendor: &'static str,
    pub model: &'static str,
    pub class: DeviceClass,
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
/// các driver async (như `bq25773`, `bq40z50-rx`) được bọc bằng `block_on` bên
/// trong adapter. Cách này giữ trait dùng được qua `dyn` mà không cần `async_trait`.
pub trait Chip: Send {
    fn descriptor(&self) -> &ChipDescriptor;

    /// Thông tin tĩnh (đọc một lần khi kết nối).
    fn identify(&mut self) -> Result<ChipInfo, DeviceError>;

    /// Một lần đọc số đo. **Không bao giờ ghi** vào chip: nếu số đo nào cần chip
    /// được cấu hình trước (ví dụ ADC đang tắt) thì để trống và thêm
    /// [`crate::telemetry::Notice`].
    fn poll(&mut self) -> Result<Telemetry, DeviceError>;

    /// Việc duy trì có ghi vào chip mà host phải làm để số đo/trạng thái không bị
    /// mất (BQ25773: watchdog 175 s sẽ tắt ADC và đưa dòng sạc về 0). Session chỉ
    /// gọi khi người dùng cho phép (`AccessMode::Maintain` trở lên). Trả về *id*
    /// việc vừa làm (snake_case, ví dụ `"refresh_watchdog"`; UI dịch theo id), hoặc
    /// `None` nếu chưa cần gì. Chip tự quyết định có cần làm không nên hàm này gọi
    /// thường xuyên cũng rẻ.
    fn maintain(&mut self) -> Result<Option<&'static str>, DeviceError> {
        Ok(None)
    }

    /// Bề mặt điều khiển sạc, nếu chip có. Chỉ session gọi, sau khi qua
    /// [`crate::control::authorize`].
    fn charge_control(&mut self) -> Option<&mut dyn ChargeControl> {
        None
    }
}

/// Hàm tạo chip, chạy **trong luồng session** để việc mở cổng/dò chip (có thể
/// chặn) không làm đứng UI.
pub type ChipFactory = Box<dyn FnOnce() -> Result<Box<dyn Chip>, DeviceError> + Send + 'static>;
