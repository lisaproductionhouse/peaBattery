//! Phần giao diện dùng chung cho mọi lớp thiết bị.

use gpui::{Div, div, prelude::*, rgb};
use peabattery_core::{Severity, Telemetry};

use crate::{theme, ui};

pub fn temperature_color(celsius: f32) -> u32 {
    if celsius >= 65.0 {
        theme::RED
    } else if celsius >= 55.0 {
        theme::AMBER
    } else {
        theme::INK
    }
}

pub fn flags_section(telemetry: &Telemetry) -> Div {
    let body = if telemetry.flags.is_empty() {
        div()
            .text_color(rgb(theme::INK_DIM))
            .child("Không có cờ nào đang bật.")
    } else {
        let mut list = div().flex().flex_wrap().gap_3();
        for flag in &telemetry.flags {
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(ui::pill(
                        flag.id,
                        theme::severity_color(flag.severity),
                        flag.severity == Severity::Fault,
                    ))
                    .child(
                        div()
                            .text_color(rgb(theme::INK_DIM))
                            .child(flag.description),
                    ),
            );
        }
        list
    };
    ui::section("Cờ trạng thái").child(body)
}
