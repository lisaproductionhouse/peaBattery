//! Phía thiết bị: một khung vào → tối đa một khung ra.

use embedded_hal::i2c::{Error as _, ErrorKind, I2c, Operation};

use crate::codec::{MAX_BODY, MAX_FRAME, MAX_RAW, decode_frame, encode_frame};
use crate::message::{
    BoardInfo, ERROR_UNKNOWN_KIND, MAX_DATA, MAX_OPS, OP_WRITE, Status, decode_transfer,
    encode_hello_ok, kind,
};

/// Máy chủ cầu nối; firmware chỉ cần gom byte đến khi gặp 0 rồi gọi
/// [`Server::handle_frame`].
#[derive(Debug, Clone, Copy)]
pub struct Server {
    board: BoardInfo<'static>,
}

impl Server {
    pub const fn new(board: BoardInfo<'static>) -> Self {
        Self { board }
    }

    /// `frame` không gồm byte phân cách. Trả độ dài phản hồi (gồm byte phân cách)
    /// trong `out`, hoặc `None` nếu khung hỏng (im lặng; host sẽ hết giờ).
    pub fn handle_frame<I: I2c>(
        &mut self,
        i2c: &mut I,
        frame: &[u8],
        out: &mut [u8; MAX_FRAME],
    ) -> Option<usize> {
        let mut scratch = [0; MAX_RAW];
        let request = decode_frame(frame, &mut scratch)?;
        let mut body = [0; MAX_BODY];
        let (reply, len) = match request.kind {
            kind::HELLO => (kind::HELLO_OK, encode_hello_ok(&self.board, &mut body)?),
            kind::TRANSFER => (
                kind::TRANSFER_RESULT,
                self.transfer(i2c, request.body, &mut body),
            ),
            _ => {
                body[0] = ERROR_UNKNOWN_KIND;
                (kind::ERROR, 1)
            }
        };
        encode_frame(reply, request.seq, &body[..len], out)
    }

    /// Chạy một giao dịch; trả độ dài body phản hồi (trạng thái + dữ liệu đọc).
    fn transfer<I: I2c>(&self, i2c: &mut I, body: &[u8], out: &mut [u8; MAX_BODY]) -> usize {
        let fail = |out: &mut [u8; MAX_BODY], status: Status| {
            out[0] = status as u8;
            1
        };
        let Some(request) = decode_transfer(body) else {
            return fail(out, Status::Invalid);
        };
        if request.written > usize::from(self.board.max_write)
            || request.read > usize::from(self.board.max_read)
        {
            return fail(out, Status::Invalid);
        }
        let mut received = [0_u8; MAX_DATA];
        {
            let mut operations: [Operation<'_>; MAX_OPS] =
                [const { Operation::Write(&[]) }; MAX_OPS];
            let mut to_write = request.data;
            let mut free: &mut [u8] = &mut received;
            let mut count = 0;
            for (op_kind, len) in request.operations() {
                // `decode_transfer` đã bảo đảm tổng độ dài khớp.
                operations[count] = if op_kind == OP_WRITE {
                    let (chunk, rest) = to_write.split_at(len);
                    to_write = rest;
                    Operation::Write(chunk)
                } else {
                    let (chunk, rest) = core::mem::take(&mut free).split_at_mut(len);
                    free = rest;
                    Operation::Read(chunk)
                };
                count += 1;
            }
            if let Err(error) = i2c.transaction(request.address, &mut operations[..count]) {
                let status = match error.kind() {
                    ErrorKind::NoAcknowledge(_) => Status::Nack,
                    ErrorKind::Bus => Status::BusError,
                    ErrorKind::ArbitrationLoss => Status::ArbitrationLoss,
                    _ => Status::Other,
                };
                return fail(out, status);
            }
        }
        out[0] = Status::Ok as u8;
        out[1..=request.read].copy_from_slice(&received[..request.read]);
        1 + request.read
    }
}

#[cfg(test)]
mod tests {
    use embedded_hal::i2c::{ErrorType, NoAcknowledgeSource};

    use super::*;
    use crate::message::{decode_hello_ok, encode_transfer};

    #[derive(Debug)]
    struct Nack;

    impl embedded_hal::i2c::Error for Nack {
        fn kind(&self) -> ErrorKind {
            ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address)
        }
    }

    /// Chỉ địa chỉ 0x6B trả lời; mọi byte đọc là số thứ tự.
    struct Fake;

    impl ErrorType for Fake {
        type Error = Nack;
    }

    impl I2c for Fake {
        fn transaction(&mut self, address: u8, ops: &mut [Operation<'_>]) -> Result<(), Nack> {
            if address != 0x6B {
                return Err(Nack);
            }
            for op in ops {
                if let Operation::Read(buffer) = op {
                    for (i, byte) in buffer.iter_mut().enumerate() {
                        *byte = i as u8 + 1;
                    }
                }
            }
            Ok(())
        }
    }

    const BOARD: BoardInfo<'static> = BoardInfo {
        name: "test",
        firmware: [0, 1, 0],
        max_write: 8,
        max_read: 8,
        repeated_start: true,
    };

    fn exchange(request_kind: u8, seq: u8, body: &[u8]) -> (u8, u8, std::vec::Vec<u8>) {
        let mut wire = [0; MAX_FRAME];
        let n = encode_frame(request_kind, seq, body, &mut wire).unwrap();
        let mut reply = [0; MAX_FRAME];
        let m = Server::new(BOARD)
            .handle_frame(&mut Fake, &wire[..n - 1], &mut reply)
            .unwrap();
        let mut scratch = [0; MAX_RAW];
        let frame = decode_frame(&reply[..m - 1], &mut scratch).unwrap();
        (frame.kind, frame.seq, frame.body.to_vec())
    }

    fn transfer(address: u8, write: &[u8], read: usize) -> std::vec::Vec<u8> {
        let mut buffer = std::vec![0; read];
        let operations = [Operation::Write(write), Operation::Read(&mut buffer)];
        let mut body = [0; MAX_BODY];
        let n = encode_transfer(address, &operations, &mut body).unwrap();
        exchange(kind::TRANSFER, 9, &body[..n]).2
    }

    #[test]
    fn hello_reports_board_and_echoes_sequence() {
        let (reply, seq, body) = exchange(kind::HELLO, 42, &[1]);
        assert_eq!((reply, seq), (kind::HELLO_OK, 42));
        assert_eq!(decode_hello_ok(&body).unwrap().name(), "test");
    }

    #[test]
    fn transfer_returns_data_and_maps_errors() {
        assert_eq!(transfer(0x6B, &[0x2E], 2), [Status::Ok as u8, 1, 2]);
        assert_eq!(transfer(0x10, &[0x2E], 2), [Status::Nack as u8]);
        assert_eq!(
            transfer(0x6B, &[0; 9], 1),
            [Status::Invalid as u8],
            "over board limit"
        );
    }

    #[test]
    fn unknown_kind_and_garbage() {
        assert_eq!(exchange(0x55, 1, &[]).0, kind::ERROR);
        let mut reply = [0; MAX_FRAME];
        assert!(
            Server::new(BOARD)
                .handle_frame(&mut Fake, &[3, 1, 2], &mut reply)
                .is_none()
        );
    }
}
