# Lộ trình

| # | Bước | Trạng thái | Xong khi |
|---|---|---|---|
| 1 | Nền móng: core, session, mô phỏng, UI | ✅ | — |
| 1b | Kiến trúc đa chip / đa board (giai đoạn còn hướng tới bộ sạc) | ✅ | — |
| 2 | Cầu nối: giao thức, backend nối tiếp, firmware ESP32-C3 (phía PC) | ✅ | `bridge_probe` bắt tay + quét I²C qua board giả độc lập |
| 2b | Đổi trọng tâm sang BQ40Z50: bỏ nhánh sạc, thêm bề mặt bảo mật (`SecurityControl`, `AccessMode::Control`) | ✅ | — |
| 3 | **Đọc dữ liệu pin + unseal/unlock BQ40Z50** | ✅ phần lõi | `peabattery-chip-bq40z50` đọc đúng số đo + cell + cờ, và chạy đúng luồng Sealed→Unsealed→FullAccess→Seal — trên thiết bị mô phỏng và qua cầu nối mô phỏng |
| 3b | Ô nhập khoá Unseal/Full Access thật trên UI khi nguồn không phải mô phỏng | ✅ mã, **chưa thử bằng mắt** | Gõ được khoá hex (tối đa 8 ký tự), Enter hoặc nút Gửi để gửi |
| 3d | Backend CP2112 (`peabattery-cp2112`), UI đổi thành "Mô phỏng \| Serial \| CP2112" | ✅ mã, **chưa thử với CP2112 thật** | Mở được CP2112, đọc đúng một pack BQ40Z50 thật qua nó |
| 3c | Thử trên phần cứng thật: CP2112 + pack BQ40Z50 (đã có board), sau đó ESP32-C3 khi có | | `bridge_probe`/UI đọc đúng điện áp một pack BQ40Z50 thật |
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
