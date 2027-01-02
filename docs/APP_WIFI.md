# peaBMS: thêm kết nối Wi-Fi và tách hai trạng thái

Đặc tả cho phía app. Firmware đã sẵn sàng (TCP từ bản 0.2.0, chế độ `usb_only` / `wifi` từ 0.3.0); app cần
thêm đường truyền TCP, tự dò mạch, mô hình trạng thái và nút đổi chế độ. Khung dữ liệu và thông điệp theo
`BRIDGE_PROTOCOL.md`.

## 1. Đường truyền TCP

- Luồng byte giống hệt cổng nối tiếp: `COBS(...) 0x00`. Bắt tay như USB: gửi `0x00`, rồi HELLO mỗi
  300 ms, tối đa 4 s.
- Cổng lấy từ bản ghi SRV khi tự dò, mặc định `3333` khi nhập tay.
- Bật `TCP_NODELAY`, ghi mỗi khung bằng một lần gửi, bỏ phản hồi có `seq` cũ.
- Thời gian chờ mỗi giao dịch: đề xuất **2 s** cho Wi-Fi (khác mức 500 ms của cổng nối tiếp). Mạch dùng Modem
  Sleep nên yêu cầu đầu tiên sau lúc rảnh có thể chậm thêm vài trăm ms.
- Không tự gửi lại lệnh ghi.
- Mạch chỉ nhận **một máy** mỗi lúc; máy thứ hai thường bị từ chối kết nối. Máy đang giữ mà tắt đột
  ngột thì mạch tự giải phóng sau khoảng 20 s.
- Mất kết nối thì thử lại với giãn cách tăng dần (1 s đến 10 s), mỗi lần **dò lại địa chỉ**.

## 2. Tìm mạch, không cố định IP

Dịch vụ DNS-SD `_peabms._tcp.local.` Mạch đang ở chế độ `usb_only` không xuất hiện ở đây (xem mục 4).

| Bản ghi | Nội dung |
|---|---|
| Tên thể hiện | tên mạch, mặc định `peabms-bridge-xxxx` |
| SRV | cổng TCP và `<tên>.local` |
| A | địa chỉ IPv4 |
| TXT | `proto=1`, `id=<MAC, 12 số hex thường>`, `fw=<phiên bản>` |

Cách làm đề xuất:

1. Lưu `id` của mạch người dùng đã chọn. Khi mở app, dò và nối vào mục có đúng `id`, dù IP hay tên đổi.
2. Chưa chọn hoặc không thấy: hiện danh sách mạch dò được (tên, IP, `id`, `fw`) để người dùng chọn.
3. Luôn có ô nhập tay `host[:port]` (tên `.local`, tên máy hoặc IP). Không điền sẵn IP nào.

Trong Rust có thể dùng crate `mdns-sd` (không cần cài Bonjour). Trên Windows, lần đầu cần cho phép app
qua tường lửa ở mạng Private. mDNS không đi qua subnet/VLAN khác, và Wi-Fi khách thường chặn các máy
thấy nhau; khi đó dùng ô nhập IP.

## 3. Hai trạng thái độc lập

**Mạch cầu nối:** `Chưa kết nối` · `Đang tìm` · `Đang kết nối` · `Đã kết nối` · `Đang bận`

**Pin:** `Chưa rõ` · `Đang đọc được` · `Không phản hồi` · `Lỗi đường dây`

Nguyên tắc: nhận được `HELLO_OK` và đường truyền còn sống thì mạch là `Đã kết nối`, **bất kể có pin hay
không**. Mất đường truyền thì pin về `Chưa rõ` (có thể giữ số liệu cũ, làm mờ, kèm giờ đọc).

| `TRANSFER_RESULT.status` | Ý nghĩa | Mạch | Pin |
|---|---|---|---|
| 0 | thành công | Đã kết nối | Đang đọc được |
| 1 NACK ở lệnh thăm dò | không thấy pin ở địa chỉ này | giữ nguyên | Không phản hồi |
| 1 NACK ở lệnh khác | pin không hỗ trợ lệnh đó | giữ nguyên | giữ nguyên |
| 2 | SCL/SDA bị giữ thấp, hoặc pin kéo xung quá lâu | giữ nguyên | Lỗi đường dây |
| 3 | mất arbitration | giữ nguyên | giữ nguyên, đọc lại sau |
| 4 | yêu cầu sai hoặc quá giới hạn | giữ nguyên | giữ nguyên (lỗi app) |
| 5 | đường kia (USB/Wi-Fi) đang dùng | Đang bận | giữ nguyên |
| không có phản hồi | lỗi đường truyền | sau 3 lần liền: Chưa kết nối | Chưa rõ |

- **Lệnh thăm dò:** đọc `Voltage()` (ghi `09`, đọc 2 byte), chip Smart Battery nào cũng có. Khi pin
  `Không phản hồi` thì chỉ thăm dò mỗi 2–3 s, đọc được lại thì đọc đầy đủ.
- **Nhịp tim:** khi không có giao dịch nào thành công, gửi HELLO mỗi 5 s. HELLO không đụng tới bus pin
  và được trả lời cả khi đường kia đang giữ bus.
- Status 5 ở firmware này chỉ có nghĩa là bận; USB được ưu tiên và quyền dùng bus tự nhả sau 3 s.
- Chưa gắn dây pin thì mọi lần đọc trả status 1. Đó là `Không phản hồi`, không phải mất kết nối.

## 4. Nút chọn chế độ `usb_only` / `wifi`

Thông điệp, mã kết quả và cách nối lại: mục "MODE" trong `BRIDGE_PROTOCOL.md`.

1. Bắt tay xong thì gửi `MODE` rỗng. Trả `ERROR` → ẩn nút (board không có Wi-Fi hoặc firmware cũ).
2. Nối qua **USB**: hiện công tắc theo `mode`. `flags` bit 0 = 0 thì khoá lựa chọn `wifi`, ghi "Chưa cấu hình
   Wi-Fi".
3. Nối qua **Wi-Fi**: chỉ hiển thị chế độ, ghi "Cắm cáp USB để đổi".
4. Người dùng đổi: gửi `MODE` 1 byte. `result = 1` → hiện `Đang khởi động lại` (không báo lỗi pin), đóng cổng,
   nối lại, hỏi `MODE` để xác nhận.
5. Vừa chuyển sang `wifi`: mạch cần vài giây vào mạng rồi mới dò thấy.
6. Nhớ chế độ theo `mac` (từ INFO; cùng địa chỉ với `id` của mDNS, chỉ khác dấu `:`) để không báo "mất mạch trong mạng" với mạch mà
   người dùng đã đặt `usb_only`.

## 5. Nghiệm thu

1. Cắm USB, không nối pin: mạch `Đã kết nối`, pin `Không phản hồi`.
2. Qua Wi-Fi: dò thấy mạch, chọn và đọc được.
3. Nhập tay tên `.local` rồi nhập IP: đều nối được.
4. Rút nguồn mạch rồi cắm lại: app báo mất kết nối, sau đó tự nối lại dù IP đổi.
5. Đang đọc qua Wi-Fi thì dùng USB: phía Wi-Fi báo `Đang bận`, không báo lỗi pin.
6. Máy thứ hai nối khi máy thứ nhất đang giữ: báo không nối được hoặc mạch đang bận.
7. Rút dây SDA khi đang đọc: pin `Không phản hồi`, mạch vẫn `Đã kết nối`.
8. Đổi sang `usb_only` qua USB: app tự nối lại, dò mạng không còn thấy mạch; rút điện cắm lại vẫn `usb_only`.
9. Đổi lại `wifi`: khoảng 15 s sau dò thấy mạch.
10. Đang nối qua Wi-Fi: không đổi được chế độ.

## 6. Thêm, nếu cần

- `INFO` (kind `0x20`, body rỗng, trả `0xA0`): văn bản `khoá=giá trị` gồm `fw`, `mac`, `uptime_s`, `mode`,
  `ip`, `rssi`, `ssid`... Dùng cho bảng "Chi tiết thiết bị". Board không hỗ trợ sẽ trả `ERROR`.
- TCP hiện **không có xác thực**. Nếu nhiều người dùng chung mạng, nên thêm mã truy cập; việc này cần
  sửa cả firmware lẫn app.
