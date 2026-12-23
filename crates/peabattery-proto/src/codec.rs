//! Đóng khung: `COBS(kind, seq, body..., crc16_le) 0x00`.

/// Byte phân cách khung; COBS bảo đảm nó không xuất hiện bên trong khung.
pub const DELIMITER: u8 = 0;
/// Body tối đa của một khung.
pub const MAX_BODY: usize = 240;
/// Khung trước khi mã hoá: kind + seq + body + CRC.
pub const MAX_RAW: usize = MAX_BODY + 4;
/// Khung trên dây: phụ phí COBS (≤ 2 byte với kích thước này) + byte phân cách.
pub const MAX_FRAME: usize = MAX_RAW + 3;

/// CRC-16/CCITT-FALSE (đa thức 0x1021, khởi tạo 0xFFFF).
pub fn crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &byte in data {
        crc ^= u16::from(byte) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

/// Mã hoá COBS (không thêm byte phân cách). `None` nếu `output` không đủ.
pub fn cobs_encode(input: &[u8], output: &mut [u8]) -> Option<usize> {
    let mut code_index = 0;
    let mut write = 1;
    let mut code: u8 = 1;
    for &byte in input {
        if byte == 0 {
            *output.get_mut(code_index)? = code;
            code_index = write;
            write += 1;
            code = 1;
        } else {
            *output.get_mut(write)? = byte;
            write += 1;
            code += 1;
            if code == 0xFF {
                *output.get_mut(code_index)? = code;
                code_index = write;
                write += 1;
                code = 1;
            }
        }
    }
    *output.get_mut(code_index)? = code;
    Some(write)
}

/// Giải mã COBS (không gồm byte phân cách). `None` nếu dữ liệu sai dạng.
pub fn cobs_decode(input: &[u8], output: &mut [u8]) -> Option<usize> {
    let mut read = 0;
    let mut write = 0;
    while read < input.len() {
        let code = input[read];
        if code == 0 {
            return None;
        }
        read += 1;
        for _ in 1..code {
            let byte = *input.get(read)?;
            if byte == 0 {
                return None;
            }
            *output.get_mut(write)? = byte;
            write += 1;
            read += 1;
        }
        if code != 0xFF && read < input.len() {
            *output.get_mut(write)? = 0;
            write += 1;
        }
    }
    Some(write)
}

/// Ghi một khung hoàn chỉnh (gồm byte phân cách) vào `out`.
pub fn encode_frame(kind: u8, seq: u8, body: &[u8], out: &mut [u8]) -> Option<usize> {
    if body.len() > MAX_BODY {
        return None;
    }
    let mut raw = [0_u8; MAX_RAW];
    raw[0] = kind;
    raw[1] = seq;
    let end = 2 + body.len();
    raw[2..end].copy_from_slice(body);
    let crc = crc16(&raw[..end]).to_le_bytes();
    raw[end..end + 2].copy_from_slice(&crc);
    let written = cobs_encode(&raw[..end + 2], out)?;
    *out.get_mut(written)? = DELIMITER;
    Some(written + 1)
}

/// Một khung đã giải mã và kiểm CRC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame<'a> {
    pub kind: u8,
    pub seq: u8,
    pub body: &'a [u8],
}

/// Giải mã một khung đã bỏ byte phân cách. `None` = khung hỏng (bỏ qua).
pub fn decode_frame<'a>(frame: &[u8], scratch: &'a mut [u8; MAX_RAW]) -> Option<Frame<'a>> {
    let len = cobs_decode(frame, scratch)?;
    if len < 4 {
        return None;
    }
    let (data, crc) = scratch[..len].split_at(len - 2);
    if crc16(data) != u16::from_le_bytes([crc[0], crc[1]]) {
        return None;
    }
    Some(Frame {
        kind: data[0],
        seq: data[1],
        body: &data[2..],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    fn encode(input: &[u8]) -> Vec<u8> {
        let mut out = [0_u8; 600];
        let n = cobs_encode(input, &mut out).unwrap();
        out[..n].to_vec()
    }

    #[test]
    fn crc_matches_reference_vector() {
        assert_eq!(crc16(b"123456789"), 0x29B1);
    }

    #[test]
    fn cobs_reference_vectors() {
        assert_eq!(encode(&[0x00]), [0x01, 0x01]);
        assert_eq!(encode(&[0x00, 0x00]), [0x01, 0x01, 0x01]);
        assert_eq!(
            encode(&[0x11, 0x22, 0x00, 0x33]),
            [0x03, 0x11, 0x22, 0x02, 0x33]
        );
    }

    #[test]
    fn cobs_roundtrips_long_runs_and_never_emits_zero() {
        for len in [0, 1, 253, 254, 255, 500] {
            for zero_every in [0, 1, 7, 254] {
                let data: Vec<u8> = (0..len)
                    .map(|i| {
                        if zero_every != 0 && i % zero_every == 0 {
                            0
                        } else {
                            (i % 255) as u8 + 1
                        }
                    })
                    .collect();
                let encoded = encode(&data);
                assert!(!encoded.contains(&0), "len={len} zero_every={zero_every}");
                let mut out = [0_u8; 600];
                let n = cobs_decode(&encoded, &mut out).unwrap();
                assert_eq!(
                    &out[..n],
                    data.as_slice(),
                    "len={len} zero_every={zero_every}"
                );
            }
        }
    }

    #[test]
    fn frame_roundtrip_and_corruption_detection() {
        let body = [0, 1, 0, 255, 0];
        let mut wire = [0_u8; MAX_FRAME];
        let n = encode_frame(0x10, 7, &body, &mut wire).unwrap();
        assert_eq!(wire[n - 1], DELIMITER);
        assert!(!wire[..n - 1].contains(&0));

        let mut scratch = [0_u8; MAX_RAW];
        let frame = decode_frame(&wire[..n - 1], &mut scratch).unwrap();
        assert_eq!((frame.kind, frame.seq, frame.body), (0x10, 7, &body[..]));

        for index in 0..n - 1 {
            let mut bad = wire;
            bad[index] ^= 0x04;
            let mut scratch = [0_u8; MAX_RAW];
            let decoded = decode_frame(&bad[..n - 1], &mut scratch);
            assert!(
                decoded.is_none_or(|f| f.body != body || (f.kind, f.seq) != (0x10, 7)),
                "flip at {index} went unnoticed"
            );
        }
    }

    #[test]
    fn largest_body_fits_in_max_frame() {
        let body = [0xAA; MAX_BODY];
        let mut wire = [0_u8; MAX_FRAME];
        assert!(encode_frame(1, 1, &body, &mut wire).is_some());
        assert!(encode_frame(1, 1, &[0; MAX_BODY + 1], &mut wire).is_none());
    }
}
