//! Các trang của ứng dụng. Mỗi trang là hàm thuần dựng phần tử từ dữ liệu của
//! `peabattery-core`.

pub mod common;
pub mod gauge;
pub mod security;

use gpui::Div;
use peabattery_core::{ChipInfo, Telemetry};

pub fn overview(telemetry: &Telemetry, info: &ChipInfo) -> Div {
    gauge::render(telemetry, &info.pack)
}
