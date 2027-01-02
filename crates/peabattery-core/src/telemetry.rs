//! Phong bì số đo, cùng mô tả chip.

use std::time::SystemTime;

use crate::control::SecurityState;
use crate::gauge::{GaugeReadings, PackInfo};

/// Mức nghiêm trọng của một cờ trạng thái; dùng để chọn màu/độ nổi bật trên UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    Info,
    Warning,
    Alarm,
    Fault,
}

/// Một cờ trạng thái đang bật do chip báo (ví dụ `DSG`, `COV`, `CFETF`).
///
/// `id` theo tên trong tài liệu TI; `description` là mô tả ngắn tiếng Anh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusFlag {
    pub id: &'static str,
    pub description: &'static str,
    pub severity: Severity,
}

/// Ghi chú về *chất lượng* của lần đọc này (khác với cờ lỗi của chip), ví dụ
/// "dung lượng đang theo đơn vị công suất". UI dịch theo `id`, `text` là tiếng
/// Anh dự phòng.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Notice {
    pub id: &'static str,
    pub text: &'static str,
}

/// Một số đo nhiệt độ kèm nhãn cảm biến (`"Pack"`, `"FET"`, ...), đơn vị 0,01 °C.
///
/// Dùng 0,01 °C (không phải 0,1 °C) để đổi từ 0,1 K của SBS sang °C không bao
/// giờ cần làm tròn: 0 °C = 273,15 K, hằng số đó ở thang 0,1 K là 2731,5 — một
/// số có `.5`, nên trừ nó ở thang 0,1 °C luôn ra kết quả có đuôi `.5` (không
/// bao giờ là số nguyên), và làm tròn ở đó luôn lệch cùng một chiều, không bao
/// giờ bù lại cho nhau. Ở thang 0,01 °C, hằng số là 27315 (số nguyên), nên
/// phép trừ luôn ra số nguyên — không có gì để làm tròn hay lệch cả. Phát hiện
/// khi so kết quả với một công cụ đọc BQ40Z50 khác trên cùng một pack thật.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TemperatureReading {
    pub label: &'static str,
    pub centi_celsius: i16,
}

impl TemperatureReading {
    pub fn celsius(self) -> f32 {
        f32::from(self.centi_celsius) / 100.0
    }
}

/// Chiều dòng điện (dương = vào pin/sạc, âm = ra khỏi pin/xả).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Charging,
    Discharging,
    Idle,
}

impl Direction {
    /// Dòng nhỏ hơn ngưỡng này (mA, theo giá trị tuyệt đối) coi là "nghỉ".
    pub const IDLE_BAND_MA: i32 = 25;

    pub fn of_current_ma(current_ma: i32) -> Self {
        if current_ma >= Self::IDLE_BAND_MA {
            Self::Charging
        } else if current_ma <= -Self::IDLE_BAND_MA {
            Self::Discharging
        } else {
            Self::Idle
        }
    }
}

/// Một lần đọc hoàn chỉnh từ chip. Trường `Option` bên trong `readings` là thứ
/// chip có thể không có hoặc không đọc được ở trạng thái hiện tại (xem
/// [`Notice`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Telemetry {
    pub taken_at: SystemTime,
    pub readings: GaugeReadings,
    pub temperatures: Vec<TemperatureReading>,
    /// Cờ đang bật (trạng thái, cảnh báo, lỗi — không gồm mức bảo mật, xem
    /// [`Self::security`]).
    pub flags: Vec<StatusFlag>,
    pub notices: Vec<Notice>,
    /// Mức bảo mật hiện tại, nếu chip có khái niệm này. Đọc được miễn phí cùng
    /// telemetry thường (TI gói nó trong thanh ghi trạng thái), nên không cần
    /// lệnh riêng chỉ để xem — chỉ *đổi* mức mới cần đi qua `SecurityControl`.
    pub security: Option<SecurityState>,
}

impl Telemetry {
    /// Cảm biến nóng nhất.
    pub fn hottest(&self) -> Option<TemperatureReading> {
        self.temperatures
            .iter()
            .copied()
            .max_by_key(|t| t.centi_celsius)
    }

    /// Mức nghiêm trọng cao nhất trong các cờ đang bật.
    pub fn worst_severity(&self) -> Option<Severity> {
        self.flags.iter().map(|f| f.severity).max()
    }
}

/// Một dòng nhãn–giá trị trong phần "Thiết bị" (serial, firmware, điện trở...).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoItem {
    pub label: &'static str,
    pub value: String,
}

/// Thông tin tĩnh của chip/pack, đọc một lần khi kết nối.
#[derive(Debug, Clone, PartialEq)]
pub struct ChipInfo {
    /// Các dòng nhận dạng hiển thị nguyên trạng.
    pub identity: Vec<InfoItem>,
    pub pack: PackInfo,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn telemetry(flags: Vec<StatusFlag>, temperatures: Vec<TemperatureReading>) -> Telemetry {
        Telemetry {
            taken_at: SystemTime::UNIX_EPOCH,
            readings: GaugeReadings::default(),
            temperatures,
            flags,
            notices: vec![],
            security: None,
        }
    }

    #[test]
    fn direction_uses_idle_band() {
        assert_eq!(Direction::of_current_ma(24), Direction::Idle);
        assert_eq!(Direction::of_current_ma(-24), Direction::Idle);
        assert_eq!(Direction::of_current_ma(25), Direction::Charging);
        assert_eq!(Direction::of_current_ma(-1800), Direction::Discharging);
    }

    #[test]
    fn worst_severity_picks_highest() {
        let flag = |severity| StatusFlag {
            id: "X",
            description: "x",
            severity,
        };
        assert_eq!(telemetry(vec![], vec![]).worst_severity(), None);
        let t = telemetry(
            vec![
                flag(Severity::Info),
                flag(Severity::Alarm),
                flag(Severity::Warning),
            ],
            vec![],
        );
        assert_eq!(t.worst_severity(), Some(Severity::Alarm));
    }

    #[test]
    fn hottest_picks_highest_temperature() {
        let sensor = |label, centi_celsius| TemperatureReading {
            label,
            centi_celsius,
        };
        let t = telemetry(vec![], vec![sensor("Pack", 281), sensor("FET", 335)]);
        assert_eq!(t.hottest(), Some(sensor("FET", 335)));
    }
}
