//! Session: luồng nền sở hữu một chip, đọc định kỳ và phát sự kiện cho UI.
//!
//! - Lệnh đi vào qua `std::sync::mpsc` ([`SessionHandle`]).
//! - Sự kiện đi ra qua `async_channel` — UI `await` trực tiếp, không cần polling.
//! - Thả [`SessionHandle`] sẽ yêu cầu luồng dừng (không chặn).
//! - Mọi truy cập chip đều đi qua luồng này nên bus I²C luôn được dùng tuần tự, và
//!   [`AccessMode`] là **cổng ghi duy nhất**: chip không bao giờ bị ghi ngoài
//!   quyền người dùng đã cấp.

use std::io;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use thiserror::Error;

use crate::chip::{ChipDescriptor, ChipFactory};
use crate::control::{self, ChargeLimits, ChargeSetting, ControlError};
use crate::error::DeviceError;
use crate::telemetry::{ChipInfo, Telemetry};

/// Quyền ghi mà người dùng cấp cho session. Mặc định chỉ quan sát.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum AccessMode {
    /// Chỉ đọc. Không có byte nào được ghi vào chip.
    #[default]
    ObserveOnly,
    /// Cho phép chip tự "duy trì" (làm mới watchdog, bật ADC...) — xem
    /// [`crate::Chip::maintain`].
    Maintain,
    /// Cho phép thay đổi cấu hình (sẽ dùng ở các bước sau).
    Control,
}

/// Cấu hình một session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionConfig {
    /// Khoảng cách giữa hai lần đọc.
    pub poll_interval: Duration,
    /// Số lần đọc lỗi liên tiếp trước khi coi là mất liên lạc.
    pub max_consecutive_errors: u32,
    pub access: AccessMode,
    /// Giới hạn của pack thật; `None` = từ chối mọi lệnh đặt dòng/áp khác 0.
    pub charge_limits: Option<ChargeLimits>,
}

impl SessionConfig {
    pub const MIN_POLL_INTERVAL: Duration = Duration::from_millis(20);
}

impl Default for SessionConfig {
    fn default() -> Self {
        Self {
            poll_interval: Duration::from_millis(500),
            max_consecutive_errors: 5,
            access: AccessMode::default(),
            charge_limits: None,
        }
    }
}

/// Lý do session kết thúc.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DisconnectReason {
    #[error("disconnected on request")]
    Requested,
    #[error("could not open the device: {0}")]
    OpenFailed(DeviceError),
    #[error("too many consecutive errors, last: {0}")]
    TooManyErrors(DeviceError),
}

/// Sự kiện session gửi cho UI. Luôn kết thúc bằng đúng một `Disconnected`
/// (trừ khi luồng bị panic hoặc phía nhận đã bỏ kênh).
#[derive(Debug, Clone, PartialEq)]
pub enum SessionEvent {
    Connected {
        chip: ChipDescriptor,
        info: ChipInfo,
    },
    Telemetry(Telemetry),
    /// Chip vừa thực hiện một việc duy trì có ghi; chuỗi là *id* việc đó (xem
    /// [`crate::Chip::maintain`]) để UI ghi nhật ký.
    Maintenance(&'static str),
    /// Kết quả một lệnh điều khiển; `Ok` là giá trị chip xác nhận.
    ControlResult {
        setting: ChargeSetting,
        outcome: Result<u16, ControlError>,
    },
    /// Lỗi tạm thời, session vẫn chạy.
    Warning(DeviceError),
    Disconnected(DisconnectReason),
}

enum Command {
    Stop,
    SetPollInterval(Duration),
    SetAccess(AccessMode),
    SetCharge(ChargeSetting),
}

/// Tay cầm điều khiển session. Thả nó = yêu cầu dừng.
#[derive(Debug)]
pub struct SessionHandle {
    commands: mpsc::Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl SessionHandle {
    /// Đổi chu kỳ đọc (bị chặn dưới bởi [`SessionConfig::MIN_POLL_INTERVAL`]).
    pub fn set_poll_interval(&self, interval: Duration) {
        let _ = self.commands.send(Command::SetPollInterval(interval));
    }

    /// Đổi quyền ghi; có hiệu lực từ chu kỳ kế tiếp.
    pub fn set_access_mode(&self, mode: AccessMode) {
        let _ = self.commands.send(Command::SetAccess(mode));
    }

    /// Đặt dòng/áp sạc; kết quả về qua [`SessionEvent::ControlResult`].
    pub fn set_charge(&self, setting: ChargeSetting) {
        let _ = self.commands.send(Command::SetCharge(setting));
    }

    /// Yêu cầu dừng, không chờ.
    pub fn stop(&self) {
        let _ = self.commands.send(Command::Stop);
    }

    /// Dừng rồi chờ luồng kết thúc; có thể chặn đến hết thao tác bus đang dở.
    pub fn stop_and_join(mut self) {
        self.stop();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for SessionHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Khởi động session. `factory` chạy trong luồng mới.
///
/// Kênh sự kiện không giới hạn: ở chu kỳ vài Hz UI luôn theo kịp, và sự kiện
/// `Disconnected` tuyệt đối không được phép bị rơi.
pub fn spawn(
    factory: ChipFactory,
    config: SessionConfig,
) -> io::Result<(SessionHandle, async_channel::Receiver<SessionEvent>)> {
    let (command_tx, command_rx) = mpsc::channel();
    let (event_tx, event_rx) = async_channel::unbounded();
    let thread = thread::Builder::new()
        .name("peabattery-session".into())
        .spawn(move || run(factory, config, &command_rx, &event_tx))?;
    Ok((
        SessionHandle {
            commands: command_tx,
            thread: Some(thread),
        },
        event_rx,
    ))
}

fn run(
    factory: ChipFactory,
    config: SessionConfig,
    commands: &mpsc::Receiver<Command>,
    events: &async_channel::Sender<SessionEvent>,
) {
    // `false` nghĩa là UI đã bỏ kênh nhận → không còn ai nghe, thoát luôn.
    let emit = |event: SessionEvent| events.send_blocking(event).is_ok();

    let mut chip = match factory() {
        Ok(chip) => chip,
        Err(error) => {
            emit(SessionEvent::Disconnected(DisconnectReason::OpenFailed(
                error,
            )));
            return;
        }
    };
    let info = match chip.identify() {
        Ok(info) => info,
        Err(error) => {
            emit(SessionEvent::Disconnected(DisconnectReason::OpenFailed(
                error,
            )));
            return;
        }
    };
    if !emit(SessionEvent::Connected {
        chip: chip.descriptor().clone(),
        info,
    }) {
        return;
    }

    let mut interval = config.poll_interval.max(SessionConfig::MIN_POLL_INTERVAL);
    let mut access = config.access;
    let mut next_poll = Instant::now();
    let mut consecutive_errors = 0_u32;

    loop {
        let wait = next_poll.saturating_duration_since(Instant::now());
        match commands.recv_timeout(wait) {
            Ok(Command::Stop) | Err(RecvTimeoutError::Disconnected) => {
                emit(SessionEvent::Disconnected(DisconnectReason::Requested));
                return;
            }
            Ok(Command::SetPollInterval(new_interval)) => {
                interval = new_interval.max(SessionConfig::MIN_POLL_INTERVAL);
                next_poll = next_poll.min(Instant::now() + interval);
            }
            Ok(Command::SetAccess(mode)) => {
                access = mode;
                next_poll = Instant::now(); // áp dụng ngay ở lần đọc kế tiếp
            }
            Ok(Command::SetCharge(setting)) => {
                let outcome =
                    control::authorize(setting, access, config.charge_limits).and_then(|()| {
                        let target = chip.charge_control().ok_or(ControlError::Unsupported)?;
                        Ok(control::apply(target, setting)?)
                    });
                if !emit(SessionEvent::ControlResult { setting, outcome }) {
                    return;
                }
                next_poll = Instant::now(); // đọc lại ngay để thấy hiệu lực
            }
            Err(RecvTimeoutError::Timeout) => {
                if access >= AccessMode::Maintain {
                    match chip.maintain() {
                        Ok(Some(what)) => {
                            if !emit(SessionEvent::Maintenance(what)) {
                                return;
                            }
                        }
                        Ok(None) => {}
                        // Không tính vào số lỗi liên tiếp: nếu bus hỏng thật thì
                        // `poll` ngay sau đó cũng lỗi và sẽ leo thang.
                        Err(error) => {
                            if !emit(SessionEvent::Warning(error)) {
                                return;
                            }
                        }
                    }
                }
                match chip.poll() {
                    Ok(telemetry) => {
                        consecutive_errors = 0;
                        if !emit(SessionEvent::Telemetry(telemetry)) {
                            return;
                        }
                    }
                    Err(error) => {
                        consecutive_errors += 1;
                        if consecutive_errors >= config.max_consecutive_errors.max(1) {
                            emit(SessionEvent::Disconnected(DisconnectReason::TooManyErrors(
                                error,
                            )));
                            return;
                        }
                        if !emit(SessionEvent::Warning(error)) {
                            return;
                        }
                    }
                }
                // Hẹn từ *bây giờ*: nếu một lần đọc chậm, không dồn các lần bù.
                next_poll = Instant::now() + interval;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::SystemTime;

    use super::*;
    use crate::chip::{Capability, Chip, DeviceClass};
    use crate::gauge::{GaugeReadings, PackInfo};
    use crate::telemetry::{ClassInfo, TelemetryBody};

    struct StubChip {
        descriptor: ChipDescriptor,
        /// Từ lần đọc thứ `fail_from` trở đi trả lỗi.
        fail_from: usize,
        reads: usize,
        maintain_calls: Arc<AtomicUsize>,
    }

    impl StubChip {
        fn boxed(fail_from: usize, maintain_calls: Arc<AtomicUsize>) -> Box<dyn Chip> {
            Box::new(Self {
                descriptor: ChipDescriptor {
                    id: "stub",
                    vendor: "test",
                    model: "Stub",
                    class: DeviceClass::FuelGauge,
                    revision: None,
                    capabilities: &[Capability::Telemetry, Capability::Maintenance],
                },
                fail_from,
                reads: 0,
                maintain_calls,
            })
        }
    }

    impl Chip for StubChip {
        fn descriptor(&self) -> &ChipDescriptor {
            &self.descriptor
        }

        fn identify(&mut self) -> Result<ChipInfo, DeviceError> {
            Ok(ChipInfo {
                identity: vec![],
                class: ClassInfo::Gauge(PackInfo {
                    cell_count: 4,
                    ..PackInfo::default()
                }),
            })
        }

        fn poll(&mut self) -> Result<Telemetry, DeviceError> {
            self.reads += 1;
            if self.reads > self.fail_from {
                return Err(DeviceError::Timeout);
            }
            Ok(Telemetry {
                taken_at: SystemTime::UNIX_EPOCH,
                body: TelemetryBody::Gauge(GaugeReadings {
                    pack_voltage_mv: 14_800,
                    cell_voltages_mv: vec![3700; 4],
                    relative_soc_pct: Some(50),
                    ..GaugeReadings::default()
                }),
                temperatures: vec![],
                flags: vec![],
                notices: vec![],
            })
        }

        fn maintain(&mut self) -> Result<Option<&'static str>, DeviceError> {
            self.maintain_calls.fetch_add(1, Ordering::SeqCst);
            Ok(Some("stub maintenance"))
        }
    }

    fn config(max_consecutive_errors: u32, access: AccessMode) -> SessionConfig {
        SessionConfig {
            poll_interval: Duration::from_millis(20),
            max_consecutive_errors,
            access,
            charge_limits: None,
        }
    }

    fn counter() -> Arc<AtomicUsize> {
        Arc::new(AtomicUsize::new(0))
    }

    fn next(rx: &async_channel::Receiver<SessionEvent>) -> SessionEvent {
        rx.recv_blocking()
            .expect("session ended without Disconnected")
    }

    fn next_telemetry(rx: &async_channel::Receiver<SessionEvent>) {
        loop {
            if matches!(next(rx), SessionEvent::Telemetry(_)) {
                return;
            }
        }
    }

    #[test]
    fn connects_streams_and_stops_on_request() {
        let calls = counter();
        let (handle, rx) = spawn(
            Box::new(move || Ok(StubChip::boxed(usize::MAX, calls))),
            config(3, AccessMode::ObserveOnly),
        )
        .unwrap();
        assert!(matches!(next(&rx), SessionEvent::Connected { .. }));
        for _ in 0..3 {
            assert!(matches!(next(&rx), SessionEvent::Telemetry(_)));
        }
        handle.stop_and_join();
        let last = std::iter::from_fn(|| rx.recv_blocking().ok())
            .last()
            .unwrap();
        assert_eq!(
            last,
            SessionEvent::Disconnected(DisconnectReason::Requested)
        );
    }

    #[test]
    fn reports_open_failure() {
        let (_handle, rx) = spawn(
            Box::new(|| Err(DeviceError::Timeout)),
            config(3, AccessMode::ObserveOnly),
        )
        .unwrap();
        assert_eq!(
            next(&rx),
            SessionEvent::Disconnected(DisconnectReason::OpenFailed(DeviceError::Timeout))
        );
    }

    #[test]
    fn escalates_after_consecutive_errors() {
        let calls = counter();
        let (handle, rx) = spawn(
            Box::new(move || Ok(StubChip::boxed(1, calls))),
            config(3, AccessMode::ObserveOnly),
        )
        .unwrap();
        let events: Vec<_> = std::iter::from_fn(|| rx.recv_blocking().ok()).collect();
        let warnings = events
            .iter()
            .filter(|e| matches!(e, SessionEvent::Warning(_)))
            .count();
        assert_eq!(
            warnings, 2,
            "3rd consecutive error ends the session instead of warning"
        );
        assert_eq!(
            events.last(),
            Some(&SessionEvent::Disconnected(
                DisconnectReason::TooManyErrors(DeviceError::Timeout)
            ))
        );
        handle.stop_and_join();
    }

    #[test]
    fn thread_exits_when_receiver_is_dropped() {
        let calls = counter();
        let (handle, rx) = spawn(
            Box::new(move || Ok(StubChip::boxed(usize::MAX, calls))),
            config(3, AccessMode::ObserveOnly),
        )
        .unwrap();
        drop(rx);
        handle.stop_and_join(); // phải trả về, không treo
    }

    #[test]
    fn observe_only_never_calls_maintain_and_access_can_change_at_runtime() {
        let calls = counter();
        let probe = Arc::clone(&calls);
        let (handle, rx) = spawn(
            Box::new(move || Ok(StubChip::boxed(usize::MAX, calls))),
            config(3, AccessMode::ObserveOnly),
        )
        .unwrap();

        for _ in 0..3 {
            next_telemetry(&rx);
        }
        assert_eq!(
            probe.load(Ordering::SeqCst),
            0,
            "ObserveOnly must not write"
        );

        handle.set_access_mode(AccessMode::Maintain);
        let mut saw_maintenance = false;
        for _ in 0..20 {
            if matches!(next(&rx), SessionEvent::Maintenance("stub maintenance")) {
                saw_maintenance = true;
                break;
            }
        }
        assert!(saw_maintenance);
        assert!(probe.load(Ordering::SeqCst) >= 1);

        handle.set_access_mode(AccessMode::ObserveOnly);
        for _ in 0..3 {
            next_telemetry(&rx); // lệnh đã chắc chắn được xử lý
        }
        let settled = probe.load(Ordering::SeqCst);
        for _ in 0..3 {
            next_telemetry(&rx);
        }
        assert_eq!(
            probe.load(Ordering::SeqCst),
            settled,
            "no maintenance after going back"
        );
        handle.stop_and_join();
    }
}
