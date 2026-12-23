//! Phong bì số đo dùng chung cho mọi lớp thiết bị, cùng mô tả chip.

use std::time::SystemTime;

use crate::charger::{ChargerInfo, ChargerReadings};
use crate::chip::DeviceClass;
use crate::gauge::{GaugeReadings, PackInfo};

/// Mức nghiêm trọng của một cờ trạng thái; dùng để chọn màu/độ nổi bật trên UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    Info,
    Warning,
    Alarm,
    Fault,
}

/// Một cờ trạng thái đang bật do chip báo (ví dụ `DSG`, `FAULT_ACOV`).
///
/// `id` theo tên trong datasheet; `description` là mô tả ngắn tiếng Anh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusFlag {
    pub id: &'static str,
    pub description: &'static str,
    pub severity: Severity,
}

/// Ghi chú về *chất lượng* của lần đọc này (khác với cờ lỗi của chip), ví dụ
/// "ADC đang tắt nên không có điện áp/dòng". UI dịch theo `id`, `text` là tiếng
/// Anh dự phòng.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Notice {
    pub id: &'static str,
    pub text: &'static str,
}

/// Một số đo nhiệt độ kèm nhãn cảm biến (`"Cell"`, `"FET"`, ...), đơn vị 0,1 °C.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TemperatureReading {
    pub label: &'static str,
    pub deci_celsius: i16,
}

impl TemperatureReading {
    pub fn celsius(self) -> f32 {
        f32::from(self.deci_celsius) / 10.0
    }
}

/// Số đo đặc thù của chip, chỉ để hiển thị (UI không cần hiểu ý nghĩa).
#[derive(Debug, Clone, PartialEq)]
pub struct Measurement {
    pub label: &'static str,
    pub value: f64,
    pub unit: &'static str,
    pub decimals: u8,
}

impl Measurement {
    pub fn value_text(&self) -> String {
        format!("{:.*}", usize::from(self.decimals), self.value)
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

/// Phần số đo riêng của từng lớp thiết bị.
#[derive(Debug, Clone, PartialEq)]
pub enum TelemetryBody {
    Charger(ChargerReadings),
    Gauge(GaugeReadings),
}

/// Một lần đọc hoàn chỉnh từ chip. Trường `Option` bên trong là thứ chip có thể
/// không có, hoặc không đọc được ở trạng thái hiện tại (xem [`Notice`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Telemetry {
    pub taken_at: SystemTime,
    pub body: TelemetryBody,
    pub temperatures: Vec<TemperatureReading>,
    /// Cờ đang bật (trạng thái, cảnh báo, lỗi).
    pub flags: Vec<StatusFlag>,
    pub notices: Vec<Notice>,
}

impl Telemetry {
    pub fn class(&self) -> DeviceClass {
        match self.body {
            TelemetryBody::Charger(_) => DeviceClass::Charger,
            TelemetryBody::Gauge(_) => DeviceClass::FuelGauge,
        }
    }

    /// Cảm biến nóng nhất.
    pub fn hottest(&self) -> Option<TemperatureReading> {
        self.temperatures
            .iter()
            .copied()
            .max_by_key(|t| t.deci_celsius)
    }

    /// Mức nghiêm trọng cao nhất trong các cờ đang bật.
    pub fn worst_severity(&self) -> Option<Severity> {
        self.flags.iter().map(|f| f.severity).max()
    }
}

/// Một dòng nhãn–giá trị trong phần "Thiết bị" (ID, địa chỉ I²C, điện trở cảm biến...).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoItem {
    pub label: &'static str,
    pub value: String,
}

/// Thông tin tĩnh riêng của từng lớp thiết bị.
#[derive(Debug, Clone, PartialEq)]
pub enum ClassInfo {
    Charger(ChargerInfo),
    Gauge(PackInfo),
}

/// Thông tin tĩnh của chip/pack, đọc một lần khi kết nối.
#[derive(Debug, Clone, PartialEq)]
pub struct ChipInfo {
    /// Các dòng nhận dạng hiển thị nguyên trạng.
    pub identity: Vec<InfoItem>,
    pub class: ClassInfo,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn telemetry(flags: Vec<StatusFlag>, temperatures: Vec<TemperatureReading>) -> Telemetry {
        Telemetry {
            taken_at: SystemTime::UNIX_EPOCH,
            body: TelemetryBody::Charger(ChargerReadings::default()),
            temperatures,
            flags,
            notices: vec![],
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
    fn hottest_and_class() {
        let sensor = |label, deci_celsius| TemperatureReading {
            label,
            deci_celsius,
        };
        let t = telemetry(vec![], vec![sensor("Cell", 281), sensor("FET", 335)]);
        assert_eq!(t.hottest(), Some(sensor("FET", 335)));
        assert_eq!(t.class(), DeviceClass::Charger);
    }

    #[test]
    fn measurement_text_honours_decimals() {
        let m = Measurement {
            label: "PSYS pin",
            value: 80.0,
            unit: "mV",
            decimals: 0,
        };
        assert_eq!(m.value_text(), "80");
        let m = Measurement {
            label: "x",
            value: 1.2345,
            unit: "V",
            decimals: 2,
        };
        assert_eq!(m.value_text(), "1.23");
    }
}
