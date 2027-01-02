//! Thiết bị I²C mô phỏng ở **mức thanh ghi/lệnh**: chạy được *driver thật* của
//! chip trên nó (trực tiếp hoặc qua cầu nối mô phỏng), không cần mạch.

use embedded_hal::i2c::{ErrorType, I2c, Operation};
use peabattery_core::{BusError, I2cTransport, TransportCaps};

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

    /// Bus có sẵn một đồng hồ pin SBS ở địa chỉ 0x0B.
    pub fn bq40z50() -> Self {
        Self::default().with_device(Bq40z50Gauge::ADDRESS, Bq40z50Gauge::default())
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

/// Đồng hồ pin theo chuẩn Smart Battery (SBS) ở mức lệnh SMBus, đủ để chạy
/// driver SBS thật (`bq40z50-rx`):
///
/// - Lệnh word chuẩn (0x00–0x3F): ghi/đọc 2 byte trực tiếp tại một con trỏ lệnh
///   tự tăng, không byte độ dài — đúng cách `bq40z50-rx` 0.9.0 truy cập (xem
///   `AsyncRegisterInterface` trong mã nguồn của nó).
/// - Chuỗi (0x20–0x22): *block read* có byte độ dài đứng trước, theo quy ước
///   SBS cho dữ liệu dạng chuỗi.
/// - Thanh ghi mở rộng 32-bit (SafetyStatus 0x51, PfStatus 0x53,
///   OperationStatus 0x54): đọc trực tiếp 4 byte, cũng không byte độ dài.
/// - `ManufacturerBlockAccess` (0x44): chỉ cài đúng phần cần cho bảo mật — lệnh
///   `Seal` (subcommand 0x0044) và cơ chế gửi khoá 2-word mà `unseal_fg`/
///   `send_access_key` của driver dùng cho cả Unseal lẫn Full Access. **Cách
///   nhận diện "hai word liên tiếp là một khoá" ở đây là suy luận hợp lý của
///   peaBattery để mô phỏng, không phải tài liệu nội bộ của TI** — cần xác
///   nhận lại hành vi này trên phần cứng thật.
pub struct Bq40z50Gauge {
    words: [u16; 0x40],
    command: u8,
    sec: u8, // 0=Reserved 1=FullAccess 2=Unsealed 3=Sealed — khớp OperationStatus.SEC
    /// Toàn bộ 32 bit của OperationStatus, trừ SEC (bit 8..10, ghi đè bởi
    /// `self.sec` lúc đọc — xem `with_operation_status`).
    operation_status: u32,
    safety_status: u32,
    pf_status: u32,
    unseal_key: [u16; 2],
    full_access_key: [u16; 2],
    pending_key_word: Option<u16>,
}

const MAC_CMD: u8 = 0x44;
const MAC_SEAL: u16 = 0x0030;
const REG_SAFETY_STATUS: u8 = 0x51;
const REG_PF_STATUS: u8 = 0x53;
const REG_OPERATION_STATUS: u8 = 0x54;

impl Bq40z50Gauge {
    pub const ADDRESS: u8 = 0x0B;
    pub const MANUFACTURER: &'static str = "Texas Instruments";
    pub const DEVICE_NAME: &'static str = "bq40z50";
    pub const CHEMISTRY: &'static str = "LION";

    /// Đặt giá trị một word thường (SBS 0x00–0x3F, ví dụ CellVoltage1 = 0x3F).
    pub fn with_word(mut self, command: u8, value: u16) -> Self {
        if let Some(word) = self.words.get_mut(usize::from(command)) {
            *word = value;
        }
        self
    }

    /// Đặt khoá Unseal/Full Access của thiết bị giả lập này (mặc định khớp
    /// [`crate::gauge::DEMO_UNSEAL_KEY`]/[`crate::gauge::DEMO_FULL_ACCESS_KEY`]).
    pub fn with_keys(mut self, unseal: [u16; 2], full_access: [u16; 2]) -> Self {
        self.unseal_key = unseal;
        self.full_access_key = full_access;
        self
    }

    /// Đặt các bit khác của OperationStatus (0x54) ngoài SEC — SEC luôn do
    /// `self.sec` quyết định lúc đọc, bất kể đặt gì ở đây.
    pub fn with_operation_status(mut self, bits: u32) -> Self {
        self.operation_status = bits;
        self
    }

    pub fn with_safety_status(mut self, bits: u32) -> Self {
        self.safety_status = bits;
        self
    }

    pub fn with_pf_status(mut self, bits: u32) -> Self {
        self.pf_status = bits;
        self
    }

    fn security_state(&self) -> u8 {
        self.sec
    }

    fn write_word(&mut self, command: u8, value: u16) {
        if let Some(word) = self.words.get_mut(usize::from(command)) {
            *word = value;
        }
    }

    /// Một word được ghi vào MAC (0x44). Trả `true` nếu đó là một subcommand
    /// "biết trước" (xử lý ngay), `false` nếu có thể là một nửa khoá bảo mật.
    fn handle_mac_subcommand(&mut self, subcommand: u16) -> bool {
        match subcommand {
            MAC_SEAL => {
                self.sec = 3; // Sealed
                self.pending_key_word = None;
                true
            }
            _ => false,
        }
    }

    fn handle_mac_write(&mut self, subcommand: u16) {
        if self.handle_mac_subcommand(subcommand) {
            return;
        }
        match self.pending_key_word.take() {
            None => self.pending_key_word = Some(subcommand), // chờ word thứ hai
            Some(lower) => {
                let key = [lower, subcommand];
                self.sec = match self.sec {
                    3 if key == self.unseal_key => 2,      // Sealed → Unsealed
                    2 if key == self.full_access_key => 1, // Unsealed → FullAccess
                    other => other,                        // khoá sai: giữ nguyên
                };
            }
        }
    }
}

impl Default for Bq40z50Gauge {
    fn default() -> Self {
        let mut battery = Self {
            words: [0; 0x40],
            command: 0,
            sec: 3, // Sealed khi mới cấp nguồn
            operation_status: 0,
            safety_status: 0,
            pf_status: 0,
            unseal_key: crate::gauge::DEMO_UNSEAL_KEY,
            full_access_key: crate::gauge::DEMO_FULL_ACCESS_KEY,
            pending_key_word: None,
        };
        battery.write_word(0x08, 2_982); // Temperature, 0,1 K
        battery.write_word(0x09, 14_812); // Voltage, mV
        battery.write_word(0x0A, (-1_820_i16) as u16); // Current, mA
        battery.write_word(0x0D, 62); // RelativeStateOfCharge, %
        battery.write_word(0x0F, 2_976); // RemainingCapacity, mAh
        battery.write_word(0x10, 4_800); // FullChargeCapacity, mAh
        battery.write_word(0x11, 98); // RunTimeToEmpty, phút
        battery.write_word(0x13, u16::MAX); // AverageTimeToFull: không áp dụng
        battery.write_word(0x16, 0x00C0); // BatteryStatus: INIT | DSG
        battery.write_word(0x17, 112); // CycleCount
        battery.write_word(0x18, 5_000); // DesignCapacity, mAh
        battery.write_word(0x19, 14_400); // DesignVoltage, mV
        battery.write_word(0x1C, 1); // SerialNumber
        battery.write_word(0x3C, 3_695); // CellVoltage4, mV
        battery.write_word(0x3D, 3_705); // CellVoltage3, mV
        battery.write_word(0x3E, 3_700); // CellVoltage2, mV
        battery.write_word(0x3F, 3_712); // CellVoltage1, mV
        battery
    }
}

/// Ghi `value` (little-endian — đúng cách các field_set `bits: [u8;4]` của
/// `device-driver` đọc, khớp quy ước SMBus/SBS) vào `buffer`, cắt theo độ dài
/// `buffer` thật sự có.
fn fill_le(buffer: &mut [u8], value: u32) {
    let bytes = value.to_le_bytes();
    let n = buffer.len().min(bytes.len());
    buffer[..n].copy_from_slice(&bytes[..n]);
}

impl I2cDevice for Bq40z50Gauge {
    fn write(&mut self, data: &[u8]) {
        let Some((&command, rest)) = data.split_first() else {
            return;
        };
        self.command = command;
        if command == MAC_CMD {
            // [0x44, len=2, subcmd_lsb, subcmd_msb] — len chỉ con số cố định ở
            // driver này nên không cần đọc lại, chỉ cần 2 byte dữ liệu cuối.
            if let [_len, lsb, msb] = *rest {
                self.handle_mac_write(u16::from_le_bytes([lsb, msb]));
            }
            return;
        }
        if rest.len() == 2 {
            self.write_word(command, u16::from_le_bytes([rest[0], rest[1]]));
        }
    }

    fn read(&mut self, buffer: &mut [u8]) {
        buffer.fill(0xFF); // chủ đọc quá dữ liệu thì thấy bus thả nổi
        match self.command {
            0x20..=0x22 => {
                let text = match self.command {
                    0x20 => Self::MANUFACTURER,
                    0x21 => Self::DEVICE_NAME,
                    _ => Self::CHEMISTRY,
                };
                let block = std::iter::once(text.len() as u8).chain(text.bytes());
                for (slot, byte) in buffer.iter_mut().zip(block) {
                    *slot = byte;
                }
            }
            REG_SAFETY_STATUS => fill_le(buffer, self.safety_status),
            REG_PF_STATUS => fill_le(buffer, self.pf_status),
            REG_OPERATION_STATUS => {
                // SEC nằm ở bit 8..10 (byte 1, bit 0..2) của thanh ghi 32-bit,
                // luôn lấy từ `self.sec` — đè lên bất cứ gì `with_operation_status`
                // đặt ở các bit đó.
                const SEC_MASK: u32 = 0b111 << 8;
                let bits =
                    (self.operation_status & !SEC_MASK) | (u32::from(self.security_state()) << 8);
                fill_le(buffer, bits);
            }
            MAC_CMD => {
                // Không có phản hồi MAC nào cần đọc lại trong tập lệnh hiện hỗ trợ
                // (Seal không trả dữ liệu; khoá cũng vậy) — để giá trị thả nổi.
            }
            _ => {
                if let Some(&word) = self.words.get(usize::from(self.command)) {
                    for (slot, byte) in buffer.iter_mut().zip(word.to_le_bytes()) {
                        *slot = byte;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read16(bus: &mut SimI2cBus, command: u8) -> u16 {
        let mut buffer = [0; 2];
        I2c::write_read(bus, Bq40z50Gauge::ADDRESS, &[command], &mut buffer).unwrap();
        u16::from_le_bytes(buffer)
    }

    fn operation_status_sec(bus: &mut SimI2cBus) -> u8 {
        let mut buffer = [0; 4];
        I2c::write_read(
            bus,
            Bq40z50Gauge::ADDRESS,
            &[REG_OPERATION_STATUS],
            &mut buffer,
        )
        .unwrap();
        buffer[1] & 0b111
    }

    fn send_key(bus: &mut SimI2cBus, word: u16) {
        I2c::write(
            bus,
            Bq40z50Gauge::ADDRESS,
            &[MAC_CMD, 2, word as u8, (word >> 8) as u8],
        )
        .unwrap();
    }

    #[test]
    fn reads_standard_words_and_block_strings() {
        let mut bus = SimI2cBus::bq40z50();
        assert_eq!(read16(&mut bus, 0x09), 14_812);
        assert_eq!(read16(&mut bus, 0x0A) as i16, -1_820);
        assert_eq!(read16(&mut bus, 0x3F), 3_712, "CellVoltage1");

        let mut name = [0_u8; 32];
        I2c::write_read(&mut bus, Bq40z50Gauge::ADDRESS, &[0x21], &mut name).unwrap();
        assert_eq!(usize::from(name[0]), Bq40z50Gauge::DEVICE_NAME.len());
        assert_eq!(
            &name[1..1 + usize::from(name[0])],
            Bq40z50Gauge::DEVICE_NAME.as_bytes()
        );
    }

    #[test]
    fn unknown_address_nacks() {
        assert_eq!(
            I2c::write(&mut SimI2cBus::bq40z50(), 0x10, &[0]),
            Err(BusError::Nack)
        );
    }

    #[test]
    fn starts_sealed_wrong_key_does_nothing_right_key_unseals_then_full_access() {
        let mut bus = SimI2cBus::bq40z50();
        assert_eq!(operation_status_sec(&mut bus), 3, "Sealed on power-up");

        send_key(&mut bus, 0);
        send_key(&mut bus, 0);
        assert_eq!(
            operation_status_sec(&mut bus),
            3,
            "wrong key must not change SEC"
        );

        let [lower, upper] = crate::gauge::DEMO_UNSEAL_KEY;
        send_key(&mut bus, lower);
        send_key(&mut bus, upper);
        assert_eq!(operation_status_sec(&mut bus), 2, "Unsealed");

        let [lower, upper] = crate::gauge::DEMO_FULL_ACCESS_KEY;
        send_key(&mut bus, lower);
        send_key(&mut bus, upper);
        assert_eq!(operation_status_sec(&mut bus), 1, "FullAccess");

        I2c::write(&mut bus, Bq40z50Gauge::ADDRESS, &[MAC_CMD, 2, 0x30, 0x00]).unwrap(); // Seal
        assert_eq!(
            operation_status_sec(&mut bus),
            3,
            "Seal always returns to Sealed"
        );
    }
}
