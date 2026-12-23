//! Công cụ dòng lệnh để thử board thật trước khi có adapter chip:
//!
//! ```text
//! cargo run -p peabattery-link --example bridge_probe                # liệt kê cổng
//! cargo run -p peabattery-link --example bridge_probe -- /dev/ttyACM0
//! ```
//!
//! Bắt tay, in giới hạn của board, quét I²C, và nếu thấy thiết bị ở 0x6B thì đọc
//! MANUFACTURE_ID/DEVICE_ID của BQ25773 (chỉ đọc, không ghi gì).

use embedded_hal::i2c::I2c;
use peabattery_core::{Backend, Endpoint};
use peabattery_link::{SERIAL_BACKEND_ID, SerialBridgeBackend};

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
    if found.contains(&0x6B) {
        let mut ids = [0_u8; 2];
        opened.bus.write_read(0x6B, &[0x2E], &mut ids)?;
        println!(
            "0x6B: MANUFACTURE_ID=0x{:02X} DEVICE_ID=0x{:02X}",
            ids[0], ids[1]
        );
    }
    Ok(())
}
