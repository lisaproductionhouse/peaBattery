//! "Firmware" chạy trên PC: mô phỏng board để test toàn bộ đường truyền.

use std::io;
use std::time::{Duration, Instant};

use embedded_hal::i2c::I2c;
use peabattery_proto::codec::MAX_FRAME;
use peabattery_proto::server::Server;

use crate::link::{FrameReader, Link};

const IDLE_WAIT: Duration = Duration::from_millis(100);

/// Phục vụ yêu cầu trên `link` cho đến khi đầu kia đóng.
pub fn serve(mut link: impl Link, i2c: &mut impl I2c, mut server: Server) -> io::Result<()> {
    let mut reader = FrameReader::default();
    let mut reply = [0; MAX_FRAME];
    loop {
        match reader.next_frame(&mut link, Instant::now() + IDLE_WAIT) {
            Ok(frame) => {
                if let Some(len) = server.handle_frame(i2c, &frame, &mut reply) {
                    link.write_all(&reply[..len])?;
                    link.flush()?;
                }
            }
            Err(error) if error.kind() == io::ErrorKind::TimedOut => {}
            Err(error) if error.kind() == io::ErrorKind::BrokenPipe => return Ok(()),
            Err(error) => return Err(error),
        }
    }
}
