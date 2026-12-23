//! **Backend**: cách ứng dụng tìm và mở phần cứng cầu nối mà không phụ thuộc board
//! cụ thể. Chip ([`crate::registry`]) và board là hai trục độc lập: chip nào cũng
//! chạy được trên backend nào đủ khả năng ([`crate::TransportCaps`]).
//!
//! Mỗi crate backend cài [`Backend`] và được đăng ký vào [`BackendRegistry`] lúc
//! khởi động; UI chỉ thấy danh sách [`Endpoint`].

use std::fmt;
use std::sync::Arc;

use thiserror::Error;

use crate::bus::BusHandle;
use crate::telemetry::InfoItem;

/// Một "cửa" ra phần cứng tìm thấy được (cổng COM, thiết bị HID...).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    /// [`Backend::id`] đã tìm ra nó.
    pub backend: &'static str,
    /// Địa chỉ mà backend hiểu: tên cổng (`/dev/ttyACM0`, `COM5`), đường dẫn HID...
    pub path: String,
    /// Tên hiển thị cho người dùng.
    pub label: String,
}

/// Bus đã mở, kèm thông tin board/firmware để hiển thị.
#[derive(Debug, Clone)]
pub struct OpenedBus {
    pub bus: BusHandle,
    pub details: Vec<InfoItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BackendError {
    #[error("endpoint not found: {0}")]
    NotFound(String),
    #[error("could not open: {0}")]
    Open(String),
    /// Mở được cổng nhưng board không trả lời đúng giao thức cầu nối.
    #[error("bridge handshake failed: {0}")]
    Handshake(String),
}

pub trait Backend: Send + Sync {
    /// Định danh ổn định, ví dụ `"serial-bridge"`, `"cp2112"`.
    fn id(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    fn enumerate(&self) -> Result<Vec<Endpoint>, BackendError>;
    /// Có thể chặn vài giây (Arduino tự reset khi mở cổng): gọi ở luồng nền.
    fn open(&self, endpoint: &Endpoint) -> Result<OpenedBus, BackendError>;
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("backend `{0}` is already registered")]
pub struct DuplicateBackend(pub &'static str);

#[derive(Default, Clone)]
pub struct BackendRegistry {
    backends: Vec<Arc<dyn Backend>>,
}

impl fmt::Debug for BackendRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list()
            .entries(self.backends.iter().map(|b| b.id()))
            .finish()
    }
}

impl BackendRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, backend: impl Backend + 'static) -> Result<(), DuplicateBackend> {
        if self.backends.iter().any(|b| b.id() == backend.id()) {
            return Err(DuplicateBackend(backend.id()));
        }
        self.backends.push(Arc::new(backend));
        Ok(())
    }

    /// Mọi endpoint của mọi backend. Lỗi của một backend (thiếu quyền, thiếu thư
    /// viện...) không làm mất kết quả của backend khác.
    pub fn enumerate(&self) -> (Vec<Endpoint>, Vec<(&'static str, BackendError)>) {
        let mut endpoints = Vec::new();
        let mut errors = Vec::new();
        for backend in &self.backends {
            match backend.enumerate() {
                Ok(found) => endpoints.extend(found),
                Err(error) => errors.push((backend.id(), error)),
            }
        }
        (endpoints, errors)
    }

    pub fn open(&self, endpoint: &Endpoint) -> Result<OpenedBus, BackendError> {
        self.backends
            .iter()
            .find(|b| b.id() == endpoint.backend)
            .ok_or_else(|| BackendError::NotFound(endpoint.backend.to_owned()))?
            .open(endpoint)
    }
}

#[cfg(test)]
mod tests {
    use embedded_hal::i2c::Operation;

    use super::*;
    use crate::bus::{BusError, I2cTransport, TransportCaps};

    struct Nothing;

    impl I2cTransport for Nothing {
        fn capabilities(&self) -> TransportCaps {
            TransportCaps::UNLIMITED
        }
        fn transaction(&mut self, _: u8, _: &mut [Operation<'_>]) -> Result<(), BusError> {
            Err(BusError::Nack)
        }
    }

    struct Fake(&'static str, bool);

    impl Backend for Fake {
        fn id(&self) -> &'static str {
            self.0
        }
        fn display_name(&self) -> &'static str {
            "Fake"
        }
        fn enumerate(&self) -> Result<Vec<Endpoint>, BackendError> {
            if self.1 {
                return Err(BackendError::Open("no permission".into()));
            }
            Ok(vec![Endpoint {
                backend: self.0,
                path: "p".into(),
                label: "l".into(),
            }])
        }
        fn open(&self, _: &Endpoint) -> Result<OpenedBus, BackendError> {
            Ok(OpenedBus {
                bus: BusHandle::new(Nothing),
                details: vec![],
            })
        }
    }

    #[test]
    fn enumeration_isolates_failing_backends_and_open_routes_by_id() {
        let mut registry = BackendRegistry::new();
        registry.register(Fake("good", false)).unwrap();
        registry.register(Fake("broken", true)).unwrap();
        assert_eq!(
            registry.register(Fake("good", false)),
            Err(DuplicateBackend("good"))
        );

        let (endpoints, errors) = registry.enumerate();
        assert_eq!(endpoints.len(), 1);
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].0, "broken");

        assert!(registry.open(&endpoints[0]).is_ok());
        let unknown = Endpoint {
            backend: "nope",
            path: String::new(),
            label: String::new(),
        };
        assert!(matches!(
            registry.open(&unknown),
            Err(BackendError::NotFound(_))
        ));
    }
}
