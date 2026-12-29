//! Mã hoá/giải mã report HID của CP2112 — hàm thuần, không đụng tới thiết bị,
//! nên test được không cần phần cứng thật.
//!
//! Nguồn: driver nhân Linux `hid-cp2112.c` (đối chiếu cả bản cũ và bản mới nhất
//! tính đến cuối 2026) và tài liệu gốc *AN495: CP2112 Interface Specification*
//! (silabs.com) — hai nguồn độc lập cho cùng một bố cục byte, dùng để tự kiểm
//! tra chéo khi viết file này.
//!
//! CP2112 là thiết bị HID *có đánh số report*: byte đầu tiên của mọi report
//! (báo cáo) luôn là chính "report ID" đó (trùng với mã lệnh), theo đúng quy
//! ước mà mọi thư viện HID đa nền tảng (bao gồm `hidapi`) đều dùng.

/// Report OUTPUT: ghi dữ liệu vào SMBus. Tối đa 61 byte dữ liệu (kích thước
/// báo cáo HID 64 byte trừ 3 byte đầu).
pub const REPORT_DATA_WRITE: u8 = 0x14;
/// Report OUTPUT: yêu cầu đọc (không kèm ghi trước).
pub const REPORT_DATA_READ_REQUEST: u8 = 0x10;
/// Report OUTPUT: ghi rồi đọc trong cùng một giao dịch (repeated start).
pub const REPORT_DATA_WRITE_READ_REQUEST: u8 = 0x11;
/// Report OUTPUT: xin CP2112 gửi nốt dữ liệu đã đọc được (đọc thật sự theo
/// khối tối đa [`MAX_READ_CHUNK`] byte/lần).
pub const REPORT_DATA_READ_FORCE_SEND: u8 = 0x12;
/// Report INPUT: phản hồi của [`REPORT_DATA_READ_FORCE_SEND`].
pub const REPORT_DATA_READ_RESPONSE: u8 = 0x13;
/// Report OUTPUT: hỏi trạng thái giao dịch đang chạy.
pub const REPORT_TRANSFER_STATUS_REQUEST: u8 = 0x15;
/// Report INPUT: phản hồi của [`REPORT_TRANSFER_STATUS_REQUEST`].
pub const REPORT_TRANSFER_STATUS_RESPONSE: u8 = 0x16;
/// Report OUTPUT: huỷ giao dịch đang chờ (dùng khi hết giờ).
pub const REPORT_CANCEL_TRANSFER: u8 = 0x17;
/// Report FEATURE: đọc phiên bản phần cứng/firmware.
pub const REPORT_VERSION: u8 = 0x05;
/// Report FEATURE: đọc/ghi cấu hình SMBus (tốc độ, timeout, số lần thử lại...).
pub const REPORT_SMBUS_CONFIG: u8 = 0x06;

/// Ghi tối đa (byte dữ liệu, không tính 3 byte đầu của report).
pub const MAX_WRITE: usize = 61;
/// Phần ghi tối đa khi đi kèm một lần đọc (giới hạn của "Target Address", AN495 §6.2).
pub const MAX_WRITE_BEFORE_READ: usize = 16;
/// Đọc tối đa một giao dịch.
pub const MAX_READ: usize = 512;
/// Dữ liệu tối đa trả về trong một report `DATA_READ_RESPONSE` (64 byte report
/// trừ 3 byte đầu: report id, status, length) — đọc hơn số này cần nhiều lần
/// `DATA_READ_FORCE_SEND`.
pub const MAX_READ_CHUNK: usize = 61;
/// Kích thước report feature `SMBUS_CONFIG` (gồm byte report id).
pub const SMBUS_CONFIG_LEN: usize = 14;

/// Kết quả hỏi trạng thái giao dịch (`STATUS0_*` trong driver gốc).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferOutcome {
    /// Giao dịch còn đang chạy trên bus — hỏi lại sau.
    Busy,
    /// Xong; không có nghĩa là có dữ liệu đọc hay chưa (xem
    /// [`REPORT_DATA_READ_FORCE_SEND`] cho phần đọc).
    Complete,
    /// Lỗi; giá trị kèm theo là `STATUS1_*` thô để phân loại thêm.
    Error(u8),
}

/// `STATUS1_TIMEOUT_NACK` và `STATUS1_TIMEOUT_BUS`: theo cả driver Linux lẫn
/// FreeBSD, CP2112 gộp chung "không thiết bị nào ACK" và "bus bị giữ thấp" vào
/// cùng một mã — phần cứng không phân biệt được hai trường hợp này.
pub const STATUS1_TIMEOUT: [u8; 2] = [0x00, 0x01];
pub const STATUS1_ARBITRATION_LOST: u8 = 0x02;

/// [0x14, địa_chỉ<<1, độ_dài, dữ_liệu...]. `None` nếu `data` vượt [`MAX_WRITE`]
/// hoặc `out` không đủ chỗ.
pub fn encode_write(out: &mut [u8], address: u8, data: &[u8]) -> Option<usize> {
    if data.len() > MAX_WRITE {
        return None;
    }
    let total = 3 + data.len();
    let slot = out.get_mut(..total)?;
    slot[0] = REPORT_DATA_WRITE;
    slot[1] = address << 1;
    slot[2] = data.len() as u8;
    slot[3..].copy_from_slice(data);
    Some(total)
}

/// [0x10, địa_chỉ<<1, độ_dài(2 byte big-endian)]. `length` phải trong 1..=512.
pub fn encode_read_request(out: &mut [u8], address: u8, length: usize) -> Option<usize> {
    if !(1..=MAX_READ).contains(&length) {
        return None;
    }
    let slot = out.get_mut(..4)?;
    slot[0] = REPORT_DATA_READ_REQUEST;
    slot[1] = address << 1;
    slot[2..4].copy_from_slice(&(length as u16).to_be_bytes());
    Some(4)
}

/// [0x11, địa_chỉ<<1, độ_dài_đọc(2 byte BE), độ_dài_ghi, dữ_liệu_ghi...].
/// `write_data` tối đa [`MAX_WRITE_BEFORE_READ`] byte; `read_length` 1..=512.
pub fn encode_write_read_request(
    out: &mut [u8],
    address: u8,
    write_data: &[u8],
    read_length: usize,
) -> Option<usize> {
    if write_data.len() > MAX_WRITE_BEFORE_READ || !(1..=MAX_READ).contains(&read_length) {
        return None;
    }
    let total = 5 + write_data.len();
    let slot = out.get_mut(..total)?;
    slot[0] = REPORT_DATA_WRITE_READ_REQUEST;
    slot[1] = address << 1;
    slot[2..4].copy_from_slice(&(read_length as u16).to_be_bytes());
    slot[4] = write_data.len() as u8;
    slot[5..].copy_from_slice(write_data);
    Some(total)
}

pub fn encode_status_request(out: &mut [u8; 2]) {
    *out = [REPORT_TRANSFER_STATUS_REQUEST, 0x01];
}

pub fn encode_cancel(out: &mut [u8; 2]) {
    *out = [REPORT_CANCEL_TRANSFER, 0x01];
}

/// [0x12, độ_dài_xin(2 byte BE)]; độ dài tự kẹp về [`MAX_READ_CHUNK`].
pub fn encode_force_send(out: &mut [u8; 3], remaining: usize) {
    let length = remaining.min(MAX_READ_CHUNK) as u16;
    out[0] = REPORT_DATA_READ_FORCE_SEND;
    out[1..3].copy_from_slice(&length.to_be_bytes());
}

/// Giải mã report INPUT `TRANSFER_STATUS_RESPONSE`. `None` nếu không phải
/// report này, hoặc `status0` là IDLE/giá trị lạ (không coi là kết quả để chờ
/// tiếp — khớp hành vi driver gốc: chỉ BUSY mới được thử lại).
pub fn decode_status_response(resp: &[u8]) -> Option<TransferOutcome> {
    let [REPORT_TRANSFER_STATUS_RESPONSE, status0, status1, ..] = *resp else {
        return None;
    };
    match status0 {
        0x01 => Some(TransferOutcome::Busy),
        0x02 => Some(TransferOutcome::Complete),
        0x03 => Some(TransferOutcome::Error(status1)),
        _ => None,
    }
}

/// Giải mã report INPUT `DATA_READ_RESPONSE`, trả lát dữ liệu thật trong
/// `resp` (đã kẹp theo độ dài report báo cáo lẫn độ dài thật của `resp`).
pub fn decode_read_response(resp: &[u8]) -> Option<&[u8]> {
    let [REPORT_DATA_READ_RESPONSE, _status, length, ..] = *resp else {
        return None;
    };
    let length = usize::from(length).min(resp.len().saturating_sub(3));
    resp.get(3..3 + length)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_request_matches_an495_layout() {
        let mut out = [0xAA; 64];
        let n = encode_write(&mut out, 0x0B, &[0x09, 0x01]).unwrap();
        assert_eq!(n, 5);
        assert_eq!(&out[..5], [0x14, 0x0B << 1, 2, 0x09, 0x01]);
    }

    #[test]
    fn write_rejects_over_61_bytes() {
        let mut out = [0; 64];
        assert_eq!(encode_write(&mut out, 0x0B, &[0; 62]), None);
        assert!(encode_write(&mut out, 0x0B, &[0; 61]).is_some());
    }

    #[test]
    fn read_request_uses_big_endian_length() {
        let mut out = [0; 4];
        let n = encode_read_request(&mut out, 0x0B, 0x0102).unwrap();
        assert_eq!(n, 4);
        assert_eq!(out, [0x10, 0x0B << 1, 0x01, 0x02]);
        assert_eq!(encode_read_request(&mut out, 0x0B, 0), None);
        assert_eq!(encode_read_request(&mut out, 0x0B, 513), None);
    }

    #[test]
    fn write_read_request_matches_an495_layout() {
        let mut out = [0xAA; 64];
        let n = encode_write_read_request(&mut out, 0x0B, &[0x09], 2).unwrap();
        assert_eq!(n, 6);
        assert_eq!(&out[..6], [0x11, 0x0B << 1, 0x00, 0x02, 0x01, 0x09]);
        assert_eq!(encode_write_read_request(&mut out, 0x0B, &[0; 17], 1), None);
    }

    #[test]
    fn force_send_clamps_to_max_chunk() {
        let mut out = [0; 3];
        encode_force_send(&mut out, 512);
        assert_eq!(out, [0x12, 0x00, 61]);
        encode_force_send(&mut out, 5);
        assert_eq!(out, [0x12, 0x00, 5]);
    }

    #[test]
    fn status_response_decodes_each_status0() {
        assert_eq!(
            decode_status_response(&[0x16, 0x01, 0x00]),
            Some(TransferOutcome::Busy)
        );
        assert_eq!(
            decode_status_response(&[0x16, 0x02, 0x00]),
            Some(TransferOutcome::Complete)
        );
        assert_eq!(
            decode_status_response(&[0x16, 0x03, 0x00]),
            Some(TransferOutcome::Error(0x00))
        );
        assert_eq!(
            decode_status_response(&[0x16, 0x00, 0x00]),
            None,
            "IDLE must not be treated as a wait-again result"
        );
        assert_eq!(
            decode_status_response(&[0x13, 0x02, 0x00]),
            None,
            "wrong report id"
        );
        assert_eq!(decode_status_response(&[]), None);
    }

    #[test]
    fn read_response_slices_out_only_the_real_bytes() {
        let mut resp = [0u8; 64];
        resp[0] = REPORT_DATA_READ_RESPONSE;
        resp[1] = 0x00;
        resp[2] = 3;
        resp[3..6].copy_from_slice(&[0x11, 0x22, 0x33]);
        assert_eq!(decode_read_response(&resp), Some(&[0x11, 0x22, 0x33][..]));
        assert_eq!(
            decode_read_response(&resp[..5]),
            Some(&[0x11, 0x22][..]),
            "truncated buffer clamps too"
        );
        assert_eq!(decode_read_response(&[0x10, 0, 0]), None, "wrong report id");
    }
}
