//! Reserved bits and reserved values, against M2-104 §2.1.3 and the per-message
//! sections.
//!
//! A reserved bit is ignored on decode and zero on encode. A packet is
//! canonical when `Ump::from(x.decode()) == x`: its reserved bits are zero, and
//! a field another field makes meaningless has its canonical value (attribute
//! data under type 0, bank bytes under a clear Bank Valid bit, and a chord bass
//! accidental under bass note 0, which is -8). A reserved value in an
//! enumerated or bounded field is kept raw and the message re-encodes exactly.
//! An undefined status, a reserved message type, a count that cannot be framed
//! and a `0ddddddd` data byte with its top bit set are `Unknown`, which keeps
//! the words.

use tutti_ump::flex;
use tutti_ump::flex::{
    Alteration, AlterationType, ChordBass, ChordPitch, ChordType, Data, KeySharpsFlats, Note,
    SetChordName, SetKeySignature, Setup, SharpsFlats,
};
use tutti_ump::function_block;
use tutti_ump::function_block::{GroupsSpanned, Midi1Bandwidth, UserInterfaceHint};
use tutti_ump::midi2;
use tutti_ump::midi2::ControlValue;
use tutti_ump::stream;
use tutti_ump::stream::{BlockSelect, FunctionBlockDiscovery, FunctionBlockNamePacket, Stream};
use tutti_ump::sysex8;

use tutti_midi1::MidiChannel;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::data_types::U4;
use tutti_ump::function_block::MidiCiVersion;
use tutti_ump::midi2::Velocity;
use tutti_ump::midi2::{Attribute, Pitch, RegisteredPerNoteController};
use tutti_ump::reserved::MaybeReserved;
use tutti_ump::stream::Protocol;
use tutti_ump::utility::{DeltaClockstamp, Utility};
use tutti_ump::{Address, Group, Message, Ump, Unknown};

/// `dirty` decodes to the message `clean` encodes, and re-encoding gives
/// `clean`: the reserved bits are read as zero and written as zero.
fn ignores(dirty: [u32; 4], clean: [u32; 4]) {
    let message = Ump::masked(clean)
        .decode()
        .unwrap_or_else(|u| panic!("clean {clean:08x?} is {u:?}"));
    assert_eq!(
        Ump::masked(dirty).decode(),
        Ok(message),
        "dirty {dirty:08x?}"
    );
    assert_eq!(Ump::from(message), Ump::masked(clean));
    assert_ne!(dirty, clean);
}

fn unknown(words: [u32; 4]) {
    assert_eq!(
        Ump::masked(words).decode().map_err(Unknown::ump),
        Err(Ump::masked(words)),
        "{words:08x?}"
    );
}

const ALL: u32 = 0xFFFF_FFFF;

/// Spec: m2-104/2.1.3#2, m2-104/2.1.3#3, m2-104/2.1.3#4, m2-104/2.1.3#5, m2-104/7.4.9#1,
/// m2-104/7.4.9#2, m2-104/7.4.14#1, m2-104/7.4.14#2, m2-104/7.6#1, m2-104/7.7#3, m2-104/7.8#3
#[test]
fn reserved_bits_are_ignored() {
    // Utility: the group nibble and the data of a NOOP are reserved.
    ignores([0x0F0F_FFFF, ALL, ALL, ALL], [0; 4]);
    ignores([0x0A11_1234, 0, 0, 0], [0x0010_1234, 0, 0, 0]);
    ignores([0x0A20_ABCD, 0, 0, 0], [0x0020_ABCD, 0, 0, 0]);
    // System: unused data bytes, and bit 7 of a data byte.
    ignores([0x15F6_FFFF, 0, 0, 0], [0x15F6_0000, 0, 0, 0]);
    ignores([0x15F3_09FF, 0, 0, 0], [0x15F3_0900, 0, 0, 0]);
    ignores([0x15F8_0000, ALL, ALL, ALL], [0x15F8_0000, 0, 0, 0]);
    // MIDI 1.0: bit 7 of each data byte, and the unused byte.
    ignores([0x2395_BCFF, 0, 0, 0], [0x2395_3C7F, 0, 0, 0]);
    ignores([0x23C5_89FF, 0, 0, 0], [0x23C5_0900, 0, 0, 0]);
    ignores([0x23D5_B3FF, 0, 0, 0], [0x23D5_3300, 0, 0, 0]);
    ignores([0x23E5_C5C6, 0, 0, 0], [0x23E5_4546, 0, 0, 0]);
    // SysEx 7: bytes past `# of bytes` and bit 7 of the ones within it.
    ignores([0x3202_7F7F, ALL, ALL, ALL], [0x3202_7F7F, 0, 0, 0]);
    ignores([0x3200_FFFF, ALL, ALL, ALL], [0x3200_0000, 0, 0, 0]);
    // SysEx 8: bytes past `# of bytes`; the stream id alone leaves all data
    // reserved.
    ignores([0x5401_07FF, ALL, ALL, ALL], [0x5401_0700, 0, 0, 0]);
    // §7.4.2: with attribute type 0 the attribute data is ignored.
    ignores(
        [0x4192_3C00, 0xABCD_1234, 0, 0],
        [0x4192_3C00, 0xABCD_0000, 0, 0],
    );
    // MIDI 2.0: the reserved byte of Poly Pressure, Control Change, Channel
    // Pressure and Pitch Bend, bit 7 of the note and controller bytes.
    ignores(
        [0x41A2_BCFF, 0x1122_3344, ALL, ALL],
        [0x41A2_3C00, 0x1122_3344, 0, 0],
    );
    ignores(
        [0x41B2_87FF, 0x1122_3344, 0, 0],
        [0x41B2_0700, 0x1122_3344, 0, 0],
    );
    ignores([0x41D2_FFFF, 5, 0, 0], [0x41D2_0000, 5, 0, 0]);
    ignores([0x41E2_FFFF, 5, 0, 0], [0x41E2_0000, 5, 0, 0]);
    ignores([0x4162_BCFF, 5, 0, 0], [0x4162_3C00, 5, 0, 0]);
    // The bank and index of an RPN are 7-bit.
    ignores([0x4122_8182, 5, 0, 0], [0x4122_0102, 5, 0, 0]);
    // Program Change: undefined option flags, the reserved byte of word 2 and
    // bit 7 of its 7-bit bytes; with B clear the bank bytes are ignored.
    ignores(
        [0x41C2_0001, 0x09AA_B4A4, 0, 0],
        [0x41C2_0001, 0x0900_3424, 0, 0],
    );
    ignores(
        [0x41C2_00FE, 0x89FF_FFFF, 0, 0],
        [0x41C2_0000, 0x0900_0000, 0, 0],
    );
    ignores(
        [0x41C2_FF01, 0x8900_0000, 0, 0],
        [0x41C2_0001, 0x0900_0000, 0, 0],
    );
    // Per-Note Management: the undefined option flags and the note's bit 7.
    ignores([0x41F2_BCFF, ALL, ALL, ALL], [0x41F2_3C03, 0, 0, 0]);
    // Flex: the channel nibble of a Group message, unused words and bytes.
    ignores(
        [0xD613_0000, 0x02FA_F080, ALL, ALL],
        [0xD610_0000, 0x02FA_F080, 0, 0],
    );
    ignores(
        [0xD610_0001, 0x0302_08FF, ALL, ALL],
        [0xD610_0001, 0x0302_0800, 0, 0],
    );
    ignores(
        [0xD610_0005, 0x54FF_FFFF, ALL, ALL],
        [0xD610_0005, 0x5400_0000, 0, 0],
    );
    ignores(
        [0xD610_0002, 0x1803_0200, 0x0200_FFFF, ALL],
        [0xD610_0002, 0x1803_0200, 0x0200_0000, 0],
    );
    ignores(
        [0xD610_0006, 0x0301_1900, 0x0000_FFFF, 0x8000_0000],
        [0xD610_0006, 0x0301_1900, 0x0000_0000, 0x8000_0000],
    );
    // Chord Name with an all-zero bass block: bass note 0 is the tonic, its
    // accidental is not read, and the canonical accidental is the field's -8.
    ignores(
        [0xDA00_0006, 0x0301_0000, 0, 0],
        [0xDA00_0006, 0x0301_0000, 0, 0x8000_0000],
    );
    // Chord Name: with bass note 0 the bass accidental is not read.
    ignores(
        [0xD610_0006, 0x0301_1900, 0, 0x3000_0000],
        [0xD610_0006, 0x0301_1900, 0, 0x8000_0000],
    );
    // Stream: unused filter bits, capability bits, the unused words.
    ignores(
        [0xF000_0101, 0xFFFF_FFFF, ALL, ALL],
        [0xF000_0101, 0x0000_001F, 0, 0],
    );
    ignores(
        [0xF001_0101, 0x83FF_FFFF, ALL, ALL],
        [0xF001_0101, 0x8300_0303, 0, 0],
    );
    ignores([0xF005_02FC, ALL, ALL, ALL], [0xF005_0200, 0, 0, 0]);
    ignores([0xF010_FF0F, ALL, ALL, ALL], [0xF010_FF03, 0, 0, 0]);
    ignores(
        [0xF011_83FB, 0x0402_0110, ALL, ALL],
        [0xF011_833B, 0x0402_0110, 0, 0],
    );
    ignores(
        [0xF002_FFFF, 0xFF80_A0EB, 0x8102_8304, 0x8506_8708],
        [0xF002_0000, 0x0000_206B, 0x0102_0304, 0x0506_0708],
    );
    ignores([0xF020_FFFF, ALL, ALL, ALL], [0xF020_0000, 0, 0, 0]);
    ignores([0xF021_FFFF, ALL, ALL, ALL], [0xF021_0000, 0, 0, 0]);
}

#[test]
fn reserved_message_types_are_unknown() {
    // M2-104 Table 4: 0x6 to 0xA, 0xB, 0xC and 0xE are reserved.
    for mt in [0x6u32, 0x7, 0x8, 0x9, 0xA, 0xB, 0xC, 0xE] {
        unknown([
            (mt << 28) | 0x0123_4567,
            0x89AB_CDEF,
            0x0F0F_0F0F,
            0xF0F0_F0F0,
        ]);
    }
}

#[test]
fn undefined_statuses_are_unknown() {
    // Utility status 5 to 15.
    for status in 5..16u32 {
        unknown([status << 20, 0, 0, 0]);
    }
    // System: 0xF0 and 0xF7 are not used by UMP, 0xF4, 0xF5, 0xF9 and 0xFD
    // are reserved (Table 17).
    for status in [0xF0u32, 0xF4, 0xF5, 0xF7, 0xF9, 0xFD] {
        unknown([0x1000_0000 | (status << 16), 0, 0, 0]);
    }
    // MIDI 1.0 opcodes 0 to 7 and 0xF.
    for opcode in (0..8u32).chain([0xF]) {
        unknown([0x2000_0000 | (opcode << 20), 0, 0, 0]);
    }
    // SysEx 7 status 4 to 15, and more than 6 bytes.
    for status in 4..16u32 {
        unknown([0x3000_0000 | (status << 20), 0, 0, 0]);
    }
    for count in 7..16u32 {
        unknown([0x3000_0000 | (count << 16), 0, 0, 0]);
    }
    // MIDI 2.0 opcode 7.
    unknown([0x4070_0000, 0, 0, 0]);
    // Data 128 status 4 to 7 and 0xA to 0xF.
    for status in (4..8u32).chain(0xA..16) {
        unknown([0x5000_0000 | (status << 20), 0, 0, 0]);
    }
    // Flex: status bank 3 and above, undefined statuses of banks 0 to 2.
    unknown([0xD610_0300, 0, 0, 0]);
    unknown([0xD610_FF00, 0, 0, 0]);
    for status in [0x03u32, 0x04, 0x07, 0xFF] {
        unknown([0xD610_0000 | status, 0, 0, 0]);
    }
    unknown([0xD610_010D, 0, 0, 0]);
    unknown([0xD610_0205, 0, 0, 0]);
    // Stream: 0x07, 0x13, 0x22, and the unused statuses.
    for status in [0x07u32, 0x0F, 0x13, 0x22, 0x3FF] {
        unknown([0xF000_0000 | (status << 16), 0, 0, 0]);
    }
}

/// The message `words` decode to, which re-encodes to `words`.
fn read(words: [u32; 4]) -> Message {
    let message = Ump::masked(words)
        .decode()
        .unwrap_or_else(|u| panic!("{words:08x?} is {u:?}"));
    assert_eq!(
        Ump::from(message),
        Ump::masked(words),
        "re-encode {message:?}"
    );
    message
}

fn flex_of(words: [u32; 4]) -> flex::Data {
    match read(words) {
        Message::FlexData(_, flex) => flex,
        other => panic!("{other:?}"),
    }
}

fn chord_of(words: [u32; 4]) -> SetChordName {
    match flex_of(words) {
        Data::Setup(Setup::SetChordName(_, chord)) => chord,
        other => panic!("{other:?}"),
    }
}

/// The raw value a reserved payload keeps, or a failure when the value is a
/// defined one.
trait Raw {
    fn raw(&self) -> Option<u8>;
}

impl<T> Raw for MaybeReserved<T> {
    fn raw(&self) -> Option<u8> {
        match self {
            MaybeReserved::Reserved(r) => Some(r.get()),
            MaybeReserved::Value(_) => None,
        }
    }
}

impl Raw for flex::Address {
    fn raw(&self) -> Option<u8> {
        match self {
            flex::Address::Reserved(r) => Some(r.get()),
            _ => None,
        }
    }
}

#[test]
fn reserved_values_are_kept() {
    let group = |v| Group::new(v).unwrap();
    let channel = |v| MidiChannel::new(v).unwrap();
    let note_number = |v| NoteNumber::new(v).unwrap();

    // A Delta Clockstamp Ticks Per Quarter Note of 0 is reserved (§7.2.3.1).
    let Message::Utility(Utility::DeltaClockstamp(DeltaClockstamp::ReservedTicksPerQuarterNote(
        zero,
    ))) = read([0x0030_0000, 0, 0, 0])
    else {
        panic!("a reserved Ticks Per Quarter Note")
    };
    assert_eq!(zero.get(), 0);
    assert!(matches!(
        read([0x0030_01E0, 0, 0, 0]),
        Message::Utility(Utility::DeltaClockstamp(DeltaClockstamp::TicksPerQuarterNote(t))) if t.get() == 480
    ));
    // Attribute types 4 to 255 are reserved (Table 8): the data is kept too.
    for (words, on, kind, data) in [
        ([0x4192_3C04u32, 0xABCD_1234, 0, 0], true, 4u8, 0x1234u16),
        ([0x4182_3CFF, 0x0001_FFFF, 0, 0], false, 0xFF, 0xFFFF),
    ] {
        let Message::Midi2ChannelVoice(address, voice) = read(words) else {
            panic!("{words:08x?}")
        };
        assert_eq!(
            address,
            Address {
                group: group(1),
                channel: channel(2)
            }
        );
        let (midi2::ChannelVoice::NoteOn {
            note, attribute, ..
        }
        | midi2::ChannelVoice::NoteOff {
            note, attribute, ..
        }) = voice
        else {
            panic!("{voice:?}")
        };
        assert_eq!(
            (note, on),
            (
                note_number(60),
                matches!(voice, midi2::ChannelVoice::NoteOn { .. })
            )
        );
        let Attribute::Other(reserved) = attribute else {
            panic!("{attribute:?}")
        };
        assert_eq!((reserved.kind(), reserved.data()), (kind, data));
    }
    // A Registered Per-Note Controller number is an index, read as one whether
    // or not Appendix A defines it, like an RPN, an NRPN or a CC index: 12, which a Profile
    // defines, is no more than a number here.
    for controller in [0u32, 4, 9, 12, 13, 69, 80, 96, 255] {
        let Message::Midi2ChannelVoice(
            _,
            midi2::ChannelVoice::RegisteredPerNoteController {
                controller: read_as,
                ..
            },
        ) = read([0x4102_3C00 | controller, 7, 0, 0])
        else {
            panic!("{controller}")
        };
        let MaybeReserved::Reserved(reserved) = read_as else {
            panic!("{controller} is kept as {read_as:?}")
        };
        assert_eq!(u32::from(reserved.get()), controller);
        assert_eq!(read_as.raw(), Some(reserved.get()));
    }
    // Flex Address 2 and 3 are reserved (Table 10).
    let Data::Setup(Setup::SetKeySignature(address, key)) =
        flex_of([0xD620_0005, 0x5400_0000, 0, 0])
    else {
        panic!()
    };
    assert_eq!((address.raw(), key.tonic), (Some(2), Some(Note::D.into())));
    let Some(flex::Packet {
        address,
        status: kind,
        ..
    }) = flex_of([0xD630_0101, 0x4800_0000, 0, 0]).text()
    else {
        panic!()
    };
    assert_eq!(
        (address.raw(), kind),
        (
            Some(3),
            flex::Status::Metadata(flex::MetadataStatus::ProjectName)
        )
    );
    // Key Signature tonic 8 to 15 is reserved.
    let Data::Setup(Setup::SetKeySignature(_, key)) = flex_of([0xD610_0005, 0x5800_0000, 0, 0])
    else {
        panic!()
    };
    assert_eq!(key.tonic.and_then(|t| t.raw()), Some(8));
    // Chord Name: an accidental outside Tables 13 and 15, a tonic of 8 and up,
    // an alteration type of 5 and up, a bass note with a reserved accidental.
    let chord = chord_of([0xD610_0006, 0x3801_0000, 0, 0x8000_0000]);
    assert_eq!(chord.tonic_sharps_flats.raw(), Some(3));
    assert_eq!(chord.chord_tonic_note.and_then(|t| t.raw()), Some(8));
    let chord = chord_of([0xD610_0006, 0x0301_5000, 0x5000_0000, 0x8000_0000]);
    assert_eq!(
        [
            chord.alterations[0].alteration_type.raw(),
            chord.alterations[2].alteration_type.raw()
        ],
        [Some(5), Some(5)]
    );
    let chord = chord_of([0xD610_0006, 0x0301_0000, 0, 0x8100_0000]);
    assert_eq!(chord.bass.pitch.and_then(|p| p.sharps_flats.raw()), Some(8));
    // Endpoint Info: 33 to 127 Function Blocks are reserved (§7.1.2).
    for count in [33u8, 127] {
        let Message::Stream(Stream::EndpointInfo(info)) =
            read([0xF001_0101, u32::from(count) << 24, 0, 0])
        else {
            panic!("{count}")
        };
        let MaybeReserved::Reserved(reserved) = info.number_of_function_blocks else {
            panic!("{count} is kept as {:?}", info.number_of_function_blocks)
        };
        assert_eq!(reserved.get(), count);
        assert_eq!(info.number_of_function_blocks.value(), None);
        assert!(function_block::Count::new(count).is_none());
    }
    for count in [0u8, 1, 32] {
        let Message::Stream(Stream::EndpointInfo(info)) =
            read([0xF001_0101, u32::from(count) << 24, 0, 0])
        else {
            panic!("{count}")
        };
        assert_eq!(
            info.number_of_function_blocks
                .value()
                .map(function_block::Count::get),
            Some(count)
        );
    }
    // Stream Configuration: protocols other than 1 and 2.
    for protocol in [0u8, 3, 0xFF] {
        let Message::Stream(Stream::ConfigurationRequest(config)) =
            read([0xF005_0000 | u32::from(protocol) << 8, 0, 0, 0])
        else {
            panic!("{protocol}")
        };
        let MaybeReserved::Reserved(reserved) = config.protocol else {
            panic!("{:?}", config.protocol)
        };
        assert_eq!(reserved.get(), protocol);
    }
    // Function Block Discovery: a block number above 31 that is not 0xFF is
    // kept as the number it is.
    for block in [32u8, 0xFE] {
        let words = [0xF010_0003 | u32::from(block) << 8, 0, 0, 0];
        let Message::Stream(Stream::FunctionBlockDiscovery(FunctionBlockDiscovery {
            block: MaybeReserved::Reserved(reserved),
            ..
        })) = read(words)
        else {
            panic!("{words:08x?}");
        };
        assert_eq!(reserved.get(), block);
    }
    // A chord type past 0x1B, as a type and as a bass type.
    for words in [
        [0xD610_0006u32, 0x031C_0000, 0, 0x8000_0000],
        [0xD610_0006, 0x0301_0000, 0, 0x801C_0000],
    ] {
        let c = chord_of(words);
        let reserved = |f: MaybeReserved<ChordType>| matches!(f, MaybeReserved::Reserved(r) if r.get() == 0x1C);
        assert!(reserved(c.chord_type) || reserved(c.bass.chord_type));
        assert!(ChordType::new(0x1C).is_none());
    }
}

#[test]
fn an_inactive_function_block_with_zeroed_fields_is_still_read() {
    // The message a device sends for a block it has switched off: direction
    // 0 is reserved, and the active flag and the id are still there to read.
    let Ok(Message::Stream(Stream::FunctionBlockInfo(info))) =
        Ump::masked([0xF011_0500, 0, 0, 0]).decode()
    else {
        panic!("a Function Block Info with zeroed fields is a Function Block Info");
    };
    assert!(!info.active);
    assert_eq!(
        info.number.value().map(function_block::Number::get),
        Some(5)
    );
    assert!(matches!(info.direction, MaybeReserved::Reserved(r) if r.get() == 0));
    assert!(matches!(info.groups_spanned, MaybeReserved::Reserved(r) if r.get() == 0));
    assert_eq!(
        Ump::from(Message::Stream(Stream::FunctionBlockInfo(info))),
        Ump::masked([0xF011_0500, 0, 0, 0])
    );
}

#[test]
fn a_later_revisions_reserved_codes_leave_the_message_readable() {
    // tutti_ump::function_block::Direction 0, MIDI 1.0 value 3, a block id above 31, a first group above
    // 15 and a span of 0 or above 16, one at a time.
    for (words, check) in [
        ([0xF011_8300u32, 0x0402_0110u32], 0),
        ([0xF011_830F, 0x0402_0110], 1),
        ([0xF011_A303, 0x0402_0110], 2),
        ([0xF011_8303, 0x1002_0110], 3),
        ([0xF011_8303, 0x0400_0110], 4),
        ([0xF011_8303, 0x0411_0110], 5),
    ] {
        let Ok(Message::Stream(Stream::FunctionBlockInfo(info))) =
            Ump::masked([words[0], words[1], 0, 0]).decode()
        else {
            panic!("{words:08x?} is a Function Block Info");
        };
        assert_eq!(
            Ump::from(Message::Stream(Stream::FunctionBlockInfo(info))).words()[..2],
            words
        );
        match check {
            0 => assert!(matches!(info.direction, MaybeReserved::Reserved(r) if r.get() == 0)),
            1 => assert!(matches!(info.midi1, Some(MaybeReserved::Reserved(r)) if r.get() == 3)),
            2 => assert!(matches!(info.number, MaybeReserved::Reserved(r) if r.get() == 0x23)),
            3 => assert!(matches!(info.first_group, MaybeReserved::Reserved(r) if r.get() == 0x10)),
            4 => assert!(matches!(info.groups_spanned, MaybeReserved::Reserved(r) if r.get() == 0)),
            _ => assert!(
                matches!(info.groups_spanned, MaybeReserved::Reserved(r) if r.get() == 0x11)
            ),
        }
    }
    // Function Block Name: a block above 31.
    assert!(matches!(
        read([0xF012_2000, 0, 0, 0]),
        Message::Stream(Stream::FunctionBlockName(FunctionBlockNamePacket { block: MaybeReserved::Reserved(r), .. })) if r.get() == 0x20
    ));
}

#[test]
fn what_cannot_be_framed_is_unknown() {
    // A MIDI 1.0 data byte drawn `0ddddddd` with the top bit set is malformed:
    // MTC, Song Position, Song Select, SysEx 7 data within `# of bytes`.
    unknown([0x15F1_DA00, 0, 0, 0]);
    unknown([0x15F2_C546, 0, 0, 0]);
    unknown([0x15F2_45C6, 0, 0, 0]);
    unknown([0x15F3_8900, 0, 0, 0]);
    unknown([0x3201_8000, 0, 0, 0]);
    unknown([0x3203_0001, 0x8000_0000, 0, 0]);
    unknown([0x3206_0000, 0x0000_0080, 0, 0]);
    // SysEx 8: `# of bytes` 0 is not valid, 0xF is only for an End (§7.8).
    unknown([0x5400_0700, 0, 0, 0]);
    unknown([0x540F_0700, 0, 0, 0]);
    unknown([0x541F_0700, 0, 0, 0]);
    unknown([0x542F_0700, 0, 0, 0]);
    // Flex: Format is 0 and Address is 1 for the setup messages (§7.5.3 to
    // §7.5.5), which a Reserved address or a Channel one is not.
    unknown([0xD650_0000, 0, 0, 0]);
    unknown([0xD600_0000, 0, 0, 0]);
    unknown([0xD600_0001, 0, 0, 0]);
    unknown([0xD600_0002, 0, 0, 0]);
    unknown([0xD620_0000, 0, 0, 0]);
    // Stream messages that are not multi-packet have Format 0.
    unknown([0xF400_0101, 0, 0, 0]);
    unknown([0xF420_0000, 0, 0, 0]);
}

#[test]
fn unknown_keeps_every_word_of_the_packet() {
    // A reserved type 0xE is four words, so all four are the packet's.
    let words = [0xE123_4567, 0x89AB_CDEF, 0x0F0F_0F0F, 0xF0F0_F0F0];
    match Ump::masked(words).decode() {
        Err(unknown) => assert_eq!(<[u32; 4]>::from(unknown.ump()), words),
        other => panic!("{other:?}"),
    }
    // A defined type with a reserved value keeps the words it has.
    let words = [0x0050_0000, 0, 0, 0];
    assert_eq!(
        Ump::masked(words).decode().map_err(Unknown::ump),
        Err(Ump::masked(words))
    );
}

#[test]
fn a_defined_message_has_no_unknown_form() {
    // Spot check that the defined side is `Ok`, so the tests above cannot pass
    // by everything being `Unknown`.
    for words in [[0u32; 4], [0x2090_3C40, 0, 0, 0], [0xF020_0000, 0, 0, 0]] {
        assert!(matches!(
            Ump::masked(words).decode(),
            Ok(Message::Utility(_) | Message::Midi1ChannelVoice(..) | Message::Stream(_))
        ));
    }
}

/// Every one of the 256 numbers round-trips through the controller type: a
/// number Appendix A defines is named and never kept as `Reserved`, so equal
/// numbers are equal values, and a reserved one is refused by `TryFrom`.
#[test]
fn a_registered_per_note_controller_number_round_trips() {
    let defined = |n: u8| {
        [
            1, 2, 3, 7, 8, 10, 11, 70, 71, 72, 73, 74, 75, 76, 77, 78, 79,
        ]
        .contains(&n)
            || (91..=95).contains(&n)
    };
    for n in 0..=255u8 {
        match RegisteredPerNoteController::try_from(n) {
            Ok(c) => {
                assert!(defined(n), "{n} is reserved but named {c:?}");
                assert_eq!(c.number(), n);
                assert_eq!(u8::from(c), n);
            }
            Err(reserved) => {
                assert!(!defined(n), "{n} is defined but refused");
                assert_eq!(reserved.get(), n);
            }
        }
    }
}

/// Each closed table enum names exactly the numbers its table defines and refuses the rest as the
/// reserved raw, and a name writes the number it was read from.
#[test]
fn a_table_enum_reads_exactly_the_numbers_its_table_defines() {
    fn pin<T>(defined: usize)
    where
        T: TryFrom<u8, Error = tutti_ump::reserved::Reserved> + Copy,
        u8: From<T>,
    {
        let mut named = 0;
        for n in 0..=255u8 {
            match T::try_from(n) {
                Ok(value) => {
                    named += 1;
                    assert_eq!(u8::from(value), n);
                }
                Err(reserved) => assert_eq!(reserved.get(), n),
            }
        }
        assert_eq!(named, defined);
    }
    pin::<Protocol>(2);
    pin::<function_block::Direction>(3);
    pin::<Midi1Bandwidth>(2);
    pin::<UserInterfaceHint>(4);
    pin::<BlockSelect>(33);
    pin::<Note>(7);
    pin::<SharpsFlats>(5);
    pin::<AlterationType>(5);
}

/// Every message a caller can construct encodes a value its table defines: the
/// defined variants of every enum that can also hold a reserved value (which
/// only the decoder builds, see `Reserved`) encode to packets that read back as
/// the same defined variants, in every message that carries one.
/// Spec: m2-104/2.1.3#1, m2-104/7.4.4#1
#[test]
fn a_constructed_message_encodes_no_reserved_value() {
    let group = |v| Group::new(v).unwrap();
    let address = Address {
        group: group(1),
        channel: MidiChannel::new(2).unwrap(),
    };
    let round_trip = |message: Message| {
        let ump = Ump::from(message);
        assert_eq!(
            ump.decode(),
            Ok(message),
            "{message:?} as {:08x?}",
            <[u32; 4]>::from(ump)
        );
    };
    for attribute in [
        Attribute::NoAttributeData,
        Attribute::ManufacturerSpecific(0xABCD),
        Attribute::ProfileSpecific(0x1234),
        Attribute::Pitch7_9(Pitch::from_q7_9(0x3C00)),
    ] {
        round_trip(Message::Midi2ChannelVoice(
            address,
            midi2::ChannelVoice::NoteOn {
                note: NoteNumber::new(60).unwrap(),
                velocity: Velocity::new(0x8000),
                attribute,
            },
        ));
    }
    // Every controller number Appendix A names, and no other.
    let mut named = 0;
    for number in 0..=255u8 {
        let Ok(controller) = RegisteredPerNoteController::try_from(number) else {
            continue;
        };
        named += 1;
        round_trip(Message::Midi2ChannelVoice(
            address,
            midi2::ChannelVoice::RegisteredPerNoteController {
                note: NoteNumber::new(60).unwrap(),
                controller: controller.into(),
                value: ControlValue::new(7),
            },
        ));
    }
    assert_eq!(named, 22, "Table 22 names 22 controllers");
    let none = Alteration {
        alteration_type: AlterationType::None.into(),
        degree: U4::new(0).unwrap(),
    };
    let flex = |f| Message::FlexData(group(6), f);
    let letters = [
        None,
        Some(Note::A),
        Some(Note::B),
        Some(Note::C),
        Some(Note::D),
        Some(Note::E),
        Some(Note::F),
        Some(Note::G),
    ];
    for address in [
        flex::Address::Channel(MidiChannel::new(9).unwrap()),
        flex::Address::Group,
    ] {
        for tonic in letters {
            round_trip(flex(Data::Setup(Setup::SetKeySignature(
                address,
                SetKeySignature {
                    sharps_flats: KeySharpsFlats::new(-3),
                    tonic: tonic.map(MaybeReserved::Value),
                },
            ))));
        }
    }
    let accidentals = [
        SharpsFlats::DoubleFlat,
        SharpsFlats::Flat,
        SharpsFlats::Natural,
        SharpsFlats::Sharp,
        SharpsFlats::DoubleSharp,
    ];
    let kinds = [
        AlterationType::None,
        AlterationType::Add,
        AlterationType::Subtract,
        AlterationType::Raise,
        AlterationType::Lower,
    ];
    for tonic_sharps_flats in accidentals {
        for kind in kinds {
            round_trip(flex(Data::Setup(Setup::SetChordName(
                flex::Address::Group,
                SetChordName {
                    tonic_sharps_flats: tonic_sharps_flats.into(),
                    chord_tonic_note: Some(Note::C.into()),
                    chord_type: ChordType::new(1).unwrap().into(),
                    alterations: [
                        Alteration {
                            alteration_type: kind.into(),
                            degree: U4::new(3).unwrap(),
                        },
                        none,
                        none,
                        none,
                    ],
                    bass: ChordBass {
                        pitch: Some(ChordPitch {
                            sharps_flats: tonic_sharps_flats.into(),
                            note: Note::G.into(),
                        }),
                        chord_type: ChordType::new(0).unwrap().into(),
                        alterations: [none; 2],
                    },
                },
            ))));
        }
    }
    for direction in [
        function_block::Direction::Input,
        function_block::Direction::Output,
        function_block::Direction::Bidirectional,
    ] {
        for midi1 in [
            None,
            Some(Midi1Bandwidth::Unrestricted),
            Some(Midi1Bandwidth::Restricted),
        ] {
            round_trip(Message::Stream(Stream::FunctionBlockInfo(
                function_block::Info {
                    active: true,
                    number: function_block::Number::new(3).unwrap().into(),
                    direction: direction.into(),
                    user_interface_hint: UserInterfaceHint::Both,
                    midi1: midi1.map(Into::into),
                    first_group: Group::new(0).unwrap().into(),
                    groups_spanned: GroupsSpanned::new(1).unwrap().into(),
                    midi_ci_version: None,
                    max_sysex8_streams: sysex8::MaxStreams::new(0),
                },
            )));
        }
    }
    for protocol in [Protocol::Midi1, Protocol::Midi2] {
        round_trip(Message::Stream(Stream::ConfigurationRequest(
            stream::Configuration {
                protocol: protocol.into(),
                rx_jr: true,
                tx_jr: false,
            },
        )));
    }
}

/// The numbers a host outside the wire holds of a Function Block (an operating
/// system's record, say), read through `MaybeReserved::from_raw`.
#[derive(Clone, Copy, Debug)]
struct RawBlock {
    active: bool,
    id: u8,
    direction: u8,
    midi1: u8,
    first_group: u8,
    groups_spanned: u8,
    midi_ci_version: u8,
}

impl RawBlock {
    fn info(self) -> function_block::Info {
        function_block::Info {
            active: self.active,
            number: MaybeReserved::from_raw(self.id),
            direction: MaybeReserved::from_raw(self.direction),
            user_interface_hint: UserInterfaceHint::Sender,
            midi1: (self.midi1 != 0).then(|| MaybeReserved::from_raw(self.midi1)),
            first_group: MaybeReserved::from_raw(self.first_group),
            groups_spanned: MaybeReserved::from_raw(self.groups_spanned),
            midi_ci_version: (self.midi_ci_version != 0)
                .then(|| MaybeReserved::from_raw(self.midi_ci_version)),
            max_sysex8_streams: sysex8::MaxStreams::new(9),
        }
    }
}

/// A raw read from outside a packet reads as the decoder reads the wire: a
/// Function Block kept as numbers is the Function Block Info the same numbers
/// decode to as words, so a reserved raw is kept and a value in range is never
/// reserved; a number wider than its field is reserved and stays its raw.
#[test]
fn a_raw_from_outside_a_packet_reads_as_the_decoder_reads_the_wire() {
    for direction in 0..4u8 {
        for midi1 in 0..4u8 {
            for id in [0u8, 31, 32, 127] {
                let block = RawBlock {
                    active: true,
                    id,
                    direction,
                    midi1,
                    first_group: 16,
                    groups_spanned: 0,
                    midi_ci_version: 7,
                };
                let words = [
                    0xF011_8000
                        | (u32::from(id) << 8)
                        | (2 << 4)
                        | (u32::from(midi1) << 2)
                        | u32::from(direction),
                    (16 << 24) | (7 << 8) | 9,
                    0,
                    0,
                ];
                let Ok(Message::Stream(Stream::FunctionBlockInfo(decoded))) =
                    Ump::masked(words).decode()
                else {
                    panic!("{words:08x?}");
                };
                assert_eq!(block.info(), decoded, "{block:?}");
            }
        }
    }
    let read = |edit: fn(&mut RawBlock)| {
        let mut block = RawBlock {
            active: true,
            id: 3,
            direction: 3,
            midi1: 0,
            first_group: 4,
            groups_spanned: 2,
            midi_ci_version: 0,
        };
        edit(&mut block);
        block.info()
    };
    let defined = read(|_| {});
    assert_eq!(
        defined.number,
        MaybeReserved::Value(function_block::Number::new(3).unwrap())
    );
    assert_eq!(
        defined.first_group,
        MaybeReserved::Value(Group::new(4).unwrap())
    );
    assert_eq!(
        defined.groups_spanned,
        MaybeReserved::Value(GroupsSpanned::new(2).unwrap())
    );
    assert!(
        matches!(read(|b| b.first_group = 16).first_group, MaybeReserved::Reserved(r) if r.get() == 16)
    );
    assert!(
        matches!(read(|b| b.groups_spanned = 17).groups_spanned, MaybeReserved::Reserved(r) if r.get() == 17)
    );
    assert!(
        matches!(read(|b| b.groups_spanned = 0).groups_spanned, MaybeReserved::Reserved(r) if r.get() == 0)
    );
    assert_eq!(defined.midi_ci_version, None);
    assert_eq!(
        read(|b| b.midi_ci_version = 0x1F).midi_ci_version,
        Some(MaybeReserved::Value(MidiCiVersion::new(0x1F).unwrap()))
    );
    // A reserved MIDI-CI version on the wire is kept as read and writes back unchanged.
    for raw in [0x20u32, 0xFF] {
        let words = [0xF011_8301, 0x0001_0000 | (raw << 8), 0, 0];
        let Ok(Message::Stream(Stream::FunctionBlockInfo(block))) = Ump::masked(words).decode()
        else {
            panic!("{words:08x?}")
        };
        assert_eq!(
            <[u32; 4]>::from(Ump::from(Message::Stream(Stream::FunctionBlockInfo(block)))),
            words
        );
        assert!(
            matches!(block.midi_ci_version, Some(MaybeReserved::Reserved(r)) if u32::from(r.get()) == raw),
            "{raw:#x}"
        );
    }
    assert!(matches!(read(|b| b.id = 200).number, MaybeReserved::Reserved(r) if r.get() == 200));
    assert!(matches!(read(|b| b.id = 128).number, MaybeReserved::Reserved(r) if r.get() == 128));
    // Written, the 7-bit block number keeps to its bits: the active flag above it is not touched.
    let wide = read(|b| {
        b.id = 200;
        b.active = false;
    });
    let word = Ump::from(Message::Stream(Stream::FunctionBlockInfo(wide))).words()[0];
    assert_eq!((word >> 8) & 0xFF, 200 & 0x7F);
    assert_eq!(word & 0x8000, 0);
    assert!(matches!(
        read(|b| b.direction = 255).direction,
        MaybeReserved::Reserved(r) if r.get() == 255
    ));
    assert!(matches!(
        read(|b| b.midi1 = 255).midi1,
        Some(MaybeReserved::Reserved(r)) if r.get() == 255
    ));
    assert!(matches!(
        read(|b| b.direction = 4).direction,
        MaybeReserved::Reserved(_)
    ));
    assert!(matches!(
        read(|b| b.midi1 = 4).midi1,
        Some(MaybeReserved::Reserved(_))
    ));
    assert_eq!(
        read(|b| b.midi1 = 4).direction,
        function_block::Direction::Bidirectional.into()
    );
    for raw in 0..=u8::MAX {
        assert_eq!(
            matches!(
                MaybeReserved::<Protocol>::from_raw(raw),
                MaybeReserved::Reserved(_)
            ),
            !matches!(raw, 1 | 2),
            "{raw}"
        );
    }
    assert_eq!(
        MaybeReserved::<Protocol>::from_raw(1),
        Protocol::Midi1.into()
    );
    assert!(
        matches!(MaybeReserved::<Protocol>::from_raw(0), MaybeReserved::Reserved(r) if r.get() == 0)
    );
}
