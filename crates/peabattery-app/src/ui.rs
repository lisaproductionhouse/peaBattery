//! Các mảnh UI nhỏ dùng chung: khối có tiêu đề, hàng nhãn–giá trị, viên cờ, thanh tiến độ.

use gpui::{Div, FontWeight, SharedString, div, prelude::*, px, relative, rgb};

use crate::theme;

/// Khối nội dung: đường kẻ phía trên rồi tiêu đề.
pub fn section(title: &'static str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .pt_4()
        .pb_5()
        .border_t_1()
        .border_color(rgb(theme::STRIP))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(theme::INK_DIM))
                .child(title),
        )
}

/// Hàng "nhãn ........ giá trị đơn vị", giá trị căn phải trong ô rộng cố định để
/// chữ số không nhảy khi đổi giá trị. `note` là ghi chú nhỏ (vd. "đang xả").
pub fn kv_row(
    label: impl Into<SharedString>,
    value: String,
    unit: &'static str,
    color: u32,
    note: Option<(&'static str, u32)>,
) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .py_1()
        .border_b_1()
        .border_color(rgb(theme::STRIP))
        .child(div().text_color(rgb(theme::INK_DIM)).child(label.into()))
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .when_some(note, |row, (text, note_color)| {
                    row.child(div().text_xs().text_color(rgb(note_color)).child(text))
                })
                .child(
                    div()
                        .min_w(px(92.))
                        .flex()
                        .justify_end()
                        .text_lg()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(color))
                        .child(value),
                )
                .child(
                    div()
                        .w(px(20.))
                        .text_color(rgb(theme::INK_FAINT))
                        .child(unit),
                ),
        )
}

/// Cặp nhãn nhỏ trên, giá trị dưới.
pub fn fact(label: &'static str, value: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_xs()
                .text_color(rgb(theme::INK_FAINT))
                .child(label),
        )
        .child(div().font_weight(FontWeight::MEDIUM).child(value.into()))
}

/// Viên cờ trạng thái; `solid` dành cho mức nghiêm trọng nhất.
pub fn pill(text: &'static str, color: u32, solid: bool) -> Div {
    let pill = div()
        .px_2()
        .py_0p5()
        .rounded(px(3.))
        .border_1()
        .border_color(rgb(color))
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD);
    if solid {
        pill.bg(rgb(color))
            .text_color(rgb(theme::CASING))
            .child(text)
    } else {
        pill.text_color(rgb(color)).child(text)
    }
}

/// Thanh tiến độ ngang, `fraction` trong 0.0–1.0.
pub fn progress_bar(fraction: f32, color: u32) -> Div {
    div()
        .w_full()
        .h(px(8.))
        .rounded(px(2.))
        .overflow_hidden()
        .bg(rgb(theme::CASING))
        .border_1()
        .border_color(rgb(theme::STRIP))
        .child(
            div()
                .h_full()
                .w(relative(fraction.clamp(0.0, 1.0)))
                .bg(rgb(color)),
        )
}
