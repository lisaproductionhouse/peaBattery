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
use crate::control::{self, ControlError, SecurityCommand, SecurityState};
use crate::error::DeviceError;
use crate::telemetry::{ChipInfo, Telemetry};

/// Quyền ghi mà người dùng cấp cho session. Mặc định chỉ quan sát.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum AccessMode {
    /// Chỉ đọc. Không có byte nào được ghi vào chip.
    #[default]
    ObserveOnly,
    /// Cho phép lệnh bảo mật (gửi khoá, niêm phong lại) và các thao tác ghi khác
    /// sau này (data flash...).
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
    /// Kết quả một lệnh bảo mật; `Ok` là mức bảo mật **sau khi** thực hiện lệnh
    /// (khoá sai không gây lỗi bus, nên đây là cách duy nhất biết lệnh có hiệu
    /// lực hay không).
    SecurityResult {
        command: SecurityCommand,
        outcome: Result<SecurityState, ControlError>,
    },
    /// Lỗi tạm thời, session vẫn chạy.
    Warning(DeviceError),
    Disconnected(DisconnectReason),
}

enum Command {
    Stop,
    SetPollInterval(Duration),
    SetAccess(AccessMode),
    SendSecurity(SecurityCommand),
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

    /// Đổi quyền ghi; có hiệu lực từ lệnh/chu kỳ kế tiếp.
    pub fn set_access_mode(&self, mode: AccessMode) {
        let _ = self.commands.send(Command::SetAccess(mode));
    }

    /// Gửi một lệnh bảo mật; kết quả về qua [`SessionEvent::SecurityResult`].
    pub fn send_security_command(&self, command: SecurityCommand) {
        let _ = self.commands.send(Command::SendSecurity(command));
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
            Ok(Command::SetAccess(mode)) => access = mode,
            Ok(Command::SendSecurity(command)) => {
                let outcome = control::authorize(access).and_then(|()| {
                    let target = chip.security_control().ok_or(ControlError::Unsupported)?;
                    Ok(control::apply(target, command)?)
                });
                if !emit(SessionEvent::SecurityResult { command, outcome }) {
                    return;
                }
                next_poll = Instant::now(); // đọc lại ngay để thấy hiệu lực
            }
            Err(RecvTimeoutError::Timeout) => {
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
    use std::time::SystemTime;

    use super::*;
    use crate::chip::{Capability, Chip};
    use crate::control::SecurityControl;
    use crate::gauge::{GaugeReadings, PackInfo};

    struct StubChip {
        descriptor: ChipDescriptor,
        /// Từ lần đọc thứ `fail_from` trở đi trả lỗi.
        fail_from: usize,
        reads: usize,
        security: SecurityState,
        correct_key: [u16; 2],
    }

    impl StubChip {
        fn boxed(fail_from: usize) -> Box<dyn Chip> {
            Box::new(Self {
                descriptor: ChipDescriptor {
                    id: "stub",
                    vendor: "test",
                    model: "Stub",
                    revision: None,
                    capabilities: &[Capability::Telemetry, Capability::SecurityModes],
                },
                fail_from,
                reads: 0,
                security: SecurityState::Sealed,
                correct_key: [0x1234, 0x5678],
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
                pack: PackInfo {
                    cell_count: 4,
                    ..Default::default()
                },
            })
        }

        fn poll(&mut self) -> Result<Telemetry, DeviceError> {
            self.reads += 1;
            if self.reads > self.fail_from {
                return Err(DeviceError::Timeout);
            }
            Ok(Telemetry {
                taken_at: SystemTime::UNIX_EPOCH,
                readings: GaugeReadings {
                    pack_voltage_mv: 14_800,
                    cell_voltages_mv: vec![3700; 4],
                    relative_soc_pct: Some(50),
                    ..GaugeReadings::default()
                },
                temperatures: vec![],
                flags: vec![],
                notices: vec![],
                security: Some(self.security),
            })
        }

        fn security_control(&mut self) -> Option<&mut dyn SecurityControl> {
            Some(self)
        }
    }

    impl SecurityControl for StubChip {
        fn security_state(&mut self) -> Result<SecurityState, DeviceError> {
            Ok(self.security)
        }

        fn send_access_key(&mut self, key: [u16; 2]) -> Result<(), DeviceError> {
            if key == self.correct_key && self.security == SecurityState::Sealed {
                self.security = SecurityState::Unsealed;
            }
            Ok(())
        }

        fn seal(&mut self) -> Result<(), DeviceError> {
            self.security = SecurityState::Sealed;
            Ok(())
        }
    }

    fn config(max_consecutive_errors: u32, access: AccessMode) -> SessionConfig {
        SessionConfig {
            poll_interval: Duration::from_millis(20),
            max_consecutive_errors,
            access,
        }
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

    fn next_security_outcome(
        rx: &async_channel::Receiver<SessionEvent>,
    ) -> Result<SecurityState, ControlError> {
        loop {
            if let SessionEvent::SecurityResult { outcome, .. } = next(rx) {
                return outcome;
            }
        }
    }

    #[test]
    fn connects_streams_and_stops_on_request() {
        let (handle, rx) = spawn(
            Box::new(|| Ok(StubChip::boxed(usize::MAX))),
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
        let (handle, rx) = spawn(
            Box::new(|| Ok(StubChip::boxed(1))),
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
        let (handle, rx) = spawn(
            Box::new(|| Ok(StubChip::boxed(usize::MAX))),
            config(3, AccessMode::ObserveOnly),
        )
        .unwrap();
        drop(rx);
        handle.stop_and_join(); // phải trả về, không treo
    }

    #[test]
    fn security_commands_need_control_mode_and_wrong_key_leaves_state_unchanged() {
        let (handle, rx) = spawn(
            Box::new(|| Ok(StubChip::boxed(usize::MAX))),
            config(3, AccessMode::ObserveOnly),
        )
        .unwrap();
        next_telemetry(&rx);

        handle.send_security_command(SecurityCommand::SendAccessKey([0, 0]));
        assert_eq!(
            next_security_outcome(&rx),
            Err(ControlError::NotInControlMode)
        );

        handle.set_access_mode(AccessMode::Control);
        handle.send_security_command(SecurityCommand::SendAccessKey([0, 0]));
        assert_eq!(
            next_security_outcome(&rx),
            Ok(SecurityState::Sealed),
            "wrong key must not change the state, and must not be a bus error"
        );

        handle.send_security_command(SecurityCommand::SendAccessKey([0x1234, 0x5678]));
        assert_eq!(next_security_outcome(&rx), Ok(SecurityState::Unsealed));
        handle.stop_and_join();
    }
}
