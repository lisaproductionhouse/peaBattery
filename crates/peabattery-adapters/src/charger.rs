use embedded_batteries_async::charger::{Charger, Error, ErrorKind};
use peabattery_core::{ChargeControl, DeviceError};
use pollster::block_on;

/// Bọc driver cài [`Charger`] để có ngay [`ChargeControl`]. Adapter của chip giữ
/// driver trong đây, đọc telemetry qua `.0` và trả `&mut` cho session khi điều khiển.
#[derive(Debug)]
pub struct StandardDriver<D>(pub D);

fn device_error(error: impl Error) -> DeviceError {
    match error.kind() {
        ErrorKind::CommError => DeviceError::Bus(format!("{error:?}")),
        _ => DeviceError::InvalidData(format!("{error:?}")),
    }
}

impl<D: Charger> ChargeControl for StandardDriver<D> {
    fn set_charge_current_ma(&mut self, current_ma: u16) -> Result<u16, DeviceError> {
        block_on(self.0.charging_current(current_ma)).map_err(device_error)
    }

    fn set_charge_voltage_mv(&mut self, voltage_mv: u16) -> Result<u16, DeviceError> {
        block_on(self.0.charging_voltage(voltage_mv)).map_err(device_error)
    }
}
