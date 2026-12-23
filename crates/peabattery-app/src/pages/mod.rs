//! Các trang của ứng dụng. Mỗi trang là hàm thuần dựng phần tử từ dữ liệu của
//! `peabattery-core`; trang Tổng quan chọn bố cục theo *lớp thiết bị*, không theo
//! chip cụ thể — thêm chip cùng lớp không phải sửa gì ở đây.

pub mod charger;
pub mod common;
pub mod gauge;

use gpui::{Div, div, prelude::*, rgb};
use peabattery_core::{ChipInfo, ClassInfo, Telemetry, TelemetryBody};

use crate::theme;

pub fn overview(telemetry: &Telemetry, info: &ChipInfo) -> Div {
    match (&telemetry.body, &info.class) {
        (TelemetryBody::Charger(readings), ClassInfo::Charger(charger)) => {
            charger::render(telemetry, readings, charger)
        }
        (TelemetryBody::Gauge(readings), ClassInfo::Gauge(pack)) => {
            gauge::render(telemetry, readings, pack)
        }
        _ => div()
            .py_6()
            .text_color(rgb(theme::RED))
            .child("Chip báo thông tin và số đo thuộc hai lớp thiết bị khác nhau."),
    }
}
