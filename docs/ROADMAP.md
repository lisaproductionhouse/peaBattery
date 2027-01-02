# Lộ trình

| # | Bước | Trạng thái | Xong khi |
|---|---|---|---|
| 1 | Nền móng: core, session, mô phỏng, UI | ✅ | — |
| 1b | Kiến trúc đa chip / đa board (giai đoạn còn hướng tới bộ sạc) | ✅ | — |
| 2 | Cầu nối: giao thức, backend nối tiếp, firmware ESP32-C3 (phía PC) | ✅ | `bridge_probe` bắt tay + quét I²C qua board giả độc lập |
| 2b | Đổi trọng tâm sang BQ40Z50: bỏ nhánh sạc, thêm bề mặt bảo mật (`SecurityControl`, `AccessMode::Control`) | ✅ | — |
| 3 | **Đọc dữ liệu pin + unseal/unlock BQ40Z50** | ✅ phần lõi | `peabattery-chip-bq40z50` đọc đúng số đo + cell + cờ, và chạy đúng luồng Sealed→Unsealed→FullAccess→Seal — trên thiết bị mô phỏng và qua cầu nối mô phỏng |
| 3b | Ô nhập khoá Unseal/Full Access thật trên UI khi nguồn không phải mô phỏng | ✅ mã, **chưa thử bằng mắt** | Gõ được khoá hex (tối đa 8 ký tự), Enter hoặc nút Gửi để gửi |
| 3d | Backend CP2112 (`peabattery-cp2112`), UI đổi thành "Mô phỏng \| Serial \| CP2112" | ✅ | Mở được CP2112, đọc đúng một pack BQ40Z50 thật qua nó |
| 3c | Thử trên phần cứng thật: CP2112 + pack BQ40Z50 | ✅ | CP2112 + pack HP HT03XL (BQ40Z551, 3 cell) — điện áp/dòng/SOC/dung lượng/chu kỳ/3 cell khớp một công cụ khác; 3 lỗi lộ ra đã sửa (xem ARCHITECTURE §7b) |
| 3e | Thử gửi khoá Unseal/Full Access thật (qua ô nhập của Bước 3b) trên pack đã có | | Mở được Unsealed/Full Access trên phần cứng thật, không chỉ mô phỏng |
| 3f | ESP32-C3 thật khi có board | | `bridge_probe` đọc đúng một pack qua ESP32-C3 |
| 3g | Tích hợp Wi-Fi/TCP phía app — kế hoạch chi tiết ở [WIFI_INTEGRATION_PLAN.md](WIFI_INTEGRATION_PLAN.md), theo board/firmware mới ở `BRIDGE_PROTOCOL.md`/`APP_WIFI.md` (bạn gửi lại cùng nội dung lần hai, ngày 02/01 — đối chiếu byte-for-byte, không đổi gì so với bản đã lên kế hoạch) | đang lên kế hoạch | (xem các bước con dưới) |
| 3g.1 | `peabattery-proto`: thêm kind `INFO`/`INFO_OK`/`MODE`/`MODE_RESULT` | ✅ phần mã hoá/giải mã thuần (17 test, `peabattery-proto`) | Còn lại: nối vào `Server`/`device::serve` để test qua mô phỏng — dời sang cùng lúc với 3g.3 (xem kế hoạch §3) |
| 3g.2 | **Chốt trước khi code:** tách `SessionEvent` thành trạng thái mạch/pin độc lập (đề xuất ở mục 2 của kế hoạch) | **vẫn chờ xác nhận** | — |
| 3g.3 | `peabattery-link`: `TcpLink`, `TcpBridgeBackend`, dò mDNS (`_peabms._tcp.local.`), tự nối lại có giãn cách | | Mở được qua `TcpListener` cục bộ, test như serial (không cần mạng thật) |
| 3g.4 | UI: nguồn "Wi-Fi", hai chỉ báo mạch/pin tách biệt, nút `usb_only`/`wifi`, panel "Chi tiết thiết bị" | | — |
| 3g.5 | Thử với ESP32-C3 thật qua Wi-Fi (cần 3f có board trước) | | Dò mDNS, đọc pack, đổi `usb_only`/`wifi` đều đúng trên phần cứng thật |
| 4 | Thanh ghi và Data Flash (chỉ đọc): bảng có tìm kiếm, xuất CSV/JSON, biểu đồ theo thời gian | | Duyệt được data flash theo tên trường |
| 5 | Ghi cấu hình an toàn (nếu cần): sao lưu → diff → ghi → đọc lại → khôi phục cho `write_dataflash` (ghi theo khối ≤ 32 byte, không nguyên tử) | | Lỗi giữa chừng mô phỏng luôn khôi phục được |
| 6 | Đồng hồ pin thứ hai (TI dòng SBS khác) để chứng minh kiến trúc mở | | Chạy mà không sửa `peabattery-app` |
| 7 | Board lập trình được thứ hai: firmware Arduino Uno | | Cùng một chip chạy trên cả ESP32-C3 lẫn Uno |
| 8 | Hoàn thiện: cài đặt, vi/en, font, đóng gói, CI | | Bản cài trên Windows/macOS/Linux |

## Cần xác nhận trước Bước 3c

- Khoá Unseal/Full Access thật của pack đang có (không phải khoá demo trong mã).
- Trên Linux: đã cấp quyền truy cập `/dev/hidraw*` cho CP2112 chưa (xem README) — nếu chưa, mở sẽ báo lỗi
  quyền truy cập chứ không phải lỗi của peaBattery.
- Mức điện áp I²C của BQ40Z50 trên mạch — CP2112 chạy ở mức điện áp theo nguồn `VDD`/`REGIN` của chính nó
  (xem datasheet CP2112 của board bạn đang dùng), nên cần khớp với mức mà BQ40Z50 chấp nhận.
- Trên bus I²C của mạch còn chủ nào khác không.
