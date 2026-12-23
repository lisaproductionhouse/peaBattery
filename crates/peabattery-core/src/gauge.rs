//! Mô hình số đo cho lớp thiết bị **đồng hồ đo pin** (fuel gauge / BMS).

use crate::telemetry::Direction;

/// Thống kê điện áp các cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellStats {
    pub min_mv: u16,
    pub max_mv: u16,
    pub min_index: usize,
    pub max_index: usize,
}

impl CellStats {
    /// Chênh lệch giữa cell cao nhất và thấp nhất, mV.
    pub fn delta_mv(&self) -> u16 {
        self.max_mv - self.min_mv
    }
}

/// Thông tin tĩnh của pack, đọc một lần khi kết nối.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PackInfo {
    pub manufacturer: Option<String>,
    pub device_name: Option<String>,
    pub chemistry: Option<String>,
    pub serial_number: Option<String>,
    pub cell_count: u8,
    pub design_capacity_mah: Option<u32>,
    pub design_voltage_mv: Option<u32>,
}

/// Số đo của đồng hồ pin. Trường `Option` là thứ chip có thể không có.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GaugeReadings {
    pub pack_voltage_mv: u32,
    /// Dương = đang sạc, âm = đang xả (quy ước SBS).
    pub current_ma: i32,
    pub cell_voltages_mv: Vec<u16>,
    pub relative_soc_pct: Option<u8>,
    pub state_of_health_pct: Option<u8>,
    pub remaining_capacity_mah: Option<u32>,
    pub full_charge_capacity_mah: Option<u32>,
    pub cycle_count: Option<u16>,
    pub time_to_empty_min: Option<u32>,
    pub time_to_full_min: Option<u32>,
}

impl GaugeReadings {
    pub fn direction(&self) -> Direction {
        Direction::of_current_ma(self.current_ma)
    }

    /// Công suất tức thời, mW (âm khi xả).
    pub fn power_mw(&self) -> i64 {
        i64::from(self.pack_voltage_mv) * i64::from(self.current_ma) / 1000
    }

    /// `None` nếu không có cell nào.
    pub fn cell_stats(&self) -> Option<CellStats> {
        let mut cells = self.cell_voltages_mv.iter().copied().enumerate();
        let (first_index, first) = cells.next()?;
        let mut stats = CellStats {
            min_mv: first,
            max_mv: first,
            min_index: first_index,
            max_index: first_index,
        };
        for (index, mv) in cells {
            if mv < stats.min_mv {
                stats.min_mv = mv;
                stats.min_index = index;
            }
            if mv > stats.max_mv {
                stats.max_mv = mv;
                stats.max_index = index;
            }
        }
        Some(stats)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn readings(current_ma: i32, cells: &[u16]) -> GaugeReadings {
        GaugeReadings {
            pack_voltage_mv: cells.iter().map(|&c| u32::from(c)).sum(),
            current_ma,
            cell_voltages_mv: cells.to_vec(),
            ..GaugeReadings::default()
        }
    }

    #[test]
    fn cell_stats_finds_extremes_and_delta() {
        let stats = readings(0, &[3800, 3790, 3835, 3790]).cell_stats().unwrap();
        assert_eq!((stats.min_mv, stats.min_index), (3790, 1));
        assert_eq!((stats.max_mv, stats.max_index), (3835, 2));
        assert_eq!(stats.delta_mv(), 45);
    }

    #[test]
    fn cell_stats_is_none_without_cells() {
        assert!(readings(0, &[]).cell_stats().is_none());
    }

    #[test]
    fn power_is_negative_while_discharging() {
        let mut r = readings(-1500, &[]);
        r.pack_voltage_mv = 14_800;
        assert_eq!(r.power_mw(), -22_200);
        assert_eq!(r.direction(), Direction::Discharging);
    }
}
