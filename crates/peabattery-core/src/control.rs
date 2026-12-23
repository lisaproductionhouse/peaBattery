//! Điều khiển sạc — bề mặt chung cho mọi bộ sạc, khớp với trait chuẩn
//! `embedded_batteries(_async)::charger::Charger` (`charging_current`,
//! `charging_voltage`), và cổng kiểm soát mọi lệnh ghi đó.

use thiserror::Error;

use crate::error::DeviceError;
use crate::session::AccessMode;

/// Đặt dòng/áp sạc. Cả hai trả giá trị chip **xác nhận** (đã lượng tử hoá/kẹp);
/// 0 = tắt sạc.
pub trait ChargeControl {
    fn set_charge_current_ma(&mut self, current_ma: u16) -> Result<u16, DeviceError>;
    fn set_charge_voltage_mv(&mut self, voltage_mv: u16) -> Result<u16, DeviceError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChargeSetting {
    CurrentMa(u16),
    VoltageMv(u16),
}

impl ChargeSetting {
    pub fn value(self) -> u16 {
        match self {
            Self::CurrentMa(value) | Self::VoltageMv(value) => value,
        }
    }
}

/// Giới hạn an toàn lấy từ **pack thật** (loại cell, số cell), không phải từ chip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChargeLimits {
    pub max_current_ma: u16,
    pub max_voltage_mv: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ControlError {
    #[error("access mode does not allow writes")]
    NotInControlMode,
    #[error("no pack limits configured")]
    NoLimits,
    #[error("above the pack limit of {limit}")]
    AboveLimit { limit: u16 },
    #[error("this chip has no charge control")]
    Unsupported,
    #[error(transparent)]
    Device(#[from] DeviceError),
}

/// Quyết định một lệnh có được phép ghi không. Tắt sạc (0) là chiều an toàn nên
/// không cần giới hạn, nhưng vẫn cần chế độ `Control`.
pub fn authorize(
    setting: ChargeSetting,
    access: AccessMode,
    limits: Option<ChargeLimits>,
) -> Result<(), ControlError> {
    if access < AccessMode::Control {
        return Err(ControlError::NotInControlMode);
    }
    if setting.value() == 0 {
        return Ok(());
    }
    let limits = limits.ok_or(ControlError::NoLimits)?;
    let limit = match setting {
        ChargeSetting::CurrentMa(_) => limits.max_current_ma,
        ChargeSetting::VoltageMv(_) => limits.max_voltage_mv,
    };
    if setting.value() > limit {
        return Err(ControlError::AboveLimit { limit });
    }
    Ok(())
}

pub(crate) fn apply(
    target: &mut dyn ChargeControl,
    setting: ChargeSetting,
) -> Result<u16, DeviceError> {
    match setting {
        ChargeSetting::CurrentMa(value) => target.set_charge_current_ma(value),
        ChargeSetting::VoltageMv(value) => target.set_charge_voltage_mv(value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: ChargeLimits = ChargeLimits {
        max_current_ma: 3_000,
        max_voltage_mv: 16_800,
    };

    #[test]
    fn writes_need_control_mode_and_pack_limits() {
        use AccessMode::{Control, Maintain, ObserveOnly};
        let current = ChargeSetting::CurrentMa(2_000);
        for mode in [ObserveOnly, Maintain] {
            assert_eq!(
                authorize(current, mode, Some(LIMITS)),
                Err(ControlError::NotInControlMode)
            );
        }
        assert_eq!(
            authorize(current, Control, None),
            Err(ControlError::NoLimits)
        );
        assert_eq!(authorize(current, Control, Some(LIMITS)), Ok(()));
        assert_eq!(
            authorize(ChargeSetting::VoltageMv(17_000), Control, Some(LIMITS)),
            Err(ControlError::AboveLimit { limit: 16_800 })
        );
        assert_eq!(
            authorize(ChargeSetting::CurrentMa(0), Control, None),
            Ok(())
        );
    }
}
