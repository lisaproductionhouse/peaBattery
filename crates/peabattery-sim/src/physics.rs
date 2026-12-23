//! Thành phần vật lý dùng chung cho các bộ mô phỏng.

use std::time::{Duration, Instant};

/// Cách tính thời gian ảo của mô phỏng.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TimeMode {
    /// Thời gian thật × `speed` (60 = một giây thật ứng với một phút của pin).
    Realtime { speed: f32 },
    /// Mỗi lần đọc tiến đúng khoảng này — dùng cho test tất định.
    Fixed(Duration),
}

const MAX_REAL_STEP: Duration = Duration::from_secs(5);

pub(crate) struct SimClock {
    mode: TimeMode,
    last: Option<Instant>,
}

impl SimClock {
    pub(crate) fn new(mode: TimeMode) -> Self {
        Self { mode, last: None }
    }

    /// Thời gian ảo trôi qua kể từ lần gọi trước.
    pub(crate) fn next_step(&mut self) -> Duration {
        match self.mode {
            TimeMode::Fixed(step) => step,
            TimeMode::Realtime { speed } => {
                let now = Instant::now();
                let real = self
                    .last
                    .replace(now)
                    .map_or(Duration::ZERO, |previous| now.duration_since(previous));
                let speed = if speed.is_finite() {
                    speed.clamp(0.0, 10_000.0)
                } else {
                    0.0
                };
                Duration::from_secs_f32(real.min(MAX_REAL_STEP).as_secs_f32() * speed)
            }
        }
    }
}

/// xorshift64*: đủ cho nhiễu mô phỏng, không cần thêm phụ thuộc `rand`.
pub(crate) struct Rng(u64);

impl Rng {
    pub(crate) fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Giá trị ngẫu nhiên trong `[-amplitude, amplitude]`.
    pub(crate) fn symmetric(&mut self, amplitude: f32) -> f32 {
        let unit = (self.next_u64() >> 40) as f32 / (1_u64 << 24) as f32;
        (unit * 2.0 - 1.0) * amplitude
    }
}

/// SOC → điện áp hở mạch một cell Li-ion (mV), nội suy tuyến tính.
const OCV_TABLE: [(f32, f32); 10] = [
    (0.00, 3000.0),
    (0.05, 3300.0),
    (0.10, 3450.0),
    (0.20, 3600.0),
    (0.30, 3680.0),
    (0.50, 3780.0),
    (0.70, 3900.0),
    (0.85, 4040.0),
    (0.95, 4150.0),
    (1.00, 4200.0),
];

pub(crate) fn ocv_mv(soc: f32) -> f32 {
    let soc = soc.clamp(0.0, 1.0);
    for pair in OCV_TABLE.windows(2) {
        let ((s0, v0), (s1, v1)) = (pair[0], pair[1]);
        if soc <= s1 {
            return v0 + (soc - s0) / (s1 - s0) * (v1 - v0);
        }
    }
    OCV_TABLE[OCV_TABLE.len() - 1].1
}

/// Sạc CC–CV: dòng không đổi đến `cv_start`, sau đó giảm dần, dừng ở `full`.
pub(crate) fn cc_cv_current_ma(soc: f32, cc_ma: f32, cv_start: f32, full: f32, min_ma: f32) -> f32 {
    if soc >= full {
        0.0
    } else if soc < cv_start {
        cc_ma
    } else {
        (cc_ma * (1.0 - soc) / (1.0 - cv_start)).max(min_ma)
    }
}
