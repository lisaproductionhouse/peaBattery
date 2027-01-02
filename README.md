# peaBattery

Ứng dụng desktop (Rust + [GPUI](https://gpui.rs)) để **đọc số đo pin Li-ion và chuyển mức bảo mật**
(Sealed/Unsealed/Full Access) của đồng hồ pin, qua một board cầu nối I²C thay được. Không dùng để sạc.
Chip thật đầu tiên: **TI BQ40Z50**. Board: CP2112 (giao thức HID riêng của Silicon Labs) và ESP32-C3/Arduino Uno
(chạy firmware peaBattery qua cổng nối tiếp).

**Trạng thái:** đọc số đo + luồng unseal/unlock chạy được, kiểm chứng trên thiết bị mô phỏng mức thanh ghi và
qua cầu nối mô phỏng với driver `bq40z50-rx` thật. Backend CP2112 mới biên dịch được, **chưa thử với phần
cứng thật** (xem [docs/ROADMAP.md](docs/ROADMAP.md)).

## Chạy

```sh
cargo run -p peabattery-app                                   # UI: "Mô phỏng" | "Serial" | "CP2112"
cargo test -p peabattery-core -p peabattery-sim -p peabattery-proto -p peabattery-link \
            -p peabattery-adapters -p peabattery-chip-bq40z50 -p peabattery-cp2112
cargo run -p peabattery-link --example bridge_probe           # (board chạy firmware) liệt kê cổng nối tiếp
cargo run -p peabattery-link --example bridge_probe -- <cổng> # bắt tay, quét I²C, đọc điện áp (không ghi)
```

Cần Rust stable mới nhất. Linux cần thêm (danh sách đã dùng trên Ubuntu 24.04):

```sh
sudo apt install libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libxcb1-dev libx11-xcb-dev \
  libxcb-xkb-dev libfontconfig1-dev libfreetype-dev libssl-dev libvulkan-dev libegl-dev libasound2-dev \
  libudev-dev cmake
```

### Dùng CP2112 trên Linux: cấp quyền truy cập thiết bị HID

Mặc định Linux chỉ cho `root` đọc/ghi `/dev/hidraw*`, nên cắm CP2112 vào rồi chạy app ngay thường sẽ báo lỗi
quyền truy cập (không phải lỗi của peaBattery). Thêm một rule udev:

```sh
echo 'SUBSYSTEM=="hidraw", ATTRS{idVendor}=="10c4", ATTRS{idProduct}=="ea90", MODE="0666"' \
  | sudo tee /etc/udev/rules.d/99-cp2112.rules
sudo udevadm control --reload-rules && sudo udevadm trigger
```

Rút và cắm lại CP2112 sau khi thêm rule. (macOS và Windows không cần bước này.)

## Cấu trúc

| Thư mục | Vai trò |
|---|---|
| `crates/peabattery-core` | Mô hình số đo, trait `Chip` + registry, bề mặt bảo mật, bus I²C + backend, session. Không phụ thuộc UI/phần cứng. |
| `crates/peabattery-adapters` | Lớp chung trên trait chuẩn `embedded-batteries-async::SmartBattery`. |
| `crates/peabattery-chip-bq40z50` | Adapter TI BQ40Z50 thật: điện áp cell, thanh ghi trạng thái mở rộng, bảo mật. |
| `crates/peabattery-sim` | Đồng hồ pin giả lập (mức `Chip` và mức thanh ghi/lệnh I²C). |
| `crates/peabattery-proto` | Giao thức cầu nối, `no_std`, dùng chung PC ↔ firmware peaBattery. |
| `crates/peabattery-link` | Backend cổng nối tiếp (board chạy firmware peaBattery: ESP32, Arduino...), công cụ `bridge_probe`. |
| `crates/peabattery-cp2112` | Backend CP2112 — nói thẳng giao thức HID riêng của Silicon Labs (AN495), không qua firmware. |
| `crates/peabattery-app` | Giao diện GPUI. |
| `firmware/esp32c3-bridge` | Firmware ESP32-C3 (ngoài workspace). |

Tài liệu: [kiến trúc](docs/ARCHITECTURE.md) · [giao thức cầu nối](docs/BRIDGE_PROTOCOL.md) ·
[Wi-Fi phía app](docs/APP_WIFI.md) · [kế hoạch tích hợp Wi-Fi](docs/WIFI_INTEGRATION_PLAN.md) ·
[lộ trình](docs/ROADMAP.md)
