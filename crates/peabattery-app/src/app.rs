//! Khung ứng dụng: nguồn chip (mô phỏng hoặc board thật qua cầu nối), trạng
//! thái kết nối, dây nối session → giao diện, bố cục chính.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Context, Div, FocusHandle, FontWeight, KeyDownEvent, SharedString, Task, Window,
    div, prelude::*, px, rgb,
};
use peabattery_adapters::BlockingDelay;
use peabattery_chip_bq40z50::Bq40z50Chip;
use peabattery_core::{
    AccessMode, BackendError, BackendRegistry, Capability, ChipDescriptor, ChipFactory, ChipInfo,
    DeviceError, DisconnectReason, Endpoint, OpenRequest, Registry, SecurityCommand, SessionConfig,
    SessionEvent, SessionHandle, Telemetry, session,
};
use peabattery_cp2112::{CP2112_BACKEND_ID, Cp2112Backend};
use peabattery_link::{SERIAL_BACKEND_ID, SerialBridgeBackend};
use peabattery_sim::{DEMO_FULL_ACCESS_KEY, DEMO_UNSEAL_KEY, GaugeScenario, SimControl};

use crate::{pages, theme, ui};

const LOG_CAPACITY: usize = 200;
const LOG_VISIBLE: usize = 10;
const MIN_CELLS: u8 = 1;
const MAX_CELLS: u8 = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChipSource {
    Simulated,
    /// Board lập trình được, chạy firmware peaBattery, qua cổng nối tiếp
    /// (`peabattery_link::SerialBridgeBackend` — ESP32, Arduino Uno...).
    Serial,
    /// Cầu nối cố định CP2112 (Silicon Labs), giao thức HID riêng của hãng.
    Cp2112,
}

impl ChipSource {
    /// `None` cho `Simulated` (không qua `Backend` nào).
    fn backend_id(self) -> Option<&'static str> {
        match self {
            Self::Simulated => None,
            Self::Serial => Some(SERIAL_BACKEND_ID),
            Self::Cp2112 => Some(CP2112_BACKEND_ID),
        }
    }
}

/// Ô nhập khoá nào — dùng để chọn đúng field/focus-handle mà không phải viết
/// trùng lặp hai lần phần xử lý phím.
#[derive(Clone, Copy, PartialEq, Eq)]
enum KeyField {
    Unseal,
    FullAccess,
}

/// Tối đa 8 ký tự hex = một giá trị 32-bit (`[u16;2]` sau khi tách cao/thấp).
const MAX_KEY_HEX_LEN: usize = 8;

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

/// Thông tin chip của kết nối đang mở.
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
    source: ChipSource,
    backends: BackendRegistry,
    endpoints: Vec<Endpoint>,
    selected_endpoint: Option<usize>,
    board_cell_count: u8,
    /// Khoá nhập tay (hex, tối đa 8 ký tự) cho kết nối qua board — chip mô
    /// phỏng dùng khoá demo có sẵn (nút riêng) nên không cần ô này.
    unseal_key_input: String,
    full_access_key_input: String,
    unseal_key_focus: FocusHandle,
    full_access_key_focus: FocusHandle,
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

fn security_command_text(command: SecurityCommand) -> &'static str {
    match command {
        SecurityCommand::SendAccessKey(_) => "gửi khoá",
        SecurityCommand::Seal => "niêm phong",
    }
}

impl AppView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let sim = SimControl::default();
        let mut registry = Registry::new();
        let registry_error = peabattery_sim::register_all(&mut registry, &sim).err();

        let mut backends = BackendRegistry::new();
        backends.register(SerialBridgeBackend).ok();
        backends.register(Cp2112Backend).ok();

        let mut view = Self {
            registry,
            source: ChipSource::Simulated,
            backends,
            endpoints: Vec::new(),
            selected_endpoint: None,
            board_cell_count: 4,
            unseal_key_input: String::new(),
            full_access_key_input: String::new(),
            unseal_key_focus: cx.focus_handle(),
            full_access_key_focus: cx.focus_handle(),
            link: LinkState::Disconnected,
            access: AccessMode::default(),
            session: None,
            listener: None,
            sim,
            latest: None,
            log: VecDeque::new(),
            started: Instant::now(),
        };
        match registry_error {
            Some(error) => {
                view.push_log(LogLevel::Error, format!("Lỗi danh mục mô phỏng: {error}"))
            }
            None => {
                view.push_log(LogLevel::Info, "Sẵn sàng. Chọn nguồn rồi nhấn Kết nối.");
            }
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

    fn supports_security(&self) -> bool {
        match (&self.link, self.source) {
            (LinkState::Connected(connection), _) => {
                connection.chip.supports(Capability::SecurityModes)
            }
            // Bq40z50Chip luôn có bề mặt này, dùng chung cho cả hai nguồn phần cứng.
            (_, ChipSource::Serial | ChipSource::Cp2112) => true,
            (_, ChipSource::Simulated) => self
                .registry
                .find(peabattery_sim::GAUGE_ID)
                .is_some_and(|spec| spec.descriptor.supports(Capability::SecurityModes)),
        }
    }

    /// Endpoint thuộc backend đang chọn (lọc khỏi danh sách gộp của mọi backend).
    fn visible_endpoints(&self) -> impl Iterator<Item = (usize, &Endpoint)> {
        let backend_id = self.source.backend_id();
        self.endpoints
            .iter()
            .enumerate()
            .filter(move |(_, endpoint)| Some(endpoint.backend) == backend_id)
    }

    // ------------------------------------------------------------ hành động

    fn set_source(&mut self, source: ChipSource, cx: &mut Context<Self>) {
        if matches!(self.link, LinkState::Disconnected) && self.source != source {
            self.source = source;
            self.latest = None;
            if source.backend_id().is_some() {
                self.refresh_endpoints();
            }
            cx.notify();
        }
    }

    fn refresh_endpoints(&mut self) {
        let (endpoints, errors) = self.backends.enumerate();
        for (backend, error) in errors {
            self.push_log(
                LogLevel::Warn,
                format!("Backend `{backend}` không liệt kê được: {error}"),
            );
        }
        self.endpoints = endpoints;
        let backend_id = self.source.backend_id();
        self.selected_endpoint = self
            .endpoints
            .iter()
            .position(|endpoint| Some(endpoint.backend) == backend_id);
        if self.selected_endpoint.is_none() {
            self.push_log(
                LogLevel::Info,
                "Không thấy thiết bị nào cho nguồn đang chọn.",
            );
        }
    }

    fn select_endpoint(&mut self, index: usize, cx: &mut Context<Self>) {
        if matches!(self.link, LinkState::Disconnected) && index < self.endpoints.len() {
            self.selected_endpoint = Some(index);
            cx.notify();
        }
    }

    fn adjust_cell_count(&mut self, delta: i8, cx: &mut Context<Self>) {
        if !matches!(self.link, LinkState::Disconnected) {
            return;
        }
        let next = (self.board_cell_count as i8 + delta).clamp(MIN_CELLS as i8, MAX_CELLS as i8);
        self.board_cell_count = next as u8;
        cx.notify();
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
            AccessMode::Control => "Chế độ điều khiển: cho phép lệnh bảo mật.",
        };
        self.push_log(LogLevel::Info, text);
        cx.notify();
    }

    fn connect(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.link, LinkState::Disconnected) {
            return;
        }
        let factory: ChipFactory = match self.source {
            ChipSource::Simulated => {
                let Some(spec) = self.registry.find(peabattery_sim::GAUGE_ID).cloned() else {
                    self.push_log(LogLevel::Error, "Không có chip mô phỏng nào đăng ký.");
                    return;
                };
                spec.factory(OpenRequest::default())
            }
            ChipSource::Serial | ChipSource::Cp2112 => {
                let Some(endpoint) = self.selected_endpoint.and_then(|i| self.endpoints.get(i))
                else {
                    self.push_log(LogLevel::Error, "Chưa chọn thiết bị nào.");
                    return;
                };
                let backends = self.backends.clone();
                let endpoint = endpoint.clone();
                let cell_count = self.board_cell_count;
                Box::new(move || {
                    let opened = backends
                        .open(&endpoint)
                        .map_err(|error: BackendError| DeviceError::Bus(error.to_string()))?;
                    let chip = Bq40z50Chip::new(opened.bus, BlockingDelay, cell_count);
                    Ok(Box::new(chip) as _)
                })
            }
        };

        let config = SessionConfig {
            access: self.access,
            ..SessionConfig::default()
        };
        match session::spawn(factory, config) {
            Ok((handle, events)) => {
                self.session = Some(handle);
                self.link = LinkState::Connecting;
                self.latest = None;
                self.push_log(LogLevel::Info, "Đang kết nối…");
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

    fn set_gauge_scenario(&mut self, scenario: GaugeScenario, cx: &mut Context<Self>) {
        self.sim.set_gauge_scenario(scenario);
        cx.notify();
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

    fn send_security(&mut self, command: SecurityCommand, cx: &mut Context<Self>) {
        if let Some(handle) = &self.session {
            handle.send_security_command(command);
        }
        cx.notify();
    }

    fn key_input(&self, field: KeyField) -> &str {
        match field {
            KeyField::Unseal => &self.unseal_key_input,
            KeyField::FullAccess => &self.full_access_key_input,
        }
    }

    fn key_input_mut(&mut self, field: KeyField) -> &mut String {
        match field {
            KeyField::Unseal => &mut self.unseal_key_input,
            KeyField::FullAccess => &mut self.full_access_key_input,
        }
    }

    fn key_focus_handle(&self, field: KeyField) -> &FocusHandle {
        match field {
            KeyField::Unseal => &self.unseal_key_focus,
            KeyField::FullAccess => &self.full_access_key_focus,
        }
    }

    /// Gõ trong ô khoá: chỉ nhận chữ số hex, Backspace, Enter (gửi luôn), Esc
    /// (xoá). Bỏ qua tổ hợp có Ctrl/Alt/Cmd để không chặn phím tắt hệ thống.
    fn handle_key_input(&mut self, field: KeyField, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        match event.keystroke.key.as_str() {
            "backspace" => {
                self.key_input_mut(field).pop();
            }
            "escape" => self.key_input_mut(field).clear(),
            "enter" => {
                self.submit_key_field(field, cx);
                return;
            }
            key => {
                let typed = event.keystroke.key_char.as_deref().unwrap_or(key);
                if typed.chars().count() != 1 {
                    return;
                }
                let Some(ch) = typed.chars().next() else {
                    return;
                };
                if ch.is_ascii_hexdigit() {
                    let input = self.key_input_mut(field);
                    if input.len() < MAX_KEY_HEX_LEN {
                        input.push(ch.to_ascii_uppercase());
                    }
                }
            }
        }
        cx.notify();
    }

    /// Parse ô khoá (hex, tới 8 ký tự = 32-bit) rồi gửi; báo lỗi vào nhật ký
    /// nếu trống hoặc không phải số hex thay vì âm thầm bỏ qua.
    fn submit_key_field(&mut self, field: KeyField, cx: &mut Context<Self>) {
        let text = self.key_input(field).to_owned();
        match u32::from_str_radix(&text, 16) {
            Ok(value) if !text.is_empty() => {
                let key = [(value & 0xFFFF) as u16, (value >> 16) as u16];
                self.send_security(SecurityCommand::SendAccessKey(key), cx);
            }
            _ => self.push_log(
                LogLevel::Warn,
                "Khoá không hợp lệ — nhập số hex (ví dụ 12345678), tối đa 8 ký tự.",
            ),
        }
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
            SessionEvent::SecurityResult { command, outcome } => {
                let what = security_command_text(command);
                match outcome {
                    Ok(state) => {
                        let label = pages::security::state_label(Some(state)).0;
                        self.push_log(LogLevel::Info, format!("Đã {what}; mức hiện tại: {label}."));
                    }
                    Err(error) => {
                        self.push_log(LogLevel::Warn, format!("Không thể {what}: {error}"));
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
                    .child(self.source_switch(cx))
                    .child(self.access_switch(cx))
                    .child(self.connect_button(cx))
                    .child(div().text_color(rgb(theme::INK_DIM)).child(status)),
            )
            .child(self.chip_summary())
    }

    fn source_switch(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let can_switch = matches!(self.link, LinkState::Disconnected);
        let segment = |label: &'static str, active: bool, source: ChipSource| {
            let mut segment = div().id(label).px_3().py_1().text_color(rgb(if active {
                theme::INK
            } else {
                theme::INK_DIM
            }));
            if active {
                segment = segment.bg(rgb(theme::PANEL));
            }
            if !active && can_switch {
                segment = segment
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(theme::PANEL)))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_source(source, cx)));
            } else if !active {
                segment = segment.opacity(0.5);
            }
            segment.child(label)
        };
        div()
            .flex()
            .rounded(px(4.))
            .overflow_hidden()
            .border_1()
            .border_color(rgb(theme::STRIP))
            .child(segment(
                "Mô phỏng",
                self.source == ChipSource::Simulated,
                ChipSource::Simulated,
            ))
            .child(segment(
                "Serial",
                self.source == ChipSource::Serial,
                ChipSource::Serial,
            ))
            .child(segment(
                "CP2112",
                self.source == ChipSource::Cp2112,
                ChipSource::Cp2112,
            ))
    }

    fn access_switch(&self, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.supports_security() {
            return div();
        }
        let mut row = div()
            .flex()
            .rounded(px(4.))
            .overflow_hidden()
            .border_1()
            .border_color(rgb(theme::STRIP));
        for (index, (mode, label)) in [
            (AccessMode::ObserveOnly, "Chỉ quan sát"),
            (AccessMode::Control, "Điều khiển"),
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
            LinkState::Connected(connection) => summary.child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(connection.chip.display_name()),
            ),
            _ => summary,
        }
    }

    fn sidebar(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(220.))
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
                    .child(nav_item("Thanh ghi", false, Some("sắp có")))
                    .child(nav_item("Data Flash", false, Some("sắp có"))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .px_1()
                    .when(self.source == ChipSource::Simulated, |panel| {
                        panel.child(self.scenario_panel(cx))
                    })
                    .when(self.source.backend_id().is_some(), |panel| {
                        panel.child(self.board_panel(cx))
                    })
                    .when(self.supports_security(), |panel| {
                        panel.child(self.security_panel(window, cx))
                    }),
            )
    }

    fn scenario_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.sim.gauge_scenario();
        let mut scenarios = div().flex().flex_col().gap_1();
        for (index, scenario) in GaugeScenario::ALL.into_iter().enumerate() {
            let selected = scenario == current;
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
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.set_gauge_scenario(scenario, cx)),
                    )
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
                            .child(scenario_label(scenario)),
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
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(theme::INK_DIM))
                    .child("Kịch bản mô phỏng"),
            )
            .child(scenarios)
            .child(link_toggle)
    }

    fn board_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let can_edit = matches!(self.link, LinkState::Disconnected);
        let (title, empty_text, refresh_text) = match self.source {
            ChipSource::Serial => (
                "Cổng nối tiếp",
                "Không thấy cổng nào.",
                "Làm mới danh sách cổng",
            ),
            ChipSource::Cp2112 => (
                "Thiết bị CP2112",
                "Không thấy thiết bị CP2112 nào.",
                "Làm mới danh sách thiết bị",
            ),
            ChipSource::Simulated => ("", "", ""),
        };
        let visible: Vec<(usize, &Endpoint)> = self.visible_endpoints().collect();
        let mut ports = div().flex().flex_col().gap_1();
        if visible.is_empty() {
            ports = ports.child(div().text_color(rgb(theme::INK_FAINT)).child(empty_text));
        }
        for (index, endpoint) in visible {
            let selected = self.selected_endpoint == Some(index);
            ports = ports.child(
                div()
                    .id(("port", index))
                    .px_2()
                    .py_1()
                    .rounded(px(4.))
                    .text_xs()
                    .when(selected, |row| {
                        row.bg(rgb(theme::PANEL)).text_color(rgb(theme::INK))
                    })
                    .when(!selected, |row| row.text_color(rgb(theme::INK_DIM)))
                    .when(can_edit, |row| {
                        row.cursor_pointer()
                            .hover(|style| style.bg(rgb(theme::PANEL)))
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.select_endpoint(index, cx)),
                            )
                    })
                    .child(endpoint.label.clone()),
            );
        }
        let refresh = div()
            .id("refresh-ports")
            .px_2()
            .py_1()
            .rounded(px(4.))
            .border_1()
            .border_color(rgb(theme::STRIP))
            .text_color(rgb(theme::INK_DIM))
            .when(can_edit, |button| {
                button
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(theme::PANEL)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.refresh_endpoints();
                        cx.notify();
                    }))
            })
            .child(refresh_text);

        let stepper = |label: &'static str, delta: i8| {
            div()
                .id(("cells", usize::from(delta < 0)))
                .size(px(22.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .border_1()
                .border_color(rgb(theme::STRIP))
                .when(can_edit, |button| {
                    button
                        .cursor_pointer()
                        .hover(|style| style.bg(rgb(theme::PANEL)))
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.adjust_cell_count(delta, cx)),
                        )
                })
                .child(label)
        };

        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(theme::INK_DIM))
                    .child(title),
            )
            .child(ports)
            .child(refresh)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pt_2()
                    .child(div().text_color(rgb(theme::INK_DIM)).child("Số cell"))
                    .child(stepper("–", -1))
                    .child(
                        div()
                            .w(px(16.))
                            .flex()
                            .justify_center()
                            .child(self.board_cell_count.to_string()),
                    )
                    .child(stepper("+", 1)),
            )
    }

    fn security_panel(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let connected = matches!(self.link, LinkState::Connected(_));
        let in_control = self.access == AccessMode::Control;
        let security = self.latest.as_ref().and_then(|t| t.security);
        let can_use_demo_keys = connected && in_control && self.source == ChipSource::Simulated;
        let can_seal = connected && in_control;

        div()
            .flex()
            .flex_col()
            .gap_2()
            .pt_3()
            .border_t_1()
            .border_color(rgb(theme::STRIP))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(theme::INK_DIM))
                            .child("Bảo mật"),
                    )
                    .child(pages::security::pill(security)),
            )
            .when(!in_control, |panel| {
                panel.child(
                    div()
                        .text_xs()
                        .text_color(rgb(theme::INK_FAINT))
                        .child("Bật \"Điều khiển\" ở thanh trên để gửi lệnh."),
                )
            })
            .when(self.source == ChipSource::Simulated, |panel| {
                panel
                    .child(Self::security_action(
                        cx,
                        "Khoá Unseal (demo)",
                        can_use_demo_keys,
                        SecurityCommand::SendAccessKey(DEMO_UNSEAL_KEY),
                    ))
                    .child(Self::security_action(
                        cx,
                        "Khoá Full Access (demo)",
                        can_use_demo_keys,
                        SecurityCommand::SendAccessKey(DEMO_FULL_ACCESS_KEY),
                    ))
            })
            .when(self.source != ChipSource::Simulated, |panel| {
                panel
                    .child(self.key_input_row(
                        window,
                        cx,
                        KeyField::Unseal,
                        "Khoá Unseal",
                        connected && in_control,
                    ))
                    .child(self.key_input_row(
                        window,
                        cx,
                        KeyField::FullAccess,
                        "Khoá Full Access",
                        connected && in_control,
                    ))
            })
            .child(Self::security_action(
                cx,
                "Niêm phong lại (Seal)",
                can_seal,
                SecurityCommand::Seal,
            ))
    }

    /// Nút một lệnh bảo mật; tách thành hàm nhận `cx` làm tham số (thay vì
    /// closure bắt `cx`) để gọi được nhiều lần trong cùng một chuỗi `.child`
    /// mà không bị mượn `cx` chồng lấn.
    fn security_action(
        cx: &mut Context<Self>,
        label: &'static str,
        enabled: bool,
        command: SecurityCommand,
    ) -> impl IntoElement {
        let mut button = div()
            .id(label)
            .px_2()
            .py_1()
            .rounded(px(4.))
            .text_xs()
            .border_1()
            .border_color(rgb(theme::STRIP));
        if enabled {
            button = button
                .text_color(rgb(theme::INK))
                .cursor_pointer()
                .hover(|style| style.bg(rgb(theme::PANEL)))
                .on_click(cx.listener(move |this, _, _, cx| this.send_security(command, cx)));
        } else {
            button = button.text_color(rgb(theme::INK_FAINT)).opacity(0.6);
        }
        button.child(label)
    }

    /// Một hàng "nhãn + ô nhập hex + nút Gửi" cho khoá Unseal/Full Access
    /// thật. `enabled` tắt cả ô nhập lẫn nút khi chưa kết nối hoặc chưa ở chế
    /// độ Điều khiển, để tránh gõ nhầm tưởng đã gửi được.
    fn key_input_row(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        field: KeyField,
        label: &'static str,
        enabled: bool,
    ) -> impl IntoElement {
        let handle = self.key_focus_handle(field).clone();
        let text = self.key_input(field);
        let focused = enabled && handle.is_focused(window);

        let mut box_ = div()
            .id((
                "key-input",
                if field == KeyField::Unseal {
                    0_usize
                } else {
                    1
                },
            ))
            .track_focus(&handle)
            .flex_1()
            .min_w_0()
            .px_2()
            .py_1()
            .rounded(px(4.))
            .text_xs()
            .border_1()
            .border_color(rgb(if focused { theme::PEA } else { theme::STRIP }));
        if enabled {
            box_ = box_
                .cursor_text()
                .on_key_down(
                    cx.listener(move |this, event, _, cx| this.handle_key_input(field, event, cx)),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.key_focus_handle(field).clone().focus(window, cx);
                    cx.notify();
                }));
        } else {
            box_ = box_.opacity(0.5);
        }
        let box_ = if text.is_empty() {
            box_.text_color(rgb(theme::INK_FAINT)).child("vd. 12345678")
        } else {
            box_.text_color(rgb(theme::INK)).child(text.to_owned())
        };

        let send = div()
            .id((
                "key-send",
                if field == KeyField::Unseal {
                    0_usize
                } else {
                    1
                },
            ))
            .px_2()
            .py_1()
            .rounded(px(4.))
            .text_xs()
            .border_1()
            .border_color(rgb(theme::STRIP));
        let send = if enabled {
            send.text_color(rgb(theme::INK))
                .cursor_pointer()
                .hover(|style| style.bg(rgb(theme::PANEL)))
                .on_click(cx.listener(move |this, _, _, cx| this.submit_key_field(field, cx)))
        } else {
            send.text_color(rgb(theme::INK_FAINT)).opacity(0.6)
        }
        .child("Gửi");

        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().text_xs().text_color(rgb(theme::INK_DIM)).child(label))
            .child(div().flex().items_center().gap_2().child(box_).child(send))
    }

    /// Ghi chú về chất lượng dữ liệu, kèm nút xử lý nếu có.
    fn notices(&self, telemetry: &Telemetry) -> Div {
        let mut list = div().flex().flex_col().gap_2();
        for notice in &telemetry.notices {
            list = list.child(
                div()
                    .px_3()
                    .py_2()
                    .rounded(px(3.))
                    .border_l_2()
                    .border_color(rgb(theme::AMBER))
                    .bg(rgb(theme::PANEL))
                    .child(notice.text),
            );
        }
        list.pb_3()
    }

    fn content(&self, _cx: &mut Context<Self>) -> impl IntoElement {
        let body: AnyElement =
            match (&self.link, &self.latest) {
                (LinkState::Connected(connection), Some(telemetry)) => div()
                    .flex()
                    .flex_col()
                    .child(self.notices(telemetry))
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
                        "Chọn \"Mô phỏng\" hoặc \"Qua board\" ở thanh trên rồi nhấn Kết nối.",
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
                    .child(self.sidebar(window, cx))
                    .child(self.content(cx)),
            )
    }
}

fn scenario_label(scenario: GaugeScenario) -> &'static str {
    match scenario {
        GaugeScenario::Idle => "Nghỉ",
        GaugeScenario::Discharge => "Xả",
        GaugeScenario::Charge => "Sạc",
        GaugeScenario::CellImbalance => "Lệch cell",
        GaugeScenario::OverTemperature => "Quá nhiệt",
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
