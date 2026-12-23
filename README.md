# peaBattery

Ứng dụng desktop (Rust + [GPUI](https://gpui.rs)) để giám sát và cấu hình chip quản lý pin Li-ion — bộ sạc và
đồng hồ pin — qua một board cầu nối I²C. Chip thật đầu tiên: **TI BQ25773** (bộ sạc). Board đầu tiên: ESP32-C3;
thiết kế sẵn cho Arduino Uno, CP2112 và board khác.

**Trạng thái:** xong nền móng đa chip/đa board và phía PC của cầu nối; chưa có adapter chip thật trên UI
(xem [docs/ROADMAP.md](docs/ROADMAP.md)).

## Chạy

```sh
cargo run -p peabattery-app                                   # UI với bộ sạc / đồng hồ pin mô phỏng
cargo test -p peabattery-core -p peabattery-sim -p peabattery-proto -p peabattery-link -p peabattery-adapters
cargo run -p peabattery-link --example bridge_probe           # liệt kê cổng nối tiếp
cargo run -p peabattery-link --example bridge_probe -- <cổng> # bắt tay, quét I²C, đọc ID BQ25773 (không ghi)
```

Cần Rust stable mới nhất. Linux cần thêm (danh sách đã dùng trên Ubuntu 24.04):

```sh
sudo apt install libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libxcb1-dev libx11-xcb-dev \
  libxcb-xkb-dev libfontconfig1-dev libfreetype-dev libssl-dev libvulkan-dev libegl-dev libasound2-dev \
  libudev-dev cmake
```

## Cấu trúc

| Thư mục | Vai trò |
|---|---|
| `crates/peabattery-core` | Mô hình số đo, trait `Chip` + registry, bus I²C + backend, session, cổng ghi. Không phụ thuộc UI/phần cứng. |
| `crates/peabattery-adapters` | Phần chung trên trait chuẩn `embedded-batteries`: đồng hồ SBS, điều khiển sạc. |
| `crates/peabattery-sim` | Bộ sạc/đồng hồ pin giả lập; BQ25773 mô phỏng mức thanh ghi. |
| `crates/peabattery-proto` | Giao thức cầu nối, `no_std`, dùng chung PC ↔ firmware. |
| `crates/peabattery-link` | Backend cổng nối tiếp (mọi board chạy firmware), công cụ `bridge_probe`. |
| `crates/peabattery-app` | Giao diện GPUI. |
| `firmware/esp32c3-bridge` | Firmware ESP32-C3 (ngoài workspace). |

Tài liệu: [kiến trúc](docs/ARCHITECTURE.md) · [giao thức cầu nối](docs/BRIDGE_PROTOCOL.md) · [lộ trình](docs/ROADMAP.md)
