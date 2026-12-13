//! `NoteVelocity`: the whole 16-bit field of a MIDI 2.0 Note On or Note Off,
//! zero included (M2-104 section 7.4.2).

use tutti_midi1::MidiChannel;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_ump::channel_voice::NoteVelocity;
use tutti_ump::midi2;
use tutti_ump::{Address, Message, Ump};

/// Every `u16` is a velocity: `new` keeps it and `get` gives it back, and the
/// bounds are the field's ends.
#[test]
fn the_whole_field_is_a_velocity() {
    for raw in [0, 1, 0x7FFF, 0x8000, 0xFFFE, 0xFFFF] {
        let v = NoteVelocity::new(raw);
        assert_eq!(v.get(), raw);
        assert_eq!(u16::from(v), raw);
    }
    assert_eq!(NoteVelocity::MIN.get(), 0);
    assert_eq!(NoteVelocity::MAX.get(), 0xFFFF);
}

/// The velocity sits in the top 16 bits of the packet's second word, through a
/// Note On and a Note Off, and decodes back as the same `NoteVelocity` (a Note
/// On at velocity 0 stays a Note On).
#[test]
fn a_velocity_survives_encode_and_decode() {
    let address = Address::from(MidiChannel::new(5).unwrap());
    let note = NoteNumber::new(64).unwrap();
    for raw in [0, 1, 0x00FF, 0x8000, 0xABCD, 0xFFFF] {
        let v = NoteVelocity::new(raw);
        for voice in [
            midi2::ChannelVoice::note_on(note, v),
            midi2::ChannelVoice::note_off(note, v),
        ] {
            let ump = Ump::from(Message::Midi2ChannelVoice(address, voice));
            assert_eq!(ump.words()[1], u32::from(raw) << 16, "{raw:#06x}");
            assert_eq!(
                ump.decode().unwrap(),
                Message::Midi2ChannelVoice(address, voice),
                "{raw:#06x}"
            );
        }
    }
}
