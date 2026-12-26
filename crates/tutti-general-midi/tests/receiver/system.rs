//! The two System On messages, GM1's and GM2's, and GM System Off (GM2 section 4.9).

use tutti_general_midi::INITIAL_VALUES;
use tutti_general_midi::percussion::SFX_SET;
use tutti_general_midi::system_message::{RESET_DEADLINE, Status};
use tutti_units::Seconds;
use tutti_universal_sysex::tuning::{
    FrequencyData, KeyChange, KeyChanges, NonRealTime, Offsets, ScaleOctave,
    SingleNoteTuningChangeBank,
};

use super::*;

const ON: [(gm::Mode, Status); 2] = [
    (gm::Mode::SystemOn, Status::Level1),
    (gm::Mode::Level2SystemOn, Status::Level2),
];

/// Tells channel 1 things a System message is to undo.
fn change_settings(rig: &mut Rig) {
    for (controller, value) in [(7, 20), (11, 50), (1, 90), (10, 0), (64, 127)] {
        rig.send(0, control_change(controller, value));
    }
    rig.send(0, bend(u32::MAX));
    rig.send(0, registered(Rpn::PITCH_BEND_SENSITIVITY, 24 << 25));
    rig.drum_set(10, 0);
}

/// Every channel's sounds cut, then the reset said.
fn cut_then_reset(status: Status) -> Vec<Event<u32>> {
    let cuts = MidiChannel::all()
        .map(|channel| Event::ChannelVoice(tutti_midi_receiver::Event::SoundOff { channel }));
    cuts.chain([Event::Reset(status)]).collect()
}

/// GM2 sections 4.9.1 and 4.9.2 with 2.5 and 3: System On mutes every sound, which the one
/// [`Event::Reset`] says, and leaves the initial status: no note, the pedals up, every channel's
/// controllers at General MIDI's values whatever the device's own mode has, and Channel 10 the
/// Rhythm Channel.
///
/// Spec: gm2/rx/system-on
#[test]
fn general_midi_on_mutes_and_returns_every_channel_to_its_defaults() {
    for (message, status) in ON {
        let mut rig = Rig::new(own_mode(false));
        change_settings(&mut rig);
        rig.strike(0, 60);
        rig.strike(5, 62);
        assert_eq!(
            rig.universal(ALL, general_midi(message)),
            cut_then_reset(status)
        );
        assert_eq!(rig.channel_notes().sounding_notes().count(), 0);
        assert!(!rig.channel_notes().is_damper_down(channel(0)));
        for on in 0..16 {
            assert_eq!(rig.state(on), INITIAL_VALUES, "{on}");
            assert_eq!(rig.channel_pitch(on), 0.0);
            let role = if on == 9 { Role::Rhythm } else { Role::Melody };
            assert_eq!(rig.receiver.role(channel(on)), role, "{on}");
        }
        // The range is General MIDI's, not the 12 the device starts with nor the 24 a message
        // set.
        assert_eq!(pitches(&rig.send(0, bend(u32::MAX))), [(0, 2.0)]);
        // The pedal is up: a key down and up releases at once.
        let id = rig.strike(0, 64);
        assert_eq!(rig.lift(0, 64), [id]);
    }
}

/// GM2 sections 3.3.1 and 4.9: the initial status has the Standard Set on Channel 10, whose
/// keys take no Note Off (section 2.8.1).
///
/// Spec: gm2/rx/system-on
#[test]
fn general_midi_on_returns_channel_10_to_the_standard_set() {
    for (message, _) in ON {
        let mut rig = Rig::new(config());
        rig.drum_set(9, SFX_SET.get());
        rig.universal(ALL, general_midi(message));
        rig.strike(9, 60);
        assert_eq!(rig.lift(9, 60), []);
    }
}

/// GM2 section 4.9.1: the reset is complete within 100 ms. The receiver's is when the call
/// returns, and the caller's sounds are to be muted within it.
///
/// Spec: gm2/rx/system-on
#[test]
fn the_reset_deadline_is_100_ms() {
    assert_eq!(RESET_DEADLINE, Seconds::new(0.1));
}

/// GM2 sections 2.5 and 4.9: System On puts the device in its initial status, where every
/// channel is in Mode 3 (Omni Off, Poly), whatever mode the device starts in. System Off
/// returns it to that one (section 4.9.3).
///
/// Spec: gm2/rx/initial-mode, gm2/rx/system-on, gm2/rx/system-off
#[test]
fn general_midi_on_puts_a_monophonic_device_in_mode_3() {
    for overlap in [Overlap::Legato, Overlap::Retrigger] {
        for (message, _) in ON {
            let mut rig = Rig::new(own_mode(true).with_mono_overlap(overlap));
            assert!(rig.channel_notes().is_mono(channel(0)));
            rig.universal(ALL, general_midi(message));
            rig.strike(0, 60);
            let second = rig.send(0, note_on(62));
            assert!(
                matches!(notes(&second)[..], [midi1::Event::Start(_)]),
                "{overlap:?} after {message:?}: {second:?}"
            );
            rig.universal(ALL, general_midi(gm::Mode::SystemOff));
            rig.strike(0, 60);
            let second = rig.send(0, note_on(62));
            assert!(
                !matches!(notes(&second)[..], [midi1::Event::Start(_)]),
                "{overlap:?}: {second:?}"
            );
        }
    }
}

/// GM2 section 4.9.3: GM System Off returns a device to its initialized mode: its own bend
/// range and Rhythm Channels.
///
/// Spec: gm2/rx/system-off, m2-118/3.2.1#2
#[test]
fn general_midi_off_returns_to_the_devices_own_mode() {
    let mut rig = Rig::new(own_mode(false));
    rig.universal(ALL, general_midi(gm::Mode::Level2SystemOn));
    change_settings(&mut rig);
    rig.strike(0, 60);
    assert_eq!(
        rig.universal(ALL, general_midi(gm::Mode::SystemOff)),
        cut_then_reset(Status::Initialized)
    );
    assert_eq!(rig.channel_notes().sounding_notes().count(), 0);
    for on in 0..16 {
        assert_eq!(rig.receiver.role(channel(on)), Role::Melody, "{on}");
    }
    assert_eq!(pitches(&rig.send(0, bend(u32::MAX))), [(0, 12.0)]);
}

/// GM2 section 4.9.3: a device that is exclusively GM ignores GM System Off.
///
/// Spec: gm2/rx/system-off
#[test]
fn an_exclusively_general_midi_device_ignores_system_off() {
    let mut rig = Rig::new(config());
    change_settings(&mut rig);
    let id = rig.strike(0, 60);
    let before = rig.state(0);
    assert_eq!(rig.universal(ALL, general_midi(gm::Mode::SystemOff)), []);
    assert_eq!(rig.state(0), before);
    assert_eq!(rig.receiver.role(channel(10)), Role::Rhythm);
    assert!(rig.pitch(id).is_some());
}

/// General MIDI's initial status is what the All Call messages return to their defaults; a
/// device's own knob (the own-ID volume, M1 p.57) is not a message and stays.
///
/// Spec: gm2/rx/system-on, gm2/rx/master-volume
#[test]
fn general_midi_resets_the_master_but_not_the_own_knob() {
    for (message, _) in ON {
        let mut rig = Rig::new(config());
        rig.universal(ALL, coarse_tuning(0x4C));
        rig.universal(ALL, volume(0));
        rig.universal(OWN, volume(0x2000));
        rig.universal(ALL, general_midi(message));
        assert_eq!(rig.volumes(), [0x3FFF, 0x2000]);
        assert_eq!(rig.channel_pitch(0), 0.0, "A440 again");
    }
}

/// A reset that no message asks for is a fresh start: the Master settings of every ID return to
/// their defaults, and the channels to the initialized mode.
#[test]
fn reset_returns_to_the_devices_own_mode_and_every_master_level() {
    let mut rig = Rig::new(own_mode(true));
    rig.universal(ALL, general_midi(gm::Mode::Level2SystemOn));
    rig.universal(ALL, volume(0x2000));
    rig.universal(OWN, volume(0x2000));
    rig.universal(ALL, coarse_tuning(0x4C));
    rig.receiver.reset();
    assert_eq!(rig.volumes(), [0x3FFF; 2]);
    assert_eq!(rig.channel_pitch(0), 0.0);
    assert_eq!(rig.receiver.role(channel(9)), Role::Melody);
    assert!(rig.channel_notes().is_mono(channel(0)));
}

/// MTS stores tuning programs, not channel controls: General MIDI On returns the channels to
/// their initial status, program 0 of bank 0 and no octave offset (RP-020's default), and what
/// the programs hold stays.
///
/// Spec: gm2/rx/system-on
#[test]
fn general_midi_on_returns_the_channels_to_program_zero_and_keeps_the_tables() {
    let mut rig = Rig::new(config());
    let frequency = |note| FrequencyData::equal_tempered(key(note));
    let mut changes = KeyChanges::new();
    let change = KeyChange {
        key: key(60),
        frequency: frequency(65),
    };
    changes.push_within_capacity(change).expect("room");
    let stored = NonRealTime::SingleNoteTuningChangeWithBank(SingleNoteTuningChangeBank {
        bank: U7::MIN,
        program: u7(3),
        changes,
    });
    let mut offsets = [u7(0x40); 12];
    offsets[0] = u7(0x45);
    let octave = NonRealTime::ScaleOctaveTuning1Byte(ScaleOctave {
        channels: Set::masked(1),
        offsets: Offsets(offsets),
    });
    let mts = |message| Universal::NonRealTime(universal::NonRealTime::MidiTuningStandard(message));
    rig.universal(ALL, mts(stored));
    rig.send(0, registered(Rpn::TUNING_PROGRAM_SELECT, 3 << 25));
    rig.universal(ALL, mts(octave));
    let id = rig.strike(0, 60);
    let off = rig.pitch(id).unwrap() - 65.05;
    assert!(off.abs() < 1e-6, "{off}");
    rig.universal(ALL, general_midi(gm::Mode::SystemOn));
    assert_eq!(rig.state(0).tuning_program(), U7::MIN);
    let id = rig.strike(0, 60);
    assert_eq!(rig.pitch(id), Some(60.0));
    let table = rig
        .receiver
        .universal_receiver()
        .tuning()
        .table(U7::MIN, u7(3));
    assert_eq!(table.unwrap().get(key(60)), frequency(65));
}

/// The ids `events` stop, in order.
fn stops(events: &[Event<u32>]) -> Vec<u32> {
    notes(events)
        .into_iter()
        .filter_map(|event| match event {
            midi1::Event::Stop(id) => Some(id),
            _ => None,
        })
        .collect()
}

/// All Sound Off stops every sound of its channel (M1 4.2.1 p. 25): a note that fades by the
/// caller's own rule too, whether its key was still down or not.
///
/// Spec: m1/rx/all-sound-off
#[test]
fn all_sound_off_stops_a_note_that_fades() {
    let mut rig = Rig::new(config());
    let released = rig.strike(0, 60);
    let down = rig.strike(0, 62);
    let elsewhere = rig.strike(1, 64);
    rig.receiver.release(released);
    rig.receiver.stop_fading(released);
    rig.receiver.stop_fading(down);
    rig.receiver.stop_fading(elsewhere);
    assert_eq!(
        stops(&rig.send(0, control_change(120, 0))),
        [released, down]
    );
    assert_eq!(stops(&rig.send(0, control_change(120, 0))), [] as [u32; 0]);
    rig.receiver.end(elsewhere);
    assert_eq!(stops(&rig.send(1, control_change(120, 0))), [] as [u32; 0]);
}

/// What a note sounded may still be fading once a Mono Channel's next note took its sound
/// over: All Sound Off stops it too, until the caller ends it.
///
/// Spec: m1/rx/all-sound-off
#[test]
fn all_sound_off_stops_what_a_mono_takeover_left() {
    let mut rig = Rig::new(own_mode(true));
    let first = rig.strike(0, 60);
    let second = rig.strike(0, 62);
    let mut stopped = stops(&rig.send(0, control_change(120, 0)));
    stopped.sort_unstable();
    assert_eq!(stopped, [first, second]);
}

/// General MIDI System On says every sound goes, tails too ([`Event::Reset`]), so an All
/// Sound Off after it has none of them to stop.
#[test]
fn general_midi_on_leaves_no_fading_note_to_stop() {
    let mut rig = Rig::new(config());
    let id = rig.strike(0, 60);
    rig.receiver.stop_fading(id);
    let events = rig.universal(ALL, general_midi(gm::Mode::Level2SystemOn));
    assert!(events.contains(&Event::Reset(Status::Level2)), "{events:?}");
    assert_eq!(stops(&rig.send(0, control_change(120, 0))), [] as [u32; 0]);
}
