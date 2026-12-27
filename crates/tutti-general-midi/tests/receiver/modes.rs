//! Channels, polyphony and modes (GM2 sections 2.2, 2.3, 2.5 and 3.5).

use tutti_general_midi::{INITIAL_VALUES, POLYPHONY};

use tutti_midi_receiver::ItemSet;
use tutti_units::Cents;

use super::*;

/// GM2 sections 2.3 to 2.5 and 3: all 16 channels answer, each in Mode 3 with General MIDI's
/// initial values.
///
/// Spec: gm2/rx/sixteen-channels, gm2/rx/initial-mode
#[test]
fn all_16_channels_start_in_mode_3_with_the_initial_values() {
    let mut rig = Rig::new(config());
    for on in 0..16 {
        let role = if on == 9 { Role::Rhythm } else { Role::Melody };
        assert_eq!(rig.state(on), general_midi_start(role));
        let first = rig.strike(on, 60);
        let second = rig.strike(on, 62);
        assert!(rig.pitch(first).is_some(), "channel {on}");
        assert!(rig.pitch(second).is_some(), "channel {on}");
    }
    assert_eq!(rig.channel_notes().sounding_notes().count(), 32);
}

/// GM2 section 2.2: 32 notes or more sound at once, whatever smaller number the configuration
/// gives.
///
/// Spec: gm2/rx/polyphony
#[test]
fn it_keeps_32_notes_however_few_it_is_configured_for() {
    let small = Config {
        notes: NonZeroUsize::MIN,
        ..config()
    };
    let mut rig = Rig::new(small);
    for number in 0..u8::try_from(POLYPHONY).unwrap() {
        rig.strike(0, 40 + number);
    }
    assert_eq!(POLYPHONY, 32);
    assert_eq!(rig.channel_notes().sounding_notes().count(), 32);
    assert_eq!(rig.receiver.losses(), Losses::ZERO);
}

/// GM2 section 2.5: a Melody Channel takes Mode 4 with M of 1, and Poly Mode On returns it to
/// Mode 3 (section 3.5.7). Either turns its notes off.
///
/// Spec: gm2/rx/mode-4, gm2/rx/mono-poly-messages
#[test]
fn a_melody_channel_takes_mode_4_with_m_of_1() {
    let mut rig = Rig::new(config());
    let first = rig.strike(0, 60);
    assert_eq!(released(&rig.send(0, control_change(126, 1))), [first]);
    let first_down = rig.strike(0, 62);
    let next = rig.send(0, note_on(64));
    assert!(
        matches!(notes(&next)[..], [midi1::Event::Retarget { from, .. }] if from == first_down),
        "{next:?}"
    );
    assert_eq!(released(&rig.send(0, control_change(127, 0))).len(), 1);
    rig.strike(0, 65);
    let next = rig.send(0, note_on(67));
    assert!(
        matches!(notes(&next)[..], [midi1::Event::Start(_)]),
        "{next:?}"
    );
}

/// GM2 section 2.5: a Mode message with any other M does nothing, and so turns no note off.
///
/// Spec: gm2/rx/mode-4
#[test]
fn a_mono_mode_on_for_other_than_one_channel_is_ignored() {
    for m in [0, 2, 16] {
        let mut rig = Rig::new(config());
        for on in [0, 9] {
            rig.strike(on, 60);
            assert_eq!(rig.send(on, control_change(126, m)), [], "M = {m}");
            assert!(!rig.channel_notes().is_mono(channel(on)));
        }
    }
}

/// GM2 sections 3.5.4 and 3.5.5: Omni Mode Off and On turn the channel's notes off and do not
/// change the mode, Omni not being supported. So All Notes Off is still obeyed after Omni Mode
/// On, which M1 p.24 would have a receiver with Omni on ignore.
///
/// Spec: gm2/rx/omni-messages
#[test]
fn omni_mode_on_leaves_all_notes_off_obeyed_and_the_channel_polyphonic() {
    let mut rig = Rig::new(config());
    for omni in [124, 125] {
        let id = rig.strike(0, 60);
        assert_eq!(released(&rig.send(0, control_change(omni, 0))), [id]);
    }
    let first = rig.strike(0, 62);
    let second = rig.strike(0, 64);
    assert_eq!(
        released(&rig.send(0, control_change(123, 0))),
        [first, second]
    );
}

/// GM2 sections 3.5.1 to 3.5.3, on a Melody and on a Rhythm Channel: All Sound Off stops every
/// note, All Notes Off releases it, and Reset All Controllers returns Expression and keeps
/// Channel Volume and Pan.
///
/// Spec: gm2/rx/all-off-messages
#[test]
fn the_all_off_messages_are_answered() {
    for on in [0, 9] {
        let mut rig = Rig::new(config());
        let id = rig.strike(on, 60);
        assert_eq!(
            notes(&rig.send(on, control_change(120, 0))),
            [midi1::Event::Stop(id)]
        );
        let id = rig.strike(on, 60);
        assert_eq!(released(&rig.send(on, control_change(123, 0))), [id]);
        for (controller, value) in [(7, 20), (10, 0), (11, 5)] {
            rig.send(on, control_change(controller, value));
        }
        let before = rig.state(on);
        rig.send(on, control_change(121, 0));
        let after = rig.state(on);
        let fresh = INITIAL_VALUES;
        assert_eq!(after.expression(), fresh.expression());
        assert_eq!(after.volume(), before.volume());
        assert_eq!(after.pan_steps(), before.pan_steps());
    }
}

/// GM2 sections 3.3.21, 3.3.22 and 3.4.5: Data Entry sets the selected parameter, and after
/// RPN NULL it is ignored.
///
/// Spec: gm2/rx/data-entry
#[test]
fn data_entry_sets_the_selected_parameter_until_rpn_null() {
    use tutti_midi1::channel_voice::Message;
    let mut rig = Rig::new(config());
    // Returns whether the message set or selected anything the receiver is told of.
    let send = |rig: &mut Rig, controller, value| {
        let message = Message::ControlChange {
            controller: ControllerNumber::new(controller).unwrap(),
            value: u7(value),
        };
        let voice = rig.receiver.translate(channel(0), message);
        if let Some(voice) = voice {
            rig.send(0, voice);
        }
        voice.is_some()
    };
    // RPN 00/00, Pitch Bend Sensitivity, to 12 semitones.
    for (controller, value) in [(101, 0), (100, 0)] {
        send(&mut rig, controller, value);
    }
    assert!(send(&mut rig, 6, 12));
    assert_eq!(pitches(&rig.send(0, bend(u32::MAX))), [(0, 12.0)]);
    for (controller, value) in [(101, 127), (100, 127)] {
        send(&mut rig, controller, value);
    }
    let null = rig.items(0);
    assert!(!send(&mut rig, 6, 3), "Data Entry after RPN NULL");
    assert_eq!(rig.items(0).differences(&null), ItemSet::EMPTY);
}

/// A configuration is a `const`, with Channels 10 and 11 switchable (GM2 section 2.4) and, in
/// the initialized mode of General MIDI 2, Channel 10 the Rhythm Channel.
#[test]
fn a_configuration_is_a_const() {
    const CONFIG: Config = Config::new(
        NonZeroUsize::new(64).unwrap(),
        Semitones::new(48.0),
        Capacity::DEFAULT,
    );
    const MODE: InitializedMode = InitializedMode::general_midi_2();
    const LEVEL: Level2 = Level2::new();
    assert_eq!(CONFIG.modes, Modes::GeneralMidi(GeneralMidi::Level2(LEVEL)));
    assert_eq!(
        LEVEL.switchable_channels,
        Set::from([channel(9), channel(10)])
    );
    assert_eq!(MODE.rhythm_channels, Set::from([channel(9)]));
}

/// M1 p.A-4: a switch between Poly and Mono turns the notes off, one made on the device too,
/// and the caller is told.
#[test]
fn a_mode_set_on_the_device_releases_and_reports() {
    let mut rig = Rig::new(config());
    let id = rig.strike(0, 60);
    let events = rig.call(|receiver| receiver.set_mono(channel(0), true));
    assert_eq!(released(&events), [id]);
    assert_eq!(rig.call(|receiver| receiver.set_mono(channel(0), true)), []);
}

/// Spec: gm2/rx/channel-coarse-range
#[test]
fn channel_coarse_tuning_reaches_12_semitones_either_way() {
    let mut rig = Rig::new(config());
    for semitones in [-12_i32, 12] {
        let msb = u32::try_from(64 + semitones).unwrap();
        rig.send(0, registered(Rpn::CHANNEL_COARSE_TUNING, msb << 25));
        let id = rig.strike(0, 60);
        assert_eq!(rig.pitch(id), Some(f64::from(60 + semitones)));
        rig.lift(0, 60);
    }
}

/// Spec: gm2/rx/portamento-mode-4
#[test]
fn a_mode_4_channel_glides_and_starts_with_portamento_time_0() {
    let mut rig = Rig::new(config());
    let time = rig.state(0).controller(ControllerNumber::PORTAMENTO_TIME);
    assert_eq!(time, ControlValue::MIN);
    rig.send(0, control_change(126, 1));
    rig.send(0, control_change(65, 127));
    rig.strike(0, 60);
    let events = rig.send(0, note_on(64));
    // Legato: the sounding voice goes on to the new note, gliding from the old key.
    let [
        Event::ChannelVoice(tutti_midi_receiver::Event::Note(midi1::Event::Retarget {
            to, ..
        })),
    ] = events[..]
    else {
        panic!("{events:?}");
    };
    assert_eq!(to.glide_from, Some(key(60)));
}

/// Spec: rp-045/rx/modulation-depth-minimum
#[test]
fn the_modulation_depth_range_reaches_6_semitones() {
    let mut rig = Rig::new(config());
    rig.send(0, registered(Rpn::MODULATION_DEPTH_RANGE, 6 << 25));
    let range = rig.state(0).modulation_depth_range();
    assert_eq!(range, Cents::new(600.0));
}
