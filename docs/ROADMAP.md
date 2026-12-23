# Lộ trình

| # | Bước | Trạng thái | Xong khi |
|---|---|---|---|
| 1 | Nền móng: core, session, mô phỏng, UI | ✅ | — |
| 1b | Kiến trúc đa chip / đa lớp / đa board | ✅ | UI có trang bộ sạc và trang đồng hồ pin; backend tách khỏi chip |
| 1c | Lớp chung trên trait chuẩn: đồng hồ SBS, điều khiển sạc có cổng kiểm soát | ✅ | `bq40z50-rx` và `bq25773` chạy được trên thiết bị mô phỏng |
| 2 | Cầu nối: giao thức, backend nối tiếp, firmware ESP32-C3 | 🟡 phía PC xong | `bridge_probe` đọc được ID BQ25773 **trên phần cứng thật** |
| 3 | Adapter `peabattery-chip-bq25773` (telemetry riêng + `StandardDriver` cho điều khiển); chọn cổng và quét I²C trên UI | | Trang bộ sạc hiển thị đúng số đo từ mạch thật ở cả hai chế độ quan sát/duy trì |
| 4 | Thanh ghi và Cài đặt (chỉ đọc), bản đồ thanh ghi sinh từ manifest (`device.ddsl`), biểu đồ, xuất CSV | | Xem được mọi thanh ghi theo tên trường |
| 5 | Chế độ Điều khiển trên UI: nhập giới hạn pack, xác nhận, nhật ký; ghi tham số ngoài trait | | Đổi dòng/áp sạc có giới hạn, đọc lại kiểm tra, có nhật ký |
| 6 | Bộ sạc thứ hai (ví dụ BQ25723) | | Chạy mà không sửa `peabattery-app` |
| 7 | Board thứ hai: firmware Arduino Uno, backend CP2112 | | Cùng một chip chạy trên ba loại board |
| 8 | Đồng hồ pin BQ40Z50: thêm điện áp cell, data flash trên nền `SmartBatteryChip` | | Trang pin chạy với pack thật |
| 9 | Hoàn thiện: cài đặt, vi/en, font, đóng gói, CI | | Bản cài trên Windows/macOS/Linux |

## Cần xác nhận trước Bước 3

- Giá trị điện trở cảm biến dòng sạc và dòng vào trên mạch của bạn.
- Trên bus I²C của mạch còn chủ nào khác (EC) không, hay công cụ là chủ duy nhất.
- Số cell và điện áp/dòng sạc tối đa của pack (để đặt giới hạn an toàn).
