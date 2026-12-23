//! Backend cổng nối tiếp: ESP32 (USB-Serial-JTAG hoặc chip USB-UART), Arduino...

use std::io::{self, Read, Write};
use std::time::Duration;

use peabattery_core::{Backend, BackendError, BusHandle, Endpoint, InfoItem, OpenedBus};
use serialport::{SerialPort, SerialPortInfo, SerialPortType};

use crate::client::BridgeClient;
use crate::link::Link;

pub const SERIAL_BACKEND_ID: &str = "serial-bridge";
const BAUD_RATE: u32 = 115_200;
/// Arduino Uno reset khi mở cổng và cần ~2 s cho bootloader.
const HANDSHAKE_PATIENCE: Duration = Duration::from_secs(4);

pub struct SerialLink(Box<dyn SerialPort>);

impl SerialLink {
    pub fn open(path: &str) -> io::Result<Self> {
        let port = serialport::new(path, BAUD_RATE)
            .timeout(Duration::from_millis(100))
            .open()?;
        Ok(Self(port))
    }
}

impl Read for SerialLink {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.read(buffer)
    }
}

impl Write for SerialLink {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.0.write(buffer)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

impl Link for SerialLink {
    fn set_read_timeout(&mut self, timeout: Duration) -> io::Result<()> {
        Ok(self.0.set_timeout(timeout)?)
    }
}

fn describe(port: &SerialPortInfo) -> String {
    match &port.port_type {
        SerialPortType::UsbPort(usb) => format!(
            "{} — {} ({:04x}:{:04x})",
            port.port_name,
            usb.product.as_deref().unwrap_or("USB serial"),
            usb.vid,
            usb.pid
        ),
        _ => port.port_name.clone(),
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SerialBridgeBackend;

impl Backend for SerialBridgeBackend {
    fn id(&self) -> &'static str {
        SERIAL_BACKEND_ID
    }

    fn display_name(&self) -> &'static str {
        "Cầu nối tiếp (ESP32, Arduino...)"
    }

    fn enumerate(&self) -> Result<Vec<Endpoint>, BackendError> {
        let ports =
            serialport::available_ports().map_err(|error| BackendError::Open(error.to_string()))?;
        Ok(ports
            .iter()
            .map(|port| Endpoint {
                backend: SERIAL_BACKEND_ID,
                path: port.port_name.clone(),
                label: describe(port),
            })
            .collect())
    }

    fn open(&self, endpoint: &Endpoint) -> Result<OpenedBus, BackendError> {
        if endpoint.backend != SERIAL_BACKEND_ID {
            return Err(BackendError::NotFound(endpoint.backend.to_owned()));
        }
        let link = SerialLink::open(&endpoint.path)
            .map_err(|error| BackendError::Open(error.to_string()))?;
        let client = BridgeClient::connect(link, HANDSHAKE_PATIENCE)
            .map_err(|error| BackendError::Handshake(error.to_string()))?;
        let info = client.info().clone();
        let [major, minor, patch] = info.firmware;
        let item = |label, value: String| InfoItem { label, value };
        Ok(OpenedBus {
            details: vec![
                item("Board", info.board),
                item("Firmware", format!("{major}.{minor}.{patch}")),
                item("Max write", format!("{} B", info.caps.max_write)),
                item("Max read", format!("{} B", info.caps.max_read)),
            ],
            bus: BusHandle::new(client),
        })
    }
}
