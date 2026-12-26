use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Kịch bản của đồng hồ pin giả lập.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum GaugeScenario {
    /// Không tải, dòng ≈ 0.
    Idle,
    /// Xả 1,8 A cho đến khi cạn.
    #[default]
    Discharge,
    /// Sạc CC–CV cho đến khi đầy.
    Charge,
    /// Xả nhẹ, hai cell lệch nhau khoảng 100 mV.
    CellImbalance,
    /// Xả nặng, nhiệt độ tăng dần vượt ngưỡng cảnh báo.
    OverTemperature,
}

impl GaugeScenario {
    pub const ALL: [Self; 5] = [
        Self::Idle,
        Self::Discharge,
        Self::Charge,
        Self::CellImbalance,
        Self::OverTemperature,
    ];
}

#[derive(Debug, Clone, Copy)]
struct State {
    gauge: GaugeScenario,
    link_up: bool,
}

/// Tay cầm điều khiển đồng hồ pin giả lập từ bên ngoài (UI, test); chia sẻ được
/// giữa các luồng. Mọi bản sao cùng điều khiển cùng một thiết bị.
#[derive(Debug, Clone)]
pub struct SimControl {
    state: Arc<Mutex<State>>,
}

impl Default for SimControl {
    fn default() -> Self {
        Self {
            state: Arc::new(Mutex::new(State {
                gauge: GaugeScenario::default(),
                link_up: true,
            })),
        }
    }
}

impl SimControl {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn gauge_scenario(&self) -> GaugeScenario {
        self.lock().gauge
    }

    pub fn set_gauge_scenario(&self, scenario: GaugeScenario) {
        self.lock().gauge = scenario;
    }

    /// `false` = mô phỏng mất liên lạc: mọi lần đọc trả `DeviceError::Timeout`.
    pub fn link_up(&self) -> bool {
        self.lock().link_up
    }

    pub fn set_link_up(&self, up: bool) {
        self.lock().link_up = up;
    }
}
