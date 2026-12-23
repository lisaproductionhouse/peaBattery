//! Giao thức cầu nối peaBattery: PC ↔ board chạy firmware, trên một dòng byte
//! (cổng nối tiếp hoặc USB CDC). Không phụ thuộc board cụ thể: mỗi board tự báo
//! giới hạn của mình khi bắt tay. Đặc tả đầy đủ: `docs/BRIDGE_PROTOCOL.md`.
//!
//! `no_std`, không cấp phát, nên firmware Rust (ESP32, RP2040...) dùng thẳng được;
//! board khác (Arduino Uno) cài lại theo đặc tả.
//!
//! - [`codec`]: khung COBS + CRC-16, phân cách bằng byte 0.
//! - [`message`]: loại thông điệp và cách mã hoá.
//! - [`server`]: phía thiết bị — nhận khung, chạy giao dịch I²C, trả khung.

#![no_std]

#[cfg(test)]
extern crate std;

pub mod codec;
pub mod message;
pub mod server;
