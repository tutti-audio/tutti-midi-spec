//! Stores and reads MIDI 2.0's Universal MIDI Packet (M2-104), the 32-bit-word format
//! that carries both MIDI 1.0 and MIDI 2.0 messages.
//!
//! It has typed values for groups, channels and controller numbers, decodes and encodes
//! messages, parses MIDI 1.0 byte streams and handles SysEx. It is `no_std`, needs `alloc`
//! and does no I/O.
//!
//! # Dependencies
//!
//! The units and musical types in this crate's signatures (`Bpm`, `Seconds`, `Note` and
//! kin) come from [`tutti_units`] and [`tutti_music`], which this crate re-exports
//! at its root: name them as `tutti_ump::tutti_units` and `tutti_ump::tutti_music`, so the
//! versions always agree. `alloc` is required by `unicode-normalization`, which a [`Name`]
//! needs for NFC (M2-104 section 1.8); the crate's own allocations are [`Held`]'s boxes,
//! `SysexAssembler::with_capacity` and a [`Name`]'s text that is not in NFC yet.
//!
//! # Features
//!
//! - `serde`: `Serialize` and `Deserialize` on the value types a stored [`Message`] can
//!   contain. A range-checked field reads back through its own check.
//!
//! # Overview
//!
//! The Universal MIDI Packet (M2-104): its storage, its addresses and its
//! messages.
//!
//! [`Ump`] is one packet as four `u32` words. [`MidiGroup`], [`MidiChannel`]
//! and [`ControllerNumber`] are the addresses a packet carries, as newtypes so that a
//! transposed `(group, channel)` pair does not compile. [`Message`] is one
//! defined message as a `Copy` value with no lifetime. [`Ump::decode`]
//! and `From<Message> for Ump` hold the bit positions of every message. The
//! packet-level readers and writers on [`Ump`] (`words`, `message_type`, `group`,
//! `channel`, `is_note_off`, `is_system_real_time`, `note_key_event`, `note_off`,
//! `sustain_up`) are the only other code that shifts a packet's words, and each
//! agrees with `decode` and `encode` on every packet (a test holds it); the value
//! types shift only their own raw (a fixed-point pitch, a 14-bit value, a bitset),
//! never a packet's. MIDI 1.0 on the wire is the
//! other place that knows bit positions: [`Voice1::bytes`] and
//! [`System::bytes`] write a message's bytes, [`frame`] adds a SysEx's
//! delimiters, and [`Midi1Parser`] reads a byte stream
//! into [`Message`]s. [`Sysex7Message`] and [`Sysex7Assembler`]
//! are a checked complete SysEx and the one SysEx7 reassembler (a stream per
//! Group), over a buffer the caller owns, as [`Sysex8Assembler`] and
//! [`mds::MixedDataAssembler`] are of System Exclusive 8 (a message per Group and
//! Stream ID, [`Sysex8Stream::packets`] its inverse, its Stream IDs from the
//! receiver's [`Sysex8StreamIds`]) and Mixed Data Sets (a set
//! per Group and MDS ID, [`mds::MixedDataSet::packets`] its inverse);
//! [`Sysex7Message::packets`] is its inverse, the one writer of a payload as
//! SysEx7 packets ([`Sysex7Packets::from_payload`] for a checked [`Sysex7Payload`]), as
//! [`flex::flex_text_packets`] is of a text as Flex Data packets. [`split_stream`]
//! cuts a buffer
//! of concatenated packets (a native-UMP transport's) into [`Ump`]s.
//!
//! ```
//! use tutti_ump::{Message, Ump, Voice2};
//!
//! // MIDI 2.0 Note On: group 0, channel 0, note 60, 16-bit velocity 0x8000.
//! let packet = Ump([0x4090_3C00, 0x8000_0000, 0, 0]);
//! let Ok(Message::Midi2(address, Voice2::NoteOn { note, velocity, .. })) = packet.decode() else {
//!     unreachable!()
//! };
//! assert_eq!((address.channel.get(), note.get(), velocity.get()), (0, 60, 0x8000));
//! ```
//!
//! Decoding reads no reserved bit. A reserved value in an enumerated field is
//! kept as a [`Reserved`] in a [`Field`] of the enumeration, which only the decoder builds: a later revision's
//! message stays readable and re-encodes exactly, and no sender can name a
//! reserved value (M2-104 section 2.1.3). The same holds for a reserved Ticks
//! Per Quarter Note ([`Utility::ReservedTicksPerQuarterNote`]), a reserved
//! Function Block count ([`Field::Reserved`]), accents of a shape
//! Set Metronome does not have ([`BarAccents::Reserved`]) and an attribute type
//! past M2-104's four ([`Attribute::Other`]), which a Profile such as M2-123's
//! articulation reads and writes. A packet that cannot be framed comes back as
//! [`Unknown`] with its words, and a consumer forwards it unchanged, never
//! drops it. A packet
//! re-encodes to itself when it is canonical: its reserved bits are zero, and a
//! field another field makes meaningless has its canonical value (attribute
//! data under type 0, bank bytes under a clear Bank Valid bit, and a chord bass
//! accidental under bass note 0, which is -8). A MIDI 1.0 Note On at velocity
//! 0 is a Note On here: decoding never translates. Reading it as a Note Off, and
//! scaling between the two protocols, is `Voice2::from(voice1)`,
//! [`ExtremeValues::translate`] and [`Message::to_midi2`].
//!
//! # Messages are values
//!
//! A [`Message`] has no lifetime: it can be matched, stored or queued on any
//! thread with no allocation. Every message M2-104 defines is one packet of at
//! most 16 bytes, so text and SysEx chunks are small arrays in their variants;
//! a whole string or SysEx message is reassembled above the codec, off the audio
//! thread, by [`flex::FlexTextAssembler`] and [`Sysex7Assembler`]. The limits on a
//! reassembled name (Endpoint Name, Function Block Name, Product Instance Id)
//! are not the codec's: a consumer checks them where it builds a name.
//!
//! The fields are typed ([`NoteNumber`], [`U4`], [`U7`], [`U14`], [`Pitch`] and
//! the address types). A public `new` refuses an out-of-range raw (`new(raw).unwrap()`
//! builds one from a literal or constant, in a `const` too), and `masked` is the
//! one constructor that masks, for bits a decoder has just framed. Only the
//! codec shifts bits: a consumer matches on [`Message`], and the graph's queues
//! call [`Ump::is_note_off`].
//!
//! The crate is `no_std` and needs `alloc`, with no `std` feature, and does no I/O. Its
//! dependencies are `tutti-units` and `tutti-music` (plus the crates their derives
//! use), `bytemuck`, `libm`, `thiserror` and `unicode-normalization`, and `serde`
//! behind the `serde` feature. The codec, the parsers and the assemblers allocate
//! nothing; [`Held`] allocates once, in `new`, to box the tables it keeps of what a
//! source has started, and a [`Name`] allocates only to compose a text that is not
//! in NFC yet.

#![cfg_attr(docsrs, feature(doc_cfg))]
#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod address;
mod attribute;
mod bend_value;
mod bounded_text;
mod ci_version;
mod control_value;
mod controller_number;
mod decode;
mod encode;
mod field;
pub mod flex;
mod form;
mod group_channel_index;
mod held_controllers;
mod held_keys;
mod iso8601;
mod jr_ticks;
mod lanes;
mod manufacturer;
pub mod mds;
mod mds_chunk;
mod message;
mod messages;
mod midi1;
mod midi_channel;
mod midi_group;
mod midi_set;
mod midi_translation;
mod mixed_data;
mod name;
mod note_velocity;
mod os;
mod protocol;
mod reserved;
mod rpn;
mod scale;
mod sysex;
mod sysex8;
mod sysex8_id;
mod text;
mod ump;

pub use tutti_music;
pub use tutti_units;

pub use address::Address;
pub use attribute::{Attribute, OtherAttribute, OtherAttributeError};
pub use bend_value::BendValue;
pub use bounded_text::{BoundedText, BoundedTextError};
pub use ci_version::CiVersion;
pub use control_value::ControlValue;
pub use controller_number::ControllerNumber;
pub use field::{NoteNumber, NoteNumberError, Pitch, U4, U7, U14, U28, first_non_seven_bit};
#[cfg(feature = "serde")]
pub use flex::bar_accents::DefinedAccentsError;
pub use flex::bar_accents::{BarAccents, ReservedAccents};
pub use flex::flex_tempo::FlexTempo;
pub use flex::types::{
    Accidental, Alteration, AlterationKind, ChordBass, ChordName, ChordPitch, ChordType, Flex,
    FlexAddress, FlexTimeSignature, FlexTimeSignatureError, KeySignature, Letter, Metronome,
    SharpsFlats, TimeSignatureError,
};
pub use form::Form;
pub use group_channel_index::GroupChannelIndex;
pub use held_controllers::HeldControllers;
pub use held_keys::{Held, KeyBitset};
pub use jr_ticks::JrTicks;
pub use lanes::Step;
pub use manufacturer::{ManufacturerBytesError, ManufacturerId};
#[cfg(feature = "serde")]
pub use message::SysexPacketError;
pub use message::{
    Bank, BlockDirection, BlockFilter, BlockSelect, Data128, DeltaClockstamp, DeviceIdentity,
    DiscoveryFilter, EndpointInfoNotification, FunctionBlockCount, FunctionBlockId,
    FunctionBlockInfo, GroupSpan, Message, Midi1Port, PerNoteManagement,
    RegisteredPerNoteController, SoftwareRevision, SoftwareRevisionError, Stream, StreamConfig,
    Sysex7Packet, Sysex8Packet, System, TicksPerQuarterNote, UiHint, UmpVersion, Unknown, Utility,
    Voice1, Voice2,
};
pub use messages::{Join, spans};
pub use midi_channel::MidiChannel;
pub use midi_group::MidiGroup;
pub use midi_set::{FunctionBlockSet, FunctionBlockSetIter, MidiSet, MidiSetIter, MidiSlot};
pub use midi_translation::{ExtremeValues, NoMidi1FormError};
pub use midi1::{Framed, Midi1Bytes, Midi1Parser, frame, parse_exact};
pub use name::{
    BLOCK_NAME_BYTES, BlockName, ENDPOINT_NAME_BYTES, EndpointName, INSTANCE_ID_BYTES,
    InstanceIdError, Name, ProductInstanceId,
};
pub use note_velocity::NoteVelocity;
pub use os::{OsFunctionBlock, read_function_block, read_protocol};
pub use protocol::Protocol;
#[cfg(feature = "serde")]
pub use reserved::DefinedValueError;
pub use reserved::{Field, Reserved};
pub use rpn::{Nrpn, RegisteredData, Rpn};
pub use sysex::{
    SYSEX7_MAX_PAYLOAD, Sysex7Assembler, Sysex7Error, Sysex7Message, Sysex7Packets, Sysex7Part,
    Sysex7Payload, Sysex7Ref,
};
pub use sysex8::{Sysex8Assembler, Sysex8Message, Sysex8Packets, Sysex8Stream, Sysex8StreamIds};
pub use sysex8_id::{Sysex8StreamCount, Sysex8StreamId};
pub use text::{StreamText, StreamTextAssembler, TextPackets, text_packets};
pub use ump::{MessageType, NoteKey, NoteKeyEvent, Ump, split_stream};
