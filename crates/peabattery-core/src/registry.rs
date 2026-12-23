//! Danh mục các chip có thể mở.
//!
//! Mỗi crate chip đăng ký một [`ChipSpec`]; UI liệt kê và mở chip qua đây mà không
//! biết chip cụ thể. Thêm chip = thêm một `ChipSpec`, không sửa UI.

use std::fmt;
use std::sync::Arc;

use thiserror::Error;

use crate::bus::BusHandle;
use crate::chip::{Chip, ChipDescriptor, ChipFactory, DeviceClass};
use crate::error::DeviceError;

/// Chip gắn với thế giới bên ngoài bằng cách nào.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attachment {
    /// Không cần bus (bộ mô phỏng cấp cao).
    Virtual,
    /// Nói chuyện qua I²C; `default_address` là địa chỉ 7-bit mặc định.
    I2c { default_address: u8 },
}

/// Thứ cần có để mở một chip.
#[derive(Debug, Clone, Default)]
pub struct OpenRequest {
    /// Bắt buộc với [`Attachment::I2c`].
    pub bus: Option<BusHandle>,
    /// Ghi đè địa chỉ mặc định.
    pub address: Option<u8>,
}

type OpenFn = dyn Fn(OpenRequest) -> Result<Box<dyn Chip>, DeviceError> + Send + Sync;

/// Khai báo một dòng chip: mô tả tĩnh + cách gắn + cách mở.
#[derive(Clone)]
pub struct ChipSpec {
    pub descriptor: ChipDescriptor,
    pub attachment: Attachment,
    open: Arc<OpenFn>,
}

impl fmt::Debug for ChipSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChipSpec")
            .field("descriptor", &self.descriptor)
            .field("attachment", &self.attachment)
            .finish_non_exhaustive()
    }
}

impl ChipSpec {
    pub fn new(
        descriptor: ChipDescriptor,
        attachment: Attachment,
        open: impl Fn(OpenRequest) -> Result<Box<dyn Chip>, DeviceError> + Send + Sync + 'static,
    ) -> Self {
        Self {
            descriptor,
            attachment,
            open: Arc::new(open),
        }
    }

    pub fn open(&self, request: OpenRequest) -> Result<Box<dyn Chip>, DeviceError> {
        (self.open)(request)
    }

    /// Dạng dùng cho [`crate::session::spawn`]: việc mở chạy trong luồng session.
    pub fn factory(&self, request: OpenRequest) -> ChipFactory {
        let open = Arc::clone(&self.open);
        Box::new(move || open(request))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("chip id `{0}` is already registered")]
pub struct DuplicateChip(pub &'static str);

#[derive(Debug, Clone, Default)]
pub struct Registry {
    specs: Vec<ChipSpec>,
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, spec: ChipSpec) -> Result<(), DuplicateChip> {
        if self.find(spec.descriptor.id).is_some() {
            return Err(DuplicateChip(spec.descriptor.id));
        }
        self.specs.push(spec);
        Ok(())
    }

    pub fn specs(&self) -> &[ChipSpec] {
        &self.specs
    }

    pub fn find(&self, id: &str) -> Option<&ChipSpec> {
        self.specs.iter().find(|spec| spec.descriptor.id == id)
    }

    pub fn of_class(&self, class: DeviceClass) -> impl Iterator<Item = &ChipSpec> + '_ {
        self.specs
            .iter()
            .filter(move |spec| spec.descriptor.class == class)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chip::Capability;
    use crate::telemetry::{ChipInfo, ClassInfo, Telemetry};

    struct Dummy(ChipDescriptor);

    impl Chip for Dummy {
        fn descriptor(&self) -> &ChipDescriptor {
            &self.0
        }
        fn identify(&mut self) -> Result<ChipInfo, DeviceError> {
            Ok(ChipInfo {
                identity: vec![],
                class: ClassInfo::Gauge(Default::default()),
            })
        }
        fn poll(&mut self) -> Result<Telemetry, DeviceError> {
            Err(DeviceError::Unsupported("dummy"))
        }
    }

    fn descriptor(id: &'static str, class: DeviceClass) -> ChipDescriptor {
        ChipDescriptor {
            id,
            vendor: "test",
            model: "Dummy",
            class,
            revision: None,
            capabilities: &[Capability::Telemetry],
        }
    }

    fn spec(id: &'static str, class: DeviceClass) -> ChipSpec {
        let d = descriptor(id, class);
        ChipSpec::new(d.clone(), Attachment::Virtual, move |_| {
            Ok(Box::new(Dummy(d.clone())))
        })
    }

    #[test]
    fn registers_finds_and_filters_by_class() {
        let mut registry = Registry::new();
        registry.register(spec("a", DeviceClass::Charger)).unwrap();
        registry
            .register(spec("b", DeviceClass::FuelGauge))
            .unwrap();
        registry.register(spec("c", DeviceClass::Charger)).unwrap();

        assert_eq!(registry.specs().len(), 3);
        assert!(registry.find("b").is_some());
        assert!(registry.find("zzz").is_none());
        let chargers: Vec<_> = registry
            .of_class(DeviceClass::Charger)
            .map(|s| s.descriptor.id)
            .collect();
        assert_eq!(chargers, ["a", "c"]);
    }

    #[test]
    fn duplicate_ids_are_rejected() {
        let mut registry = Registry::new();
        registry.register(spec("a", DeviceClass::Charger)).unwrap();
        assert_eq!(
            registry.register(spec("a", DeviceClass::FuelGauge)),
            Err(DuplicateChip("a"))
        );
    }

    #[test]
    fn factory_opens_the_chip_when_called() {
        let spec = spec("a", DeviceClass::Charger);
        let factory = spec.factory(OpenRequest::default());
        let chip = factory().unwrap();
        assert_eq!(chip.descriptor().id, "a");
    }
}
