//! Stores and reads MIDI 2.0's Universal MIDI Packet (M2-104), the 32-bit-word format
//! that carries both MIDI 1.0 and MIDI 2.0 messages.
//!
//! It has typed values for groups, channels and controller numbers, decodes and encodes
//! messages, handles SysEx and translates between MIDI 1.0
//! and MIDI 2.0 messages by M2-104 Appendix D's Default Translation. It is `no_std`, needs `alloc`
//! and does no I/O.
//!
//! # Dependencies
//!
//! The MIDI 1.0 values and messages this crate carries (`U7`, `MidiChannel`, `ChannelVoice`, `System`
//! and kin) come from [`crate::midi1`], re-exported at the root like the two below.
//!
//! The units and musical types in this crate's signatures (`Bpm`, `Seconds`, `Note` and
//! kin) come from [`tutti_units`] and [`tutti_music`], which this crate re-exports
//! at its root: name them as `tutti_ump::tutti_units` and `tutti_ump::tutti_music`, so the
//! versions always agree. `alloc` is required by `unicode-normalization`, which a [`stream::Name`]
//! needs to check NFC (M2-104 section 1.8): its check is allocation-free for text it can decide
//! from a quick look, and its full check buffers combining marks in a four-character inline
//! buffer that moves to the heap past four. The crate's own allocations are
//! [`crate::sysex7::Assembler::boxed`] and the `String` conversions of a [`stream::Name`] and
//! of a [`stream::ProductInstanceId`]; everything else, the codec, the parsers and the
//! assemblers included, allocates nothing, bar the NFC check of a [`stream::Name`] just
//! described.
//!
//! # Features
//!
//! - `serde`: `Serialize` and `Deserialize` on the value types a stored [`Message`] can
//!   contain, and on [`Ump`] as its four words. A range-checked field reads back
//!   through its own check. A [`crate::discovery::Endpoint`] is stored as the arguments of its
//!   builder (which allocates, once, to read it back) and read through the builder.
//!
//! # Overview
//!
//! [`Ump`] is one packet as four `u32` words. [`MidiGroup`], [`MidiChannel`](crate::midi1::MidiChannel)
//! and [`ControllerNumber`](crate::midi1::controller::ControllerNumber) are the addresses a packet carries, as newtypes so that a
//! transposed `(group, channel)` pair does not compile. [`Message`] is one
//! defined message as a `Copy` value with no lifetime. [`Ump::decode`]
//! and `From<Message> for Ump` hold the bit positions of every message. The
//! packet-level readers and writers on [`Ump`] (`words`, `message_type`, `group`,
//! `channel`, `is_note_off`, `is_system_real_time`) are the only other code that shifts
//! a packet's words, and each
//! agrees with `decode` and `encode` on every packet (a test holds it); the value
//! types shift only their own raw (a fixed-point pitch, a 14-bit value, a bitset),
//! never a packet's. [`packets`] cuts a buffer of concatenated packets (a
//! native-UMP transport's) into [`Ump`]s.
//!
//! The root holds the packet ([`Ump`], [`MessageType`], [`Message`], [`Unknown`],
//! [`packets`]), the addressing ([`MidiGroup`], [`Address`]) and [`Instant`], the point in time
//! every machine that waits takes as its `now`. Each part of M2-104 is a
//! module named for it, and an item never repeats its module's name: [`reserved`] (2.1.3),
//! [`unicode`] (1.8) and [`assembler`] (what the five assemblers share) hold the types the
//! messages share, and [`sysex7::Form`], [`stream::Protocol`] and
//! [`function_block::CiVersion`] sit with the message that defines them.
//!
//! - [`utility`] (section 7.2) and [`midi2`] (7.4): the message families. The MIDI 1.0 System
//!   (7.6) and Channel Voice (7.3) messages are [`crate::midi1::system::System`] and
//!   [`crate::midi1::channel_voice::ChannelVoice`], carried by [`Message`]; [`channel_voice`]
//!   holds the values MIDI 2.0's Channel Voice messages carry.
//! - [`sysex7`] and [`sysex8`] (7.7, 7.8), [`mixed_data_set`] (7.9): the data messages, their
//!   packets, writers and assemblers.
//! - [`flex`]: Flex Data (7.5).
//! - [`stream`]: the UMP Stream messages (7.1); [`discovery`]: the Endpoint that
//!   answers them, the reader of a peer's and the [`discovery::Initiator`] that asks
//!   (section 5, M2-100 Table 4); [`function_block`] (section 6). [`retry`] is the
//!   resend schedule of the initiators, whose waits the spec leaves to the caller.
//! - [`byte_stream`]: the translation between MIDI 1.0 and MIDI 2.0 (Appendix D, M2-115): the stateless
//!   conversions ([`Message::to_midi2`]), the stateful [`byte_stream::Translator`]
//!   (D.3: RPN/NRPN runs, Bank Select, the High Resolution Velocity Prefix and
//!   Reset All Controllers) and [`Message::to_midi1`] (D.2, with the run of four
//!   Control Changes of a Registered or Assignable Controller).
//!
//! ```
//! use tutti_ump::{Message, Ump};
//!
//! // MIDI 2.0 Note On: group 0, channel 0, note 60, 16-bit velocity 0x8000.
//! let packet = Ump::masked([0x4090_3C00, 0x8000_0000, 0, 0]);
//! let Ok(Message::Midi2ChannelVoice(address, tutti_ump::midi2::ChannelVoice::NoteOn { note, velocity, .. })) = packet.decode() else {
//!     unreachable!()
//! };
//! assert_eq!((address.channel.get(), note.get(), velocity.get()), (0, 60, 0x8000));
//! ```
//!
//! Decoding reads no reserved bit. A reserved value in an enumerated field is
//! kept as a [`Reserved`](reserved::Reserved) in a [`Field`](reserved::Field) of the enumeration, which only the decoder builds: a later revision's
//! message stays readable and re-encodes exactly, and no sender can name a
//! reserved value (M2-104 section 2.1.3). The same holds for a reserved Ticks
//! Per Quarter Note ([`utility::DeltaClockstamp::ReservedTicksPerQuarterNote`]), a reserved
//! Function Block count ([`Field::Reserved`](reserved::Field::Reserved)), accents of a shape
//! Set Metronome does not have ([`flex::BarAccents::Reserved`]) and an attribute type
//! past M2-104's four ([`midi2::Attribute::Other`]), which a Profile may read and write. A packet that cannot be framed comes back as
//! [`Unknown`] with its words, and a consumer forwards it unchanged, never
//! drops it. A packet
//! re-encodes to itself when it is canonical: its reserved bits are zero, and a
//! field another field makes meaningless has its canonical value (attribute
//! data under type 0, bank bytes under a clear Bank Valid bit, and a chord bass
//! accidental under bass note 0, which is -8). A MIDI 1.0 Note On at velocity
//! 0 is a Note On here: decoding never translates. Reading it as a Note Off, and
//! scaling between the two protocols, is `crate::midi2::ChannelVoice::try_from(voice1)`,
//! [`Message::to_midi1`] and [`Message::to_midi2`].
//!
//! # Messages are values
//!
//! A [`Message`] has no lifetime: it can be matched, stored or queued on any
//! thread with no allocation. Every message M2-104 defines is one packet of at
//! most 16 bytes, so text and SysEx chunks are small arrays in their variants;
//! a whole string or SysEx message is reassembled above the codec, by
//! [`flex::TextAssembler`] and [`crate::sysex7::Assembler`]. The limits on a
//! reassembled name (Endpoint Name, Function Block Name, Product Instance Id)
//! are not the codec's: a consumer checks them where it builds a name.
//!
//! The fields are typed ([`NoteNumber`](crate::midi1::channel_voice::NoteNumber), [`U4`](crate::midi1::U4), [`U7`](crate::midi1::U7), [`U14`](crate::midi1::U14), [`midi2::Pitch`] and
//! the address types). A public `new` refuses an out-of-range raw (`new(raw).unwrap()`
//! builds one from a literal or constant, in a `const` too), and `masked` is the
//! one constructor that masks, for bits a decoder has just framed. Only the
//! codec shifts bits: a consumer matches on [`Message`], and a host's queue
//! calls [`Ump::is_note_off`].
//!
//! # Assemblers
//!
//! A message of several packets is read back by one of five assemblers:
//! [`crate::sysex7::Assembler`], [`crate::sysex8::Assembler`], [`mixed_data_set::Assembler`],
//! [`flex::TextAssembler`] and [`crate::stream::TextAssembler`]. They share these rules,
//! and each adds its own to its documentation:
//!
//! - **A caller's buffer holds the open messages**, a lane of the longest message each, and
//!   nothing grows or allocates. A constructor refuses a lane count the buffer cannot hold,
//!   or more than sixteen (one per Group), with a [`LaneCountError`](assembler::LaneCountError): it never grants
//!   fewer lanes than asked.
//! - **A lost message is counted once**, in the assembler's `dropped`, when it is lost: an
//!   open message that another packet of its Group interrupts, that outgrows its lane, or
//!   that `reset` ends; a message with no free lane; a `Continue` or `End` with nothing
//!   open (its `Start` was missed). The message is dropped whole, never cut, and its
//!   lane then skips the rest of it silently, up to its `End` or until a `Start` begins
//!   the next message, which is read as usual. A `Complete` is a whole message that needs no
//!   run: it is delivered, ends no skipping, and an open message it finds is lost.
//! - **A Stream text keeps one lane per Function Block number**, because UMP Stream messages
//!   have no Group, may interleave (M2-104 §7.1) and each Function Block Name packet names its
//!   block (§7.1.9); a packet touches only its own lane. SysEx7 forbids other messages
//!   between a `Start` and `End` on a Group (§7.7), so it loses on interruption.
//! - **One packet counts at most two messages**: the open one it ends and the new one it
//!   cannot take. A message the assembler has no lane to remember is counted again by
//!   each packet that reaches it.
//! - **In a text, the zero padding ends the text, and a byte after it makes the message
//!   invalid**: [`flex::TextAssembler`] and [`crate::stream::TextAssembler`] drop it,
//!   counted, the first in `invalid` and never also in `dropped`, the second in `dropped`. A zero is data in a SysEx or Mixed Data Set, where a length says where the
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
pub mod assembler;
pub mod byte_stream;
pub mod channel_voice;
mod codec;
pub mod discovery;
pub mod flex;
pub mod function_block;
mod instant;
mod message;
pub mod midi2;
pub mod mixed_data_set;
pub mod reserved;
pub mod retry;
mod scale;
pub mod stream;
pub mod sysex7;
pub mod sysex8;
mod ump;
pub mod unicode;
pub mod utility;

pub use tutti_midi1 as midi1;
pub use tutti_music;
pub use tutti_units;

pub use address::{Address, MidiGroup};
pub use instant::Instant;
pub use message::{Message, Unknown};
pub use ump::{MessageType, Packets, Ump, WordsError, packets};
