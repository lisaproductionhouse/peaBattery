//! Sinh từ `device.ddsl` của crate `bq25773` 0.3.0 (bản đồ thanh ghi BQ25773).
//! Mỗi dòng: (địa chỉ, số byte, giá trị sau cấp nguồn, chỉ đọc).

pub(crate) const REGISTERS: [(u8, u8, u16, bool); 37] = [
    (0x00, 2, 0xE70E, false), // CHARGE_OPTION_0
    (0x02, 2, 0x0000, false), // CHARGE_CURRENT
    (0x04, 2, 0x0000, false), // CHARGE_VOLTAGE
    (0x06, 2, 0x0320, false), // IIN_HOST
    (0x08, 2, 0x0280, false), // VINDPM
    (0x0A, 2, 0x01E0, false), // OTG_CURRENT
    (0x0C, 2, 0x03E8, false), // OTG_VOLTAGE
    (0x0E, 2, 0x0528, false), // VSYS_MIN
    (0x10, 2, 0x3020, false), // CHARGE_PROFILE
    (0x12, 2, 0x6C6C, false), // GATE_DRIVE
    (0x14, 2, 0x0685, false), // CHARGE_OPTION_5
    (0x16, 2, 0x01C2, false), // AUTO_CHARGE
    (0x18, 2, 0x0000, true),  // CHARGER_STATUS_0
    (0x1A, 2, 0x0000, true),  // ADC_VBAT
    (0x1C, 2, 0x0000, true),  // ADC_PSYS
    (0x1E, 2, 0x0000, true),  // ADC_CMPIN_TR
    (0x20, 2, 0x0000, false), // CHARGER_STATUS_1
    (0x22, 2, 0x3800, false), // PROCHOT_STATUS_REG
    (0x24, 2, 0x0320, true),  // IIN_DPM
    (0x26, 2, 0x0000, true),  // ADC_VBUS
    (0x28, 2, 0x0000, true),  // ADC_IBAT
    (0x2A, 2, 0x0000, true),  // ADC_IIN
    (0x2C, 2, 0x0000, true),  // ADC_VSYS
    (0x2E, 1, 0x0040, true),  // MANUFACTURE_ID
    (0x2F, 1, 0x0009, true),  // DEVICE_ID
    (0x30, 2, 0x3201, false), // CHARGE_OPTION_1
    (0x32, 2, 0x00B7, false), // CHARGE_OPTION_2
    (0x34, 2, 0x0534, false), // CHARGE_OPTION_3
    (0x36, 2, 0x4A39, false), // PROCHOT_OPTION_0
    (0x38, 2, 0x41A0, false), // PROCHOT_OPTION_1
    (0x3A, 2, 0x9000, false), // ADC_OPTION
    (0x3C, 2, 0x0048, false), // CHARGE_OPTION_4
    (0x3E, 2, 0x0024, false), // VMIN_ACTIVE_PROTECTION
    (0x60, 2, 0x0000, true),  // AUTOTUNE_READ
    (0x62, 2, 0xC8C8, false), // AUTOTUNE_FORCE
    (0x64, 2, 0x00C7, false), // GM_ADJUST_FORCE
    (0x80, 2, 0x0013, false), // VIRTUAL_CONTROL
];
