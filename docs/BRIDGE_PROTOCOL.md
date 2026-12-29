# Giao thức cầu nối (phiên bản 1)

Cho mọi board chạy firmware. Tham chiếu: `crates/peabattery-proto`. Cổng nối tiếp 115200 8N1 (USB CDC bỏ qua
baud). Mỗi lúc một yêu cầu.

## Khung

`COBS( kind, seq, body…, crc16_lo, crc16_hi )  0x00`

CRC-16/CCITT-FALSE (đa thức 0x1021, khởi tạo 0xFFFF) trên `kind … body`; `crc16("123456789") = 0x29B1`.
Body tối đa 240 byte. Board nhỏ được phép đệm ít hơn, miễn đủ cho giới hạn nó tự báo.

## Thông điệp

| kind | Tên | Body |
|---|---|---|
| 0x01 | HELLO | `protocol_version` |
| 0x81 | HELLO_OK | `version, fw_major, fw_minor, fw_patch, flags, max_write:u16le, max_read:u16le, name_len, name[≤16]` |
| 0x10 | TRANSFER | `address(7-bit), n(1..4), n × (op: 0=ghi 1=đọc, len), dữ liệu ghi nối tiếp` |
| 0x90 | TRANSFER_RESULT | `status, dữ liệu đọc nối tiếp` (dữ liệu chỉ khi status = 0) |
| 0xFF | ERROR | `code` (1 = không hiểu kind) |

`flags` bit 0: hỗ trợ repeated start. `status`: 0 OK, 1 NACK, 2 lỗi bus, 3 mất arbitration, 4 yêu cầu sai hoặc
quá giới hạn, 5 khác. Phản hồi mang cùng `seq`.

## Quy tắc cho firmware

1. Gom byte đến `0x00`; khung quá dài hoặc sai CRC thì **im lặng** bỏ.
2. Một TRANSFER = **một** giao dịch I²C, repeated start giữa ghi và đọc; không tách, không tự gửi lại.
3. Báo giới hạn thật; vượt thì trả status 4, **không cắt cụt**.
4. Không in log ra cùng cổng.

## Quy tắc phía PC

Gửi `0x00` rồi HELLO lặp lại mỗi 300 ms, tối đa 4 s. Chờ mỗi giao dịch 500 ms. Bỏ phản hồi có `seq` cũ. Không tự
gửi lại giao dịch: phản hồi mất không có nghĩa là lệnh ghi chưa xảy ra.

## Ghi chú theo board

| Board | Cách nối với PC | Lưu ý |
|---|---|---|
| ESP32-C3 | USB Serial/JTAG | 3,3 V. Firmware: `firmware/esp32c3-bridge`. |
| ESP32 (đời đầu) | UART qua chip USB-UART | Cùng giao thức, cùng backend. |
| Arduino Uno | USB-UART trên board | `Wire` đệm **32 byte** (tính cả byte địa chỉ thanh ghi) → báo `max_write = max_read = 32`; dùng `endTransmission(false)`; reset khi mở cổng (host đã chờ). **Logic 5 V**: Uno chạy I²C ở 5 V; nhiều IC quản lý pin dùng mức thấp hơn (1,2–3,3 V) nên có thể cần mạch dịch mức — mức điện áp I²C thật của BQ40Z50 chưa được xác nhận trong dự án này (xem giả định A2 trong ARCHITECTURE.md), đừng nối thẳng cho đến khi kiểm tra datasheet hoặc đo thử. |
| CP2112 | USB HID | **Không** dùng giao thức này — đã có backend riêng, `peabattery-cp2112`, nói thẳng giao thức HID cố định của Silicon Labs (AN495). Ghi ≤ 61 byte, ghi-trước-đọc ≤ 16, đọc ≤ 512; repeated start chỉ có từ bản cứng > 1. Trên Linux cần rule udev cho `/dev/hidraw*` (xem README) hoặc sẽ gặp lỗi quyền truy cập. |
