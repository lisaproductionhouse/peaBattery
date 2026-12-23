use std::time::Duration;

use embedded_hal_async::delay::DelayNs;

/// Chờ bằng cách ngủ luồng — đúng ở đây vì mỗi chip chạy trong luồng session
/// riêng và được gọi qua `block_on`.
#[derive(Debug, Clone, Copy, Default)]
pub struct BlockingDelay;

impl DelayNs for BlockingDelay {
    async fn delay_ns(&mut self, ns: u32) {
        std::thread::sleep(Duration::from_nanos(u64::from(ns)));
    }
}
