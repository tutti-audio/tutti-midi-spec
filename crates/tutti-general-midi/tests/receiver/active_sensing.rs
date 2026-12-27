//! Active Sensing.

use tutti_midi1::Instant;
use tutti_midi1::active_sensing::{Monitor, TIMEOUT};

use super::*;

/// GM2 section 5.1: an input that had Active Sensing and falls silent turns off every voice,
/// pedal damped ones and a Rhythm Channel's, which ignores Note Off, too.
///
/// Spec: gm2/rx/active-sensing
#[test]
fn a_silent_input_turns_off_every_voice() {
    let mut rig = Rig::new(config());
    let mut input = Monitor::new();
    let start = Instant::from_micros(0);
    assert!(!input.receive_active_sensing(start));
    rig.send(0, control_change(64, 127));
    let damped = rig.strike(0, 60);
    rig.lift(0, 60);
    let down = rig.strike(1, 62);
    let drum = rig.strike(9, 38);
    assert!(!input.on_timeout(start + TIMEOUT));
    assert!(input.on_timeout(input.deadline().unwrap()));
    let events = rig.call(|receiver| {
        let lifted = receiver.turn_voices_off();
        assert!(lifted.damper.contains(MidiChannel::MIN) && lifted.sostenuto.is_empty());
    });
    assert_eq!(released(&events), [damped, down, drum]);
    let again = rig.call(|receiver| {
        receiver.turn_voices_off();
    });
    assert!(again.is_empty(), "once");
}
