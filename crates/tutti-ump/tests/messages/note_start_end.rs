//! Which message starts or ends a note, in either protocol: a MIDI 1.0 Note On at velocity 0 is
//! a Note Off (M1, Note On) and a MIDI 2.0 one is a Note On (M2-104 section 7.4.2, D.3.1).

use tutti_midi1::channel_voice::{self, NoteNumber};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::midi2::{ControlValue, Velocity};
use tutti_ump::{Address, Group, Message, Ump, midi2};

const ADDRESS: Address = Address {
    group: Group::MIN,
    channel: MidiChannel::MIN,
};

fn note(n: u8) -> NoteNumber {
    NoteNumber::new(n).unwrap()
}

/// Spec: m2-104/rx/velocity-zero-is-a-note-on
#[test]
fn a_note_on_at_velocity_zero_ends_a_midi1_note_and_starts_a_midi2_one() {
    let midi1 = |voice| Message::midi1(ADDRESS, voice);
    let midi2 = |voice| Message::midi2(ADDRESS, voice);
    let key = Some((ADDRESS, note(60)));

    let silent = midi1(channel_voice::Message::note_on(note(60), U7::MIN));
    assert_eq!((silent.started_note(), silent.ended_note()), (None, key));
    let struck = midi1(channel_voice::Message::note_on(
        note(60),
        U7::new(1).unwrap(),
    ));
    assert_eq!((struck.started_note(), struck.ended_note()), (key, None));
    let released = midi1(channel_voice::Message::note_off(note(60), U7::MIN));
    assert_eq!(
        (released.started_note(), released.ended_note()),
        (None, key)
    );

    let silent = midi2(midi2::ChannelVoice::note_on(note(60), Velocity::MIN));
    assert_eq!((silent.started_note(), silent.ended_note()), (key, None));
    let released = midi2(midi2::ChannelVoice::note_off(note(60), Velocity::MIN));
    assert_eq!(
        (released.started_note(), released.ended_note()),
        (None, key)
    );
}

#[test]
fn a_message_that_is_no_note_starts_and_ends_none() {
    let messages = [
        Message::midi1(
            ADDRESS,
            channel_voice::Message::control_change(ControllerNumber::DAMPER_PEDAL, U7::MAX),
        ),
        Message::midi1(
            ADDRESS,
            channel_voice::Message::PolyphonicKeyPressure {
                note: note(60),
                pressure: U7::MAX,
            },
        ),
        Message::midi2(
            ADDRESS,
            midi2::ChannelVoice::control_change(ControllerNumber::DAMPER_PEDAL, ControlValue::MAX),
        ),
        Message::midi2(ADDRESS, midi2::PerNoteManagement::Detach.voice(note(60))),
        Message::System(
            ADDRESS.group,
            tutti_midi1::system::Message::RealTime(tutti_midi1::system::RealTime::Start),
        ),
    ];
    for message in messages {
        assert_eq!(
            (message.started_note(), message.ended_note()),
            (None, None),
            "{message:?}"
        );
    }
}

/// The packet's reading and the message's agree: `Ump::is_note_off` is whether the message
/// ends a note, for every note, velocity and protocol.
#[test]
fn a_packet_is_a_note_off_exactly_when_its_message_ends_a_note() {
    for n in [0, 60, 127] {
        for v in [0u8, 1, 64, 127] {
            let v1 = U7::new(v).unwrap();
            let v2 = Velocity::new(u16::from(v) << 9);
            let messages = [
                Message::midi1(ADDRESS, channel_voice::Message::note_on(note(n), v1)),
                Message::midi1(ADDRESS, channel_voice::Message::note_off(note(n), v1)),
                Message::midi2(ADDRESS, midi2::ChannelVoice::note_on(note(n), v2)),
                Message::midi2(ADDRESS, midi2::ChannelVoice::note_off(note(n), v2)),
            ];
            for message in messages {
                assert_eq!(
                    Ump::from(message).is_note_off(),
                    message.ended_note().is_some(),
                    "{message:?}"
                );
            }
        }
    }
}
