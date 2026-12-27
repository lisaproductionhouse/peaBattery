# Lộ trình

| # | Bước | Trạng thái | Xong khi |
|---|---|---|---|
| 1 | Nền móng: core, session, mô phỏng, UI | ✅ | — |
| 1b | Kiến trúc đa chip / đa board (giai đoạn còn hướng tới bộ sạc) | ✅ | — |
| 2 | Cầu nối: giao thức, backend nối tiếp, firmware ESP32-C3 (phía PC) | ✅ | `bridge_probe` bắt tay + quét I²C qua board giả độc lập |
| 2b | Đổi trọng tâm sang BQ40Z50: bỏ nhánh sạc, thêm bề mặt bảo mật (`SecurityControl`, `AccessMode::Control`) | ✅ | — |
| 3 | **Đọc dữ liệu pin + unseal/unlock BQ40Z50** | ✅ phần lõi | `peabattery-chip-bq40z50` đọc đúng số đo + cell + cờ, và chạy đúng luồng Sealed→Unsealed→FullAccess→Seal — cả hai trên thiết bị mô phỏng mức thanh ghi và qua cầu nối mô phỏng; UI có nguồn "Qua board" (chọn cổng, số cell) |
| 3b | Ô nhập khoá Unseal/Full Access thật trên UI khi nguồn là "Qua board" (chip mô phỏng vẫn dùng nút khoá demo cho nhanh) | ✅ mã, **chưa thử bằng mắt** | Gõ được khoá hex (tối đa 8 ký tự), Enter hoặc nút Gửi để gửi |
| 3c | Thử trên phần cứng thật: nạp firmware ESP32-C3, xác nhận mức điện áp I²C của BQ40Z50 (xem giả định A2 trong ARCHITECTURE), đọc một pack thật | | `bridge_probe` đọc đúng điện áp một pack BQ40Z50 thật |
| 4 | Thanh ghi và Data Flash (chỉ đọc): bảng có tìm kiếm, xuất CSV/JSON, biểu đồ theo thời gian | | Duyệt được data flash theo tên trường |
| 5 | Ghi cấu hình an toàn (nếu cần): sao lưu → diff → ghi → đọc lại → khôi phục cho `write_dataflash` (ghi theo khối ≤ 32 byte, không nguyên tử) | | Lỗi giữa chừng mô phỏng luôn khôi phục được |
| 6 | Đồng hồ pin thứ hai (TI dòng SBS khác) để chứng minh kiến trúc mở | | Chạy mà không sửa `peabattery-app` |
| 7 | Board thứ hai: firmware Arduino Uno, backend CP2112 | | Cùng một chip chạy trên hai loại board |
| 8 | Hoàn thiện: cài đặt, vi/en, font, đóng gói, CI | | Bản cài trên Windows/macOS/Linux |

## Cần xác nhận trước Bước 3c

- Khoá Unseal/Full Access thật của pack đang có (không phải khoá demo trong mã).
- Mức điện áp I²C của BQ40Z50 trên mạch — để biết có cần mạch dịch mức khi dùng Arduino Uno (5 V) không.
- Trên bus I²C của mạch còn chủ nào khác không.
