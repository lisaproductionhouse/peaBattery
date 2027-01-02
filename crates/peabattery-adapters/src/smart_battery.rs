//! Đồng hồ pin bất kỳ qua trait `SmartBattery` chuẩn (SBS).

use std::time::SystemTime;

use embedded_batteries_async::smart_battery::{
    BatteryStatusFields, CapacityModeValue, Error, ErrorCode, ErrorKind, SmartBattery,
};
use peabattery_core::{
    Chip, ChipDescriptor, ChipInfo, DeviceError, GaugeReadings, InfoItem, Notice, PackInfo,
    Severity, StatusFlag, Telemetry, TemperatureReading,
};
use pollster::block_on;

/// Gọi một phương thức SBS không tham số và đổi lỗi.
macro_rules! read {
    ($battery:expr, $method:ident) => {
        block_on($battery.$method()).map_err(device_error)?
    };
}

fn device_error(error: impl Error) -> DeviceError {
    match error.kind() {
        ErrorKind::BatteryStatus(code) => {
            DeviceError::InvalidData(format!("battery reported {code:?}"))
        }
        _ => DeviceError::Bus(format!("{error:?}")),
    }
}

/// Chuỗi từ `manufacturer_name` / `device_name` / `device_chemistry` (đệm ≤ 32).
///
/// Trait quy ước chuỗi kết thúc bằng NUL, nhưng `bq40z50-rx` 0.9.0 trả nguyên
/// *block read* SMBus (byte đầu là độ dài). Byte độ dài (1..=31) không thể là ký tự
/// in đầu tiên của một chuỗi, nên phân biệt được hai dạng.
pub fn sbs_string(raw: &[u8]) -> String {
    let text = match raw.split_first() {
        Some((&len, rest)) if (1..0x20).contains(&len) => &rest[..usize::from(len).min(rest.len())],
        _ => {
            let end = raw
                .iter()
                .position(|&b| b == 0 || b == 0xFF)
                .unwrap_or(raw.len());
            &raw[..end]
        }
    };
    String::from_utf8_lossy(text).trim().to_owned()
}

/// mAh nếu chip đang báo theo dòng; `None` nếu đang ở chế độ công suất (10 mWh).
fn milliamp_hours(value: CapacityModeValue) -> Option<u32> {
    match value {
        CapacityModeValue::MilliAmpUnsigned(mah) => Some(mah.into()),
        CapacityModeValue::CentiWattUnsigned(_) => None,
    }
}

fn status_flags(status: BatteryStatusFields) -> Vec<StatusFlag> {
    use Severity::{Alarm, Info, Warning};
    [
        (
            status.over_charged_alarm(),
            "OCA",
            "Over-charged alarm",
            Alarm,
        ),
        (
            status.terminate_charge_alarm(),
            "TCA",
            "Terminate charge alarm",
            Warning,
        ),
        (
            status.over_temp_alarm(),
            "OTA",
            "Over-temperature alarm",
            Alarm,
        ),
        (
            status.terminate_discharge_alarm(),
            "TDA",
            "Terminate discharge alarm",
            Warning,
        ),
        (
            status.remaining_capacity_alarm(),
            "RCA",
            "Remaining capacity alarm",
            Warning,
        ),
        (
            status.remaining_time_alarm(),
            "RTA",
            "Remaining time alarm",
            Warning,
        ),
        (status.discharging(), "DSG", "Discharging", Info),
        (status.fully_charged(), "FC", "Fully charged", Info),
        (status.fully_discharged(), "FD", "Fully discharged", Warning),
    ]
    .into_iter()
    .filter(|&(active, ..)| active)
    .map(|(_, id, description, severity)| StatusFlag {
        id,
        description,
        severity,
    })
    .collect()
}

/// Một đồng hồ pin SBS. Chỉ đọc; điện áp từng cell không thuộc SBS nên để trống
/// (adapter riêng của chip bổ sung sau).
pub struct SmartBatteryChip<B> {
    descriptor: ChipDescriptor,
    battery: B,
    cell_count: u8,
}

impl<B: SmartBattery + Send> SmartBatteryChip<B> {
    /// `cell_count` không có trong SBS nên người dùng khai báo (0 = không rõ).
    pub fn new(descriptor: ChipDescriptor, battery: B, cell_count: u8) -> Self {
        Self {
            descriptor,
            battery,
            cell_count,
        }
    }

    /// Driver bên trong — để adapter riêng của chip gọi thêm các API ngoài
    /// trait chuẩn (thanh ghi mở rộng, bảo mật...).
    pub fn battery_mut(&mut self) -> &mut B {
        &mut self.battery
    }
}

impl<B: SmartBattery + Send> Chip for SmartBatteryChip<B> {
    fn descriptor(&self) -> &ChipDescriptor {
        &self.descriptor
    }

    fn identify(&mut self) -> Result<ChipInfo, DeviceError> {
        let mut raw = [0; 32]; // vừa cả board đệm 32 byte
        block_on(self.battery.manufacturer_name(&mut raw)).map_err(device_error)?;
        let manufacturer = sbs_string(&raw);
        raw.fill(0);
        block_on(self.battery.device_name(&mut raw)).map_err(device_error)?;
        let device_name = sbs_string(&raw);
        raw.fill(0);
        block_on(self.battery.device_chemistry(&mut raw)).map_err(device_error)?;
        let chemistry = sbs_string(&raw);
        let serial = format!("{:04X}", read!(self.battery, serial_number));
        let design_voltage_mv = u32::from(read!(self.battery, design_voltage));
        let design_capacity_mah = milliamp_hours(read!(self.battery, design_capacity));

        let item = |label, value: &str| InfoItem {
            label,
            value: value.to_owned(),
        };
        Ok(ChipInfo {
            identity: vec![
                item("Manufacturer", &manufacturer),
                item("Device name", &device_name),
                item("Chemistry", &chemistry),
                item("Serial number", &serial),
            ],
            pack: PackInfo {
                manufacturer: Some(manufacturer),
                device_name: Some(device_name),
                chemistry: Some(chemistry),
                serial_number: Some(serial),
                cell_count: self.cell_count,
                design_capacity_mah,
                design_voltage_mv: Some(design_voltage_mv),
            },
        })
    }

    fn poll(&mut self) -> Result<Telemetry, DeviceError> {
        let remaining = read!(self.battery, remaining_capacity);
        let full = read!(self.battery, full_charge_capacity);
        let time_to_empty = read!(self.battery, run_time_to_empty);
        let time_to_full = read!(self.battery, average_time_to_full);
        let status = read!(self.battery, battery_status);
        // 0,1 K → 0,01 °C, không làm tròn: *10 trước rồi mới trừ hằng số
        // nguyên 27315 (273,15 K ở thang 0,01 °C) luôn ra số nguyên đúng tuyệt
        // đối — khác với trừ 2731,5 (có `.5`) rồi làm tròn ở thang 0,1 °C, vốn
        // luôn lệch cùng một chiều (xem doc của `TemperatureReading`).
        let centi_celsius = (i32::from(read!(self.battery, temperature)) * 10 - 27_315) as i16;
        let minutes = |m: u16| (m != u16::MAX).then(|| u32::from(m));

        let readings = GaugeReadings {
            pack_voltage_mv: u32::from(read!(self.battery, voltage)),
            current_ma: i32::from(read!(self.battery, current)),
            cell_voltages_mv: Vec::new(),
            relative_soc_pct: Some(read!(self.battery, relative_state_of_charge)),
            state_of_health_pct: None,
            remaining_capacity_mah: milliamp_hours(remaining),
            full_charge_capacity_mah: milliamp_hours(full),
            cycle_count: Some(read!(self.battery, cycle_count)),
            time_to_empty_min: minutes(time_to_empty),
            time_to_full_min: minutes(time_to_full),
        };

        let mut notices = Vec::new();
        if milliamp_hours(remaining).is_none() {
            notices.push(Notice {
                id: "capacity_in_power_units",
                text: "The gauge reports capacity in 10 mWh units",
            });
        }
        if status.error_code() != ErrorCode::Ok {
            notices.push(Notice {
                id: "sbs_error",
                text: "The gauge reports an error code for the last command",
            });
        }
        Ok(Telemetry {
            taken_at: SystemTime::now(),
            readings,
            temperatures: vec![TemperatureReading {
                label: "Pack",
                centi_celsius,
            }],
            flags: status_flags(status),
            notices,
            // OperationStatus.SEC không nằm trong trait SmartBattery chuẩn; adapter
            // riêng của chip (đã đọc thanh ghi đó cho cờ/cell) điền trường này.
            security: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::sbs_string;

    #[test]
    fn accepts_both_nul_terminated_and_block_read_strings() {
        assert_eq!(sbs_string(b"LION\0\0\0"), "LION");
        assert_eq!(sbs_string(b"\x04LION\xFF\xFF"), "LION");
        assert_eq!(sbs_string(b"Texas Instruments\0"), "Texas Instruments");
        assert_eq!(sbs_string(b"\x1FAB"), "AB"); // độ dài quá đệm: lấy phần có
        assert_eq!(sbs_string(&[]), "");
    }
}
