//! Types for MIDI 2.0's Universal MIDI Packet (UMP): the format, made of 32-bit words,
//! that carries both MIDI 1.0 and MIDI 2.0 messages. It is defined by the MIDI
//! Association's M2-104 specification.
//!
//! The crate has typed values for groups, channels and controller numbers, decodes and
//! encodes messages, assembles System Exclusive and text messages that span several
//! packets, and translates between MIDI 1.0 and MIDI 2.0 messages by M2-104 Appendix D's
//! Default Translation. It is `no_std`, needs `alloc` and does no I/O.
//!
//! # Overview
//!
//! [`Ump`] is one packet as four `u32` words. [`Ump::decode`] turns it into a
//! [`Message`], and `Ump::from(message)` turns a message back into a packet. To look at a
//! packet's header without decoding it, [`Ump::message_type`], [`Ump::group`],
//! [`Ump::channel`], [`Ump::is_note_off`] and [`Ump::is_system_real_time`] read it
//! directly. [`Group`], [`MidiChannel`](crate::midi1::MidiChannel) and
//! [`ControllerNumber`](crate::midi1::control_change::ControllerNumber) are the addresses a
//! packet carries, as separate types so that a swapped `(group, channel)` pair does not
//! compile. A [`Message`] is one defined message, a `Copy` value with no lifetime.
//! [`packets`] cuts a buffer of concatenated packets (as a native-UMP transport delivers
//! them) into [`Ump`]s.
//!
//! The root holds the packet ([`Ump`], [`MessageType`], [`Message`], [`Unknown`],
//! [`packets`]), the addressing ([`Group`], [`Address`]) and [`Instant`], a point in
//! time, for the types here that wait for a reply or a timeout. Each module covers one
//! part of M2-104; [`reserved`], [`unicode`] and [`assembler`] hold types shared by
//! several messages.
//!
//! - [`controller_state`]: what a receiver keeps of a channel's controllers, wheel,
//!   pressure and registered parameters, and how Reset All Controllers returns them.
//! - [`soundfont_nrpn`]: the NRPN selection and Data Entry of SoundFont 2.04.
//! - [`per_note`]: the per-note controllers' state, and the notes a number's
//!   messages address.
//! - `receiver` (behind the `receiver` feature): a receiver of the notes of a Group's
//!   channels, which joins the MIDI 1.0 channel note receiver with the two above.
//! - [`utility`]: Utility messages such as Jitter Reduction timestamps and Delta
//!   Clockstamps (M2-104 section 7.2).
//! - [`midi2`]: MIDI 2.0 Channel Voice messages (section 7.4). The MIDI 1.0 System (7.6)
//!   and Channel Voice (7.3) messages are [`crate::midi1::system::Message`] and
//!   [`crate::midi1::channel_voice::Message`], carried by [`Message`]; [`midi2`] also holds
//!   the values those messages carry ([`midi2::Velocity`], [`midi2::Pitch`], ...).
//! - [`sysex7`], [`sysex8`]: System Exclusive messages (7.7, 7.8). [`mixed_data_set`]:
//!   Mixed Data Set messages, for large binary data (7.9). Each has its packets, writers
//!   and assembler.
//! - [`flex`]: Flex Data messages, such as tempo, key and lyrics (7.5).
//! - [`stream`]: UMP Stream messages (7.1). [`discovery`]: the Endpoint that answers
//!   them, the reader of a peer's answers and the [`discovery::Initiator`] that asks
//!   (section 5, M2-100 Table 4). [`function_block`]: Function Blocks (section 6).
//!   [`retry`]: how long to wait for a reply, and how many times to ask again, for
//!   requests the specification gives no timeout for.
//! - [`byte_stream`]: a MIDI 1.0 byte stream into UMPs (section 6.2). [`translation`]:
//!   converting between MIDI 1.0 and MIDI 2.0 messages (Appendix D, M2-115): the stateless
//!   conversions ([`Message::to_midi2`]), the stateful [`translation::Translator`] (D.3:
//!   RPN/NRPN sequences, Bank Select, the High Resolution Velocity Prefix, Reset All
//!   Controllers and System Reset) and [`Message::to_midi1`] (D.2, with the sequence of four Control Changes of a
//!   Registered or Assignable Controller).
//!
//! # Re-exported crates
//!
//! `tutti_ump::midi1` is the `tutti-midi1` crate: MIDI 1.0 values such as `U7` and
//! `MidiChannel`, and messages such as `ChannelVoice` and `System`.
//! `tutti_ump::tutti_units` and `tutti_ump::tutti_music` are the `tutti-units` and
//! `tutti-music` crates, whose types (`Bpm`, `Seconds`, `Note`, ...) appear in this
//! crate's signatures. Use these paths rather than adding the crates yourself, so the
//! versions always agree.
//!
//! # Allocation
//!
//! This crate is `no_std` and needs `alloc`. Decoding, encoding and the assemblers never
//! allocate. The exceptions are [`sysex7::Assembler::boxed`], the `String` conversions of
//! [`stream::Name`] and [`stream::ProductInstanceId`], and checking that a
//! [`stream::Name`] is in Unicode Normalization Form C (M2-104 section 1.8), which
//! allocates for text with more than four combining marks.
//!
//! # Features
//!
//! - `serde`: `Serialize` and `Deserialize` on the value types a stored [`Message`] can
//!   contain, and on [`Ump`] as its four words. A range-checked field is checked again
//!   when it is deserialized. A [`crate::discovery::Endpoint`] is serialized as the
//!   arguments of its builder; deserializing it runs the builder, which checks the
//!   values and allocates once.
//! - `receiver`: the `receiver` module, a receiver of the channel notes. It turns on
//!   `tutti-midi1`'s `receiver` feature.
//!
//! # Examples
//!
//! Decoding a MIDI 2.0 Note On:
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
//! Building the same message and getting its words, then decoding them again:
//!
//! ```
//! use tutti_ump::midi1::{MidiChannel, channel_voice::NoteNumber};
//! use tutti_ump::midi2::ChannelVoice;
//! use tutti_ump::midi2::Velocity;
//! use tutti_ump::{Message, Ump};
//!
//! let note_on = Message::midi2(
//!     MidiChannel::MIN,
//!     ChannelVoice::note_on(NoteNumber::new(60).unwrap(), Velocity::new(0x8000)),
//! );
//! let packet = Ump::from(note_on);
//! assert_eq!(packet.words(), [0x4090_3C00, 0x8000_0000]);
//! assert_eq!(packet.decode(), Ok(note_on));
//! ```
//!
//! # Unknown and reserved values
//!
//! - Bits the specification marks reserved are ignored when decoding and written as zero
//!   when encoding (M2-104 section 2.1.3).
//! - A field whose value the specification reserves does not make decoding fail. It is
//!   kept: an enumerated field decodes to [`reserved::MaybeReserved::Reserved`], which holds the
//!   raw number. Re-encoding writes it back unchanged, so a program can forward a message
//!   from a newer revision of the specification. You cannot construct one yourself. The
//!   same holds for a reserved Ticks Per Quarter Note
//!   ([`utility::DeltaClockstamp::ReservedTicksPerQuarterNote`]), accents of a shape Set
//!   SetMetronome does not have ([`flex::BarAccents::Reserved`]) and an attribute type past
//!   M2-104's four ([`midi2::Attribute::Other`]), which a Profile may read and write.
//! - A packet that cannot be framed comes back from [`Ump::decode`] as [`Unknown`], with
//!   its words: a reserved message type, an undefined status or opcode, a count that does
//!   not fit its packet, a MIDI 1.0 data byte with its high bit set, or a numeric field
//!   outside its bounds that has no reserved form (a System Exclusive byte count past
//!   the packet's room, a Mixed Data Set chunk size or manufacturer id). Forward it
//!   rather than drop it.
//! - A packet re-encodes to itself when its reserved bits are zero and a field that
//!   another field makes meaningless has its canonical value (attribute data under type 0,
//!   bank bytes under a clear Bank Valid bit, and a chord bass accidental under bass note 0,
//!   which is -8).
//! - A MIDI 1.0 Note On with velocity 0 decodes as a Note On: decoding never translates.
//!   Reading it as a Note Off, and scaling between the two protocols, is done by
//!   `crate::midi2::ChannelVoice::try_from(voice1)`, [`Message::to_midi1`] and
//!   [`Message::to_midi2`].
//!
//! # Messages are values
//!
//! A [`Message`] has no lifetime: it can be matched, stored or queued on any thread with no
//! allocation. Every message M2-104 defines is one packet of at most 16 bytes, so text and
//! SysEx chunks are small arrays in their variants; a whole string or SysEx message is
//! reassembled above the codec, by [`flex::TextAssembler`] and
//! [`crate::sysex7::Assembler`]. The length limits on a name (Endpoint Name, Function
//! Block Name, Product Instance Id) are checked by [`stream::Name`] and
//! [`stream::ProductInstanceId`] when you build one.
//!
//! The fields are typed ([`NoteNumber`](crate::midi1::channel_voice::NoteNumber),
//! [`U4`](crate::midi1::data_types::U4), [`U7`](crate::midi1::U7), [`U14`](crate::midi1::U14),
//! [`midi2::Pitch`] and the address types). A public `new` refuses an out-of-range raw
//! (`new(raw).unwrap()` builds one from a literal or constant, in a `const` too), and
//! `masked` is the one constructor that masks, for bits a decoder has just framed.
//!
//! # Assemblers
//!
//! An assembler joins the packets of a message that spans several packets (System
//! Exclusive, a Mixed Data Set, or text) into one value. There are five:
//! [`crate::sysex7::Assembler`], [`crate::sysex8::Assembler`], [`mixed_data_set::Assembler`],
//! [`flex::TextAssembler`] and [`crate::stream::TextAssembler`]. You give one a buffer; it
//! never allocates or grows. Feed it every packet of the stream with `push`; it answers
//! with a [`Step`](assembler::Step): `Complete` with the finished message, `Consumed` while a
//! message is still arriving, or `Ignored` when the packet is not one of its kind. The
//! buffer is divided into regions, one slot for each message that can be open at once. A
//! message that cannot be assembled (it ran too long, another packet interrupted it, its
//! start was missed) is discarded whole and counted once in `dropped()`. The assemblers
//! share these rules, and each adds its own to its documentation:
//!
//! - **A caller's buffer holds the open messages**, a region of the longest message each, and
//!   nothing grows or allocates. A constructor refuses a region count the buffer cannot hold,
//!   or more than sixteen (one per Group), with a [`CapacityError`](assembler::CapacityError): it never grants
//!   fewer regions than asked.
//! - **A lost message is counted once**, in the assembler's `dropped`, when it is lost: an
//!   open message that another packet of its Group interrupts, that outgrows its region, or
//!   that `reset` ends; a message with no free region; a `Continue` or `End` with nothing
//!   open (its `Start` was missed). The message is dropped whole, never cut, and its
//!   region then skips the rest of it silently, up to its `End` or until a `Start` begins
//!   the next message, which is read as usual. A `Complete` is a whole message that needs no
//!   sequence: it is delivered, ends no skipping, and an open message it finds is lost.
//! - **A Stream text keeps one region per Function Block number**, because UMP Stream messages
//!   have no Group, may interleave (M2-104 section 7.1) and each Function Block Name packet names its
//!   block (section 7.1.9); a packet touches only its own region. SysEx7 forbids other messages
//!   between a `Start` and `End` on a Group (section 7.7), so it loses on interruption.
//! - **One packet counts at most two messages**: the open one it ends and the new one it
//!   cannot take. A message the assembler has no region to remember is counted again by
//!   each packet that reaches it.
//! - **In a text, the zero padding ends the text, and a byte after it makes the message
//!   invalid**: [`flex::TextAssembler`] and [`crate::stream::TextAssembler`] drop it,
//!   counted, the first in `invalid` and never also in `dropped`, the second in `dropped`. A zero is data in a SysEx or Mixed Data Set, where a length says where the
//!   data ends.

#![cfg_attr(docsrs, feature(doc_cfg))]
#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]

// The README's examples compile.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

extern crate alloc;

mod address;
pub mod assembler;
pub mod byte_stream;
mod codec;
pub mod controller_state;
pub mod discovery;
pub mod flex;
mod form;
pub mod function_block;
mod message;
pub mod midi2;
pub mod mixed_data_set;
pub mod per_note;
#[cfg(feature = "receiver")]
#[cfg_attr(docsrs, doc(cfg(feature = "receiver")))]
pub mod receiver;
pub mod reserved;
pub mod retry;
mod scale;
pub mod soundfont_nrpn;
pub mod stream;
pub mod sysex7;
pub mod sysex8;
pub mod translation;
pub mod ump;
pub mod unicode;
pub mod utility;

pub use tutti_midi1 as midi1;
pub use tutti_music;
pub use tutti_units;

pub use address::{Address, Group};
pub use form::Form;
pub use message::{Message, Unknown};
pub use tutti_midi1::Instant;
pub use ump::{MessageType, Ump, packets};
