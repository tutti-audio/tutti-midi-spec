//! Note On, Note Off, and the messages that decide which notes sound.

use tutti_midi_receiver::LIVE_NOTES;
use tutti_midi1::channel_mode::Mode;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_ump::midi2::Pitch;
use tutti_units::Losses;

use super::*;

/// M2-104 section 7.4.1: the Note Off's velocity, and its attribute, reach the note it ends.
///
/// Spec: m2-104/rx/release-velocity
#[test]
fn a_release_carries_its_velocity_and_attribute() {
    let mut rig = Rig::new(POLY);
    rig.send(0, note_on(60));
    let data = NoteData {
        velocity: Velocity::new(0x1234),
        attribute: Attribute::ManufacturerSpecific(7),
    };
    let off = ChannelVoice::NoteOff {
        note: key(60),
        velocity: data.velocity,
        attribute: data.attribute,
    };
    let release = midi1::Event::Release {
        id: 1,
        data: Some(data),
    };
    assert_eq!(rig.send(0, off), [Event::Note(release)]);
}

/// M2-104 section 7.4.2: a Note On with velocity 0 starts a note, with that velocity.
#[test]
fn a_note_on_at_velocity_zero_starts_a_note() {
    let mut rig = Rig::new(POLY);
    let on = ChannelVoice::note_on(key(62), Velocity::MIN);
    let events = rig.send(0, on);
    let [Event::Note(midi1::Event::Start(note))] = events[..] else {
        panic!("{events:?}");
    };
    assert_eq!((note.id, note.data.velocity), (1, Velocity::MIN));
}

/// M2-104 section 7.4.15.3: an Attribute Pitch 7.9 is the pitch of its note, which goes with
/// the note's start, and the Note Number is an index.
/// Spec: m2-104/7.4.15.3#2
#[test]
fn an_attribute_pitch_is_the_notes_pitch() {
    let mut rig = Rig::new(POLY);
    let attribute = Attribute::Pitch7_9(Pitch::from_q7_9((72 << 9) | 256));
    let on = ChannelVoice::NoteOn {
        note: key(60),
        velocity: DATA.velocity,
        attribute,
    };
    let events = rig.send(0, on);
    assert_eq!(note_pitches(&events), [(1, 72.5)]);
    assert_eq!(rig.pitch(1), Some(72.5));
}

/// M2-104 section 7.4.15: a note's pitch is its key, offset by the Per-Note Pitch Bend over
/// its sensitivity and by the channel's bend and tuning.
#[test]
fn a_pitch_is_the_key_the_per_note_bend_and_the_channels_pitch() {
    let mut rig = Rig::new(POLY);
    rig.send(0, note_on(60));
    assert_eq!(rig.pitch(1), Some(60.0));
    // A quarter of the word above the centre, of 48 semitones: 24, to within the word's
    // unequal halves.
    let per_note = ChannelVoice::PerNotePitchBend {
        note: key(60),
        value: BendValue::new(0xC000_0000),
    };
    rig.send(0, per_note);
    rig.send(0, registered(2, 65 << 25));
    rig.send(0, bend(u32::MAX));
    let pitch = rig.pitch(1).unwrap();
    assert!((pitch - 87.0).abs() < 1e-6, "{pitch}");
    assert_eq!(rig.pitch(9), None);
}

/// M2-104 section 7.4.6: Control Change 88 is no velocity prefix in the MIDI 2.0 Protocol, so
/// the next Note On has the velocity it carries.
///
/// Spec: m2-104/rx/no-velocity-prefix
#[test]
fn control_change_88_is_no_velocity_prefix() {
    let mut rig = Rig::new(POLY);
    assert_eq!(rig.send(0, control_change(88, 127)), []);
    assert_eq!(rig.send(0, note_on(60)), [start(1, 0, 60)]);
}

/// M2-104 section 7.4.6.1: the source note of a Portamento Control is the top 7 bits of its
/// value, and the 25 below are ignored; only the next Note On glides from it.
///
/// Spec: m2-104/rx/portamento-source-note, m2-104/7.4.6.1#1
#[test]
fn a_portamento_source_is_the_top_seven_bits() {
    for below in [0, 1, 0x01FF_FFFF] {
        let mut rig = Rig::new(POLY);
        let control = ChannelVoice::control_change(
            ControllerNumber::PORTAMENTO_CONTROL,
            ControlValue::new(60 << 25 | below),
        );
        rig.send(0, control);
        let glides = |events: &[Event<u32>]| -> Vec<Option<NoteNumber>> {
            events
                .iter()
                .filter_map(|event| match event {
                    Event::Note(midi1::Event::Start(note)) => Some(note.glide_from),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(
            glides(&rig.send(0, note_on(64))),
            [Some(key(60))],
            "{below:#x}"
        );
        assert_eq!(glides(&rig.send(0, note_on(65))), [None], "{below:#x}");
    }
}

/// M1 p.16, over per-note state: a sounding note at the source key moves to the new note,
/// which starts with its number's values, and nothing of the old number reaches it.
#[test]
fn a_portamento_control_moves_the_per_note_values_to_the_new_number() {
    let mut rig = Rig::new(POLY);
    rig.send(0, note_on(60));
    let pressure = |number| ChannelVoice::PolyPressure {
        note: key(number),
        value: ControlValue::MAX,
    };
    rig.send(0, pressure(64));
    rig.send(0, control_change(84, 60));
    assert_eq!(controlled(&rig.send(0, note_on(64))), [2]);
    // The old number reaches what is left of the old note until it is ended, never the new.
    assert_eq!(controlled(&rig.send(0, pressure(60))), [1]);
    rig.receiver.end(1);
    assert!(controlled(&rig.send(0, pressure(60))).is_empty());
    assert_eq!(controlled(&rig.send(0, pressure(64))), [2]);
}

/// M2-104 section 7.4.6.1: the channel count of Mono Mode On is the top 7 bits, and with a
/// count of 1 the channel is mono: the next overlapped note takes the sound over.
///
/// Spec: m2-104/rx/mono-mode-on
#[test]
fn mono_mode_on_reads_the_top_seven_bits_and_makes_the_channel_mono() {
    for below in [0, 1, 0x01FF_FFFF] {
        let mut rig = Rig::new(POLY);
        let mono = ChannelVoice::control_change(
            ControllerNumber::MONO_MODE_ON,
            ControlValue::new(1 << 25 | below),
        );
        rig.send(0, mono);
        assert!(
            rig.receiver.channel_notes().is_mono(channel(0)),
            "{below:#x}"
        );
        rig.send(0, note_on(60));
        let events = rig.send(0, note_on(62));
        assert!(
            matches!(
                events[..],
                [Event::Note(midi1::Event::Retarget { from: 1, .. })]
            ),
            "{events:?}"
        );
    }
}

/// A Mono channel's returning key starts with its number's per-note values again, and the
/// note it replaces hears none of the other number's.
#[test]
fn a_key_that_returns_to_a_mono_channel_takes_its_numbers_values() {
    let mono = Config {
        channel_notes: POLY
            .channel_notes
            .with_basic_channels(midi1::BasicChannels::Each { mono: true }),
        ..POLY
    };
    let mut rig = Rig::new(mono);
    let pressure = |number| ChannelVoice::PolyPressure {
        note: key(number),
        value: ControlValue::MAX,
    };
    rig.send(0, pressure(60));
    assert_eq!(controlled(&rig.send(0, note_on(60))), [1]);
    assert!(controlled(&rig.send(0, note_on(62))).is_empty());
    assert_eq!(controlled(&rig.send(0, pressure(60))), [1]);
    assert_eq!(controlled(&rig.send(0, note_off(62))), [1]);
}

/// MIDI 1.0 Detailed Specification 4.2.1 p.21, M2-104 Appendix B.1: Channel Mode messages are
/// recognized on the Basic Channel alone, and with Omni on every channel's voice messages are
/// read as the Basic Channel's, its state too.
///
/// Spec: m2-104/rx/mode-messages-basic-channel
#[test]
fn a_mode_message_is_read_on_the_basic_channel_and_omni_reads_every_channel_as_it() {
    let one = Config {
        channel_notes: POLY
            .channel_notes
            .with_basic_channels(midi1::BasicChannels::One(
                midi1::Instrument::new(channel(2)).with_mode(Mode::OmniOnPoly),
            )),
        ..POLY
    };
    let mut rig = Rig::new(one);
    assert_eq!(rig.send(5, note_on(60)), [start(1, 2, 60)]);
    assert_eq!(channel_pitches(&rig.send(5, bend(u32::MAX))), [(2, 2.0)]);
    assert_eq!(rig.pitch(1), Some(62.0));
    // Omni on ignores All Notes Off and Reset All Controllers (pp. 24 and 25).
    assert_eq!(rig.send(2, control_change(123, 0)), []);
    assert_eq!(rig.send(2, control_change(121, 0)), []);
    assert_eq!(rig.channel_pitch(2), 2.0);
    // Omni Off on another channel is not recognized.
    assert_eq!(rig.send(5, control_change(124, 0)), []);
    assert_eq!(
        rig.send(2, control_change(124, 0)),
        [release_without_note_off(1)]
    );
    assert_eq!(rig.send(5, note_on(62)), []);
    // Nor is Reset All Controllers, with Omni off.
    assert_eq!(rig.send(5, control_change(121, 0)), []);
}

/// M2-104 section 7.4.5: a previous note responds until a Detach, so a tail pushed out by
/// later strikes of its number is no loss, whether a Note Off or All Notes Off ended it, or
/// the damper still keeps it.
#[test]
fn a_released_strike_the_per_note_state_evicts_is_no_loss() {
    for (pedal, end) in [
        (0, note_off(60)),
        (127, note_off(60)),
        (0, control_change(123, 0)),
        (127, control_change(123, 0)),
    ] {
        let mut rig = Rig::new(POLY);
        rig.send(0, control_change(64, pedal));
        for _ in 0..=LIVE_NOTES {
            rig.send(0, note_on(60));
            rig.send(0, end);
        }
        assert_eq!(rig.receiver.losses(), Losses::ZERO, "{pedal} {end:?}");
    }
    // A note a Mono Channel releases for its next one, its key still down.
    let mut rig = Rig::new(POLY);
    rig.send(0, note_on(60));
    rig.send(0, note_on(61));
    rig.send(0, control_change(68, 127));
    assert!(
        rig.send(0, note_on(62))
            .contains(&release_without_note_off(1))
    );
    rig.send(0, control_change(68, 0));
    for _ in 0..LIVE_NOTES {
        rig.send(0, note_on(60));
        rig.send(0, note_off(60));
    }
    assert_eq!(rig.receiver.losses(), Losses::ZERO);

    let mut rig = Rig::new(POLY);
    for _ in 0..=LIVE_NOTES {
        rig.send(0, note_on(60));
    }
    assert_eq!(
        rig.receiver.losses(),
        Losses::evicted(1),
        "keys still down count"
    );
}

/// MIDI 1.0 Detailed Specification 4.2.1 p.25: All Sound Off stops every note of its channel,
/// tails too, and no per-note value reaches them after.
#[test]
fn all_sound_off_ends_the_per_note_notes() {
    let mut rig = Rig::new(POLY);
    rig.send(0, note_on(60));
    rig.send(0, note_off(60));
    rig.send(0, note_on(62));
    assert_eq!(
        rig.send(0, control_change(120, 0)),
        [
            Event::Note(midi1::Event::Stop(1)),
            Event::Note(midi1::Event::Stop(2)),
            Event::SoundOff {
                channel: channel(0)
            }
        ]
    );
    for number in [60, 62] {
        let pressure = ChannelVoice::PolyPressure {
            note: key(number),
            value: ControlValue::MAX,
        };
        assert_eq!(rig.send(0, pressure), []);
    }
}

/// The caller's own `release` and `end`: a released note counts as having had its Note Off,
/// and an ended one hears nothing.
#[test]
fn a_note_the_caller_ends_hears_nothing() {
    let mut rig = Rig::new(POLY);
    rig.send(0, note_on(60));
    rig.send(0, note_on(62));
    rig.receiver.release(1);
    assert_eq!(rig.send(0, note_off(60)), []);
    let pressure = |number| ChannelVoice::PolyPressure {
        note: key(number),
        value: ControlValue::MAX,
    };
    assert_eq!(controlled(&rig.send(0, pressure(60))), [1]);
    rig.receiver.end(1);
    assert_eq!(rig.pitch(1), None);
    assert!(controlled(&rig.send(0, pressure(60))).is_empty());
    assert_eq!(rig.send(0, note_off(62)), [release(2)]);
    for _ in 0..=LIVE_NOTES {
        rig.send(0, note_on(64));
        rig.receiver.release(rig.next - 1);
    }
    assert_eq!(rig.receiver.losses(), Losses::ZERO);
}

/// A full receiver stops its oldest note, on whatever channel, and nothing reaches it after.
/// A tail it forgets to make room still follows its number, until All Sound Off on its channel.
#[test]
fn a_note_a_full_receiver_drops_hears_nothing_once_it_is_stopped() {
    let small = Config {
        channel_notes: midi1::Config::new(NonZeroUsize::new(2).unwrap()),
        ..POLY
    };
    let pressure = ChannelVoice::PolyPressure {
        note: key(60),
        value: ControlValue::MAX,
    };
    let mut rig = Rig::new(small);
    rig.send(0, note_on(60));
    rig.send(1, note_on(61));
    let events = rig.send(1, note_on(62));
    assert_eq!(events[0], Event::Note(midi1::Event::Stop(1)));
    assert_eq!(rig.send(0, pressure), []);

    let mut rig = Rig::new(small);
    rig.send(0, note_on(60));
    rig.send(0, note_off(60));
    rig.send(0, note_on(61));
    rig.send(0, note_on(62));
    assert_eq!(rig.pitch(1), Some(60.0), "a tail");
    assert_eq!(controlled(&rig.send(0, pressure)), [1]);
    rig.send(0, control_change(120, 0));
    assert_eq!(rig.send(0, pressure), []);
    assert_eq!(rig.pitch(1), None);
}

/// A note the caller fades is one the note rules see no sound of, so no Portamento Control
/// moves it, and it follows its number until it is ended (M2-104 section 7.4.5, p. 51).
#[test]
fn a_fading_note_is_no_portamento_source_and_follows_its_number_until_it_is_ended() {
    let mut rig = Rig::new(POLY);
    rig.send(0, note_on(60));
    rig.receiver.release(1);
    rig.receiver.stop_fading(1);
    let pressure = ChannelVoice::PolyPressure {
        note: key(60),
        value: ControlValue::MAX,
    };
    assert_eq!(controlled(&rig.send(0, pressure)), [1]);
    rig.send(0, control_change(84, 60));
    let events = rig.send(0, note_on(64));
    assert!(
        matches!(events[..], [Event::Note(midi1::Event::Start(_))]),
        "{events:?}"
    );
    rig.receiver.end(1);
    assert!(controlled(&rig.send(0, pressure)).is_empty());
    assert_eq!(rig.receiver.losses(), Losses::ZERO);
}

/// M2-104 section 7.4.5: a Note Off the caller's layer ignores has still come, so a note that
/// goes on sounding past the bound of its number is no loss, and All Notes Off still releases
/// it.
#[test]
fn a_note_off_that_is_ignored_leaves_the_note_sounding_and_makes_its_eviction_no_loss() {
    let mut rig = Rig::new(POLY);
    for _ in 0..=LIVE_NOTES {
        rig.send(0, note_on(60));
        rig.receiver.receive_ignored_note_off(channel(0), key(60));
    }
    assert_eq!(rig.receiver.losses(), Losses::ZERO);
    let released = rig.send(0, control_change(123, 0));
    assert_eq!(released.len(), LIVE_NOTES + 1, "{released:?}");
}

#[test]
fn a_note_is_started_and_ended_by_its_parts() {
    let mut receiver = Receiver::<u32>::new(Group::MIN, POLY);
    let started = receiver.receive_note_on(channel(0), key(60), DATA, 7);
    assert_eq!(started, Some(7));
    assert_eq!(receiver.pitch(7), Some(Semitones::new(60.0)));
    let ended = receiver.receive_note_off(channel(0), key(60), DATA, |_| None);
    assert_eq!(ended, Some(7));
    assert!(receiver.events().contains(&release(7)));
    // A second Note Off of the key ends nothing.
    let again = receiver.receive_note_off(channel(0), key(60), DATA, |_| None);
    assert_eq!(again, None);
    assert!(receiver.events().is_empty());
}

/// An instrument that has not Mode 4 and was asked for it plays with Omni on, and ignores what
/// one voice's part moves, so that it does not reach every voice (p. 23). Switches pass, and once
/// the instrument has a mode it was asked for the same messages are heard.
///
/// Spec: m1/rx/fallback-ignores-continuous
#[test]
fn a_fallen_back_receiver_ignores_continuous_controllers() {
    let instrument = midi1::Instrument::new(channel(0)).with_mode_4(midi1::Mode4::Alternate);
    let config = Config {
        channel_notes: POLY
            .channel_notes
            .with_basic_channels(midi1::BasicChannels::One(instrument)),
        ..POLY
    };
    let mut rig = Rig::new(config);
    rig.send(0, control_change(124, 0));
    rig.send(0, control_change(126, 2));
    assert!(rig.receiver.channel_notes().is_fallen_back(channel(0)));
    rig.send(0, note_on(60));
    let moving = [
        bend(u32::MAX),
        control_change(1, 100),
        control_change(7, 1),
        ChannelVoice::ChannelPressure(ControlValue::MAX),
    ];
    let start = *rig.receiver.channel(channel(0));
    for message in moving {
        assert_eq!(rig.send(0, message), [], "{message:?}");
    }
    assert_eq!(rig.receiver.channel(channel(0)), &start);
    rig.send(0, control_change(64, 127));
    assert!(rig.receiver.channel_notes().is_damper_down(channel(0)));

    rig.send(0, control_change(127, 0));
    assert!(!rig.receiver.channel_notes().is_fallen_back(channel(0)));
    for message in moving {
        rig.send(0, message);
    }
    assert_eq!(rig.receiver.channel_pitch(channel(0)), Semitones::new(2.0));
    assert_eq!(
        rig.receiver
            .channel(channel(0))
            .controller(ControllerNumber::CHANNEL_VOLUME),
        ControlValue::new(1 << 25)
    );
}
