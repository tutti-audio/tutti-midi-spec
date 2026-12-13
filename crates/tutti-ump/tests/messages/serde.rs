//! The address types read back only what they would construct, and write the
//! bare number. Run with `--features serde`.
#![cfg(feature = "serde")]

use proptest::prelude::*;
use serde::{Serialize, de::DeserializeOwned};
use std::fmt::Debug;
use tutti_ump::flex::{ChordType, ReservedAccents, SetTempo, SharpsFlats};
use tutti_ump::function_block;
use tutti_ump::function_block::GroupSpan;
use tutti_ump::mixed_data_set::ChunkUmps;
use tutti_ump::sysex7;
use tutti_ump::sysex8;

use tutti_midi1::MidiChannel;
use tutti_midi1::controller::ControllerNumber;
use tutti_ump::midi2::{OtherAttribute, Pitch};
use tutti_ump::reserved::Field;
use tutti_ump::reserved::Reserved;
use tutti_ump::utility::{TicksPerQuarterNote, Timestamp};
use tutti_ump::{Message, MidiGroup, Ump};
use tutti_ump::{
    channel_voice::BendValue, channel_voice::ControlValue, channel_voice::NoteVelocity,
};

use crate::common;

fn check<T>(what: &str, max: u8, make: fn(u8) -> Option<T>, get: fn(&T) -> u8)
where
    T: Serialize + DeserializeOwned + PartialEq + Debug,
{
    // 0 and max: accepted, and written as the bare number.
    for raw in [0, max] {
        let value = make(raw).unwrap();
        let text = serde_json::to_string(&value).unwrap();
        assert_eq!(text, raw.to_string());
        let back: T = serde_json::from_str(&text).unwrap();
        assert_eq!(get(&back), raw);
        assert_eq!(back, value);
    }
    // max + 1, 200 and 255: refused, with the raw and the width in the message.
    for raw in [max + 1, 200, 255] {
        let err = serde_json::from_str::<T>(&raw.to_string()).unwrap_err();
        // The message names the number and the width.
        let message = err.to_string();
        for part in [what.to_string(), raw.to_string()] {
            assert!(message.contains(&part), "{message} lacks {part}");
        }
    }
    // Not a `u8` at all.
    assert!(serde_json::from_str::<T>("-1").is_err());
    assert!(serde_json::from_str::<T>("256").is_err());
    assert!(serde_json::from_str::<T>("\"3\"").is_err());
}

#[test]
fn a_number_above_the_range_is_refused() {
    check("within 4 bits", 15, MidiChannel::new, |v| v.get());
    check("within 4 bits", 15, MidiGroup::new, |v| v.get());
    check("within 7 bits", 127, ControllerNumber::new, |v| v.get());
}

#[test]
fn the_bytes_are_the_bare_number() {
    assert_eq!(
        serde_json::to_string(&MidiChannel::new(3).unwrap()).unwrap(),
        "3"
    );
    assert_eq!(
        serde_json::to_string(&MidiGroup::new(15).unwrap()).unwrap(),
        "15"
    );
    assert_eq!(
        serde_json::to_string(&ControllerNumber::new(74).unwrap()).unwrap(),
        "74"
    );
    assert_eq!(
        serde_json::to_string(&[MidiChannel::new(1).unwrap(), MidiChannel::new(2).unwrap()])
            .unwrap(),
        "[1,2]"
    );
}

/// A whole-range word is written as the bare number and read back unchanged.
#[test]
fn a_whole_range_word_is_the_bare_number() {
    for raw in [0u32, 1, 0x8000_0000, u32::MAX] {
        let control = serde_json::to_string(&ControlValue::new(raw)).unwrap();
        let bend = serde_json::to_string(&BendValue::new(raw)).unwrap();
        let pitch = serde_json::to_string(&Pitch::from_q7_25(raw)).unwrap();
        assert_eq!(
            (control.as_str(), bend.as_str(), pitch.as_str()),
            (&*raw.to_string(), &*raw.to_string(), &*raw.to_string())
        );
        assert_eq!(
            serde_json::from_str::<ControlValue>(&control).unwrap(),
            ControlValue::new(raw)
        );
        assert_eq!(
            serde_json::from_str::<BendValue>(&bend).unwrap(),
            BendValue::new(raw)
        );
        assert_eq!(
            serde_json::from_str::<Pitch>(&pitch).unwrap(),
            Pitch::from_q7_25(raw)
        );
    }
    assert!(serde_json::from_str::<ControlValue>("4294967296").is_err());
    for raw in [0u16, 1, 0x8000, 0xABCD, u16::MAX] {
        let velocity = serde_json::to_string(&NoteVelocity::new(raw)).unwrap();
        assert_eq!(velocity, raw.to_string());
        assert_eq!(
            serde_json::from_str::<NoteVelocity>(&velocity).unwrap(),
            NoteVelocity::new(raw)
        );
    }
}

fn bounded_edges<T>(lo: i32, hi: i32)
where
    T: Serialize + DeserializeOwned + PartialEq + Debug,
{
    for raw in [lo, hi] {
        let value: T = serde_json::from_str(&raw.to_string()).unwrap();
        assert_eq!(serde_json::to_string(&value).unwrap(), raw.to_string());
    }
    for raw in [lo - 1, hi + 1] {
        assert!(
            serde_json::from_str::<T>(&raw.to_string()).is_err(),
            "{raw}"
        );
    }
}

/// Each range-checked field reads back its own inclusive range and refuses the
/// numbers one past either end.
#[test]
fn a_bounded_field_is_refused_one_past_either_end() {
    bounded_edges::<function_block::Id>(0, 31);
    bounded_edges::<GroupSpan>(1, 16);
    bounded_edges::<ChordType>(0, 0x1B);
    bounded_edges::<function_block::Count>(0, 32);
    bounded_edges::<TicksPerQuarterNote>(1, 65535);
    bounded_edges::<SharpsFlats>(-7, 7);
}

/// A packet read back keeps its length within its capacity.
#[test]
fn a_packet_longer_than_its_capacity_is_refused() {
    let seven = sysex7::Packet::new(tutti_ump::sysex7::Form::Complete, &[1, 2, 3]).unwrap();
    let text = serde_json::to_string(&seven).unwrap();
    assert_eq!(
        serde_json::from_str::<sysex7::Packet>(&text).unwrap(),
        seven
    );
    assert!(serde_json::from_str::<sysex7::Packet>(r#"["Complete",7,[0,0,0,0,0,0]]"#).is_err());
    assert!(serde_json::from_str::<sysex7::Packet>(r#"["Complete",1,[128,0,0,0,0,0]]"#).is_err());
    assert!(
        serde_json::from_str::<sysex8::Packet>(r#"["Complete",0,14,[0,0,0,0,0,0,0,0,0,0,0,0,0]]"#)
            .is_err()
    );
}

proptest! {
    #![proptest_config(common::config(20_000))]

    /// Every message a packet decodes to is read back from its serde form
    /// equal to itself.
    #[test]
    fn a_decoded_message_survives_serde(w in any::<[u32; 4]>(), sel in any::<u8>()) {
        let ump = Ump::masked(common::shape(w, sel));
        if let Ok(message) = ump.decode() {
            let text = serde_json::to_string(&message).unwrap();
            let back: Message = serde_json::from_str(&text).unwrap();
            prop_assert_eq!(back, message);
        }
    }
}

/// A reserved value is read back only when it is one: the decoder's own reserved
/// raws round-trip, and a raw in range, an attribute type a table defines, or
/// accents of a defined shape are refused.
#[test]
fn a_reserved_value_that_is_not_reserved_is_refused() {
    let reserved: Field<function_block::Id> = serde_json::from_str(r#"{"Reserved":40}"#).unwrap();
    assert_eq!(
        serde_json::to_string(&reserved).unwrap(),
        r#"{"Reserved":40}"#
    );
    let value: Field<function_block::Id> = serde_json::from_str(r#"{"Value":5}"#).unwrap();
    assert_eq!(value.value(), Some(function_block::Id::new(5).unwrap()));
    assert!(serde_json::from_str::<Field<function_block::Id>>(r#"{"Reserved":5}"#).is_err());
    assert!(serde_json::from_str::<Field<function_block::Id>>(r#"{"Value":32}"#).is_err());

    let attribute: OtherAttribute = serde_json::from_str("[4,9]").unwrap();
    assert_eq!((attribute.kind(), attribute.data()), (4, 9));
    assert_eq!(serde_json::to_string(&attribute).unwrap(), "[4,9]");
    for kind in [0u8, 3] {
        assert!(serde_json::from_str::<OtherAttribute>(&format!("[{kind},0]")).is_err());
    }

    let accents: ReservedAccents = serde_json::from_str("[0,3,0]").unwrap();
    assert_eq!(accents.parts(), [0, 3, 0]);
    for parts in ["[3,0,0]", "[3,2,0]", "[3,2,1]"] {
        assert!(
            serde_json::from_str::<ReservedAccents>(parts).is_err(),
            "{parts}"
        );
    }
}

/// A packet's bytes past its length are zero, as `take` and `new` leave them.
#[test]
fn a_packet_with_bytes_past_its_length_is_refused() {
    assert!(serde_json::from_str::<sysex7::Packet>(r#"["Complete",1,[5,0,0,0,0,0]]"#).is_ok());
    assert!(serde_json::from_str::<sysex7::Packet>(r#"["Complete",1,[5,9,0,0,0,0]]"#).is_err());
    let eight =
        |len: u8, tail: u8| format!(r#"["Complete",0,{len},[5,{tail},0,0,0,0,0,0,0,0,0,0,0]]"#);
    assert!(serde_json::from_str::<sysex8::Packet>(&eight(1, 0)).is_ok());
    assert!(serde_json::from_str::<sysex8::Packet>(&eight(1, 9)).is_err());
}

/// Every `u8` is a reserved raw of some field, so a `Reserved` is the bare
/// number for all 256, and a number that is no `u8` is refused.
#[test]
fn a_reserved_raw_is_the_bare_byte() {
    for raw in 0..=u8::MAX {
        let text = raw.to_string();
        let back: Reserved = serde_json::from_str(&text).unwrap();
        assert_eq!(back.get(), raw);
        assert_eq!(serde_json::to_string(&back).unwrap(), text);
    }
    assert!(serde_json::from_str::<Reserved>("256").is_err());
    assert!(serde_json::from_str::<Reserved>("-1").is_err());
}

/// A tempo, a tick count and the SysEx 8 stream id and count hold every raw of their width, so each
/// is the bare number on the wire and a number past its width is refused.
#[test]
fn the_whole_width_newtypes_are_the_bare_number() {
    for raw in [0u32, 1, 50_000_000, u32::MAX] {
        let text = serde_json::to_string(&SetTempo::new(raw)).unwrap();
        assert_eq!(text, raw.to_string());
        assert_eq!(
            serde_json::from_str::<SetTempo>(&text).unwrap(),
            SetTempo::new(raw)
        );
    }
    assert!(serde_json::from_str::<SetTempo>("4294967296").is_err());
    for raw in [0u16, 1, 0xABCD, u16::MAX] {
        let text = serde_json::to_string(&Timestamp::new(raw)).unwrap();
        assert_eq!(text, raw.to_string());
        assert_eq!(
            serde_json::from_str::<Timestamp>(&text).unwrap(),
            Timestamp::new(raw)
        );
    }
    assert!(serde_json::from_str::<Timestamp>("65536").is_err());
    for raw in [0u8, 1, 0x7F, u8::MAX] {
        let id = serde_json::to_string(&sysex8::StreamId::new(raw)).unwrap();
        let count = serde_json::to_string(&sysex8::MaxStreams::new(raw)).unwrap();
        assert_eq!(
            (id.as_str(), count.as_str()),
            (&*raw.to_string(), &*raw.to_string())
        );
        assert_eq!(
            serde_json::from_str::<sysex8::StreamId>(&id).unwrap(),
            sysex8::StreamId::new(raw)
        );
        assert_eq!(
            serde_json::from_str::<sysex8::MaxStreams>(&count).unwrap(),
            sysex8::MaxStreams::new(raw)
        );
    }
    assert!(serde_json::from_str::<sysex8::StreamId>("256").is_err());
    assert!(serde_json::from_str::<sysex8::MaxStreams>("-1").is_err());
}

/// A packet is its four words, whatever its message type uses; a chunk count is
/// its bare number and refuses the first number past the table.
#[test]
fn a_packet_is_its_four_words_and_a_chunk_count_its_bare_number() {
    let packet = Ump::masked([0x4090_3C00, 0x8000_0000, 0, 0]);
    let text = serde_json::to_string(&packet).unwrap();
    assert_eq!(text, "[1083194368,2147483648,0,0]");
    assert_eq!(serde_json::from_str::<Ump>(&text).unwrap(), packet);
    assert!(serde_json::from_str::<Ump>("[1,2,3]").is_err());

    let chunk = ChunkUmps::new(4094).unwrap();
    assert_eq!(serde_json::to_string(&chunk).unwrap(), "4094");
    assert_eq!(serde_json::from_str::<ChunkUmps>("4094").unwrap(), chunk);
    assert!(serde_json::from_str::<ChunkUmps>("0").is_err());
    assert!(serde_json::from_str::<ChunkUmps>("4095").is_err());
}

/// The schemes read back as written.
#[test]
fn a_scheme_reads_back_as_written() {
    use tutti_ump::midi2::PerNoteManagement;
    use tutti_ump::midi2::per_note_management::Scheme;
    for scheme in [
        Scheme::Reallocation(PerNoteManagement::Detach),
        Scheme::Rotation(PerNoteManagement::DetachAndReset),
    ] {
        let text = serde_json::to_string(&scheme).unwrap();
        assert_eq!(serde_json::from_str::<Scheme>(&text).unwrap(), scheme);
    }
}
