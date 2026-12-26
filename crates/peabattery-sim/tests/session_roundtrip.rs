//! Kiểm thử xuyên suốt: SimGauge → registry → session → kênh sự kiện, gồm cả
//! mất liên lạc và luồng bảo mật (unseal/full access/seal).

use std::time::Duration;

use peabattery_core::{
    AccessMode, ControlError, DeviceError, DisconnectReason, OpenRequest, Registry,
    SecurityCommand, SecurityState, SessionConfig, SessionEvent, session,
};
use peabattery_sim::{DEMO_FULL_ACCESS_KEY, DEMO_UNSEAL_KEY};
use peabattery_sim::{GAUGE_ID, GaugeScenario, SimControl, register_all};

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
            assert_eq!(info.pack.cell_count, 4);
        }
        other => panic!("expected Connected, got {other:?}"),
    }
    let mut socs = Vec::new();
    while socs.len() < 3 {
        match events.recv_blocking().unwrap() {
            SessionEvent::Telemetry(t) => {
                socs.push(t.readings.relative_soc_pct.unwrap());
                assert_eq!(t.security, Some(SecurityState::Sealed));
            }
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
fn security_commands_need_control_mode_and_follow_the_sealed_unsealed_full_access_ladder() {
    let control = SimControl::default();
    let registry = registry(&control);
    let spec = registry.find(GAUGE_ID).unwrap();
    let (handle, events) = session::spawn(
        spec.factory(OpenRequest::default()),
        fast(AccessMode::ObserveOnly),
    )
    .unwrap();

    fn next_outcome(
        events: &async_channel::Receiver<SessionEvent>,
    ) -> Result<SecurityState, ControlError> {
        loop {
            if let SessionEvent::SecurityResult { outcome, .. } = events.recv_blocking().unwrap() {
                return outcome;
            }
        }
    }

    handle.send_security_command(SecurityCommand::SendAccessKey(DEMO_UNSEAL_KEY));
    assert_eq!(next_outcome(&events), Err(ControlError::NotInControlMode));

    handle.set_access_mode(AccessMode::Control);
    handle.send_security_command(SecurityCommand::SendAccessKey([0, 0]));
    assert_eq!(
        next_outcome(&events),
        Ok(SecurityState::Sealed),
        "wrong key stays Sealed"
    );

    handle.send_security_command(SecurityCommand::SendAccessKey(DEMO_UNSEAL_KEY));
    assert_eq!(next_outcome(&events), Ok(SecurityState::Unsealed));

    handle.send_security_command(SecurityCommand::SendAccessKey(DEMO_FULL_ACCESS_KEY));
    assert_eq!(next_outcome(&events), Ok(SecurityState::FullAccess));

    handle.send_security_command(SecurityCommand::Seal);
    assert_eq!(next_outcome(&events), Ok(SecurityState::Sealed));
    handle.stop_and_join();
}
