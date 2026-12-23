//! The controllers a receiver keeps for the instrument to read: how each starts, what it
//! takes and what returns it.

use super::*;

/// GM2 section 3.3.10: the Soft controller is off at first, values 0 to 63 are off and 64 to
/// 127 on; section 3.5.2 lists it at 0 after Reset All Controllers, and System On puts the
/// initial status back (section 4.9). A Rhythm Channel does not respond to it.
///
/// Spec: gm2/rx/soft-pedal
#[test]
fn the_soft_pedal_switches_at_64_and_starts_off() {
    let mut rig = Rig::new(config());
    let down = |rig: &Rig, on| rig.channel_notes().is_soft_down(channel(on));
    assert!(!down(&rig, 0));
    for (value, on) in [(63, false), (64, true), (127, true), (0, false)] {
        rig.send(0, control_change(67, value));
        assert_eq!(down(&rig, 0), on, "value {value}");
    }
    rig.send(0, control_change(67, 127));
    rig.send(0, control_change(121, 0));
    assert!(!down(&rig, 0), "Reset All Controllers");
    rig.send(0, control_change(67, 127));
    rig.universal(ALL, general_midi(gm::Mode::Level2SystemOn));
    assert!(!down(&rig, 0), "System On");
    rig.send(9, control_change(67, 127));
    assert!(!down(&rig, 9), "a Rhythm Channel");
}
