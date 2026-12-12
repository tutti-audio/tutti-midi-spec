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
//! versions always agree. `alloc` is required by `unicode-normalization`, which a [`stream::Name`]
//! needs to check NFC (M2-104 section 1.8): its check is allocation-free for text it can decide
//! from a quick look, and its full check buffers combining marks in a four-character inline
//! buffer that moves to the heap past four. The crate's own allocations are
//! [`sysex::Sysex7Assembler::boxed`] and the `String` conversions of a [`stream::Name`] and
//! of a [`stream::ProductInstanceId`]; everything else, the codec, the parsers and the
//! assemblers included, allocates nothing, bar the NFC check of a [`stream::Name`] just
//! described.
//!
//! # Features
//!
//! - `serde`: `Serialize` and `Deserialize` on the value types a stored [`Message`] can
//!   contain, and on [`Ump`] as its four words. A range-checked field reads back
//!   through its own check.
//!
//! # Overview
//!
//! [`Ump`] is one packet as four `u32` words. [`MidiGroup`], [`MidiChannel`]
//! and [`ControllerNumber`] are the addresses a packet carries, as newtypes so that a
//! transposed `(group, channel)` pair does not compile. [`Message`] is one
//! defined message as a `Copy` value with no lifetime. [`Ump::decode`]
//! and `From<Message> for Ump` hold the bit positions of every message. The
//! packet-level readers and writers on [`Ump`] (`words`, `message_type`, `group`,
//! `channel`, `is_note_off`, `is_system_real_time`) are the only other code that shifts
//! a packet's words, and each
//! agrees with `decode` and `encode` on every packet (a test holds it); the value
//! types shift only their own raw (a fixed-point pitch, a 14-bit value, a bitset),
//! never a packet's. [`split_stream`] cuts a buffer of concatenated packets (a
//! native-UMP transport's) into [`Ump`]s.
//!
//! The root holds what most programs write: the packet, the messages of the
//! voice, utility and system families, and the typed fields and addresses they
//! carry. A family of its own is a module:
//!
//! - [`stream`]: UMP Stream and endpoint discovery (M2-104 section 7.1), with the
//!   names and the Function Block values.
//! - [`sysex`]: System Exclusive 7 and 8 (sections 7.7 and 7.8), their packets, writers
//!   and assemblers.
//! - [`mds`]: Mixed Data Sets (sections 7.9 and 7.10).
//! - [`flex`]: Flex Data (section 7.5), the setup messages and the text writer and
//!   reader.
//! - [`midi1`]: MIDI 1.0 on the byte wire, the parser, the framing and the translation
//!   to MIDI 2.0 values.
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
//! Set Metronome does not have ([`flex::BarAccents::Reserved`]) and an attribute type
//! past M2-104's four ([`Attribute::Other`]), which a Profile may read and write. A packet that cannot be framed comes back as
//! [`Unknown`] with its words, and a consumer forwards it unchanged, never
//! drops it. A packet
//! re-encodes to itself when it is canonical: its reserved bits are zero, and a
//! field another field makes meaningless has its canonical value (attribute
//! data under type 0, bank bytes under a clear Bank Valid bit, and a chord bass
//! accidental under bass note 0, which is -8). A MIDI 1.0 Note On at velocity
//! 0 is a Note On here: decoding never translates. Reading it as a Note Off, and
//! scaling between the two protocols, is `Voice2::try_from(voice1)`,
//! [`midi1::ExtremeValues::translate`] and [`Message::to_midi2`].
//!
//! # Messages are values
//!
//! A [`Message`] has no lifetime: it can be matched, stored or queued on any
//! thread with no allocation. Every message M2-104 defines is one packet of at
//! most 16 bytes, so text and SysEx chunks are small arrays in their variants;
//! a whole string or SysEx message is reassembled above the codec, by
//! [`flex::FlexTextAssembler`] and [`sysex::Sysex7Assembler`]. The limits on a
//! reassembled name (Endpoint Name, Function Block Name, Product Instance Id)
//! are not the codec's: a consumer checks them where it builds a name.
//!
//! The fields are typed ([`NoteNumber`], [`U4`], [`U7`], [`U14`], [`Pitch`] and
//! the address types). A public `new` refuses an out-of-range raw (`new(raw).unwrap()`
//! builds one from a literal or constant, in a `const` too), and `masked` is the
//! one constructor that masks, for bits a decoder has just framed. Only the
//! codec shifts bits: a consumer matches on [`Message`], and a host's queue
//! calls [`Ump::is_note_off`].
//!
//! # Assemblers
//!
//! A message of several packets is read back by one of five assemblers:
//! [`sysex::Sysex7Assembler`], [`sysex::Sysex8Assembler`], [`mds::MixedDataAssembler`],
//! [`flex::FlexTextAssembler`] and [`stream::StreamTextAssembler`]. They share these rules,
//! and each adds its own to its documentation:
//!
//! - **A caller's buffer holds the open messages**, a lane of the longest message each, and
//!   nothing grows or allocates. A constructor refuses a lane count the buffer cannot hold,
//!   or more than sixteen (one per Group), with a [`LaneCountError`]: it never grants
//!   fewer lanes than asked.
//! - **A message that cannot be delivered is dropped whole and counted**, never cut: over
//!   capacity, with no free lane, interrupted before its end, cut by a gap upstream, or
//!   invalid. The rest of a dropped message is skipped up to its `End`, not counted again.
//! - **A `Continue` or `End` with no open message is a loss, counted.** It is a packet of a
//!   message the assembler holds none of, whether its `Start` was never seen or the message
//!   was already dropped; a `Continue` also makes the assembler skip the rest of that
//!   message, so the tail counts once. A message cut short is one loss and a tail that still
//!   arrives another, so `dropped` can exceed the messages lost.
//! - **In a text, the zero padding ends the text, and a byte after it makes the message
//!   invalid**: [`flex::FlexTextAssembler`] and [`stream::StreamTextAssembler`] drop it,
//!   counted. A zero is data in a SysEx or Mixed Data Set, where a length says where the
//!   data ends.
//!
//! The crate is `no_std` and needs `alloc`, with no `std` feature, and does no I/O. Its
//! dependencies are `tutti-units` and `tutti-music` (plus the crates their derives
//! use), `bytemuck`, `libm`, `thiserror` and `unicode-normalization`, and `serde`
//! behind the `serde` feature. The allocations are the ones the Dependencies section
//! lists.

#![cfg_attr(docsrs, feature(doc_cfg))]
#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod address;
mod codec;
mod field;
pub mod flex;
mod lanes;
pub mod mds;
mod message;
pub mod midi1;
pub mod stream;
pub mod sysex;
mod ump;

pub use tutti_music;
pub use tutti_units;

pub use address::{Address, MidiChannel, MidiGroup};
pub use field::{
    Attribute, BendValue, BoundedText, BoundedTextError, CiVersion, ControlValue, ControllerNumber,
    Field, Form, JrTicks, ManufacturerBytesError, ManufacturerId, NoteNumber, NoteNumberError,
    NoteVelocity, Nrpn, OtherAttribute, OtherAttributeError, Pitch, Protocol, RegisteredData,
    Reserved, Rpn, U4, U7, U14, U28,
};
pub use lanes::{LaneCountError, Step};
pub use message::{
    Bank, Data128, DeltaClockstamp, Message, PerNoteManagement, RegisteredPerNoteController,
    System, TicksPerQuarterNote, Unknown, Utility, Voice1, Voice2,
};
pub use ump::{MessageType, SplitStream, Ump, split_stream};
