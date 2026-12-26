//! Bề mặt **bảo mật**: mọi dòng chip SBS của TI đều có cùng mô hình ba mức
//! (Sealed → Unsealed → Full Access) dù khoá và lệnh cụ thể khác nhau giữa các
//! chip, nên đây là chỗ chung, còn việc gửi khoá thật thuộc về adapter từng chip.

use thiserror::Error;

use crate::error::DeviceError;
use crate::session::AccessMode;

/// Mức bảo mật hiện tại của chip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SecurityState {
    Sealed,
    Unsealed,
    FullAccess,
    /// Chip báo một giá trị mà peaBattery chưa biết xếp vào đâu.
    Unknown,
}

/// Bề mặt điều khiển bảo mật của một chip.
pub trait SecurityControl {
    fn security_state(&mut self) -> Result<SecurityState, DeviceError>;

    /// Gửi một khoá (2 word 16-bit, theo đúng thứ tự `[thấp, cao]` của chip).
    /// Hiệu lực của khoá phụ thuộc mức hiện tại của chip: khi đang Sealed, khoá
    /// đúng sẽ mở ở mức Unsealed; khi đang Unsealed, gửi tiếp khoá Full Access sẽ
    /// mở thêm một mức. Khoá sai không báo lỗi — gọi lại [`Self::security_state`]
    /// sau đó để biết có đổi mức hay không.
    fn send_access_key(&mut self, key: [u16; 2]) -> Result<(), DeviceError>;

    /// Niêm phong lại (Sealed), bất kể đang ở mức nào.
    fn seal(&mut self) -> Result<(), DeviceError>;
}

/// Lệnh bảo mật người dùng yêu cầu qua [`crate::SessionHandle::send_security_command`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecurityCommand {
    SendAccessKey([u16; 2]),
    Seal,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ControlError {
    #[error("access mode does not allow security commands")]
    NotInControlMode,
    #[error("this chip has no security control")]
    Unsupported,
    #[error(transparent)]
    Device(#[from] DeviceError),
}

/// Mọi lệnh bảo mật đều cần `AccessMode::Control`: đây là hành động người dùng
/// chủ động chọn làm, không phải thứ session tự ý thử.
pub fn authorize(access: AccessMode) -> Result<(), ControlError> {
    if access < AccessMode::Control {
        Err(ControlError::NotInControlMode)
    } else {
        Ok(())
    }
}

pub(crate) fn apply(
    target: &mut dyn SecurityControl,
    command: SecurityCommand,
) -> Result<SecurityState, DeviceError> {
    match command {
        SecurityCommand::SendAccessKey(key) => target.send_access_key(key)?,
        SecurityCommand::Seal => target.seal()?,
    }
    target.security_state()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_control_mode_authorizes_security_commands() {
        assert_eq!(
            authorize(AccessMode::ObserveOnly),
            Err(ControlError::NotInControlMode)
        );
        assert_eq!(authorize(AccessMode::Control), Ok(()));
    }
}
