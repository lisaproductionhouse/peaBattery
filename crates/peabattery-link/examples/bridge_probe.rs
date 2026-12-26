//! Công cụ dòng lệnh để thử board thật trước khi có adapter chip:
//!
//! ```text
//! cargo run -p peabattery-link --example bridge_probe                # liệt kê cổng
//! cargo run -p peabattery-link --example bridge_probe -- /dev/ttyACM0
//! ```
//!
//! Bắt tay, in giới hạn của board, quét I²C, và nếu thấy thiết bị ở 0x0B (địa
//! chỉ SMBus chuẩn của Smart Battery) thì đọc điện áp pack (chỉ đọc, không ghi
//! gì) để xác nhận có nói chuyện được với đồng hồ pin.

use embedded_hal::i2c::I2c;
use peabattery_core::{Backend, Endpoint};
use peabattery_link::{SERIAL_BACKEND_ID, SerialBridgeBackend};

/// SMBus command 0x09 = Voltage trong chuẩn Smart Battery.
const SBS_VOLTAGE: u8 = 0x09;
/// Địa chỉ 7-bit chuẩn của một Smart Battery (BQ40Z50 bao gồm).
const SBS_GAUGE_ADDRESS: u8 = 0x0B;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let backend = SerialBridgeBackend;
    let Some(path) = std::env::args().nth(1) else {
        for endpoint in backend.enumerate()? {
            println!("{}", endpoint.label);
        }
        return Ok(());
    };
    let endpoint = Endpoint {
        backend: SERIAL_BACKEND_ID,
        path,
        label: String::new(),
    };
    let mut opened = backend.open(&endpoint)?;
    for item in &opened.details {
        println!("{}: {}", item.label, item.value);
    }
    let found = opened.bus.scan()?;
    println!(
        "I2C: {}",
        found
            .iter()
            .map(|a| format!("0x{a:02X}"))
            .collect::<Vec<_>>()
            .join(" ")
    );
    if found.contains(&SBS_GAUGE_ADDRESS) {
        let mut raw = [0_u8; 2];
        opened
            .bus
            .write_read(SBS_GAUGE_ADDRESS, &[SBS_VOLTAGE], &mut raw)?;
        println!("0x0B: Voltage = {} mV", u16::from_le_bytes(raw));
    }
    Ok(())
}
