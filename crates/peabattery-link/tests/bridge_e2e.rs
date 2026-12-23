//! Xuyên suốt: driver `bq25773` thật → BusHandle → BridgeClient → giao thức →
//! "firmware" (Server) → BQ25773 mô phỏng mức thanh ghi.

use std::thread;
use std::time::Duration;

use bq25773::Bq25773;
use embedded_batteries_async::charger::Charger;
use embedded_hal::i2c::I2c;
use peabattery_core::{BusError, BusHandle, TransportCaps};
use peabattery_link::{BridgeClient, MemoryLink, serve};
use peabattery_proto::codec::{MAX_FRAME, MAX_RAW, decode_frame, encode_frame};
use peabattery_proto::message::{BoardInfo, encode_hello_ok, kind};
use peabattery_proto::server::Server;
use peabattery_sim::i2c::SimI2cBus;
use pollster::block_on;

const ESP32_C3: BoardInfo<'static> = BoardInfo {
    name: "ESP32-C3 (sim)",
    firmware: [0, 1, 0],
    max_write: 200,
    max_read: 200,
    repeated_start: true,
};

/// Giới hạn như thư viện `Wire` của Arduino Uno.
const UNO: BoardInfo<'static> = BoardInfo {
    name: "Arduino Uno (sim)",
    max_write: 32,
    max_read: 32,
    ..ESP32_C3
};

fn board(info: BoardInfo<'static>) -> (BridgeClient<MemoryLink>, thread::JoinHandle<()>) {
    let (host, device) = MemoryLink::pair();
    let firmware = thread::spawn(move || {
        serve(device, &mut SimI2cBus::bq25773(), Server::new(info)).unwrap();
    });
    (
        BridgeClient::connect(host, Duration::from_secs(1)).unwrap(),
        firmware,
    )
}

#[test]
fn real_bq25773_driver_works_through_the_bridge() {
    let (client, firmware) = board(ESP32_C3);
    assert_eq!(client.info().board, "ESP32-C3 (sim)");
    let bus = BusHandle::new(client);
    let mut charger = Bq25773::new(bus.clone());

    let id = block_on(charger.device.manufacture_id().read_async()).unwrap();
    assert_eq!(id.manufacture_id(), 0x40);
    let id = block_on(charger.device.device_id().read_async()).unwrap();
    assert_eq!(id.device_id(), 0x09);

    assert_eq!(block_on(charger.charging_voltage(16_800)).unwrap(), 16_800);
    assert_eq!(block_on(charger.charging_current(2_000)).unwrap(), 2_000);
    assert_eq!(block_on(charger.get_charging_current()).unwrap(), 2_000);
    // Quirk của chip: ghi 0 V không đổi điện áp mà tắt dòng sạc.
    assert_eq!(block_on(charger.charging_voltage(0)).unwrap(), 16_800);
    assert_eq!(block_on(charger.get_charging_current()).unwrap(), 0);

    assert_eq!(bus.scan().unwrap(), [0x6B]);
    drop((charger, bus));
    firmware.join().unwrap();
}

#[test]
fn small_board_limits_are_enforced_before_sending() {
    let (client, firmware) = board(UNO);
    let mut bus = BusHandle::new(client);
    assert_eq!(bus.capabilities().max_write, 32);

    let mut block = [0x02; 34];
    assert_eq!(bus.write(0x6B, &block), Err(BusError::Unsupported));
    let mut current = [0; 2];
    bus.write_read(0x6B, &[0x02], &mut current).unwrap();
    assert_eq!(current, [0, 0], "oversized write must not reach the chip");

    block[0] = 0x02;
    assert!(bus.write(0x6B, &block[..3]).is_ok());
    drop(bus);
    firmware.join().unwrap();
}

#[test]
fn lost_and_late_replies_do_not_desynchronize() {
    let (host, mut device) = MemoryLink::pair();
    // Board lỗi: nuốt giao dịch đầu; ở giao dịch hai gửi trước phản hồi cũ (seq sai).
    let firmware = thread::spawn(move || {
        use std::io::{Read, Write};
        let mut pending = Vec::new();
        let mut server = Server::new(ESP32_C3);
        let mut transfers = 0;
        let mut chunk = [0; 64];
        while let Ok(n) = device.read(&mut chunk) {
            if n == 0 {
                break;
            }
            pending.extend_from_slice(&chunk[..n]);
            while let Some(end) = pending.iter().position(|&b| b == 0) {
                let frame: Vec<u8> = pending.drain(..=end).collect();
                let mut scratch = [0; MAX_RAW];
                let Some(request) = decode_frame(&frame[..frame.len() - 1], &mut scratch) else {
                    continue;
                };
                if request.kind == kind::HELLO {
                    let mut body = [0; 64];
                    let len = encode_hello_ok(&ESP32_C3, &mut body).unwrap();
                    let mut wire = [0; MAX_FRAME];
                    let len = encode_frame(kind::HELLO_OK, request.seq, &body[..len], &mut wire);
                    device.write_all(&wire[..len.unwrap()]).unwrap();
                    continue;
                }
                transfers += 1;
                if transfers == 1 {
                    continue;
                }
                let mut stale = [0; MAX_FRAME];
                let len = encode_frame(kind::TRANSFER_RESULT, request.seq - 1, &[1], &mut stale);
                device.write_all(&stale[..len.unwrap()]).unwrap();
                let mut reply = [0; MAX_FRAME];
                let len = server.handle_frame(
                    &mut SimI2cBus::bq25773(),
                    &frame[..frame.len() - 1],
                    &mut reply,
                );
                device.write_all(&reply[..len.unwrap()]).unwrap();
            }
        }
    });

    let mut client = BridgeClient::connect(host, Duration::from_secs(1)).unwrap();
    client.set_timeout(Duration::from_millis(200));
    let mut bus = BusHandle::new(client);
    let mut id = [0];
    assert_eq!(
        bus.write_read(0x6B, &[0x2E], &mut id),
        Err(BusError::Timeout)
    );
    bus.write_read(0x6B, &[0x2E], &mut id).unwrap();
    assert_eq!(id, [0x40]);
    assert_eq!(
        bus.capabilities(),
        TransportCaps {
            max_write: 200,
            max_write_before_read: 200,
            max_read: 200,
            repeated_start: true
        }
    );
    drop(bus);
    firmware.join().unwrap();
}
