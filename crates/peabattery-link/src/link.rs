//! Dòng byte hai chiều và bộ tách khung.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use peabattery_proto::codec::{DELIMITER, MAX_FRAME};

/// Dòng byte hai chiều đặt được thời gian chờ đọc (cổng nối tiếp, bộ nhớ...).
pub trait Link: Read + Write + Send {
    fn set_read_timeout(&mut self, timeout: Duration) -> io::Result<()>;
}

/// Một đầu của cặp nối trong bộ nhớ (test, mô phỏng board).
pub struct MemoryLink {
    outgoing: mpsc::Sender<Vec<u8>>,
    incoming: mpsc::Receiver<Vec<u8>>,
    pending: VecDeque<u8>,
    timeout: Duration,
}

impl MemoryLink {
    pub fn pair() -> (Self, Self) {
        let (a_tx, a_rx) = mpsc::channel();
        let (b_tx, b_rx) = mpsc::channel();
        let end = |outgoing, incoming| Self {
            outgoing,
            incoming,
            pending: VecDeque::new(),
            timeout: Duration::from_secs(1),
        };
        (end(a_tx, b_rx), end(b_tx, a_rx))
    }
}

impl Read for MemoryLink {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.pending.is_empty() {
            match self.incoming.recv_timeout(self.timeout) {
                Ok(chunk) => self.pending.extend(chunk),
                Err(RecvTimeoutError::Timeout) => return Err(io::ErrorKind::TimedOut.into()),
                Err(RecvTimeoutError::Disconnected) => return Ok(0),
            }
        }
        self.pending.read(buffer)
    }
}

impl Write for MemoryLink {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.outgoing
            .send(buffer.to_vec())
            .map_err(|_| io::ErrorKind::BrokenPipe)?;
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Link for MemoryLink {
    fn set_read_timeout(&mut self, timeout: Duration) -> io::Result<()> {
        self.timeout = timeout;
        Ok(())
    }
}

/// Gom byte thành khung phân cách bởi 0. Khung quá dài (rác, bootloader) bị bỏ
/// đến byte 0 kế tiếp.
#[derive(Default)]
pub(crate) struct FrameReader {
    pending: VecDeque<u8>,
    frame: Vec<u8>,
    overflowed: bool,
}

impl FrameReader {
    /// Khung kế tiếp (không gồm byte 0); `TimedOut` nếu quá `deadline`,
    /// `BrokenPipe` nếu đầu kia đã đóng.
    pub(crate) fn next_frame(
        &mut self,
        link: &mut (impl Link + ?Sized),
        deadline: Instant,
    ) -> io::Result<Vec<u8>> {
        loop {
            while let Some(byte) = self.pending.pop_front() {
                if byte == DELIMITER {
                    let overflowed = std::mem::take(&mut self.overflowed);
                    let frame = std::mem::take(&mut self.frame);
                    if !overflowed && !frame.is_empty() {
                        return Ok(frame);
                    }
                } else if self.frame.len() < MAX_FRAME {
                    self.frame.push(byte);
                } else {
                    self.overflowed = true;
                }
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            link.set_read_timeout(remaining.max(Duration::from_millis(1)))?;
            let mut chunk = [0; 64];
            match link.read(&mut chunk) {
                Ok(0) => return Err(io::ErrorKind::BrokenPipe.into()),
                Ok(n) => self.pending.extend(&chunk[..n]),
                Err(error) => match error.kind() {
                    io::ErrorKind::TimedOut
                    | io::ErrorKind::WouldBlock
                    | io::ErrorKind::Interrupted => {}
                    _ => return Err(error),
                },
            }
        }
    }
}
