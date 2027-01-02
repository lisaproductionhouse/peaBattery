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
    /// Mở rộng (không bắt buộc) — xem `docs/BRIDGE_PROTOCOL.md`. Board không hỗ
    /// trợ trả `ERROR` cho cả hai, không coi là lỗi kết nối.
    pub const INFO: u8 = 0x20;
    pub const INFO_OK: u8 = 0xA0;
    pub const MODE: u8 = 0x21;
    pub const MODE_RESULT: u8 = 0xA1;
}

/// Giá trị `mode` của `MODE`/`MODE_RESULT` (ESP32-C3, firmware ≥ 0.3.0).
pub mod mode {
    /// Chỉ USB, không bật radio Wi-Fi.
    pub const USB_ONLY: u8 = 0;
    /// USB và Wi-Fi/TCP cùng lúc.
    pub const WIFI: u8 = 1;
}

/// Bit 0 của `flags` trong `MODE_RESULT`: đã cấu hình Wi-Fi (chưa thì không
/// chọn được [`mode::WIFI`]).
const FLAG_WIFI_CONFIGURED: u8 = 1;

/// `result` của `MODE_RESULT`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ModeResult {
    /// Không đổi: đây là câu trả lời cho một câu hỏi, hoặc đã đúng `mode` rồi.
    Unchanged = 0,
    /// Đã lưu; mạch sẽ khởi động lại. `mode` trong `ModeStatus` là mode **sắp**
    /// chuyển sang, không phải mode đang chạy.
    Saved = 1,
    /// Yêu cầu sai (giá trị `mode` lạ, hoặc body dài hơn 1 byte).
    Invalid = 2,
    /// Đổi chế độ chỉ nhận qua USB; yêu cầu này tới qua Wi-Fi/TCP.
    UsbOnly = 3,
    /// Chưa cấu hình Wi-Fi nên không chọn được [`mode::WIFI`].
    WifiNotConfigured = 4,
    /// Mạch không ghi được flash.
    FlashWriteFailed = 5,
}

impl ModeResult {
    pub fn from_u8(value: u8) -> Option<Self> {
        [
            Self::Unchanged,
            Self::Saved,
            Self::Invalid,
            Self::UsbOnly,
            Self::WifiNotConfigured,
            Self::FlashWriteFailed,
        ]
        .into_iter()
        .find(|result| *result as u8 == value)
    }
}

/// `MODE_RESULT` đã giải mã.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModeStatus {
    pub result: ModeResult,
    /// Mode đang chạy — trừ khi `result == Saved`, khi đó là mode **sắp** chạy.
    pub mode: u8,
    pub wifi_configured: bool,
}

/// Giải mã body của `MODE_RESULT` (luôn đúng 3 byte: `result, mode, flags`).
pub fn decode_mode_result(body: &[u8]) -> Option<ModeStatus> {
    let &[result, mode, flags] = body else {
        return None;
    };
    Some(ModeStatus {
        result: ModeResult::from_u8(result)?,
        mode,
        wifi_configured: flags & FLAG_WIFI_CONFIGURED != 0,
    })
}

/// Mã hoá body của `MODE_RESULT`.
pub fn encode_mode_result(status: ModeStatus, out: &mut [u8; 3]) {
    out[0] = status.result as u8;
    out[1] = status.mode;
    out[2] = u8::from(status.wifi_configured) & FLAG_WIFI_CONFIGURED;
}

/// Phân tích body của `INFO_OK`: văn bản UTF-8, mỗi dòng một mục
/// `khoá=giá trị`. Body không phải UTF-8 hợp lệ, hoặc một dòng không có `=`,
/// cho ra không mục nào / bị bỏ qua dòng đó — không phải lỗi cứng, vì đây chỉ
/// là thông tin hiển thị thêm.
pub fn parse_info(body: &[u8]) -> impl Iterator<Item = (&str, &str)> {
    core::str::from_utf8(body)
        .unwrap_or("")
        .lines()
        .filter_map(|line| line.split_once('='))
}

/// Mã hoá các mục `(khoá, giá trị)` thành `khoá=giá trị\n` nối tiếp nhau vào
/// `out`. `None` nếu `out` không đủ chỗ.
pub fn encode_info<'a>(
    entries: impl IntoIterator<Item = (&'a str, &'a str)>,
    out: &mut [u8],
) -> Option<usize> {
    let mut at = 0;
    for (key, value) in entries {
        for part in [key, "=", value, "\n"] {
            let bytes = part.as_bytes();
            out.get_mut(at..at + bytes.len())?.copy_from_slice(bytes);
            at += bytes.len();
        }
    }
    Some(at)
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

    #[test]
    fn mode_result_roundtrip() {
        let status = ModeStatus {
            result: ModeResult::Saved,
            mode: mode::WIFI,
            wifi_configured: true,
        };
        let mut body = [0; 3];
        encode_mode_result(status, &mut body);
        assert_eq!(body, [ModeResult::Saved as u8, mode::WIFI, 1]);
        assert_eq!(decode_mode_result(&body), Some(status));
    }

    #[test]
    fn mode_result_rejects_unknown_result_or_wrong_length() {
        assert_eq!(decode_mode_result(&[9, 0, 0]), None, "unknown result byte");
        assert_eq!(decode_mode_result(&[0, 0]), None, "too short");
        assert_eq!(decode_mode_result(&[0, 0, 0, 0]), None, "too long");
    }

    #[test]
    fn mode_result_flags_keep_only_bit_0() {
        // Bit khác bit 0 của `flags` phải bị bỏ qua (đặc tả: "bit khác bỏ qua"),
        // không làm sai `wifi_configured`.
        let status =
            decode_mode_result(&[ModeResult::Unchanged as u8, mode::USB_ONLY, 0b1111_1111]);
        assert_eq!(
            status,
            Some(ModeStatus {
                result: ModeResult::Unchanged,
                mode: mode::USB_ONLY,
                wifi_configured: true
            })
        );
    }

    #[test]
    fn info_roundtrips_key_value_lines() {
        let entries = [("fw", "0.3.0"), ("mode", "wifi"), ("ssid", "home-ap")];
        let mut body = [0; 64];
        let n = encode_info(entries, &mut body).unwrap();
        assert_eq!(&body[..n], b"fw=0.3.0\nmode=wifi\nssid=home-ap\n");
        assert!(parse_info(&body[..n]).eq(entries));
    }

    #[test]
    fn info_parsing_is_lenient() {
        // Không có `=`: bỏ dòng đó, không phải lỗi cứng cho cả thông điệp.
        assert!(
            parse_info(b"fw=0.3.0\ngarbage\nmode=usb_only\n")
                .eq([("fw", "0.3.0"), ("mode", "usb_only")])
        );
        assert!(parse_info(&[0xFF, 0xFE]).eq(core::iter::empty())); // không phải UTF-8 hợp lệ
        assert!(parse_info(b"").eq(core::iter::empty()));
    }

    #[test]
    fn info_encode_reports_none_when_buffer_too_small() {
        let mut body = [0; 4];
        assert!(encode_info([("fw", "0.3.0")], &mut body).is_none());
    }
}
