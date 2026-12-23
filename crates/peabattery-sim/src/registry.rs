//! Đăng ký các chip mô phỏng vào [`Registry`].

use peabattery_core::{
    Attachment, Capability, ChipDescriptor, ChipSpec, DeviceClass, DuplicateChip, Registry,
};

use crate::charger::{SimCharger, SimChargerConfig};
use crate::control::SimControl;
use crate::gauge::{SimGauge, SimGaugeConfig};

/// Định danh của bộ sạc mô phỏng.
pub const CHARGER_ID: &str = "sim.bq25773";
/// Định danh của đồng hồ pin mô phỏng.
pub const GAUGE_ID: &str = "sim.gauge";

/// Đăng ký bộ sạc và đồng hồ pin mô phỏng; cả hai dùng chung `control`.
pub fn register_all(registry: &mut Registry, control: &SimControl) -> Result<(), DuplicateChip> {
    let charger_control = control.clone();
    registry.register(ChipSpec::new(
        ChipDescriptor {
            id: CHARGER_ID,
            vendor: "peaBattery",
            model: "BQ25773 (sim)",
            class: DeviceClass::Charger,
            revision: None,
            capabilities: &[
                Capability::Telemetry,
                Capability::Maintenance,
                Capability::ChargeControl,
            ],
        },
        Attachment::Virtual,
        move |_| {
            let chip =
                SimCharger::with_control(SimChargerConfig::default(), charger_control.clone());
            Ok(Box::new(chip))
        },
    ))?;

    let gauge_control = control.clone();
    registry.register(ChipSpec::new(
        ChipDescriptor {
            id: GAUGE_ID,
            vendor: "peaBattery",
            model: "Gauge (sim)",
            class: DeviceClass::FuelGauge,
            revision: None,
            capabilities: &[Capability::Telemetry],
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
    fn both_sims_register_and_open_with_matching_descriptors() {
        let control = SimControl::default();
        let mut registry = Registry::new();
        register_all(&mut registry, &control).unwrap();
        assert_eq!(registry.specs().len(), 2);
        for spec in registry.specs() {
            let chip = spec.open(OpenRequest::default()).unwrap();
            assert_eq!(chip.descriptor().id, spec.descriptor.id);
            assert_eq!(chip.descriptor().class, spec.descriptor.class);
            assert_eq!(chip.descriptor().capabilities, spec.descriptor.capabilities);
        }
    }

    #[test]
    fn registering_twice_is_rejected() {
        let control = SimControl::default();
        let mut registry = Registry::new();
        register_all(&mut registry, &control).unwrap();
        assert_eq!(
            register_all(&mut registry, &control),
            Err(DuplicateChip(CHARGER_ID))
        );
    }
}
