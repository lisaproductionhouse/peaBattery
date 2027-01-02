//! Adapter TI BQ40Z50 thật (qua driver `bq40z50-rx`).
//!
//! Dùng lại [`SmartBatteryChip`] cho phần chuẩn SBS (điện áp pack, dòng, SOC,
//! dung lượng, chuỗi nhận dạng...), rồi bổ sung những gì SBS chuẩn không có:
//! điện áp từng cell, ba thanh ghi trạng thái mở rộng (`SafetyStatus`,
//! `PfStatus`, `OperationStatus` — gồm cả mức bảo mật), và bề mặt
//! Sealed/Unsealed/Full Access.
//!
//! **Revision chọn lúc build, không phải lúc chạy.** `bq40z50-rx` sinh một
//! kiểu Rust khác nhau cho mỗi revision (R1/R3/R4/R5); `SmartBattery` của nó
//! có `async fn` nên không gọi được qua `dyn` để chọn revision lúc chạy mà
//! không viết lại toàn bộ ~30 phương thức bằng tay. Vì chưa có phần cứng để
//! xác nhận cách làm đó có đúng dữ liệu cho r1/r3/r4 hay không, peaBattery chọn
//! cách chắc chắn hơn: một Cargo feature (`r1`/`r3`/`r4`/`r5`, mặc định `r5`).
//! Xem `docs/ARCHITECTURE.md`.

mod flags;

use bq40z50_rx::BQ40Z50Error;
use embedded_hal_async::delay::DelayNs;
use embedded_hal_async::i2c::I2c;
use peabattery_adapters::SmartBatteryChip;
use peabattery_core::{
    Capability, Chip, ChipDescriptor, ChipInfo, DeviceError, SecurityControl, SecurityState,
    Telemetry,
};
use pollster::block_on;

#[cfg(all(
    feature = "r1",
    not(any(feature = "r3", feature = "r4", feature = "r5"))
))]
type Revision<I2C, D> = bq40z50_rx::Bq40z50R1<I2C, D>;
#[cfg(all(
    feature = "r3",
    not(any(feature = "r1", feature = "r4", feature = "r5"))
))]
type Revision<I2C, D> = bq40z50_rx::Bq40z50R3<I2C, D>;
#[cfg(all(
    feature = "r4",
    not(any(feature = "r1", feature = "r3", feature = "r5"))
))]
type Revision<I2C, D> = bq40z50_rx::Bq40z50R4<I2C, D>;
#[cfg(all(
    feature = "r5",
    not(any(feature = "r1", feature = "r3", feature = "r4"))
))]
type Revision<I2C, D> = bq40z50_rx::Bq40z50R5<I2C, D>;
#[cfg(not(any(feature = "r1", feature = "r3", feature = "r4", feature = "r5")))]
compile_error!("peabattery-chip-bq40z50: bật đúng một feature r1, r3, r4 hoặc r5");
#[cfg(any(
    all(feature = "r1", feature = "r3"),
    all(feature = "r1", feature = "r4"),
    all(feature = "r1", feature = "r5"),
    all(feature = "r3", feature = "r4"),
    all(feature = "r3", feature = "r5"),
    all(feature = "r4", feature = "r5"),
))]
compile_error!("peabattery-chip-bq40z50: chỉ bật một trong các feature r1, r3, r4, r5");

fn device_error(error: BQ40Z50Error<impl core::fmt::Debug>) -> DeviceError {
    DeviceError::Bus(format!("{error:?}"))
}

/// BQ40Z50 thật, qua một bus I²C bất kỳ (cầu nối hay mô phỏng mức thanh ghi).
pub struct Bq40z50Chip<I2C, D>
where
    I2C: I2c + Send + 'static,
    D: DelayNs + Send + 'static,
{
    descriptor: ChipDescriptor,
    base: SmartBatteryChip<Revision<I2C, D>>,
    /// Bản riêng của adapter: `SmartBatteryChip` nhận cùng giá trị này nhưng
    /// chỉ dùng nó cho `PackInfo.cell_count` ở `identify()`, không có hàm đọc
    /// lại — `poll()` cần biết đọc mấy thanh ghi `CellVoltageN` nên giữ riêng
    /// một bản ở đây.
    cell_count: u8,
}

impl<I2C, D> Bq40z50Chip<I2C, D>
where
    I2C: I2c + Send + 'static,
    D: DelayNs + Send + 'static,
{
    /// `cell_count` (1–4, tự kẹp về dải này): SBS không tự báo số cell, nên
    /// khai báo khi kết nối.
    pub fn new(i2c: I2C, delay: D, cell_count: u8) -> Self {
        let cell_count = cell_count.clamp(1, 4);
        let descriptor = ChipDescriptor {
            id: "ti.bq40z50",
            vendor: "Texas Instruments",
            model: "BQ40Z50",
            revision: Some(revision_label().to_owned()),
            capabilities: &[
                Capability::Telemetry,
                Capability::Registers,
                Capability::SecurityModes,
            ],
        };
        let driver = Revision::<I2C, D>::new(i2c, delay);
        let base = SmartBatteryChip::new(descriptor.clone(), driver, cell_count);
        Self {
            descriptor,
            base,
            cell_count,
        }
    }

    fn driver(&mut self) -> &mut Revision<I2C, D> {
        self.base.battery_mut()
    }
}

fn revision_label() -> &'static str {
    #[cfg(feature = "r1")]
    {
        "R1"
    }
    #[cfg(feature = "r3")]
    {
        "R3"
    }
    #[cfg(feature = "r4")]
    {
        "R4"
    }
    #[cfg(feature = "r5")]
    {
        "R5"
    }
}

fn security_from_sec(sec: u8) -> SecurityState {
    match sec {
        1 => SecurityState::FullAccess,
        2 => SecurityState::Unsealed,
        3 => SecurityState::Sealed,
        _ => SecurityState::Unknown, // 0 = Reserved theo tài liệu TI
    }
}

impl<I2C, D> Chip for Bq40z50Chip<I2C, D>
where
    I2C: I2c + Send + 'static,
    D: DelayNs + Send + 'static,
{
    fn descriptor(&self) -> &ChipDescriptor {
        &self.descriptor
    }

    fn identify(&mut self) -> Result<ChipInfo, DeviceError> {
        self.base.identify()
    }

    fn poll(&mut self) -> Result<Telemetry, DeviceError> {
        let mut telemetry = self.base.poll()?;
        let cell_count = self.cell_count; // đọc trước: `driver()` mượn `self` sau đây
        let driver = self.driver();

        let operation =
            block_on(driver.device.operation_status().read_async()).map_err(device_error)?;
        telemetry.security = Some(security_from_sec(operation.sec() as u8));
        telemetry.flags.extend(flags::operation_flags(&operation));

        let safety = block_on(driver.device.safety_status().read_async()).map_err(device_error)?;
        telemetry.flags.extend(flags::safety_flags(&safety));
        let permanent_fail =
            block_on(driver.device.pf_status().read_async()).map_err(device_error)?;
        telemetry
            .flags
            .extend(flags::permanent_fail_flags(&permanent_fail));

        let mut cells = Vec::with_capacity(usize::from(cell_count));
        for cell in 1..=cell_count {
            cells.push(read_cell_voltage(driver, cell)?);
        }
        // Cell chưa gắn đọc về 0 (thấy trên một pack 3-cell thật khi khai 4
        // cell) — bỏ, không coi là một cell thật đang ở 0 V (sẽ làm sai lệch
        // "cell" lớn nhất/nhỏ nhất và chênh lệch giữa các cell).
        telemetry.readings.cell_voltages_mv = cells.into_iter().filter(|&mv| mv != 0).collect();
        Ok(telemetry)
    }

    fn security_control(&mut self) -> Option<&mut dyn SecurityControl> {
        Some(self)
    }
}

fn read_cell_voltage<I2C, D>(driver: &mut Revision<I2C, D>, cell: u8) -> Result<u16, DeviceError>
where
    I2C: I2c + Send + 'static,
    D: DelayNs + Send + 'static,
{
    let value = match cell {
        1 => block_on(driver.device.cell_voltage_1().read_async()).map(|f| f.cell_voltage_1()),
        2 => block_on(driver.device.cell_voltage_2().read_async()).map(|f| f.cell_voltage_2()),
        3 => block_on(driver.device.cell_voltage_3().read_async()).map(|f| f.cell_voltage_3()),
        4 => block_on(driver.device.cell_voltage_4().read_async()).map(|f| f.cell_voltage_4()),
        other => {
            return Err(DeviceError::InvalidData(format!(
                "cell index {other} out of range"
            )));
        }
    };
    value.map_err(device_error)
}

/// Gửi khoá/niêm phong đều là một giao dịch I²C đơn — không cho biết khoá có
/// đúng hay không, chỉ đổi (hoặc không đổi) `OperationStatus.SEC`. Gọi
/// [`SecurityControl::security_state`] ngay sau để biết kết quả (session đã
/// làm việc này).
impl<I2C, D> SecurityControl for Bq40z50Chip<I2C, D>
where
    I2C: I2c + Send + 'static,
    D: DelayNs + Send + 'static,
{
    fn security_state(&mut self) -> Result<SecurityState, DeviceError> {
        let status =
            block_on(self.driver().device.operation_status().read_async()).map_err(device_error)?;
        Ok(security_from_sec(status.sec() as u8))
    }

    fn send_access_key(&mut self, key: [u16; 2]) -> Result<(), DeviceError> {
        block_on(self.driver().unseal_fg(key[0], key[1])).map_err(device_error)
    }

    fn seal(&mut self) -> Result<(), DeviceError> {
        block_on(self.driver().seal_fg()).map_err(device_error)
    }
}
