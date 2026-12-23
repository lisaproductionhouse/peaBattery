//! Phía PC của giao thức cầu nối.

use std::io;
use std::time::{Duration, Instant};

use embedded_hal::i2c::Operation;
use peabattery_core::{BusError, I2cTransport, TransportCaps};
use peabattery_proto::codec::{MAX_BODY, MAX_FRAME, MAX_RAW, decode_frame, encode_frame};
use peabattery_proto::message::{
    HelloOk, MAX_DATA, PROTOCOL_VERSION, Status, decode_hello_ok, decode_transfer_result,
    encode_transfer, kind,
};
use thiserror::Error;

use crate::link::{FrameReader, Link};

const HELLO_RETRY: Duration = Duration::from_millis(300);
const DEFAULT_TIMEOUT: Duration = Duration::from_millis(500);

#[derive(Debug, Error)]
pub enum BridgeError {
    #[error("link error: {0}")]
    Io(#[from] io::Error),
    #[error("no answer from the board")]
    NoAnswer,
    #[error("unsupported protocol version {0}")]
    Version(u8),
    #[error("malformed reply from the board")]
    Malformed,
}

/// Board tự mô tả khi bắt tay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeInfo {
    pub board: String,
    pub firmware: [u8; 3],
    pub caps: TransportCaps,
}

impl BridgeInfo {
    fn from_hello(hello: &HelloOk) -> Self {
        // Không tin tuyệt đối con số của board: kẹp theo giới hạn của giao thức.
        let max_write = usize::from(hello.max_write).min(MAX_DATA);
        let max_read = usize::from(hello.max_read).min(MAX_DATA);
        Self {
            board: hello.name().to_owned(),
            firmware: hello.firmware,
            caps: TransportCaps {
                max_write,
                max_write_before_read: max_write,
                max_read,
                repeated_start: hello.repeated_start,
            },
        }
    }
}

struct Channel<L> {
    link: L,
    reader: FrameReader,
    seq: u8,
}

impl<L: Link> Channel<L> {
    /// Gửi một yêu cầu, chờ phản hồi cùng `seq`. Phản hồi cũ (đến muộn từ một yêu
    /// cầu đã hết giờ) và khung hỏng bị bỏ qua.
    fn exchange(
        &mut self,
        request: u8,
        body: &[u8],
        expect: u8,
        timeout: Duration,
    ) -> io::Result<Vec<u8>> {
        self.seq = self.seq.wrapping_add(1);
        let mut wire = [0; MAX_FRAME];
        let len =
            encode_frame(request, self.seq, body, &mut wire).ok_or(io::ErrorKind::InvalidInput)?;
        self.link.write_all(&wire[..len])?;
        self.link.flush()?;

        let deadline = Instant::now() + timeout;
        loop {
            let raw = self.reader.next_frame(&mut self.link, deadline)?;
            let mut scratch = [0; MAX_RAW];
            let Some(frame) = decode_frame(&raw, &mut scratch) else {
                continue;
            };
            if frame.seq != self.seq {
                continue;
            }
            if frame.kind == expect {
                return Ok(frame.body.to_vec());
            }
            if frame.kind == kind::ERROR {
                return Err(io::ErrorKind::Unsupported.into());
            }
        }
    }
}

/// Kết nối tới một board đã bắt tay; dùng làm [`I2cTransport`].
///
/// Không tự gửi lại giao dịch: nếu phản hồi mất, board **có thể đã ghi** rồi, nên
/// quyết định thử lại thuộc về tầng trên.
pub struct BridgeClient<L: Link> {
    channel: Channel<L>,
    info: BridgeInfo,
    timeout: Duration,
}

impl<L: Link> BridgeClient<L> {
    /// Bắt tay, gửi lại `HELLO` cho đến khi hết `patience` (Arduino tự reset khi mở
    /// cổng nên vài lần đầu có thể không ai trả lời).
    pub fn connect(link: L, patience: Duration) -> Result<Self, BridgeError> {
        let mut channel = Channel {
            link,
            reader: FrameReader::default(),
            seq: 0,
        };
        channel.link.write_all(&[0])?; // kết thúc khung dở còn trong bộ đệm board
        let deadline = Instant::now() + patience;
        let body = loop {
            match channel.exchange(
                kind::HELLO,
                &[PROTOCOL_VERSION],
                kind::HELLO_OK,
                HELLO_RETRY,
            ) {
                Ok(body) => break body,
                Err(error) if error.kind() == io::ErrorKind::TimedOut => {
                    if Instant::now() >= deadline {
                        return Err(BridgeError::NoAnswer);
                    }
                }
                Err(error) => return Err(error.into()),
            }
        };
        let hello = decode_hello_ok(&body).ok_or(BridgeError::Malformed)?;
        if hello.protocol != PROTOCOL_VERSION {
            return Err(BridgeError::Version(hello.protocol));
        }
        Ok(Self {
            channel,
            info: BridgeInfo::from_hello(&hello),
            timeout: DEFAULT_TIMEOUT,
        })
    }

    pub fn info(&self) -> &BridgeInfo {
        &self.info
    }

    /// Thời gian chờ phản hồi cho mỗi giao dịch.
    pub fn set_timeout(&mut self, timeout: Duration) {
        self.timeout = timeout;
    }
}

impl<L: Link> I2cTransport for BridgeClient<L> {
    fn capabilities(&self) -> TransportCaps {
        self.info.caps
    }

    fn transaction(
        &mut self,
        address: u8,
        operations: &mut [Operation<'_>],
    ) -> Result<(), BusError> {
        let mut body = [0; MAX_BODY];
        let len = encode_transfer(address, operations, &mut body).ok_or(BusError::Unsupported)?;
        let reply = self
            .channel
            .exchange(
                kind::TRANSFER,
                &body[..len],
                kind::TRANSFER_RESULT,
                self.timeout,
            )
            .map_err(|error| match error.kind() {
                io::ErrorKind::TimedOut => BusError::Timeout,
                _ => BusError::Link,
            })?;
        match decode_transfer_result(&reply, operations).ok_or(BusError::Link)? {
            Status::Ok => Ok(()),
            Status::Nack => Err(BusError::Nack),
            Status::BusError | Status::Other => Err(BusError::Bus),
            Status::ArbitrationLoss => Err(BusError::ArbitrationLoss),
            Status::Invalid => Err(BusError::Invalid),
        }
    }
}
