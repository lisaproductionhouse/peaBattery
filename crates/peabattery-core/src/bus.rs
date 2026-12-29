//! Ranh giới giữa **adapter chip** và **đường truyền**.
//!
//! Driver chip hiện có (`bq40z50-rx`) viết trên `embedded-hal-async`. Vì vậy
//! mỗi adapter nhận một [`BusHandle`] — thứ cài `embedded_hal_async::i2c::I2c`
//! (và cả bản blocking) — và không cần biết phía sau là cầu ESP32-C3, bộ mô
//! phỏng hay thứ gì khác.
//!
//! Phía sau [`BusHandle`] là một [`I2cTransport`] đồng bộ, dùng được qua `dyn`.
//! Một *giao dịch* I²C luôn được chuyển nguyên khối (không tách, không xen
//! kẽ): cơ chế gửi khoá bảo mật của BQ40Z50 cần hai lệnh ghi liên tiếp không
//! bị xen bởi giao dịch khác (xem `peabattery-chip-bq40z50` và
//! `peabattery-sim::i2c`), và nói chung tách một giao dịch nhiều bước ra làm
//! đôi có thể khiến chip hiểu sai lệnh.

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use embedded_hal::i2c::{ErrorKind, ErrorType, NoAcknowledgeSource, Operation};
use thiserror::Error;

/// Lỗi của một giao dịch I²C.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum BusError {
    #[error("no acknowledge")]
    Nack,
    #[error("bus timeout")]
    Timeout,
    #[error("bus error")]
    Bus,
    #[error("arbitration lost")]
    ArbitrationLoss,
    /// Cầu nối/cổng nối tiếp hỏng (không phải lỗi của chip).
    #[error("bridge link failure")]
    Link,
    /// Yêu cầu không hợp lệ.
    #[error("invalid request")]
    Invalid,
    /// Đường truyền không làm được giao dịch này (quá số byte, không có repeated start).
    #[error("transaction not supported by this adapter")]
    Unsupported,
}

impl embedded_hal::i2c::Error for BusError {
    fn kind(&self) -> ErrorKind {
        match self {
            Self::Nack => ErrorKind::NoAcknowledge(NoAcknowledgeSource::Unknown),
            Self::ArbitrationLoss => ErrorKind::ArbitrationLoss,
            Self::Bus => ErrorKind::Bus,
            Self::Timeout | Self::Link | Self::Invalid | Self::Unsupported => ErrorKind::Other,
        }
    }
}

/// Giới hạn của một đường truyền — khác nhau giữa các board: thư viện `Wire` của
/// Arduino Uno chỉ đệm 32 byte, CP2112 ghi tối đa 61 byte (16 byte nếu kèm đọc)...
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransportCaps {
    /// Số byte ghi tối đa của giao dịch chỉ ghi.
    pub max_write: usize,
    /// Số byte ghi tối đa khi giao dịch có kèm phần đọc (write → read).
    pub max_write_before_read: usize,
    /// Số byte đọc tối đa.
    pub max_read: usize,
    /// Có giữ bus giữa phần ghi và phần đọc (repeated start) hay không.
    pub repeated_start: bool,
}

impl TransportCaps {
    pub const UNLIMITED: Self = Self {
        max_write: usize::MAX,
        max_write_before_read: usize::MAX,
        max_read: usize::MAX,
        repeated_start: true,
    };

    /// Từ chối giao dịch vượt giới hạn **trước khi** gửi: vài thư viện (như Arduino
    /// `Wire`) cắt cụt dữ liệu mà không báo lỗi, và một lệnh ghi bị cắt cụt vào
    /// chip pin là nguy hiểm.
    pub fn check(&self, operations: &[Operation<'_>]) -> Result<(), BusError> {
        let (mut written, mut read, mut write_then_read) = (0_usize, 0_usize, false);
        for operation in operations {
            match operation {
                Operation::Write(data) => written = written.saturating_add(data.len()),
                Operation::Read(buffer) => {
                    write_then_read |= written > 0;
                    read = read.saturating_add(buffer.len());
                }
            }
        }
        let write_limit = if read > 0 {
            self.max_write_before_read
        } else {
            self.max_write
        };
        if written > write_limit
            || read > self.max_read
            || (write_then_read && !self.repeated_start)
        {
            return Err(BusError::Unsupported);
        }
        Ok(())
    }
}

/// Đường truyền I²C phía chủ (PC): cầu nối tiếp (ESP32, Arduino...), CP2112, mô
/// phỏng, loopback.
pub trait I2cTransport: Send {
    /// Giới hạn thật của phần cứng phía sau; [`BusHandle`] dựa vào đây để chặn
    /// giao dịch quá cỡ.
    fn capabilities(&self) -> TransportCaps;

    fn transaction(
        &mut self,
        address: u8,
        operations: &mut [Operation<'_>],
    ) -> Result<(), BusError>;
}

/// Tay cầm bus chia sẻ được: các bản sao cùng dùng một đường truyền, mỗi giao
/// dịch được khoá nguyên khối.
#[derive(Clone)]
pub struct BusHandle {
    transport: Arc<Mutex<Box<dyn I2cTransport>>>,
}

impl fmt::Debug for BusHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BusHandle").finish_non_exhaustive()
    }
}

impl BusHandle {
    pub fn new(transport: impl I2cTransport + 'static) -> Self {
        Self {
            transport: Arc::new(Mutex::new(Box::new(transport))),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Box<dyn I2cTransport>> {
        self.transport
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub fn capabilities(&self) -> TransportCaps {
        self.lock().capabilities()
    }

    /// Chạy một giao dịch; dùng khi không cần qua trait embedded-hal.
    pub fn run(&self, address: u8, operations: &mut [Operation<'_>]) -> Result<(), BusError> {
        let mut transport = self.lock();
        transport.capabilities().check(operations)?;
        transport.transaction(address, operations)
    }

    /// Dò các địa chỉ 7-bit `0x08..=0x77` bằng cách đọc 1 byte (cách mọi board
    /// làm được, kể cả CP2112 không hỗ trợ truyền 0 byte). Trả các địa chỉ có ACK.
    ///
    /// Coi cả `Nack` lẫn `Timeout` là "không có gì ở đó" rồi quét tiếp, không
    /// dừng lại: một số cầu nối (CP2112, theo cả driver Linux lẫn FreeBSD) gộp
    /// chung "không ai ACK" và "bus timeout" vào cùng một mã, không phân biệt
    /// được hai trường hợp — và dù backend nào đi nữa, một địa chỉ phản hồi
    /// chậm/lỗi bất thường không nên làm hỏng cả lần quét các địa chỉ còn lại.
    pub fn scan(&self) -> Result<Vec<u8>, BusError> {
        let mut found = Vec::new();
        for address in 0x08..=0x77 {
            let mut byte = [0_u8];
            match self.run(address, &mut [Operation::Read(&mut byte)]) {
                Ok(()) => found.push(address),
                Err(BusError::Nack | BusError::Timeout) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(found)
    }
}

impl ErrorType for BusHandle {
    type Error = BusError;
}

impl embedded_hal::i2c::I2c for BusHandle {
    fn transaction(
        &mut self,
        address: u8,
        operations: &mut [Operation<'_>],
    ) -> Result<(), BusError> {
        self.run(address, operations)
    }
}

impl embedded_hal_async::i2c::I2c for BusHandle {
    // Đường truyền chặn theo kiểu đồng bộ: adapter chạy trong luồng session riêng
    // và bọc driver async bằng `block_on`, nên không có gì phải nhường ở đây.
    async fn transaction(
        &mut self,
        address: u8,
        operations: &mut [Operation<'_>],
    ) -> Result<(), BusError> {
        self.run(address, operations)
    }
}

#[cfg(test)]
mod tests {
    use embedded_hal::i2c::{Error as _, I2c as _};

    use super::*;

    type Log = Arc<Mutex<Vec<(u8, Vec<u8>)>>>;

    /// Ghi lại giao dịch; địa chỉ 0x10 không có thiết bị.
    #[derive(Default)]
    struct Recorder {
        log: Log,
    }

    impl I2cTransport for Recorder {
        fn capabilities(&self) -> TransportCaps {
            TransportCaps {
                max_write: 32,
                max_write_before_read: 16,
                max_read: 32,
                repeated_start: true,
            }
        }

        fn transaction(&mut self, address: u8, ops: &mut [Operation<'_>]) -> Result<(), BusError> {
            if address == 0x10 {
                return Err(BusError::Nack);
            }
            if address == 0x11 {
                return Err(BusError::Timeout);
            }
            let mut written = Vec::new();
            for op in ops {
                match op {
                    Operation::Write(data) => written.extend_from_slice(data),
                    Operation::Read(buf) => buf.fill(0xAB),
                }
            }
            self.log.lock().unwrap().push((address, written));
            Ok(())
        }
    }

    #[test]
    fn write_read_goes_through_as_one_transaction_and_clones_share_transport() {
        let recorder = Recorder::default();
        let log = Arc::clone(&recorder.log);
        let bus = BusHandle::new(recorder);
        let mut a = bus.clone();
        let mut b = bus;

        let mut buf = [0_u8; 2];
        a.write_read(0x6B, &[0x2E], &mut buf).unwrap();
        b.write(0x6B, &[0x02, 0x34, 0x12]).unwrap();

        assert_eq!(buf, [0xAB, 0xAB]);
        assert_eq!(
            *log.lock().unwrap(),
            vec![(0x6B, vec![0x2E]), (0x6B, vec![0x02, 0x34, 0x12])]
        );
    }

    #[test]
    fn oversized_transactions_never_reach_the_transport() {
        let recorder = Recorder::default();
        let log = Arc::clone(&recorder.log);
        let mut bus = BusHandle::new(recorder);

        assert_eq!(bus.write(0x6B, &[0; 33]), Err(BusError::Unsupported));
        let mut buf = [0_u8; 2];
        assert_eq!(
            bus.write_read(0x6B, &[0; 17], &mut buf),
            Err(BusError::Unsupported)
        );
        assert!(log.lock().unwrap().is_empty());

        assert!(bus.write(0x6B, &[0; 32]).is_ok());
        assert!(bus.write_read(0x6B, &[0; 16], &mut buf).is_ok());
    }

    #[test]
    fn scan_reports_only_acknowledging_addresses() {
        let found = BusHandle::new(Recorder::default()).scan().unwrap();
        assert!(!found.contains(&0x10));
        assert!(found.contains(&0x6B));
        assert_eq!(found.len(), 0x77 - 0x08 - 1); // tất cả trừ 0x10 và 0x11 (xem test timeout bên dưới)
    }

    #[test]
    fn scan_treats_timeout_like_nack_and_keeps_going() {
        // Một số cầu nối (CP2112) không phân biệt được "không ai ACK" với
        // "bus timeout" — quét vẫn phải đi hết các địa chỉ còn lại.
        let found = BusHandle::new(Recorder::default()).scan().unwrap();
        assert!(!found.contains(&0x11));
        assert!(
            found.contains(&0x6B),
            "addresses after the timed-out one must still be scanned"
        );
    }

    #[test]
    fn nack_maps_to_embedded_hal_kind_and_device_error() {
        let mut bus = BusHandle::new(Recorder::default());
        let error = bus.write(0x10, &[0]).unwrap_err();
        assert_eq!(error, BusError::Nack);
        assert!(matches!(error.kind(), ErrorKind::NoAcknowledge(_)));
        assert_eq!(crate::DeviceError::from(error), crate::DeviceError::Nack);
    }

    #[test]
    fn async_trait_is_usable_without_an_executor_dependency() {
        let mut bus = BusHandle::new(Recorder::default());
        let mut fut =
            Box::pin(async { embedded_hal_async::i2c::I2c::write(&mut bus, 0x6B, &[1]).await });
        let waker = std::task::Waker::noop();
        let mut cx = std::task::Context::from_waker(waker);
        // Future hoàn tất ngay ở lần poll đầu vì không có điểm chờ thật.
        assert_eq!(fut.as_mut().poll(&mut cx), std::task::Poll::Ready(Ok(())));
    }
}
