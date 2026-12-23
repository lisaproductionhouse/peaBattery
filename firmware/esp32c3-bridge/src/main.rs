//! USB Serial/JTAG ↔ I2C0. Toàn bộ logic giao thức nằm trong `peabattery-proto`.

#![no_std]
#![no_main]

use esp_backtrace as _;
use esp_hal::i2c::master::{Config as I2cConfig, I2c};
use esp_hal::usb::usb_serial_jtag::{Config as UsbConfig, UsbSerialJtag};
use peabattery_proto::codec::MAX_FRAME;
use peabattery_proto::message::BoardInfo;
use peabattery_proto::server::Server;

esp_bootloader_esp_idf::esp_app_desc!();

const BOARD: BoardInfo<'static> = BoardInfo {
    name: "ESP32-C3",
    firmware: [0, 1, 0],
    max_write: 200,
    max_read: 200,
    repeated_start: true,
};

#[esp_hal::main]
fn main() -> ! {
    let peripherals = esp_hal::init(esp_hal::Config::default());
    // 100 kHz (mặc định). SDA = GPIO4, SCL = GPIO5, kéo lên 3,3 V bằng điện trở ngoài.
    let mut i2c = I2c::new(peripherals.I2C0, I2cConfig::default())
        .expect("I2C config")
        .with_sda(peripherals.GPIO4)
        .with_scl(peripherals.GPIO5);
    // ESP32-C3: D+ = GPIO19, D- = GPIO18.
    let mut usb = UsbSerialJtag::new(
        peripherals.USB_DEVICE,
        peripherals.GPIO19,
        peripherals.GPIO18,
        UsbConfig::default(),
    )
    .expect("USB pins");

    let mut server = Server::new(BOARD);
    let mut frame = [0_u8; MAX_FRAME];
    let mut reply = [0_u8; MAX_FRAME];
    let mut chunk = [0_u8; 64];
    let (mut len, mut overflowed) = (0, false);
    loop {
        // Hết giờ khi host không gửi gì là bình thường.
        let Ok(received) = usb.read(&mut chunk) else {
            continue;
        };
        for &byte in &chunk[..received] {
            if byte != 0 {
                if len < frame.len() {
                    frame[len] = byte;
                    len += 1;
                } else {
                    overflowed = true;
                }
                continue;
            }
            if len > 0
                && !overflowed
                && let Some(total) = server.handle_frame(&mut i2c, &frame[..len], &mut reply)
            {
                let mut rest = &reply[..total];
                while !rest.is_empty() {
                    match usb.write(rest) {
                        Ok(written) => rest = &rest[written..],
                        Err(_) => break,
                    }
                }
                let _ = usb.flush();
            }
            (len, overflowed) = (0, false);
        }
    }
}
