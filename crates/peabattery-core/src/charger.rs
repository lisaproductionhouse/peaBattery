//! Mô hình số đo cho lớp thiết bị **bộ sạc pin**.
//!
//! Một bộ sạc NVDC (như BQ25773) nhìn từ ngoài có ba "cổng": *đầu vào*
//! (adapter/USB-C), *pin* và *hệ thống* (đường cấp cho tải). Mọi trường đều là
//! `Option` vì chip khác nhau có tập số đo khác nhau, và nhiều số đo (ADC) chỉ có
//! khi đã được bật — xem [`crate::telemetry::Notice`].

use crate::telemetry::Measurement;

/// Giai đoạn sạc (gộp từ các trạng thái của từng chip).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChargePhase {
    NotCharging,
    Trickle,
    PreCharge,
    ConstantCurrent,
    ConstantVoltage,
    Done,
}

/// Vòng điều chỉnh đầu vào đang hoạt động (adapter bị quá tải).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputRegulation {
    /// Giới hạn dòng vào (IIN_DPM).
    Current,
    /// Giới hạn điện áp vào (VINDPM).
    Voltage,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChargerReadings {
    pub phase: Option<ChargePhase>,
    pub adapter_present: Option<bool>,
    /// Đang cấp ngược ra cổng USB-C (OTG).
    pub otg_active: Option<bool>,

    pub input_voltage_mv: Option<u32>,
    /// Dương = từ adapter vào bộ sạc; âm = chảy ngược ra cổng (OTG).
    pub input_current_ma: Option<i32>,
    /// Giới hạn dòng vào đang áp dụng.
    pub input_current_limit_ma: Option<u32>,
    /// `None` = không vòng điều chỉnh đầu vào nào đang hoạt động.
    pub input_regulation: Option<InputRegulation>,

    pub battery_voltage_mv: Option<u32>,
    /// Dương = sạc; âm = pin đang cấp cho hệ thống.
    pub battery_current_ma: Option<i32>,
    /// Điện áp sạc đã lập trình.
    pub charge_voltage_target_mv: Option<u32>,
    /// Dòng sạc đã lập trình (0 = sạc bị tắt).
    pub charge_current_target_ma: Option<u32>,

    pub system_voltage_mv: Option<u32>,

    /// Số đo đặc thù của chip (chân PSYS, CMPIN...).
    pub extras: Vec<Measurement>,
}

impl ChargerReadings {
    /// Công suất vào bộ sạc, mW.
    pub fn input_power_mw(&self) -> Option<i64> {
        Some(i64::from(self.input_voltage_mv?) * i64::from(self.input_current_ma?) / 1000)
    }

    /// Công suất vào pin, mW (âm khi pin cấp cho hệ thống).
    pub fn battery_power_mw(&self) -> Option<i64> {
        Some(i64::from(self.battery_voltage_mv?) * i64::from(self.battery_current_ma?) / 1000)
    }
}

/// Thông tin tĩnh của bộ sạc.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChargerInfo {
    pub cell_count: Option<u8>,
    /// Điện trở cảm biến dòng sạc, mΩ (quyết định thang đo dòng pin).
    pub charge_sense_milliohm: Option<u8>,
    /// Điện trở cảm biến dòng vào, mΩ.
    pub input_sense_milliohm: Option<u8>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn powers_need_both_voltage_and_current() {
        let mut r = ChargerReadings {
            input_voltage_mv: Some(20_000),
            input_current_ma: Some(2_500),
            battery_voltage_mv: Some(15_000),
            battery_current_ma: Some(-1_000),
            ..ChargerReadings::default()
        };
        assert_eq!(r.input_power_mw(), Some(50_000));
        assert_eq!(r.battery_power_mw(), Some(-15_000));

        r.input_current_ma = None; // ADC tắt
        assert_eq!(r.input_power_mw(), None);
    }
}
