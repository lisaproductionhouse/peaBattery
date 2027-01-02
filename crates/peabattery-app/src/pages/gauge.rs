//! Tổng quan của lớp *đồng hồ pin*: các cell, số đo pack, dung lượng.

use gpui::{Div, FontWeight, div, prelude::*, px, relative, rgb};
use peabattery_core::{CellStats, Direction, GaugeReadings, PackInfo, Telemetry, fmt};

use crate::{pages::common, theme, ui};

/// Dải điện áp dùng để vẽ mức đầy của một cell Li-ion.
const CELL_EMPTY_MV: f32 = 3000.0;
const CELL_FULL_MV: f32 = 4200.0;

pub fn render(telemetry: &Telemetry, pack: &PackInfo) -> Div {
    let readings = &telemetry.readings;
    div()
        .flex()
        .flex_col()
        .child(super::security::section(telemetry.security))
        .child(pack_section(telemetry, readings))
        .child(capacity_section(readings, pack))
        .child(common::flags_section(telemetry))
}

fn pack_section(telemetry: &Telemetry, readings: &GaugeReadings) -> Div {
    ui::section("Pack").child(
        div()
            .flex()
            .items_start()
            .gap_8()
            // Đồng hồ đọc qua SBS chuẩn không có điện áp từng cell.
            .when(!readings.cell_voltages_mv.is_empty(), |row| {
                row.child(cells_panel(readings))
            })
            .child(readouts(telemetry, readings)),
    )
}

fn cells_panel(readings: &GaugeReadings) -> Div {
    let mut row = div().flex().items_end().gap_3();
    for (index, &mv) in readings.cell_voltages_mv.iter().enumerate() {
        row = row.child(cell(index, mv));
    }
    let mut panel = div().flex().flex_col().flex_none().gap_3().child(row);
    if readings.cell_voltages_mv.len() > 1
        && let Some(stats) = readings.cell_stats()
    {
        panel = panel.child(spread_line(stats));
    }
    panel
}

/// Một cell vẽ như cục pin trụ: núm cực dương, thân, mức đầy theo điện áp.
fn cell(index: usize, mv: u16) -> Div {
    let level = ((f32::from(mv) - CELL_EMPTY_MV) / (CELL_FULL_MV - CELL_EMPTY_MV)).clamp(0.0, 1.0);
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap_1()
        .child(
            div()
                .w(px(18.))
                .h(px(5.))
                .rounded(px(2.))
                .bg(rgb(theme::STRIP)),
        )
        .child(
            div()
                .w(px(54.))
                .h(px(124.))
                .rounded(px(10.))
                .overflow_hidden()
                .bg(rgb(theme::CASING))
                .border_1()
                .border_color(rgb(theme::STRIP))
                .flex()
                .flex_col()
                .justify_end()
                .child(div().w_full().h(relative(level)).bg(rgb(cell_color(mv)))),
        )
        .child(div().font_weight(FontWeight::MEDIUM).child(fmt::volts(mv)))
        .child(
            div()
                .text_xs()
                .text_color(rgb(theme::INK_FAINT))
                .child(format!("C{}", index + 1)),
        )
}

fn cell_color(mv: u16) -> u32 {
    match mv {
        0..3300 => theme::RED,
        3300..3500 => theme::AMBER,
        3500..=4250 => theme::PEA,
        _ => theme::RED,
    }
}

fn spread_line(stats: CellStats) -> Div {
    let delta = stats.delta_mv();
    let color = match delta {
        0..=30 => theme::PEA,
        31..=80 => theme::AMBER,
        _ => theme::RED,
    };
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .text_color(rgb(theme::INK_DIM))
                .child("Chênh lệch cell"),
        )
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(color))
                .child(format!("{delta} mV")),
        )
        .when(delta > 30, |line| {
            line.child(
                div()
                    .text_xs()
                    .text_color(rgb(theme::INK_FAINT))
                    .child(format!("C{} thấp nhất", stats.min_index + 1)),
            )
        })
}

fn readouts(telemetry: &Telemetry, readings: &GaugeReadings) -> Div {
    let (direction_text, direction_color) = match readings.direction() {
        Direction::Charging => ("đang sạc", theme::TEAL),
        Direction::Discharging => ("đang xả", theme::AMBER),
        Direction::Idle => ("nghỉ", theme::INK_DIM),
    };
    let mut rows = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .child(ui::kv_row(
            "Điện áp pack",
            fmt::volts(readings.pack_voltage_mv),
            "V",
            theme::INK,
            None,
        ))
        .child(ui::kv_row(
            "Dòng điện",
            fmt::amps(readings.current_ma),
            "A",
            direction_color,
            Some((direction_text, direction_color)),
        ))
        .child(ui::kv_row(
            "Công suất",
            fmt::watts(readings.power_mw()),
            "W",
            theme::INK,
            None,
        ));
    for reading in &telemetry.temperatures {
        rows = rows.child(ui::kv_row(
            format!("Nhiệt độ {}", reading.label),
            fmt::celsius(reading.centi_celsius),
            "°C",
            common::temperature_color(reading.celsius()),
            None,
        ));
    }
    rows
}

fn capacity_section(readings: &GaugeReadings, pack: &PackInfo) -> Div {
    let soc_color = match readings.relative_soc_pct {
        Some(pct) if pct < 15 => theme::RED,
        Some(pct) if pct < 30 => theme::AMBER,
        _ => theme::PEA,
    };
    let soc_fraction = readings
        .relative_soc_pct
        .map_or(0.0, |pct| f32::from(pct) / 100.0);
    let soc_text = readings
        .relative_soc_pct
        .map_or_else(|| "—".to_owned(), |pct| format!("{pct} %"));

    let amp_hours = |mah: Option<u32>| {
        mah.map_or_else(|| "—".to_owned(), |v| format!("{} Ah", fmt::amp_hours(v)))
    };
    let (time_label, time_value) = match (readings.time_to_empty_min, readings.time_to_full_min) {
        (Some(minutes), _) => ("Còn dùng được", fmt::minutes(minutes)),
        (None, Some(minutes)) => ("Sạc đầy sau", fmt::minutes(minutes)),
        (None, None) => ("Thời gian ước tính", "—".to_owned()),
    };

    ui::section("Dung lượng")
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .flex_1()
                        .child(ui::progress_bar(soc_fraction, soc_color)),
                )
                .child(
                    div()
                        .w(px(64.))
                        .flex()
                        .justify_end()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(soc_text),
                ),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_6()
                .child(ui::fact(
                    "Còn lại",
                    amp_hours(readings.remaining_capacity_mah),
                ))
                .child(ui::fact(
                    "Đầy hiện tại",
                    amp_hours(readings.full_charge_capacity_mah),
                ))
                .child(ui::fact("Thiết kế", amp_hours(pack.design_capacity_mah)))
                .child(ui::fact(
                    "Sức khoẻ (SOH)",
                    readings
                        .state_of_health_pct
                        .map_or_else(|| "—".to_owned(), |v| format!("{v} %")),
                ))
                .child(ui::fact(
                    "Chu kỳ sạc",
                    readings
                        .cycle_count
                        .map_or_else(|| "—".to_owned(), |v| v.to_string()),
                ))
                .child(ui::fact(time_label, time_value)),
        )
}
