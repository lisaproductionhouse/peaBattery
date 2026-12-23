//! Loại thông điệp và cách mã hoá body.

use embedded_hal::i2c::Operation;

pub const PROTOCOL_VERSION: u8 = 1;
/// Số thao tác tối đa trong một giao dịch I²C (driver thường chỉ cần 2).
pub const MAX_OPS: usize = 4;
/// Số byte ghi (hoặc đọc) tối đa của một giao dịch.
pub const MAX_DATA: usize = 200;
/// Độ dài tên board tối đa.
pub const MAX_BOARD_NAME: usize = 16;

/// Loại thông điệp (byte đầu của khung). Phản hồi = yêu cầu | 0x80.
pub mod kind {
    pub const HELLO: u8 = 0x01;
    pub const TRANSFER: u8 = 0x10;
    pub const HELLO_OK: u8 = 0x81;
    pub const TRANSFER_RESULT: u8 = 0x90;
    pub const ERROR: u8 = 0xFF;
}

/// Mã lỗi trong thông điệp `ERROR`.
pub const ERROR_UNKNOWN_KIND: u8 = 1;

pub const OP_WRITE: u8 = 0;
pub const OP_READ: u8 = 1;
const FLAG_REPEATED_START: u8 = 1;

/// Trạng thái giao dịch I²C trong `TRANSFER_RESULT`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Status {
    Ok = 0,
    Nack = 1,
    BusError = 2,
    ArbitrationLoss = 3,
    Invalid = 4,
    Other = 5,
}

impl Status {
    pub fn from_u8(value: u8) -> Option<Self> {
        [
            Self::Ok,
            Self::Nack,
            Self::BusError,
            Self::ArbitrationLoss,
            Self::Invalid,
            Self::Other,
        ]
        .into_iter()
        .find(|status| *status as u8 == value)
    }
}

/// Board tự mô tả khi bắt tay; host tuân theo các giới hạn này.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoardInfo<'a> {
    /// Tên ngắn (≤ [`MAX_BOARD_NAME`] byte ASCII), ví dụ `"ESP32-C3"`.
    pub name: &'a str,
    pub firmware: [u8; 3],
    pub max_write: u16,
    pub max_read: u16,
    pub repeated_start: bool,
}

/// `HELLO_OK` phía host đã giải mã.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HelloOk {
    pub protocol: u8,
    pub firmware: [u8; 3],
    pub repeated_start: bool,
    pub max_write: u16,
    pub max_read: u16,
    name: [u8; MAX_BOARD_NAME],
    name_len: usize,
}

impl HelloOk {
    pub fn name(&self) -> &str {
        core::str::from_utf8(&self.name[..self.name_len]).unwrap_or("?")
    }
}

// body: proto, fw[3], flags, max_write u16le, max_read u16le, name_len, name
pub fn encode_hello_ok(info: &BoardInfo<'_>, out: &mut [u8]) -> Option<usize> {
    let name = info.name.as_bytes();
    let name = &name[..name.len().min(MAX_BOARD_NAME)];
    let len = 10 + name.len();
    let out = out.get_mut(..len)?;
    out[0] = PROTOCOL_VERSION;
    out[1..4].copy_from_slice(&info.firmware);
    out[4] = if info.repeated_start {
        FLAG_REPEATED_START
    } else {
        0
    };
    out[5..7].copy_from_slice(&info.max_write.to_le_bytes());
    out[7..9].copy_from_slice(&info.max_read.to_le_bytes());
    out[9] = name.len() as u8;
    out[10..].copy_from_slice(name);
    Some(len)
}

pub fn decode_hello_ok(body: &[u8]) -> Option<HelloOk> {
    let header: &[u8; 10] = body.first_chunk()?;
    let name_len = usize::from(header[9]);
    let name_bytes = body.get(10..10 + name_len)?;
    let mut name = [0; MAX_BOARD_NAME];
    name.get_mut(..name_len)?.copy_from_slice(name_bytes);
    Some(HelloOk {
        protocol: header[0],
        firmware: [header[1], header[2], header[3]],
        repeated_start: header[4] & FLAG_REPEATED_START != 0,
        max_write: u16::from_le_bytes([header[5], header[6]]),
        max_read: u16::from_le_bytes([header[7], header[8]]),
        name,
        name_len,
    })
}

// body: address, op_count, (kind, len) * op_count, write data...
/// `None` nếu quá nhiều thao tác hoặc quá nhiều byte.
pub fn encode_transfer(address: u8, operations: &[Operation<'_>], out: &mut [u8]) -> Option<usize> {
    if operations.is_empty() || operations.len() > MAX_OPS {
        return None;
    }
    let mut at = 2 + 2 * operations.len();
    let (mut written, mut read) = (0, 0);
    for (index, operation) in operations.iter().enumerate() {
        let (op_kind, len) = match operation {
            Operation::Write(data) => {
                out.get_mut(at..at + data.len())?.copy_from_slice(data);
                at += data.len();
                written += data.len();
                (OP_WRITE, data.len())
            }
            Operation::Read(buffer) => {
                read += buffer.len();
                (OP_READ, buffer.len())
            }
        };
        let header = out.get_mut(2 + 2 * index..4 + 2 * index)?;
        header.copy_from_slice(&[op_kind, u8::try_from(len).ok()?]);
    }
    if written > MAX_DATA || read > MAX_DATA {
        return None;
    }
    *out.get_mut(0)? = address;
    *out.get_mut(1)? = operations.len() as u8;
    Some(at)
}

/// Yêu cầu giao dịch đã kiểm tra cấu trúc.
#[derive(Debug, Clone, Copy)]
pub struct TransferRequest<'a> {
    pub address: u8,
    headers: &'a [u8],
    pub data: &'a [u8],
    pub written: usize,
    pub read: usize,
}

impl TransferRequest<'_> {
    /// Các thao tác theo thứ tự: `(OP_WRITE | OP_READ, độ dài)`.
    pub fn operations(&self) -> impl Iterator<Item = (u8, usize)> + '_ {
        let (headers, _) = self.headers.as_chunks::<2>();
        headers
            .iter()
            .map(|&[op_kind, len]| (op_kind, usize::from(len)))
    }
}

pub fn decode_transfer(body: &[u8]) -> Option<TransferRequest<'_>> {
    let (&[address, count], rest) = body.split_first_chunk::<2>()?;
    let count = usize::from(count);
    if count == 0 || count > MAX_OPS {
        return None;
    }
    let headers = rest.get(..2 * count)?;
    let data = &rest[2 * count..];
    let (mut written, mut read) = (0, 0);
    for &[op_kind, len] in headers.as_chunks::<2>().0 {
        match op_kind {
            OP_WRITE => written += usize::from(len),
            OP_READ => read += usize::from(len),
            _ => return None,
        }
    }
    if written != data.len() || written > MAX_DATA || read > MAX_DATA {
        return None;
    }
    Some(TransferRequest {
        address,
        headers,
        data,
        written,
        read,
    })
}

/// Đọc `TRANSFER_RESULT`, chép dữ liệu vào các thao tác đọc. `None` = sai dạng.
pub fn decode_transfer_result(body: &[u8], operations: &mut [Operation<'_>]) -> Option<Status> {
    let (&status, mut data) = body.split_first()?;
    let status = Status::from_u8(status)?;
    if status != Status::Ok {
        return Some(status);
    }
    for operation in operations {
        if let Operation::Read(buffer) = operation {
            let (chunk, rest) = data.split_at_checked(buffer.len())?;
            buffer.copy_from_slice(chunk);
            data = rest;
        }
    }
    data.is_empty().then_some(status)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hello_ok_roundtrip() {
        let info = BoardInfo {
            name: "Arduino Uno",
            firmware: [1, 2, 3],
            max_write: 32,
            max_read: 32,
            repeated_start: true,
        };
        let mut body = [0; 64];
        let n = encode_hello_ok(&info, &mut body).unwrap();
        let hello = decode_hello_ok(&body[..n]).unwrap();
        assert_eq!(hello.name(), "Arduino Uno");
        assert_eq!(
            (hello.firmware, hello.max_write, hello.max_read),
            ([1, 2, 3], 32, 32)
        );
        assert!(hello.repeated_start);
        assert!(decode_hello_ok(&body[..n - 1]).is_none());
    }

    #[test]
    fn transfer_roundtrip_and_result() {
        let mut buffer = [0_u8; 2];
        let mut operations = [Operation::Write(&[0x30]), Operation::Read(&mut buffer)];
        let mut body = [0; 64];
        let n = encode_transfer(0x6B, &operations, &mut body).unwrap();
        let request = decode_transfer(&body[..n]).unwrap();
        assert_eq!(request.address, 0x6B);
        assert_eq!(request.data, [0x30]);
        assert!(request.operations().eq([(OP_WRITE, 1), (OP_READ, 2)]));

        let status = decode_transfer_result(&[0, 0x34, 0x12], &mut operations).unwrap();
        assert_eq!(status, Status::Ok);
        assert_eq!(buffer, [0x34, 0x12]);
    }

    #[test]
    fn rejects_malformed_transfers() {
        let mut body = [0; 240];
        let too_many = [
            Operation::Write(&[]),
            Operation::Write(&[]),
            Operation::Write(&[]),
            Operation::Write(&[]),
            Operation::Write(&[]),
        ];
        assert!(encode_transfer(1, &too_many, &mut body).is_none());
        assert!(encode_transfer(1, &[Operation::Write(&[0; MAX_DATA + 1])], &mut body).is_none());
        assert!(decode_transfer(&[0x6B, 1, OP_WRITE, 3, 1]).is_none()); // thiếu dữ liệu
        assert!(decode_transfer(&[0x6B, 1, 9, 0]).is_none()); // kind lạ
        let mut buffer = [0_u8; 2];
        let mut read = [Operation::Read(&mut buffer)];
        assert!(decode_transfer_result(&[0, 1], &mut read).is_none()); // thiếu byte đọc
    }
}
