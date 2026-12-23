//! Kiểm thử xuyên suốt: chip mô phỏng → registry → session → kênh sự kiện.

use std::time::Duration;

use peabattery_core::{
    AccessMode, ClassInfo, DeviceError, DisconnectReason, OpenRequest, Registry, SessionConfig,
    SessionEvent, TelemetryBody, session,
};
use peabattery_sim::{
    CHARGER_ID, ChargerScenario, GAUGE_ID, GaugeScenario, SimControl, register_all,
};

fn registry(control: &SimControl) -> Registry {
    let mut registry = Registry::new();
    register_all(&mut registry, control).unwrap();
    registry
}

fn fast(access: AccessMode) -> SessionConfig {
    SessionConfig {
        poll_interval: Duration::from_millis(10),
        max_consecutive_errors: 3,
        access,
        charge_limits: None,
    }
}

#[test]
fn gauge_streams_and_link_loss_ends_the_session() {
    let control = SimControl::default();
    control.set_gauge_scenario(GaugeScenario::Discharge);
    let registry = registry(&control);
    let spec = registry.find(GAUGE_ID).unwrap();
    let (handle, events) = session::spawn(
        spec.factory(OpenRequest::default()),
        fast(AccessMode::ObserveOnly),
    )
    .unwrap();

    match events.recv_blocking().unwrap() {
        SessionEvent::Connected { chip, info } => {
            assert_eq!(chip.id, GAUGE_ID);
            assert!(matches!(info.class, ClassInfo::Gauge(pack) if pack.cell_count == 4));
        }
        other => panic!("expected Connected, got {other:?}"),
    }
    let mut socs = Vec::new();
    while socs.len() < 3 {
        match events.recv_blocking().unwrap() {
            SessionEvent::Telemetry(t) => match t.body {
                TelemetryBody::Gauge(g) => socs.push(g.relative_soc_pct.unwrap()),
                TelemetryBody::Charger(_) => panic!("wrong class"),
            },
            other => panic!("unexpected event {other:?}"),
        }
    }
    assert!(
        socs.windows(2).all(|w| w[1] <= w[0]),
        "SOC must not rise: {socs:?}"
    );

    control.set_link_up(false);
    let mut warnings = 0;
    let reason = loop {
        match events.recv_blocking().unwrap() {
            SessionEvent::Telemetry(_) => {} // còn sót trong hàng đợi trước khi cắt
            SessionEvent::Warning(error) => {
                assert_eq!(error, DeviceError::Timeout);
                warnings += 1;
            }
            SessionEvent::Disconnected(reason) => break reason,
            other => panic!("unexpected {other:?}"),
        }
    };
    assert_eq!(warnings, 2);
    assert_eq!(
        reason,
        DisconnectReason::TooManyErrors(DeviceError::Timeout)
    );
    handle.stop_and_join();
}

#[test]
fn charger_needs_maintain_mode_to_expose_adc_readings() {
    let control = SimControl::default();
    control.set_charger_scenario(ChargerScenario::Charge);
    let registry = registry(&control);
    let spec = registry.find(CHARGER_ID).unwrap();
    let (handle, events) = session::spawn(
        spec.factory(OpenRequest::default()),
        fast(AccessMode::ObserveOnly),
    )
    .unwrap();

    let battery_mv = |event: SessionEvent| match event {
        SessionEvent::Telemetry(t) => match t.body {
            TelemetryBody::Charger(c) => Some(c.battery_voltage_mv),
            TelemetryBody::Gauge(_) => panic!("wrong class"),
        },
        _ => None,
    };

    assert!(matches!(
        events.recv_blocking().unwrap(),
        SessionEvent::Connected { .. }
    ));
    // Quan sát thuần: ADC tắt → không có điện áp pin.
    let mut observed = 0;
    while observed < 3 {
        if let Some(mv) = battery_mv(events.recv_blocking().unwrap()) {
            assert_eq!(mv, None);
            observed += 1;
        }
    }

    handle.set_access_mode(AccessMode::Maintain);
    let mut maintenance = Vec::new();
    let mut first_reading = None;
    while first_reading.is_none() {
        match events.recv_blocking().unwrap() {
            SessionEvent::Maintenance(what) => maintenance.push(what),
            event => first_reading = battery_mv(event).flatten(),
        }
    }
    assert_eq!(maintenance.first(), Some(&"enable_adc"));
    assert!(first_reading.unwrap() > 12_000);
    handle.stop_and_join();
}
