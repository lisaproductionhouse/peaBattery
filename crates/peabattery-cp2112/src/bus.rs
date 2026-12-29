//! [`Cp2112Bus`]: cài [`I2cTransport`] trên một `hidapi::HidDevice` đã mở,
//! theo đúng luồng report của AN495 (xem `protocol`).
//!
//! CP2112 chỉ hiểu đúng ba dạng giao dịch I²C: ghi, đọc, hoặc ghi-rồi-đọc với
//! repeated start (và repeated start chỉ có từ phiên bản phần cứng > 1) —
//! khớp chính xác với ba dạng `[Write]`, `[Read]`, `[Write, Read]` mà
//! `embedded-hal` tạo ra cho `write`/`read`/`write_read`. Dạng khác bị từ chối
//! bằng [`BusError::Unsupported`].

use embedded_hal::i2c::{ErrorType, I2c, Operation};
use hidapi::HidDevice;
use peabattery_core::{BusError, I2cTransport, TransportCaps};

use crate::protocol::{self, TransferOutcome};

/// Report trạng thái hết giờ nếu không tới trong từng ấy (driver gốc:
/// `RESPONSE_TIMEOUT`, AN495).
const RESPONSE_TIMEOUT_MS: i32 = 50;
/// Số lần hỏi lại trạng thái "đang chạy" trước khi huỷ giao dịch (driver gốc:
/// `XFER_STATUS_RETRIES`).
const STATUS_RETRIES: u32 = 10;

/// Bus CP2112 đã bắt tay xong (biết `repeated_start` từ phiên bản phần cứng).
pub struct Cp2112Bus {
    device: HidDevice,
    repeated_start: bool,
}

impl Cp2112Bus {
    pub(crate) fn new(device: HidDevice, repeated_start: bool) -> Self {
        Self {
            device,
            repeated_start,
        }
    }

    fn write_report(&self, data: &[u8]) -> Result<(), BusError> {
        self.device.write(data).map_err(|_| BusError::Link)?;
        Ok(())
    }

    /// Đọc một report INPUT; `Ok(0)` nghĩa là hết giờ (quy ước của `hidapi`),
    /// không phải lỗi — bên gọi tự quyết định hết giờ có phải lỗi hay không.
    fn read_report<'a>(&self, buf: &'a mut [u8]) -> Result<&'a [u8], BusError> {
        let n = self
            .device
            .read_timeout(buf, RESPONSE_TIMEOUT_MS)
            .map_err(|_| BusError::Link)?;
        Ok(&buf[..n])
    }

    /// Hỏi trạng thái cho tới khi Complete, lỗi, hoặc hết số lần thử.
    ///
    /// Chỉ `Busy` được thử lại — hết giờ chờ report trạng thái (không có gì
    /// trả lời trong [`RESPONSE_TIMEOUT_MS`]) là lỗi ngay, không tính vào số
    /// lần thử lại, khớp đúng hành vi của driver nhân Linux gốc.
    fn poll_until_complete(&self) -> Result<(), BusError> {
        for _ in 0..STATUS_RETRIES {
            let mut request = [0u8; 2];
            protocol::encode_status_request(&mut request);
            self.write_report(&request)?;

            let mut raw = [0u8; 64];
            let response = self.read_report(&mut raw)?;
            if response.is_empty() {
                return Err(BusError::Timeout);
            }
            match protocol::decode_status_response(response) {
                Some(TransferOutcome::Busy) => continue,
                Some(TransferOutcome::Complete) => return Ok(()),
                Some(TransferOutcome::Error(status1)) => {
                    return Err(if protocol::STATUS1_TIMEOUT.contains(&status1) {
                        BusError::Timeout
                    } else if status1 == protocol::STATUS1_ARBITRATION_LOST {
                        BusError::ArbitrationLoss
                    } else {
                        BusError::Bus
                    });
                }
                None => return Err(BusError::Link),
            }
        }
        let mut cancel = [0u8; 2];
        protocol::encode_cancel(&mut cancel);
        let _ = self.write_report(&cancel);
        Err(BusError::Timeout)
    }

    /// Rút dần dữ liệu đã đọc được, từng khối tối đa [`protocol::MAX_READ_CHUNK`]
    /// byte, cho tới khi đủ `buf.len()` — gọi sau khi [`Self::poll_until_complete`]
    /// đã xác nhận giao dịch xong.
    fn collect_read(&self, buf: &mut [u8]) -> Result<(), BusError> {
        let mut collected = 0;
        while collected < buf.len() {
            let mut request = [0u8; 3];
            protocol::encode_force_send(&mut request, buf.len() - collected);
            self.write_report(&request)?;

            let mut raw = [0u8; 64];
            let response = self.read_report(&mut raw)?;
            if response.is_empty() {
                return Err(BusError::Timeout);
            }
            let chunk = protocol::decode_read_response(response).ok_or(BusError::Link)?;
            if chunk.is_empty() {
                return Err(BusError::Bus);
            }
            let take = chunk.len().min(buf.len() - collected);
            buf[collected..collected + take].copy_from_slice(&chunk[..take]);
            collected += take;
        }
        Ok(())
    }
}

impl ErrorType for Cp2112Bus {
    type Error = BusError;
}

impl I2c for Cp2112Bus {
    fn transaction(
        &mut self,
        address: u8,
        operations: &mut [Operation<'_>],
    ) -> Result<(), BusError> {
        let mut request = [0u8; 64];
        match operations {
            [Operation::Write(data)] => {
                let len = protocol::encode_write(&mut request, address, data)
                    .ok_or(BusError::Unsupported)?;
                self.write_report(&request[..len])?;
                self.poll_until_complete()
            }
            [Operation::Read(buf)] => {
                let len = protocol::encode_read_request(&mut request, address, buf.len())
                    .ok_or(BusError::Unsupported)?;
                self.write_report(&request[..len])?;
                self.poll_until_complete()?;
                self.collect_read(buf)
            }
            [Operation::Write(data), Operation::Read(buf)] => {
                if !self.repeated_start {
                    return Err(BusError::Unsupported);
                }
                let len =
                    protocol::encode_write_read_request(&mut request, address, data, buf.len())
                        .ok_or(BusError::Unsupported)?;
                self.write_report(&request[..len])?;
                self.poll_until_complete()?;
                self.collect_read(buf)
            }
            _ => Err(BusError::Unsupported),
        }
    }
}

impl I2cTransport for Cp2112Bus {
    fn capabilities(&self) -> TransportCaps {
        TransportCaps {
            max_write: protocol::MAX_WRITE,
            max_write_before_read: protocol::MAX_WRITE_BEFORE_READ,
            max_read: protocol::MAX_READ,
            repeated_start: self.repeated_start,
        }
    }

    fn transaction(
        &mut self,
        address: u8,
        operations: &mut [Operation<'_>],
    ) -> Result<(), BusError> {
        I2c::transaction(self, address, operations)
    }
}
