//! [`Cp2112Backend`]: liệt kê và mở thiết bị CP2112 qua `hidapi`.

use hidapi::HidApi;
use peabattery_core::{Backend, BackendError, BusHandle, Endpoint, InfoItem, OpenedBus};

use crate::bus::Cp2112Bus;
use crate::protocol;

pub const CP2112_BACKEND_ID: &str = "cp2112";

/// VID:PID của CP2112 (Silicon Labs, trước đây là Cygnal) — `0x10C4:0xEA90`,
/// theo `hid-ids.h` của nhân Linux.
const VENDOR_ID: u16 = 0x10C4;
const PRODUCT_ID: u16 = 0xEA90;

#[derive(Debug, Default, Clone, Copy)]
pub struct Cp2112Backend;

fn open_failed(context: &'static str) -> impl Fn(hidapi::HidError) -> BackendError {
    move |error| BackendError::Open(format!("{context}: {error}"))
}

impl Backend for Cp2112Backend {
    fn id(&self) -> &'static str {
        CP2112_BACKEND_ID
    }

    fn display_name(&self) -> &'static str {
        "CP2112 (USB HID-to-SMBus)"
    }

    fn enumerate(&self) -> Result<Vec<Endpoint>, BackendError> {
        let api = HidApi::new().map_err(open_failed("không mở được HID API"))?;
        Ok(api
            .device_list()
            .filter(|info| info.vendor_id() == VENDOR_ID && info.product_id() == PRODUCT_ID)
            .map(|info| {
                let label = match info.serial_number() {
                    Some(serial) if !serial.is_empty() => format!("CP2112 (serial {serial})"),
                    _ => "CP2112".to_owned(),
                };
                Endpoint {
                    backend: CP2112_BACKEND_ID,
                    path: info.path().to_string_lossy().into_owned(),
                    label,
                }
            })
            .collect())
    }

    fn open(&self, endpoint: &Endpoint) -> Result<OpenedBus, BackendError> {
        if endpoint.backend != CP2112_BACKEND_ID {
            return Err(BackendError::NotFound(endpoint.backend.to_owned()));
        }
        let api = HidApi::new().map_err(open_failed("không mở được HID API"))?;
        let path = std::ffi::CString::new(endpoint.path.as_str())
            .map_err(|_| BackendError::Open("đường dẫn thiết bị không hợp lệ".into()))?;
        let device = api
            .open_path(&path)
            .map_err(open_failed("không mở được thiết bị"))?;

        // Report FEATURE "Get Version Information" (0x05): [id, part_number,
        // device_version]. `device_version` quyết định có hỗ trợ repeated
        // start hay không (bản 1 thì không, theo driver gốc).
        let mut version = [0u8; 3];
        version[0] = protocol::REPORT_VERSION;
        let read = device
            .get_feature_report(&mut version)
            .map_err(open_failed("không đọc được phiên bản"))?;
        if read < 3 {
            return Err(BackendError::Handshake(
                "phản hồi phiên bản quá ngắn".into(),
            ));
        }
        let (part_number, device_version) = (version[1], version[2]);
        let repeated_start = device_version > 1;

        // Report FEATURE "Get/Set SMBus Configuration" (0x06): đọc cấu hình
        // hiện có rồi chỉ sửa lại retry_time=1, giữ nguyên mọi trường khác
        // (tốc độ clock, timeout...) — đúng như driver gốc làm, để không ghi
        // đè cấu hình người dùng đã đặt qua công cụ của Silicon Labs.
        let mut config = [0u8; protocol::SMBUS_CONFIG_LEN];
        config[0] = protocol::REPORT_SMBUS_CONFIG;
        let read = device
            .get_feature_report(&mut config)
            .map_err(open_failed("không đọc được cấu hình SMBus"))?;
        if read < protocol::SMBUS_CONFIG_LEN {
            return Err(BackendError::Handshake(
                "phản hồi cấu hình SMBus quá ngắn".into(),
            ));
        }
        let clock_speed_hz = u32::from_be_bytes([config[1], config[2], config[3], config[4]]);
        config[11..13].copy_from_slice(&1_u16.to_be_bytes()); // retry_time = 1
        device
            .send_feature_report(&config)
            .map_err(open_failed("không ghi được cấu hình SMBus"))?;

        let bus = Cp2112Bus::new(device, repeated_start);
        Ok(OpenedBus {
            details: vec![
                InfoItem {
                    label: "Board",
                    value: "CP2112".into(),
                },
                InfoItem {
                    label: "Part number",
                    value: format!("0x{part_number:02X}"),
                },
                InfoItem {
                    label: "Device version",
                    value: device_version.to_string(),
                },
                InfoItem {
                    label: "SMBus clock",
                    value: format!("{} kHz", clock_speed_hz / 1_000),
                },
                InfoItem {
                    label: "Repeated start",
                    value: if repeated_start {
                        "có"
                    } else {
                        "không (bản cứng 1)"
                    }
                    .into(),
                },
            ],
            bus: BusHandle::new(bus),
        })
    }
}
