//! Mức bảo mật (Sealed/Unsealed/Full Access). Chỉ phần hiển thị; nút hành động
//! (gửi khoá, niêm phong) cần `cx.listener` nên nằm ở `app.rs`, bên cạnh hàm
//! [`section`] này trong cùng một khối.

use gpui::{Div, div, prelude::*, rgb};
use peabattery_core::SecurityState;

use crate::{theme, ui};

pub fn state_label(state: Option<SecurityState>) -> (&'static str, u32) {
    match state {
        Some(SecurityState::Sealed) => ("Sealed", theme::INK_DIM),
        Some(SecurityState::Unsealed) => ("Unsealed", theme::AMBER),
        Some(SecurityState::FullAccess) => ("Full Access", theme::RED),
        Some(SecurityState::Unknown) => ("Không rõ", theme::INK_FAINT),
        None => ("—", theme::INK_FAINT),
    }
}

/// Chỉ viên trạng thái; dùng khi cần ghép thêm nút hành động bên cạnh (xem `app.rs`).
pub fn pill(state: Option<SecurityState>) -> Div {
    let (label, color) = state_label(state);
    ui::pill(label, color, state == Some(SecurityState::FullAccess))
}

/// Khối đầy đủ cho trang Tổng quan: chỉ hiển thị, không có nút — dùng khi
/// không cần (hoặc chưa có) hành động đi kèm.
pub fn section(state: Option<SecurityState>) -> Div {
    ui::section("Bảo mật").child(
        div()
            .flex()
            .items_center()
            .gap_3()
            .child(pill(state))
            .child(div().text_color(rgb(theme::INK_DIM)).child(match state {
                Some(SecurityState::Sealed) => "Đã niêm phong — dùng thanh bên để gửi khoá.",
                Some(SecurityState::Unsealed) => {
                    "Đã mở khoá mức Unsealed — có thể gửi tiếp khoá Full Access."
                }
                Some(SecurityState::FullAccess) => "Đang ở mức truy cập đầy đủ.",
                _ => "Chip không báo mức bảo mật.",
            })),
    )
}
