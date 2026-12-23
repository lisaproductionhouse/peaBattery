//! Tổng quan của lớp *bộ sạc*: giai đoạn sạc, rồi ba cổng — đầu vào, hệ thống, pin.

use gpui::{Div, FontWeight, div, prelude::*, px, rgb};
use peabattery_core::{
    ChargePhase, ChargerInfo, ChargerReadings, Direction, InputRegulation, Telemetry, fmt,
};

use crate::{pages::common, theme, ui};

/// Bốn chặng của một chu kỳ sạc, theo thứ tự.
const STAGES: [&str; 4] = [
    "Tiền sạc",
    "Dòng không đổi",
    "Điện áp không đổi",
    "Hoàn tất",
];

pub fn render(telemetry: &Telemetry, readings: &ChargerReadings, info: &ChargerInfo) -> Div {
    div()
        .flex()
        .flex_col()
        .child(charge_section(readings))
        .child(ports_section(readings, info))
        .child(common::flags_section(telemetry))
}

fn stage_index(phase: ChargePhase) -> Option<usize> {
    match phase {
        ChargePhase::NotCharging => None,
        ChargePhase::Trickle | ChargePhase::PreCharge => Some(0),
        ChargePhase::ConstantCurrent => Some(1),
        ChargePhase::ConstantVoltage => Some(2),
        ChargePhase::Done => Some(3),
    }
}

fn charge_section(readings: &ChargerReadings) -> Div {
    let active = readings.phase.and_then(stage_index);
    let active_color = match readings.phase {
        Some(ChargePhase::ConstantCurrent) => theme::TEAL,
        _ => theme::PEA,
    };

    let mut track = div().flex().gap_1();
    for (index, label) in STAGES.into_iter().enumerate() {
        let reached = active.is_some_and(|current| index < current);
        let current = active == Some(index);
        track = track.child(
            div()
                .flex_1()
                .px_3()
                .py_2()
                .rounded(px(3.))
                .border_1()
                .border_color(rgb(if current {
                    active_color
                } else if reached {
                    theme::STRIP
                } else {
                    theme::PANEL
                }))
                .text_color(rgb(if current {
                    theme::CASING
                } else if reached {
                    theme::INK_DIM
                } else {
                    theme::INK_FAINT
                }))
                .when(current, |stage| {
                    stage
                        .bg(rgb(active_color))
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .child(label),
        );
    }

    let status = match (readings.phase, readings.adapter_present) {
        (_, Some(false)) => ("Không có adapter — pin đang cấp cho hệ thống", theme::AMBER),
        (Some(ChargePhase::NotCharging), _) => ("Không sạc", theme::INK_DIM),
        (None, _) => ("Chưa rõ trạng thái sạc", theme::INK_DIM),
        _ => ("Đang sạc", theme::INK),
    };

    ui::section("Sạc")
        .child(track)
        .child(div().text_color(rgb(status.1)).child(status.0))
}

fn ports_section(readings: &ChargerReadings, info: &ChargerInfo) -> Div {
    ui::section("Đường nguồn").child(
        div()
            .flex()
            .items_start()
            .gap_8()
            .child(input_port(readings))
            .child(system_port(readings))
            .child(battery_port(readings, info)),
    )
}

fn port(title: String) -> Div {
    div().flex().flex_col().flex_1().min_w_0().child(
        div()
            .pb_1()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(theme::INK_DIM))
            .child(title),
    )
}

/// Hàng số liệu; thiếu giá trị (ADC tắt) thì hiện gạch và mờ đi.
fn row(
    label: &'static str,
    value: Option<String>,
    unit: &'static str,
    color: u32,
    note: Option<(&'static str, u32)>,
) -> Div {
    match value {
        Some(value) => ui::kv_row(label, value, unit, color, note),
        None => ui::kv_row(label, "—".to_owned(), unit, theme::INK_FAINT, None),
    }
}

fn input_port(r: &ChargerReadings) -> Div {
    let regulation = match r.input_regulation {
        Some(InputRegulation::Current) => Some(("đang giới hạn dòng", theme::AMBER)),
        Some(InputRegulation::Voltage) => Some(("đang giới hạn áp", theme::AMBER)),
        None => None,
    };
    port("Đầu vào".to_owned())
        .child(row(
            "Điện áp",
            r.input_voltage_mv.map(fmt::volts),
            "V",
            theme::INK,
            None,
        ))
        .child(row(
            "Dòng điện",
            r.input_current_ma.map(fmt::amps),
            "A",
            theme::INK,
            None,
        ))
        .child(row(
            "Công suất",
            r.input_power_mw().map(fmt::watts),
            "W",
            theme::INK,
            None,
        ))
        .child(row(
            "Giới hạn dòng",
            r.input_current_limit_ma.map(fmt::amps),
            "A",
            if regulation.is_some() {
                theme::AMBER
            } else {
                theme::INK
            },
            regulation,
        ))
}

fn system_port(r: &ChargerReadings) -> Div {
    let mut port = port("Hệ thống".to_owned()).child(row(
        "Điện áp",
        r.system_voltage_mv.map(fmt::volts),
        "V",
        theme::INK,
        None,
    ));
    for extra in &r.extras {
        port = port.child(ui::kv_row(
            extra.label,
            extra.value_text(),
            extra.unit,
            theme::INK,
            None,
        ));
    }
    port
}

fn battery_port(r: &ChargerReadings, info: &ChargerInfo) -> Div {
    let (direction_text, direction_color) = match r.battery_current_ma.map(Direction::of_current_ma)
    {
        Some(Direction::Charging) => (Some("đang sạc"), theme::TEAL),
        Some(Direction::Discharging) => (Some("đang xả"), theme::AMBER),
        Some(Direction::Idle) => (Some("nghỉ"), theme::INK_DIM),
        None => (None, theme::INK),
    };
    let title = match info.cell_count {
        Some(cells) => format!("Pin ({cells} cell)"),
        None => "Pin".to_owned(),
    };
    port(title)
        .child(row(
            "Điện áp",
            r.battery_voltage_mv.map(fmt::volts),
            "V",
            theme::INK,
            None,
        ))
        .child(row(
            "Dòng điện",
            r.battery_current_ma.map(fmt::amps),
            "A",
            direction_color,
            direction_text.map(|text| (text, direction_color)),
        ))
        .child(row(
            "Công suất",
            r.battery_power_mw().map(fmt::watts),
            "W",
            theme::INK,
            None,
        ))
        .child(row(
            "Điện áp sạc đặt",
            r.charge_voltage_target_mv.map(fmt::volts),
            "V",
            theme::INK_DIM,
            None,
        ))
        .child(row(
            "Dòng sạc đặt",
            r.charge_current_target_ma.map(fmt::amps),
            "A",
            theme::INK_DIM,
            None,
        ))
}
