//! Khung ứng dụng: danh mục chip, trạng thái kết nối, dây nối session → giao diện,
//! bố cục chính.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Context, Div, FontWeight, SharedString, Task, Window, div, prelude::*, px, rgb,
};
use peabattery_core::{
    AccessMode, Attachment, Capability, ChargeSetting, ChipDescriptor, ChipInfo, DeviceClass,
    DisconnectReason, OpenRequest, Registry, SessionConfig, SessionEvent, SessionHandle, Telemetry,
    session,
};
use peabattery_sim::{ChargerScenario, GaugeScenario, SimControl};

use crate::{pages, theme, ui};

const LOG_CAPACITY: usize = 200;
const LOG_VISIBLE: usize = 10;

/// Kịch bản của bộ mô phỏng; danh sách hiển thị theo lớp của chip đang chọn.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SimChoice {
    Charger(ChargerScenario),
    Gauge(GaugeScenario),
}

const CHARGER_SCENARIOS: [(SimChoice, &str); 5] = [
    (
        SimChoice::Charger(ChargerScenario::Charge),
        "Sạc bình thường",
    ),
    (
        SimChoice::Charger(ChargerScenario::InputLimited),
        "Adapter quá tải",
    ),
    (
        SimChoice::Charger(ChargerScenario::BatteryOnly),
        "Rút adapter",
    ),
    (SimChoice::Charger(ChargerScenario::Inhibited), "Cấm sạc"),
    (
        SimChoice::Charger(ChargerScenario::AdapterOvervoltage),
        "Adapter quá áp",
    ),
];

const GAUGE_SCENARIOS: [(SimChoice, &str); 5] = [
    (SimChoice::Gauge(GaugeScenario::Idle), "Nghỉ"),
    (SimChoice::Gauge(GaugeScenario::Discharge), "Xả"),
    (SimChoice::Gauge(GaugeScenario::Charge), "Sạc"),
    (SimChoice::Gauge(GaugeScenario::CellImbalance), "Lệch cell"),
    (
        SimChoice::Gauge(GaugeScenario::OverTemperature),
        "Quá nhiệt",
    ),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum LogLevel {
    Info,
    Warn,
    Error,
}

struct LogEntry {
    at: Duration,
    level: LogLevel,
    text: SharedString,
}

/// Thông tin chip/pack của kết nối đang mở.
struct Connection {
    chip: ChipDescriptor,
    info: ChipInfo,
}

enum LinkState {
    Disconnected,
    Connecting,
    /// Đóng hộp để enum không phình theo `ChipInfo`.
    Connected(Box<Connection>),
}

pub struct AppView {
    registry: Registry,
    /// Chỉ số chip đang chọn trong `registry`.
    selected: usize,
    link: LinkState,
    access: AccessMode,
    session: Option<SessionHandle>,
    /// Tác vụ nghe sự kiện từ session; thả nó = huỷ việc nghe.
    listener: Option<Task<()>>,
    sim: SimControl,
    latest: Option<Telemetry>,
    /// Mới nhất ở đầu.
    log: VecDeque<LogEntry>,
    started: Instant,
}

fn class_label(class: DeviceClass) -> &'static str {
    match class {
        DeviceClass::Charger => "Bộ sạc",
        DeviceClass::FuelGauge => "Đồng hồ pin",
    }
}

fn maintenance_text(id: &str) -> String {
    match id {
        "enable_adc" => "Đã bật ADC.".to_owned(),
        "refresh_watchdog" => "Đã làm mới watchdog.".to_owned(),
        other => format!("Đã duy trì thiết bị ({other})."),
    }
}

impl AppView {
    pub fn new(_cx: &mut Context<Self>) -> Self {
        let sim = SimControl::default();
        let mut registry = Registry::new();
        let startup_error = peabattery_sim::register_all(&mut registry, &sim).err();
        let mut view = Self {
            registry,
            selected: 0,
            link: LinkState::Disconnected,
            access: AccessMode::default(),
            session: None,
            listener: None,
            sim,
            latest: None,
            log: VecDeque::new(),
            started: Instant::now(),
        };
        match startup_error {
            Some(error) => view.push_log(LogLevel::Error, format!("Lỗi danh mục chip: {error}")),
            None => view.push_log(LogLevel::Info, "Sẵn sàng. Chọn chip rồi nhấn Kết nối."),
        }
        view
    }

    fn push_log(&mut self, level: LogLevel, text: impl Into<SharedString>) {
        if self.log.len() == LOG_CAPACITY {
            self.log.pop_back();
        }
        self.log.push_front(LogEntry {
            at: self.started.elapsed(),
            level,
            text: text.into(),
        });
    }

    fn selected_descriptor(&self) -> Option<&ChipDescriptor> {
        self.registry
            .specs()
            .get(self.selected)
            .map(|spec| &spec.descriptor)
    }

    fn is_virtual(&self) -> bool {
        self.registry
            .specs()
            .get(self.selected)
            .is_some_and(|spec| spec.attachment == Attachment::Virtual)
    }

    // ------------------------------------------------------------ hành động

    fn select_chip(&mut self, index: usize, cx: &mut Context<Self>) {
        if matches!(self.link, LinkState::Disconnected) && index < self.registry.specs().len() {
            self.selected = index;
            self.latest = None;
            cx.notify();
        }
    }

    fn set_access(&mut self, mode: AccessMode, cx: &mut Context<Self>) {
        if self.access == mode {
            return;
        }
        self.access = mode;
        if let Some(handle) = &self.session {
            handle.set_access_mode(mode);
        }
        let text = match mode {
            AccessMode::ObserveOnly => "Chế độ chỉ quan sát: không ghi gì vào chip.",
            AccessMode::Maintain => "Chế độ duy trì: cho phép ghi để giữ ADC và watchdog.",
            AccessMode::Control => "Chế độ điều khiển.",
        };
        self.push_log(LogLevel::Info, text);
        cx.notify();
    }

    fn connect(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.link, LinkState::Disconnected) {
            return;
        }
        let Some(spec) = self.registry.specs().get(self.selected).cloned() else {
            return;
        };
        let config = SessionConfig {
            access: self.access,
            ..SessionConfig::default()
        };
        match session::spawn(spec.factory(OpenRequest::default()), config) {
            Ok((handle, events)) => {
                self.session = Some(handle);
                self.link = LinkState::Connecting;
                self.latest = None;
                self.push_log(
                    LogLevel::Info,
                    format!("Đang kết nối {}…", spec.descriptor.model),
                );
                self.listener = Some(cx.spawn(async move |this, cx| {
                    let mut ended = false;
                    while let Ok(event) = events.recv().await {
                        let last = matches!(event, SessionEvent::Disconnected(_));
                        if this.update(cx, |this, cx| this.apply(event, cx)).is_err() {
                            return;
                        }
                        if last {
                            ended = true;
                            break;
                        }
                    }
                    if !ended {
                        this.update(cx, |this, cx| this.session_lost(cx)).ok();
                    }
                }));
            }
            Err(error) => {
                self.push_log(
                    LogLevel::Error,
                    format!("Không tạo được luồng thu thập: {error}"),
                );
            }
        }
        cx.notify();
    }

    fn disconnect(&mut self, cx: &mut Context<Self>) {
        self.session = None; // thả tay cầm → luồng nhận lệnh dừng
        self.listener = None; // huỷ việc nghe sự kiện
        self.link = LinkState::Disconnected;
        self.push_log(LogLevel::Info, "Đã ngắt kết nối.");
        cx.notify();
    }

    fn set_sim_scenario(&mut self, choice: SimChoice, cx: &mut Context<Self>) {
        match choice {
            SimChoice::Charger(scenario) => self.sim.set_charger_scenario(scenario),
            SimChoice::Gauge(scenario) => self.sim.set_gauge_scenario(scenario),
        }
        cx.notify();
    }

    fn sim_choice_is_current(&self, choice: SimChoice) -> bool {
        match choice {
            SimChoice::Charger(scenario) => self.sim.charger_scenario() == scenario,
            SimChoice::Gauge(scenario) => self.sim.gauge_scenario() == scenario,
        }
    }

    fn toggle_link(&mut self, cx: &mut Context<Self>) {
        let up = !self.sim.link_up();
        self.sim.set_link_up(up);
        let text = if up {
            "Đã khôi phục liên lạc mô phỏng."
        } else {
            "Đã cắt liên lạc mô phỏng."
        };
        self.push_log(LogLevel::Info, text);
        cx.notify();
    }

    // ------------------------------------------------------------ sự kiện

    fn apply(&mut self, event: SessionEvent, cx: &mut Context<Self>) {
        match event {
            SessionEvent::Connected { chip, info } => {
                self.push_log(
                    LogLevel::Info,
                    format!("Đã kết nối {}.", chip.display_name()),
                );
                self.link = LinkState::Connected(Box::new(Connection { chip, info }));
            }
            SessionEvent::Telemetry(telemetry) => self.latest = Some(telemetry),
            SessionEvent::Maintenance(id) => self.push_log(LogLevel::Info, maintenance_text(id)),
            SessionEvent::ControlResult { setting, outcome } => {
                let what = match setting {
                    ChargeSetting::CurrentMa(value) => format!("dòng sạc {value} mA"),
                    ChargeSetting::VoltageMv(value) => format!("áp sạc {value} mV"),
                };
                match outcome {
                    Ok(accepted) => self.push_log(
                        LogLevel::Info,
                        format!("Đã đặt {what}; chip xác nhận {accepted}."),
                    ),
                    Err(error) => {
                        self.push_log(LogLevel::Warn, format!("Không đặt được {what}: {error}"));
                    }
                }
            }
            SessionEvent::Warning(error) => {
                self.push_log(
                    LogLevel::Warn,
                    format!("Đọc dữ liệu lỗi, sẽ thử lại: {error}"),
                );
            }
            SessionEvent::Disconnected(reason) => {
                let (level, text) = match &reason {
                    DisconnectReason::Requested => (LogLevel::Info, "Đã ngắt kết nối.".to_owned()),
                    DisconnectReason::OpenFailed(error) => {
                        (LogLevel::Error, format!("Không mở được thiết bị: {error}"))
                    }
                    DisconnectReason::TooManyErrors(error) => (
                        LogLevel::Error,
                        format!("Mất liên lạc sau nhiều lần lỗi liên tiếp: {error}"),
                    ),
                };
                self.push_log(level, text);
                self.link = LinkState::Disconnected;
                self.session = None;
            }
        }
        cx.notify();
    }

    /// Kênh sự kiện đóng mà không có `Disconnected` (luồng thu thập bị panic).
    fn session_lost(&mut self, cx: &mut Context<Self>) {
        self.push_log(LogLevel::Error, "Luồng thu thập dừng đột ngột.");
        self.link = LinkState::Disconnected;
        self.session = None;
        cx.notify();
    }

    // ------------------------------------------------------------ dựng giao diện

    fn topbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (dot, status) = match &self.link {
            LinkState::Disconnected => (theme::INK_FAINT, "Chưa kết nối"),
            LinkState::Connecting => (theme::AMBER, "Đang kết nối…"),
            LinkState::Connected(_) => (theme::PEA, "Đã kết nối"),
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .h(px(52.))
            .px_4()
            .border_b_1()
            .border_color(rgb(theme::STRIP))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().size(px(9.)).rounded_full().bg(rgb(dot)))
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("peaBattery"),
                            ),
                    )
                    .child(self.chip_switch(cx))
                    .child(self.access_switch(cx))
                    .child(self.connect_button(cx))
                    .child(div().text_color(rgb(theme::INK_DIM)).child(status)),
            )
            .child(self.chip_summary())
    }

    /// Chọn chip từ danh mục; chỉ đổi được khi chưa kết nối.
    fn chip_switch(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let can_switch = matches!(self.link, LinkState::Disconnected);
        let mut row = div()
            .flex()
            .rounded(px(4.))
            .overflow_hidden()
            .border_1()
            .border_color(rgb(theme::STRIP));
        for (index, spec) in self.registry.specs().iter().enumerate() {
            let active = index == self.selected;
            row = row.child(
                div()
                    .id(("chip", index))
                    .px_3()
                    .py_1()
                    .text_color(rgb(if active { theme::INK } else { theme::INK_DIM }))
                    .when(active, |segment| segment.bg(rgb(theme::PANEL)))
                    .when(!active && !can_switch, |segment| segment.opacity(0.5))
                    .when(!active && can_switch, |segment| {
                        segment
                            .cursor_pointer()
                            .hover(|style| style.bg(rgb(theme::PANEL)))
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.select_chip(index, cx)),
                            )
                    })
                    .child(spec.descriptor.model),
            );
        }
        row
    }

    /// Quyền ghi; chỉ hiện với chip cần duy trì (ADC, watchdog...).
    fn access_switch(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let needs_maintenance = self
            .selected_descriptor()
            .is_some_and(|descriptor| descriptor.supports(Capability::Maintenance));
        let mut row = div()
            .flex()
            .rounded(px(4.))
            .overflow_hidden()
            .border_1()
            .border_color(rgb(theme::STRIP));
        if !needs_maintenance {
            return div();
        }
        for (index, (mode, label)) in [
            (AccessMode::ObserveOnly, "Chỉ quan sát"),
            (AccessMode::Maintain, "Duy trì"),
        ]
        .into_iter()
        .enumerate()
        {
            let active = self.access == mode;
            row = row.child(
                div()
                    .id(("access", index))
                    .px_3()
                    .py_1()
                    .cursor_pointer()
                    .text_color(rgb(if active { theme::INK } else { theme::INK_DIM }))
                    .when(active, |segment| {
                        segment
                            .bg(rgb(theme::PANEL))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!active, |segment| {
                        segment.hover(|style| style.bg(rgb(theme::PANEL)))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.set_access(mode, cx)))
                    .child(label),
            );
        }
        div().child(row)
    }

    fn connect_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let button = div()
            .id("connect")
            .px_3()
            .py_1()
            .rounded(px(4.))
            .font_weight(FontWeight::SEMIBOLD);
        match &self.link {
            LinkState::Disconnected => button
                .bg(rgb(theme::PEA))
                .text_color(rgb(theme::CASING))
                .cursor_pointer()
                .hover(|style| style.opacity(0.85))
                .on_click(cx.listener(|this, _, _, cx| this.connect(cx)))
                .child("Kết nối"),
            LinkState::Connecting => button
                .border_1()
                .border_color(rgb(theme::STRIP))
                .text_color(rgb(theme::INK_DIM))
                .child("Đang kết nối…"),
            LinkState::Connected(_) => button
                .border_1()
                .border_color(rgb(theme::STRIP))
                .cursor_pointer()
                .hover(|style| style.bg(rgb(theme::PANEL)))
                .on_click(cx.listener(|this, _, _, cx| this.disconnect(cx)))
                .child("Ngắt kết nối"),
        }
    }

    fn chip_summary(&self) -> impl IntoElement {
        let summary = div().flex().items_center().gap_3();
        match &self.link {
            LinkState::Connected(connection) => summary
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(connection.chip.display_name()),
                )
                .child(
                    div()
                        .text_color(rgb(theme::INK_DIM))
                        .child(class_label(connection.chip.class)),
                ),
            _ => summary,
        }
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let class = self
            .selected_descriptor()
            .map(|descriptor| descriptor.class);

        let mut scenarios = div().flex().flex_col().gap_1();
        let choices: &[(SimChoice, &str)] = match class {
            Some(DeviceClass::Charger) => &CHARGER_SCENARIOS,
            Some(DeviceClass::FuelGauge) => &GAUGE_SCENARIOS,
            None => &[],
        };
        for (index, (choice, label)) in choices.iter().copied().enumerate() {
            let selected = self.sim_choice_is_current(choice);
            scenarios = scenarios.child(
                div()
                    .id(("scenario", index))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(theme::PANEL)))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_sim_scenario(choice, cx)))
                    .child(
                        div()
                            .size(px(9.))
                            .rounded_full()
                            .border_1()
                            .border_color(rgb(if selected { theme::PEA } else { theme::STRIP }))
                            .when(selected, |dot| dot.bg(rgb(theme::PEA))),
                    )
                    .child(
                        div()
                            .text_color(rgb(if selected { theme::INK } else { theme::INK_DIM }))
                            .child(label),
                    ),
            );
        }

        let link_up = self.sim.link_up();
        let link_toggle = div()
            .id("link-toggle")
            .px_2()
            .py_1()
            .rounded(px(4.))
            .border_1()
            .border_color(rgb(if link_up { theme::STRIP } else { theme::RED }))
            .text_color(rgb(if link_up { theme::INK_DIM } else { theme::RED }))
            .cursor_pointer()
            .hover(|style| style.bg(rgb(theme::PANEL)))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_link(cx)))
            .child(if link_up {
                "Cắt liên lạc"
            } else {
                "Khôi phục liên lạc"
            });

        div()
            .w(px(208.))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .justify_between()
            .px_2()
            .py_3()
            .border_r_1()
            .border_color(rgb(theme::STRIP))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(nav_item("Tổng quan", true, None))
                    .child(nav_item("Cài đặt", false, Some("sắp có")))
                    .child(nav_item("Thanh ghi", false, Some("sắp có")))
                    .when(class == Some(DeviceClass::FuelGauge), |nav| {
                        nav.child(nav_item("Data Flash", false, Some("sắp có")))
                    }),
            )
            .when(self.is_virtual(), |panel| {
                panel.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .px_1()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(theme::INK_DIM))
                                .child("Kịch bản mô phỏng"),
                        )
                        .child(scenarios)
                        .child(link_toggle),
                )
            })
    }

    /// Ghi chú về chất lượng dữ liệu, kèm nút xử lý nếu có.
    fn notices(&self, telemetry: &Telemetry, cx: &mut Context<Self>) -> Div {
        let mut list = div().flex().flex_col().gap_2();
        for (index, notice) in telemetry.notices.iter().enumerate() {
            let (text, offers_maintain) = match notice.id {
                "adc_off" => ("ADC đang tắt nên chưa có điện áp và dòng điện.", true),
                "watchdog_expired" => (
                    "Watchdog đã hết hạn: dòng sạc bị đưa về 0. Cần lập trình lại dòng sạc để sạc tiếp.",
                    false,
                ),
                "capacity_in_power_units" => {
                    ("Đồng hồ pin đang báo dung lượng theo đơn vị 10 mWh.", false)
                }
                "sbs_error" => ("Đồng hồ pin báo mã lỗi cho lệnh vừa gửi.", false),
                _ => (notice.text, false),
            };
            let offer = offers_maintain && self.access == AccessMode::ObserveOnly;
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .px_3()
                    .py_2()
                    .rounded(px(3.))
                    .border_l_2()
                    .border_color(rgb(theme::AMBER))
                    .bg(rgb(theme::PANEL))
                    .child(div().child(text))
                    .when(offer, |row| {
                        row.child(
                            div()
                                .id(("notice-action", index))
                                .flex_none()
                                .px_3()
                                .py_1()
                                .rounded(px(4.))
                                .border_1()
                                .border_color(rgb(theme::AMBER))
                                .text_color(rgb(theme::AMBER))
                                .cursor_pointer()
                                .hover(|style| style.bg(rgb(theme::CASING)))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.set_access(AccessMode::Maintain, cx);
                                }))
                                .child("Bật chế độ Duy trì"),
                        )
                    }),
            );
        }
        list.pb_3()
    }

    fn content(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let body: AnyElement = match (&self.link, &self.latest) {
            (LinkState::Connected(connection), Some(telemetry)) => div()
                .flex()
                .flex_col()
                .child(self.notices(telemetry, cx))
                .child(pages::overview(telemetry, &connection.info))
                .into_any_element(),
            (LinkState::Disconnected, _) => div()
                .flex()
                .flex_col()
                .gap_2()
                .py_8()
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Chưa có dữ liệu"),
                )
                .child(div().text_color(rgb(theme::INK_DIM)).child(
                    "Chọn chip ở thanh trên rồi nhấn Kết nối. Với chip mô phỏng, đổi kịch bản \
                         ở thanh bên để xem các trạng thái cảnh báo.",
                ))
                .into_any_element(),
            _ => div()
                .py_8()
                .text_color(rgb(theme::INK_DIM))
                .child("Đang chờ dữ liệu đầu tiên…")
                .into_any_element(),
        };
        div()
            .id("content")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .px_6()
            .py_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .max_w(px(920.))
                    .child(body)
                    .child(self.log_section()),
            )
    }

    fn log_section(&self) -> impl IntoElement {
        let mut rows = div().flex().flex_col().gap_1();
        for entry in self.log.iter().take(LOG_VISIBLE) {
            let color = match entry.level {
                LogLevel::Info => theme::INK_DIM,
                LogLevel::Warn => theme::AMBER,
                LogLevel::Error => theme::RED,
            };
            rows = rows.child(
                div()
                    .flex()
                    .gap_3()
                    .child(
                        div()
                            .w(px(44.))
                            .flex_none()
                            .text_color(rgb(theme::INK_FAINT))
                            .child(clock(entry.at)),
                    )
                    .child(div().text_color(rgb(color)).child(entry.text.clone())),
            );
        }
        ui::section("Nhật ký").child(rows)
    }
}

impl Render for AppView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(theme::CASING))
            .text_color(rgb(theme::INK))
            .text_sm()
            .child(self.topbar(cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(self.sidebar(cx))
                    .child(self.content(cx)),
            )
    }
}

fn nav_item(label: &'static str, active: bool, hint: Option<&'static str>) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .px_3()
        .py_2()
        .rounded(px(4.))
        .border_l_2()
        .border_color(rgb(if active { theme::PEA } else { theme::CASING }))
        .when(active, |item| {
            item.bg(rgb(theme::PANEL)).font_weight(FontWeight::SEMIBOLD)
        })
        .when(!active, |item| item.text_color(rgb(theme::INK_FAINT)))
        .child(label)
        .when_some(hint, |item, hint| item.child(div().text_xs().child(hint)))
}

fn clock(since_start: Duration) -> String {
    let secs = since_start.as_secs();
    format!("{:02}:{:02}", secs / 60, secs % 60)
}
