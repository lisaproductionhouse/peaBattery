//! Đăng ký đồng hồ pin mô phỏng vào [`Registry`].

use peabattery_core::{Attachment, Capability, ChipDescriptor, ChipSpec, DuplicateChip, Registry};

use crate::control::SimControl;
use crate::gauge::{SimGauge, SimGaugeConfig};

/// Định danh của đồng hồ pin mô phỏng.
pub const GAUGE_ID: &str = "sim.gauge";

/// Đăng ký đồng hồ pin mô phỏng.
pub fn register_all(registry: &mut Registry, control: &SimControl) -> Result<(), DuplicateChip> {
    let gauge_control = control.clone();
    registry.register(ChipSpec::new(
        ChipDescriptor {
            id: GAUGE_ID,
            vendor: "peaBattery",
            model: "Gauge (sim)",
            revision: None,
            capabilities: &[Capability::Telemetry, Capability::SecurityModes],
        },
        Attachment::Virtual,
        move |_| {
            let chip = SimGauge::with_control(SimGaugeConfig::default(), gauge_control.clone());
            Ok(Box::new(chip))
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use peabattery_core::OpenRequest;

    #[test]
    fn registers_and_opens_with_matching_descriptor() {
        let control = SimControl::default();
        let mut registry = Registry::new();
        register_all(&mut registry, &control).unwrap();
        assert_eq!(registry.specs().len(), 1);
        let spec = &registry.specs()[0];
        let chip = spec.open(OpenRequest::default()).unwrap();
        assert_eq!(chip.descriptor().id, spec.descriptor.id);
        assert_eq!(chip.descriptor().capabilities, spec.descriptor.capabilities);
    }

    #[test]
    fn registering_twice_is_rejected() {
        let control = SimControl::default();
        let mut registry = Registry::new();
        register_all(&mut registry, &control).unwrap();
        assert_eq!(
            register_all(&mut registry, &control),
            Err(DuplicateChip(GAUGE_ID))
        );
    }
}
