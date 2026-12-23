//! Thiết bị I²C mô phỏng ở **mức thanh ghi**: chạy được *driver thật* của chip
//! trên nó (trực tiếp hoặc qua cầu nối mô phỏng), không cần mạch.

use embedded_hal::i2c::{ErrorType, I2c, Operation};
use peabattery_core::{BusError, I2cTransport, TransportCaps};

use crate::bq25773_regs::REGISTERS;

/// Thiết bị I²C tối giản: nhận chuỗi ghi, trả chuỗi đọc.
pub trait I2cDevice: Send {
    fn write(&mut self, data: &[u8]);
    fn read(&mut self, buffer: &mut [u8]);
}

/// Bus mô phỏng; địa chỉ không có thiết bị thì NACK.
#[derive(Default)]
pub struct SimI2cBus {
    devices: Vec<(u8, Box<dyn I2cDevice>)>,
}

impl SimI2cBus {
    pub fn with_device(mut self, address: u8, device: impl I2cDevice + 'static) -> Self {
        self.devices.push((address, Box::new(device)));
        self
    }

    /// Bus có sẵn một BQ25773 ở địa chỉ 0x6B.
    pub fn bq25773() -> Self {
        Self::default().with_device(Bq25773Registers::ADDRESS, Bq25773Registers::default())
    }
}

impl ErrorType for SimI2cBus {
    type Error = BusError;
}

impl I2c for SimI2cBus {
    fn transaction(
        &mut self,
        address: u8,
        operations: &mut [Operation<'_>],
    ) -> Result<(), BusError> {
        let Some((_, device)) = self.devices.iter_mut().find(|(a, _)| *a == address) else {
            return Err(BusError::Nack);
        };
        for operation in operations {
            match operation {
                Operation::Write(data) => device.write(data),
                Operation::Read(buffer) => device.read(buffer),
            }
        }
        Ok(())
    }
}

impl I2cTransport for SimI2cBus {
    fn capabilities(&self) -> TransportCaps {
        TransportCaps::UNLIMITED
    }

    fn transaction(
        &mut self,
        address: u8,
        operations: &mut [Operation<'_>],
    ) -> Result<(), BusError> {
        I2c::transaction(self, address, operations)
    }
}

const CHARGE_CURRENT: usize = 0x02;
const CHARGE_VOLTAGE: usize = 0x04;

/// Bản đồ thanh ghi BQ25773: con trỏ tự tăng, thanh ghi 16-bit little-endian, bit
/// chỉ đọc không ghi được, cùng quirk của `CHARGE_VOLTAGE` (ghi 0 = giữ nguyên áp
/// và đưa dòng sạc về 0) và giới hạn 5000–23000 mV.
pub struct Bq25773Registers {
    memory: [u8; 256],
    read_only: [bool; 256],
    pointer: u8,
}

impl Bq25773Registers {
    pub const ADDRESS: u8 = 0x6B;

    fn word(&self, address: usize) -> u16 {
        u16::from_le_bytes([self.memory[address], self.memory[address + 1]])
    }

    fn set_word(&mut self, address: usize, value: u16) {
        self.memory[address..address + 2].copy_from_slice(&value.to_le_bytes());
    }
}

impl Default for Bq25773Registers {
    fn default() -> Self {
        let mut memory = [0; 256];
        let mut read_only = [false; 256];
        for (address, size, reset, ro) in REGISTERS {
            let at = usize::from(address);
            let bytes = reset.to_le_bytes();
            for offset in 0..usize::from(size) {
                memory[at + offset] = bytes[offset];
                read_only[at + offset] = ro;
            }
        }
        Self {
            memory,
            read_only,
            pointer: 0,
        }
    }
}

impl I2cDevice for Bq25773Registers {
    fn write(&mut self, data: &[u8]) {
        let Some((&register, values)) = data.split_first() else {
            return;
        };
        self.pointer = register;
        if values.is_empty() {
            return;
        }
        let previous_voltage = self.word(CHARGE_VOLTAGE);
        let mut address = register;
        for &value in values {
            if !self.read_only[usize::from(address)] {
                self.memory[usize::from(address)] = value;
            }
            address = address.wrapping_add(1);
        }
        if usize::from(register) == CHARGE_VOLTAGE && values.len() == 2 {
            match self.word(CHARGE_VOLTAGE) {
                0 => {
                    self.set_word(CHARGE_VOLTAGE, previous_voltage);
                    self.set_word(CHARGE_CURRENT, 0);
                }
                raw => self.set_word(CHARGE_VOLTAGE, raw.clamp(5_000, 23_000) & !0b11),
            }
        }
    }

    fn read(&mut self, buffer: &mut [u8]) {
        for byte in buffer {
            *byte = self.memory[usize::from(self.pointer)];
            self.pointer = self.pointer.wrapping_add(1);
        }
    }
}

/// Đồng hồ pin theo chuẩn Smart Battery (SBS) ở mức lệnh SMBus: đọc word ở mã
/// lệnh 0x00–0x23, chuỗi (0x20–0x22) theo kiểu *block read* (byte độ dài đứng
/// trước). Đủ để chạy driver SBS thật như `bq40z50-rx`.
pub struct SbsBattery {
    words: [u16; 0x24],
    command: u8,
}

impl SbsBattery {
    pub const ADDRESS: u8 = 0x0B;
    pub const MANUFACTURER: &'static str = "Texas Instruments";
    pub const DEVICE_NAME: &'static str = "bq40z50";
    pub const CHEMISTRY: &'static str = "LION";

    /// Đặt giá trị một word (ví dụ để giả lập cờ trong BatteryStatus 0x16).
    pub fn with_word(mut self, command: u8, value: u16) -> Self {
        if let Some(word) = self.words.get_mut(usize::from(command)) {
            *word = value;
        }
        self
    }
}

impl Default for SbsBattery {
    fn default() -> Self {
        let battery = Self {
            words: [0; 0x24],
            command: 0,
        };
        battery
            .with_word(0x08, 2_982) // Temperature, 0,1 K
            .with_word(0x09, 14_812) // Voltage, mV
            .with_word(0x0A, (-1_820_i16) as u16) // Current, mA
            .with_word(0x0D, 62) // RelativeStateOfCharge, %
            .with_word(0x0F, 2_976) // RemainingCapacity, mAh
            .with_word(0x10, 4_800) // FullChargeCapacity, mAh
            .with_word(0x11, 98) // RunTimeToEmpty, phút
            .with_word(0x13, u16::MAX) // AverageTimeToFull: không áp dụng
            .with_word(0x16, 0x00C0) // BatteryStatus: INIT | DSG
            .with_word(0x17, 112) // CycleCount
            .with_word(0x18, 5_000) // DesignCapacity, mAh
            .with_word(0x19, 14_400) // DesignVoltage, mV
            .with_word(0x1C, 1) // SerialNumber
    }
}

impl I2cDevice for SbsBattery {
    fn write(&mut self, data: &[u8]) {
        if let Some(&command) = data.first() {
            self.command = command;
        }
    }

    fn read(&mut self, buffer: &mut [u8]) {
        let text = match self.command {
            0x20 => Some(Self::MANUFACTURER),
            0x21 => Some(Self::DEVICE_NAME),
            0x22 => Some(Self::CHEMISTRY),
            _ => None,
        };
        buffer.fill(0xFF); // chủ đọc quá dữ liệu thì thấy bus thả nổi
        if let Some(text) = text {
            let block = std::iter::once(text.len() as u8).chain(text.bytes());
            for (slot, byte) in buffer.iter_mut().zip(block) {
                *slot = byte;
            }
        } else if let Some(word) = self.words.get(usize::from(self.command)) {
            for (slot, byte) in buffer.iter_mut().zip(word.to_le_bytes()) {
                *slot = byte;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read16(bus: &mut SimI2cBus, register: u8) -> u16 {
        let mut buffer = [0; 2];
        I2c::write_read(bus, 0x6B, &[register], &mut buffer).unwrap();
        u16::from_le_bytes(buffer)
    }

    #[test]
    fn reset_values_and_ids_match_the_register_map() {
        let mut bus = SimI2cBus::bq25773();
        let mut ids = [0; 2];
        I2c::write_read(&mut bus, 0x6B, &[0x2E], &mut ids).unwrap();
        assert_eq!(ids, [0x40, 0x09]);
    }

    #[test]
    fn read_only_registers_ignore_writes_and_unknown_address_nacks() {
        let mut bus = SimI2cBus::bq25773();
        I2c::write(&mut bus, 0x6B, &[0x2E, 0x00]).unwrap();
        let mut id = [0];
        I2c::write_read(&mut bus, 0x6B, &[0x2E], &mut id).unwrap();
        assert_eq!(id, [0x40]);
        assert_eq!(I2c::write(&mut bus, 0x0B, &[0]), Err(BusError::Nack));
    }

    #[test]
    fn zero_charge_voltage_disables_charge_current_instead() {
        let mut bus = SimI2cBus::bq25773();
        I2c::write(&mut bus, 0x6B, &[0x04, 0x38, 0x31]).unwrap(); // 12600 mV
        I2c::write(&mut bus, 0x6B, &[0x02, 0xD0, 0x07]).unwrap();
        I2c::write(&mut bus, 0x6B, &[0x04, 0x00, 0x00]).unwrap();
        assert_eq!(read16(&mut bus, 0x04), 12_600);
        assert_eq!(read16(&mut bus, 0x02), 0);
    }
}
