# peaBattery

Ứng dụng desktop (Rust + [GPUI](https://gpui.rs)) để **đọc số đo pin Li-ion và chuyển mức bảo mật**
(Sealed/Unsealed/Full Access) của đồng hồ pin, qua một board cầu nối I²C thay được. Không dùng để sạc.
Chip thật đầu tiên: **TI BQ40Z50**. Board đầu tiên: ESP32-C3; thiết kế sẵn cho Arduino Uno, CP2112 và board khác.

**Trạng thái:** đọc số đo + luồng unseal/unlock chạy được, kiểm chứng trên thiết bị mô phỏng mức thanh ghi và
qua cầu nối mô phỏng với driver `bq40z50-rx` thật. Chưa thử trên phần cứng thật (xem [docs/ROADMAP.md](docs/ROADMAP.md)).

## Chạy

```sh
cargo run -p peabattery-app                                   # UI; "Mô phỏng" hoặc "Qua board"
cargo test -p peabattery-core -p peabattery-sim -p peabattery-proto -p peabattery-link \
            -p peabattery-adapters -p peabattery-chip-bq40z50
cargo run -p peabattery-link --example bridge_probe           # liệt kê cổng nối tiếp
cargo run -p peabattery-link --example bridge_probe -- <cổng> # bắt tay, quét I²C, đọc điện áp (không ghi)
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
| `crates/peabattery-core` | Mô hình số đo, trait `Chip` + registry, bề mặt bảo mật, bus I²C + backend, session. Không phụ thuộc UI/phần cứng. |
| `crates/peabattery-adapters` | Lớp chung trên trait chuẩn `embedded-batteries-async::SmartBattery`. |
| `crates/peabattery-chip-bq40z50` | Adapter TI BQ40Z50 thật: điện áp cell, thanh ghi trạng thái mở rộng, bảo mật. |
| `crates/peabattery-sim` | Đồng hồ pin giả lập (mức `Chip` và mức thanh ghi/lệnh I²C). |
| `crates/peabattery-proto` | Giao thức cầu nối, `no_std`, dùng chung PC ↔ firmware. |
| `crates/peabattery-link` | Backend cổng nối tiếp (mọi board chạy firmware), công cụ `bridge_probe`. |
| `crates/peabattery-app` | Giao diện GPUI. |
| `firmware/esp32c3-bridge` | Firmware ESP32-C3 (ngoài workspace). |

Tài liệu: [kiến trúc](docs/ARCHITECTURE.md) · [giao thức cầu nối](docs/BRIDGE_PROTOCOL.md) · [lộ trình](docs/ROADMAP.md)
