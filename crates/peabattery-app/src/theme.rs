//! Bảng màu: vỏ thiết bị đo màu xám xanh, màu chỉ dùng để mã hoá ý nghĩa.
//!
//! Nền là các lớp xám xanh (vỏ → mặt panel → đường kẻ "nickel"); các màu còn lại
//! mượn từ chính cục pin: xanh đậu = ổn, hổ phách (băng Kapton) = cảnh báo / xả,
//! xanh lơ = sạc, đỏ = lỗi.

use peabattery_core::Severity;

/// Nền cửa sổ.
pub const CASING: u32 = 0x1B2229;
/// Mặt nổi (mục đang chọn, nút).
pub const PANEL: u32 = 0x25303A;
/// Đường kẻ, viền, thanh nối.
pub const STRIP: u32 = 0x3C4853;
pub const INK: u32 = 0xE9EEF1;
pub const INK_DIM: u32 = 0x9AA8B3;
pub const INK_FAINT: u32 = 0x6B7983;
/// Ổn / khoẻ / đã kết nối.
pub const PEA: u32 = 0x8FD16A;
/// Cảnh báo, đang xả.
pub const AMBER: u32 = 0xE7A53A;
/// Đang sạc, thông tin.
pub const TEAL: u32 = 0x4DB8C8;
/// Báo động, lỗi.
pub const RED: u32 = 0xE86A5C;

pub fn severity_color(severity: Severity) -> u32 {
    match severity {
        Severity::Info => TEAL,
        Severity::Warning => AMBER,
        Severity::Alarm | Severity::Fault => RED,
    }
}
