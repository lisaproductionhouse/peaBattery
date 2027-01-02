//! Định dạng số đo thành chuỗi hiển thị, chỉ dùng số nguyên (không lệch làm tròn
//! giữa các nền tảng). Hàm trả về *chỉ phần số*; đơn vị do UI ghép riêng.

fn round_div(n: i64, d: i64) -> i64 {
    if n >= 0 {
        (n + d / 2) / d
    } else {
        (n - d / 2) / d
    }
}

fn fixed(value: i64, scale: i64, decimals: usize) -> String {
    let sign = if value < 0 { "-" } else { "" };
    let abs = value.unsigned_abs();
    let scale = scale.unsigned_abs();
    format!(
        "{sign}{}.{:0width$}",
        abs / scale,
        abs % scale,
        width = decimals
    )
}

/// mV → V, 3 chữ số thập phân: `14812` → `"14.812"`.
pub fn volts(mv: impl Into<i64>) -> String {
    fixed(mv.into(), 1_000, 3)
}

/// mA → A, 3 chữ số thập phân: `-1820` → `"-1.820"`.
pub fn amps(ma: impl Into<i64>) -> String {
    fixed(ma.into(), 1_000, 3)
}

/// mW → W, 1 chữ số thập phân (làm tròn): `-26954` → `"-27.0"`.
pub fn watts(mw: impl Into<i64>) -> String {
    fixed(round_div(mw.into(), 100), 10, 1)
}

/// mAh → Ah, 2 chữ số thập phân (làm tròn): `3100` → `"3.10"`.
pub fn amp_hours(mah: impl Into<i64>) -> String {
    fixed(round_div(mah.into(), 10), 100, 2)
}

/// 0,01 °C → °C, 2 chữ số thập phân: `2740` → `"27.40"`.
pub fn celsius(centi: impl Into<i64>) -> String {
    fixed(centi.into(), 100, 2)
}

/// Số phút → `"42m"` hoặc `"1h 42m"`.
pub fn minutes(total: u32) -> String {
    if total < 60 {
        format!("{total}m")
    } else {
        format!("{}h {:02}m", total / 60, total % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn electrical_units() {
        assert_eq!(volts(14_812_u32), "14.812");
        assert_eq!(volts(3_005_u16), "3.005");
        assert_eq!(amps(-1_820_i32), "-1.820");
        assert_eq!(amps(-5_i32), "-0.005");
        assert_eq!(watts(22_240_i64), "22.2");
        assert_eq!(watts(-26_954_i64), "-27.0");
        assert_eq!(watts(-30_i64), "0.0");
    }

    #[test]
    fn capacity_and_temperature() {
        assert_eq!(amp_hours(3_100_u32), "3.10");
        assert_eq!(amp_hours(4_800_u32), "4.80");
        assert_eq!(celsius(2_740_i16), "27.40");
        assert_eq!(celsius(2_145_i16), "21.45");
        assert_eq!(celsius(-350_i16), "-3.50");
        assert_eq!(celsius(5_i16), "0.05");
    }

    #[test]
    fn durations() {
        assert_eq!(minutes(42), "42m");
        assert_eq!(minutes(102), "1h 42m");
        assert_eq!(minutes(125), "2h 05m");
    }
}
