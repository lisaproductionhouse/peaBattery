# Firmware cầu nối ESP32-C3

**Chưa biên dịch và chưa nạp thử** (môi trường phát triển không có target RISC-V). Tên API đã đối chiếu với
mã nguồn `esp-hal` 1.3.0; logic giao thức (`peabattery-proto`) đã được test trên PC.

```sh
rustup target add riscv32imc-unknown-none-elf
cargo install espflash
cargo run --release          # trong thư mục này
cargo run -p peabattery-link --example bridge_probe -- <cổng>   # từ thư mục gốc
```

| ESP32-C3 | Mạch đích |
|---|---|
| GPIO4 (SDA) | SDA |
| GPIO5 (SCL) | SCL |
| GND | GND |

Cần điện trở kéo lên 3,3 V (nếu mạch đích chưa có). `esp-hal` 1.3 yêu cầu Rust 1.100 trở lên.
