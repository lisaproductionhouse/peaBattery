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
| 0x20 | INFO | rỗng (mở rộng, xem dưới) |
| 0xA0 | INFO_OK | văn bản UTF-8, mỗi dòng một mục `khoá=giá trị` |
| 0x21 | MODE | rỗng = hỏi; `mode` (1 byte) = đổi (mở rộng, xem dưới) |
| 0xA1 | MODE_RESULT | `result, mode, flags` |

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

## Mở rộng (không bắt buộc)

Board không hỗ trợ một kind thì trả `ERROR` code 1: app ẩn tính năng đó, không coi là lỗi kết nối.
HELLO, TRANSFER và `protocol_version` = 1 không đổi.

### INFO (0x20)

Thông tin để hiển thị "Chi tiết thiết bị", bỏ qua khoá lạ. ESP32-C3 gửi `fw`, `mac`, `uptime_s`, `mode`,
`wifi` (`disabled` / `off` / `connecting` / `connected`), `ip`, `rssi`, `host`, `ssid`...

### MODE (0x21): chế độ `usb_only` / `wifi`

Có trên ESP32-C3 từ firmware 0.3.0.

| `mode` | Tên | Mạch làm gì |
|---|---|---|
| 0 | `usb_only` | chỉ USB, không bật radio Wi-Fi (mạch mát hơn) |
| 1 | `wifi` | USB và Wi-Fi/TCP cùng lúc, radio dùng Modem Sleep |

- `MODE` body rỗng = hỏi. Body 1 byte = đổi sang `mode` đó.
- `MODE_RESULT` luôn 3 byte: `result, mode, flags`. `mode` là chế độ đang chạy; riêng `result = 1` là chế độ
  sắp chuyển sang. `flags` bit 0: đã cấu hình Wi-Fi (chưa thì không chọn được `wifi`); bit khác bỏ qua.

| `result` | Nghĩa | App làm gì |
|---|---|---|
| 0 | không đổi (câu hỏi, hoặc đã đúng chế độ) | hiển thị `mode` |
| 1 | đã lưu, mạch sẽ khởi động lại | làm theo "Sau khi đổi" |
| 2 | yêu cầu sai (giá trị lạ, body dài hơn 1 byte) | lỗi phía app |
| 3 | đổi chế độ chỉ nhận qua USB | yêu cầu người dùng cắm cáp USB |
| 4 | chưa cấu hình Wi-Fi | hướng dẫn cấu hình Wi-Fi (`tools/flash.py`) |
| 5 | mạch không ghi được flash | báo lỗi, chế độ giữ nguyên |

- **Chỉ đổi được qua USB.** Qua TCP chỉ hỏi được: chuyển sang `usb_only` từ xa thì không gọi lại được mạch,
  mà cổng TCP lại không có mật khẩu.
- Chế độ đã chọn nằm trong flash, giữ qua mất điện. Nạp lại cấu hình bằng `tools/flash.py` thì quay về theo
  `bridge.conf` (khoá `mode`; không đặt thì là `wifi` khi có `wifi_ssid`).
- Chờ `MODE_RESULT` tối đa **2 s** (mạch ghi flash xong mới trả lời).
- **Sau khi đổi** (`result = 1`): mạch khởi động lại khoảng 0,1 s sau khi trả lời. PC đóng cổng, chờ 1 s, mở
  lại (cổng USB có thể biến mất một lúc; thử lại tối đa 15 s), bắt tay HELLO như thường rồi gửi `MODE` rỗng để
  xác nhận. Không nhận được `MODE_RESULT` cũng làm như vậy thay vì gửi lại ngay.

## Ghi chú theo board

| Board | Cách nối với PC | Lưu ý |
|---|---|---|
| ESP32-C3 | USB Serial/JTAG, Wi-Fi/TCP | 3,3 V. Firmware: `firmware/esp32c3-bridge`. Có `MODE`; phần Wi-Fi xem `APP_WIFI.md`. |
| RP2040 bản mini | USB CDC | 3,3 V, không có Wi-Fi nên không có `MODE`. Firmware: `firmware/rp2040-bridge`. |
| ESP32 (đời đầu) | UART qua chip USB-UART | Cùng giao thức, cùng backend. |
| Arduino Uno | USB-UART trên board | `Wire` đệm **32 byte** (tính cả byte địa chỉ thanh ghi) → báo `max_write = max_read = 32`; dùng `endTransmission(false)`; reset khi mở cổng (host đã chờ). **Logic 5 V**: BQ25773 dùng mức tham chiếu I²C 1,2–3,3 V (tối đa tuyệt đối 5,5 V) — dùng mạch dịch mức, đừng nối thẳng. |
| CP2112 | USB HID | **Không** dùng giao thức này; cần backend riêng. Ghi ≤ 61 byte, ghi-trước-đọc ≤ 16, đọc ≤ 512, không truyền được 0 byte — diễn tả bằng `TransportCaps`. |
