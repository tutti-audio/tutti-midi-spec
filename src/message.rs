//! The message catalogue: one value per defined M2-104 message, `Copy`, with
//! no lifetime.

use core::str::FromStr;

use crate::Form;
use crate::field::{NoteNumber, U4, U7, U14};
use crate::flex::types::Flex;
use crate::mds_chunk::MixedDataHeader;
use crate::{
    Address, Attribute, BendValue, CCNumber, CiVersion, ControlValue, Field, JrTicks,
    ManufacturerId, MidiGroup, NoteVelocity, Protocol, Reserved, Rpn, Sysex8StreamCount,
    Sysex8StreamId, Ump,
};
use tutti_units::Unit;

/// One UMP, decoded.
///
/// `Midi1` and `Midi2` are different message types on the wire and stay
/// different here. Utility and Stream messages have no group (M2-104 §2.1.2),
/// so they carry none.
///
/// Exhaustive on purpose, as [`Voice1`] and [`Voice2`] are: the wire format
/// closes the set of message types, and [`Unknown`] carries a packet no
/// revision defined (or this crate cannot frame), so a later revision is not a
/// new variant. A consumer that matches on it, and on the voice messages, is
/// made to decide what a new message means when one is added here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Message {
    /// Message type `0x0`.
    Utility(Utility),
    /// Message type `0x1`.
    System(MidiGroup, System),
    /// Message type `0x2`.
    Midi1(Address, Voice1),
    /// Message type `0x3`: one System Exclusive packet.
    Sysex7(MidiGroup, Sysex7Packet),
    /// Message type `0x4`.
    Midi2(Address, Voice2),
    /// Message type `0x5`: System Exclusive 8 and Mixed Data Set.
    Data128(MidiGroup, Data128),
    /// Message type `0xD`.
    Flex(MidiGroup, Flex),
    /// Message type `0xF`.
    Stream(Stream),
}

/// A packet no definition covers: a reserved message type, a defined type
/// with an undefined status, or a defined message with a reserved value in a
/// field. The words are kept, so a later revision's message can be forwarded
/// unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("no defined message in the packet {}", .0)]
pub struct Unknown(pub Ump);

// ---- Utility ---------------------------------------------------------------

/// Utility messages (M2-104 §7.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Utility {
    /// No operation.
    Noop,
    /// The sender's clock (wraps).
    JrClock(JrTicks),
    /// The time of the following messages.
    JrTimestamp(JrTicks),
    /// Delta Clockstamp ticks per quarter note.
    TicksPerQuarterNote(TicksPerQuarterNote),
    /// A Ticks Per Quarter Note of the reserved `0`, as read from the wire.
    ReservedTicksPerQuarterNote(Reserved),
    /// Ticks since the last event.
    DeltaClockstamp(DeltaTicks),
}

/// The Delta Clockstamp ticks per quarter note (`1..=65535`, M2-104
/// §7.2.3.1); `0` is reserved. A zero read from the wire is a
/// [`Utility::ReservedTicksPerQuarterNote`](crate::Utility::ReservedTicksPerQuarterNote),
/// not a value of this type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(min = 1, max = 65535))]
pub struct TicksPerQuarterNote(u16);

/// A Delta Clockstamp: ticks since the previous event (20 bits).
#[derive(Clone, Copy, Debug, PartialEq, Default, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 20))]
pub struct DeltaTicks(u32);

// ---- Constructors ----------------------------------------------------------

impl Message {
    /// A MIDI 1.0 channel voice message (message type `0x2`) at `address`;
    /// a bare [`MidiChannel`](crate::MidiChannel) addresses the first Group.
    ///
    /// ```
    /// use tutti_ump::{Message, MidiChannel, NoteNumber, U7, Voice1};
    ///
    /// let note = Message::midi1(MidiChannel::FIRST, Voice1::note_on(NoteNumber::new(60).unwrap(), U7::new(100).unwrap()));
    /// # let _ = note;
    /// ```
    #[inline]
    #[must_use]
    pub fn midi1(address: impl Into<Address>, voice: Voice1) -> Self {
        Self::Midi1(address.into(), voice)
    }

    /// A MIDI 2.0 channel voice message (message type `0x4`) at `address`;
    /// a bare [`MidiChannel`](crate::MidiChannel) addresses the first Group. A 7-bit value reaches
    /// a MIDI 2.0 field through M2-115's scaling, not by a shift.
    ///
    /// ```
    /// use tutti_ump::{
    ///     Address, BendValue, MidiChannel, MidiGroup, Message, NoteNumber, NoteVelocity, Voice2,
    /// };
    ///
    /// let channel = MidiChannel::new(3).unwrap();
    /// let note = Message::midi2(
    ///     channel,
    ///     Voice2::note_on(NoteNumber::new(60).unwrap(), NoteVelocity::new(0xC000)),
    /// );
    /// let bend = Message::midi2(
    ///     Address::new(MidiGroup::new(2).unwrap(), channel),
    ///     Voice2::PitchBend(BendValue::CENTER),
    /// );
    /// # let _ = (note, bend);
    /// ```
    #[inline]
    #[must_use]
    pub fn midi2(address: impl Into<Address>, voice: Voice2) -> Self {
        Self::Midi2(address.into(), voice)
    }
}

// ---- System ----------------------------------------------------------------

/// System Common and System Real Time messages (M2-104 §7.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum System {
    /// MIDI Time Code quarter frame: the byte `0nnndddd`.
    TimeCode(U7),
    /// Song Position Pointer, in MIDI beats.
    SongPosition(U14),
    /// Song Select.
    SongSelect(U7),
    /// Tune Request.
    TuneRequest,
    /// Timing Clock.
    TimingClock,
    /// Start.
    Start,
    /// Continue.
    Continue,
    /// Stop.
    Stop,
    /// Active Sensing.
    ActiveSensing,
    /// Reset.
    Reset,
}

impl System {
    /// How many Timing Clock messages make a quarter note (MIDI 1.0
    /// Detailed Specification, System Real Time Messages).
    pub const TIMING_CLOCKS_PER_QUARTER: u32 = 24;
}

// ---- MIDI 1.0 channel voice ------------------------------------------------

/// MIDI 1.0 Channel Voice messages (M2-104 §7.3). A Note On at velocity 0 is
/// a Note On here; reading it as a Note Off is translation's.
///
/// Exhaustive on purpose: MIDI 1.0's channel voice set is closed, and a match
/// that ignores one is a match that should not compile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Voice1 {
    /// Note Off.
    NoteOff {
        /// The note.
        note: NoteNumber,
        /// The release velocity.
        velocity: U7,
    },
    /// Note On.
    NoteOn {
        /// The note.
        note: NoteNumber,
        /// The velocity.
        velocity: U7,
    },
    /// Polyphonic key pressure.
    PolyPressure {
        /// The note.
        note: NoteNumber,
        /// The pressure.
        pressure: U7,
    },
    /// Control Change.
    ControlChange {
        /// The controller.
        controller: CCNumber,
        /// Its value.
        value: U7,
    },
    /// Program Change.
    ProgramChange(U7),
    /// Channel pressure.
    ChannelPressure(U7),
    /// Pitch Bend, `0x2000` centred.
    PitchBend(U14),
}

impl Voice1 {
    /// A Note On. At velocity 0 it is still a Note On here (a receiver reads
    /// it as a Note Off, M2-104 section 7.3.2).
    #[inline]
    #[must_use]
    pub const fn note_on(note: NoteNumber, velocity: U7) -> Self {
        Self::NoteOn { note, velocity }
    }

    /// A Note Off with release `velocity`.
    #[inline]
    #[must_use]
    pub const fn note_off(note: NoteNumber, velocity: U7) -> Self {
        Self::NoteOff { note, velocity }
    }

    /// Polyphonic key pressure.
    #[inline]
    #[must_use]
    pub const fn poly_pressure(note: NoteNumber, pressure: U7) -> Self {
        Self::PolyPressure { note, pressure }
    }

    /// A Control Change.
    #[inline]
    #[must_use]
    pub const fn control_change(controller: CCNumber, value: U7) -> Self {
        Self::ControlChange { controller, value }
    }
}

// ---- System Exclusive ------------------------------------------------------

/// One System Exclusive (7-bit) packet: up to 6 data bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(try_from = "(Form, u8, [U7; 6])", into = "(Form, u8, [U7; 6])")
)]
pub struct Sysex7Packet {
    status: Form,
    len: u8,
    bytes: [U7; 6],
}

/// Why the serialized fields of a SysEx7 or SysEx8 packet are refused.
#[cfg(feature = "serde")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum SysexPacketError {
    /// The length is above the packet's capacity of `max` bytes.
    #[error("a SysEx packet of this kind holds at most {max} bytes")]
    TooLong {
        /// The most bytes the packet holds.
        max: u8,
    },
    /// A byte past the length is not zero.
    #[error("a SysEx packet's bytes past its length are zero")]
    NotZeroPadded,
}

// The serde form of a packet is its fields as stored; a length above the
// packet's capacity is refused on the way in.
#[cfg(feature = "serde")]
impl TryFrom<(Form, u8, [U7; 6])> for Sysex7Packet {
    type Error = SysexPacketError;

    fn try_from((status, len, bytes): (Form, u8, [U7; 6])) -> Result<Self, Self::Error> {
        if len > 6 {
            return Err(SysexPacketError::TooLong { max: 6 });
        }
        if bytes[usize::from(len)..].iter().any(|b| b.get() != 0) {
            return Err(SysexPacketError::NotZeroPadded);
        }
        Ok(Self { status, len, bytes })
    }
}

#[cfg(feature = "serde")]
impl From<Sysex7Packet> for (Form, u8, [U7; 6]) {
    fn from(packet: Sysex7Packet) -> Self {
        (packet.status, packet.len, packet.bytes)
    }
}

#[cfg(feature = "serde")]
impl TryFrom<(Form, Sysex8StreamId, u8, [u8; 13])> for Sysex8Packet {
    type Error = SysexPacketError;

    fn try_from(
        (status, stream_id, len, bytes): (Form, Sysex8StreamId, u8, [u8; 13]),
    ) -> Result<Self, Self::Error> {
        if len > 13 {
            return Err(SysexPacketError::TooLong { max: 13 });
        }
        if bytes[usize::from(len)..].iter().any(|&b| b != 0) {
            return Err(SysexPacketError::NotZeroPadded);
        }
        Ok(Self {
            status,
            stream_id,
            len,
            bytes,
        })
    }
}

#[cfg(feature = "serde")]
impl From<Sysex8Packet> for (Form, Sysex8StreamId, u8, [u8; 13]) {
    fn from(packet: Sysex8Packet) -> Self {
        (packet.status, packet.stream_id, packet.len, packet.bytes)
    }
}

impl Sysex7Packet {
    /// The packet of `status` and up to six bytes of `data` (the rest of a
    /// longer slice is not read).
    pub(crate) fn of_chunk(status: Form, data: &[U7]) -> Self {
        let chunk = &data[..data.len().min(6)];
        let mut bytes = [U7::default(); 6];
        bytes[..chunk.len()].copy_from_slice(chunk);
        Self {
            status,
            len: chunk.len() as u8,
            bytes,
        }
    }

    /// The packet, or `None` for more than 6 bytes or a byte of 128 or more.
    #[must_use]
    pub fn new(status: Form, data: &[u8]) -> Option<Self> {
        if data.len() > 6 {
            return None;
        }
        let mut bytes = [U7::default(); 6];
        for (slot, &b) in bytes.iter_mut().zip(data) {
            *slot = U7::new(b)?;
        }
        Some(Self {
            status,
            len: data.len() as u8,
            bytes,
        })
    }

    /// The packet of exactly these bytes. `N` is at most 6, checked when the
    /// call is compiled, and each byte is a `U7`, so nothing can fail.
    #[must_use]
    pub fn from_bytes<const N: usize>(status: Form, data: [U7; N]) -> Self {
        const { assert!(N <= 6, "a SysEx7 packet holds at most six bytes") };
        let mut bytes = [U7::default(); 6];
        bytes[..N].copy_from_slice(&data);
        Self {
            status,
            len: N as u8,
            bytes,
        }
    }

    /// The packet's role.
    #[must_use]
    pub const fn status(&self) -> Form {
        self.status
    }

    /// The valid data bytes.
    #[must_use]
    pub fn bytes(&self) -> &[U7] {
        self.bytes.split_at(self.len as usize).0
    }

    /// The valid data bytes as plain bytes: the same bytes as
    /// [`bytes`](Self::bytes), viewed in place without a copy. Each is below
    /// 128.
    #[must_use]
    pub fn data(&self) -> &[u8] {
        bytemuck::cast_slice(self.bytes())
    }
}

/// One System Exclusive 8 packet: a stream id and up to 13 data bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(
        try_from = "(Form, Sysex8StreamId, u8, [u8; 13])",
        into = "(Form, Sysex8StreamId, u8, [u8; 13])"
    )
)]
pub struct Sysex8Packet {
    status: Form,
    stream_id: Sysex8StreamId,
    len: u8,
    bytes: [u8; 13],
}

impl Sysex8Packet {
    /// The packet of the first 13 (or fewer) of `payload`, and the bytes after
    /// them.
    pub(crate) fn take(started: bool, stream_id: Sysex8StreamId, payload: &[u8]) -> (Self, &[u8]) {
        let (chunk, rest) = payload.split_at(payload.len().min(13));
        let mut bytes = [0; 13];
        bytes[..chunk.len()].copy_from_slice(chunk);
        let packet = Self {
            status: Form::of_run(started, !rest.is_empty()),
            stream_id,
            len: chunk.len() as u8,
            bytes,
        };
        (packet, rest)
    }

    /// The packet, or `None` for more than 13 data bytes. Only a
    /// [`Sysex8Stream`](crate::Sysex8Stream) writes packets; the others are
    /// decoded.
    #[must_use]
    pub(crate) fn new(status: Form, stream_id: Sysex8StreamId, data: &[u8]) -> Option<Self> {
        if data.len() > 13 {
            return None;
        }
        let mut bytes = [0; 13];
        bytes[..data.len()].copy_from_slice(data);
        Some(Self {
            status,
            stream_id,
            len: data.len() as u8,
            bytes,
        })
    }

    /// The packet's role.
    #[must_use]
    pub const fn status(&self) -> Form {
        self.status
    }

    /// The stream id.
    #[must_use]
    pub const fn stream_id(&self) -> Sysex8StreamId {
        self.stream_id
    }

    /// The valid data bytes, after the stream id.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        self.bytes.split_at(self.len as usize).0
    }
}

/// Message type `0x5` (M2-104 §7.8 and §7.9).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Data128 {
    /// A System Exclusive 8 packet.
    Sysex8(Sysex8Packet),
    /// What a decoder returns for an End packet with `# of bytes` `0xF`, and the
    /// one SysEx 8 variant a caller builds with any Stream ID. A sender aborts
    /// with [`Sysex8Packets::abort`](crate::Sysex8Packets::abort) or
    /// [`Sysex8StreamIds::take_abort`](crate::Sysex8StreamIds::take_abort). The
    /// sender ran out of data, and the earlier data of this stream is
    /// incomplete (§7.8.1).
    /// The stream id is read from byte 3; §7.8.1 does not say it is kept, so a
    /// sender that zeroes it aborts stream 0.
    Sysex8Abort {
        /// The stream being aborted.
        stream_id: Sysex8StreamId,
    },
    /// A Mixed Data Set chunk header.
    MixedDataHeader(MixedDataHeader),
    /// A Mixed Data Set payload packet: 14 bytes, zero-padded.
    MixedDataPayload {
        /// The set this belongs to.
        mds_id: U4,
        /// The payload.
        bytes: [u8; 14],
    },
}

// ---- MIDI 2.0 channel voice ------------------------------------------------

/// A Registered Per-Note Controller number (M2-104 Appendix A, Table 22, and
/// M2-123 §8.2's Playing Position). A number the table leaves reserved is a
/// [`Field::Reserved`] of one, which only the decoder builds, so its message
/// re-encodes exactly and no sender names one. [`TryFrom<u8>`] names a number
/// the table defines and refuses a reserved one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum RegisteredPerNoteController {
    /// 1: Modulation.
    Modulation = 1,
    /// 2: Breath.
    Breath = 2,
    /// 3: Pitch 7.25 (§7.4.15.2); the value is a [`Pitch`](crate::Pitch) in Q7.25.
    Pitch = 3,
    /// 7: Volume.
    Volume = 7,
    /// 8: Balance.
    Balance = 8,
    /// 10: Pan.
    Pan = 10,
    /// 11: Expression.
    Expression = 11,
    /// 12: Playing Position (M2-123 §8.2).
    PlayingPosition = 12,
    /// 70: Sound Controller 1, Sound Variation.
    SoundVariation = 70,
    /// 71: Sound Controller 2, Timbre / Harmonic Intensity.
    Timbre = 71,
    /// 72: Sound Controller 3, Release Time.
    ReleaseTime = 72,
    /// 73: Sound Controller 4, Attack Time.
    AttackTime = 73,
    /// 74: Sound Controller 5, Brightness.
    Brightness = 74,
    /// 75: Sound Controller 6, Decay Time.
    DecayTime = 75,
    /// 76: Sound Controller 7, Vibrato Rate.
    VibratoRate = 76,
    /// 77: Sound Controller 8, Vibrato Depth.
    VibratoDepth = 77,
    /// 78: Sound Controller 9, Vibrato Delay.
    VibratoDelay = 78,
    /// 79: Sound Controller 10, undefined.
    SoundController10 = 79,
    /// 91: Effects 1 Depth, Reverb Send Level.
    ReverbSend = 91,
    /// 92: Effects 2 Depth (formerly Tremolo Depth).
    Effects2Depth = 92,
    /// 93: Effects 3 Depth, Chorus Send Level.
    ChorusSend = 93,
    /// 94: Effects 4 Depth (formerly Celeste Depth).
    Effects4Depth = 94,
    /// 95: Effects 5 Depth (formerly Phaser Depth).
    Effects5Depth = 95,
}

impl RegisteredPerNoteController {
    /// Every controller Appendix A defines: the variants a number is matched
    /// against.
    const NAMED: [Self; 23] = [
        Self::Modulation,
        Self::Breath,
        Self::Pitch,
        Self::Volume,
        Self::Balance,
        Self::Pan,
        Self::Expression,
        Self::PlayingPosition,
        Self::SoundVariation,
        Self::Timbre,
        Self::ReleaseTime,
        Self::AttackTime,
        Self::Brightness,
        Self::DecayTime,
        Self::VibratoRate,
        Self::VibratoDepth,
        Self::VibratoDelay,
        Self::SoundController10,
        Self::ReverbSend,
        Self::Effects2Depth,
        Self::ChorusSend,
        Self::Effects4Depth,
        Self::Effects5Depth,
    ];

    /// The controller number on the wire.
    #[must_use]
    pub const fn number(self) -> u8 {
        self as u8
    }
}

impl TryFrom<u8> for RegisteredPerNoteController {
    type Error = Reserved;

    /// The controller Appendix A defines at `number`, or the reserved number
    /// itself.
    fn try_from(number: u8) -> Result<Self, Reserved> {
        Self::NAMED
            .into_iter()
            .find(|controller| controller.number() == number)
            .ok_or(Reserved::wire(number))
    }
}

impl From<RegisteredPerNoteController> for u8 {
    fn from(controller: RegisteredPerNoteController) -> u8 {
        controller.number()
    }
}

/// A Program Change's bank (§7.4.9), present when the Bank Valid bit is set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Bank {
    /// Bank MSB.
    pub msb: U7,
    /// Bank LSB.
    pub lsb: U7,
}

/// What a Per-Note Management message does (M2-104 §7.4.5, the D and S option
/// flags). A message that does neither has no defined function, so it is not a
/// value of this type, and the decoder refuses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum PerNoteManagement {
    /// D: the controllers are detached from the notes that sound, which keep
    /// their values until they end.
    Detach,
    /// S: the controllers are set back to their defaults.
    Reset,
    /// D and S: detach first, then reset, so the sounding notes keep their
    /// values and the defaults apply to future notes only.
    DetachAndReset,
}

impl PerNoteManagement {
    /// The management a message with these flags asks for, or `None` for D=0
    /// and S=0, which has no defined function.
    #[must_use]
    pub const fn from_flags(detach: bool, reset: bool) -> Option<Self> {
        match (detach, reset) {
            (true, false) => Some(Self::Detach),
            (false, true) => Some(Self::Reset),
            (true, true) => Some(Self::DetachAndReset),
            (false, false) => None,
        }
    }

    /// Whether it detaches (the D flag).
    #[must_use]
    pub const fn detaches(self) -> bool {
        matches!(self, Self::Detach | Self::DetachAndReset)
    }

    /// Whether it resets (the S flag).
    #[must_use]
    pub const fn resets(self) -> bool {
        matches!(self, Self::Reset | Self::DetachAndReset)
    }

    /// The Per-Note Management message for `note`.
    #[must_use]
    pub const fn voice(self, note: NoteNumber) -> Voice2 {
        Voice2::PerNoteManagement {
            note,
            management: self,
        }
    }
}

/// MIDI 2.0 Channel Voice messages (M2-104 §7.4). Values are the wire's
/// integers; M2-115 scaling is translation's.
///
/// Exhaustive on purpose: a message added to the set should break the match of
/// an instrument that would otherwise ignore it without anyone choosing to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Voice2 {
    /// Registered Per-Note Controller.
    RegisteredPerNote {
        /// The note.
        note: NoteNumber,
        /// The controller.
        controller: Field<RegisteredPerNoteController>,
        /// Its value.
        value: ControlValue,
    },
    /// Assignable Per-Note Controller.
    AssignablePerNote {
        /// The note.
        note: NoteNumber,
        /// The controller, `0..=255`. Not a [`CCNumber`]: a Control Change
        /// index is 7 bits, and this field is a full byte with 256
        /// controllers (§7.4.4), so a `CCNumber` could not hold one above 127.
        controller: u8,
        /// Its value.
        value: ControlValue,
    },
    /// Registered Controller (RPN).
    Registered {
        /// Bank (the RPN MSB).
        bank: U7,
        /// Index (the RPN LSB).
        index: U7,
        /// Its value.
        value: ControlValue,
    },
    /// Assignable Controller (NRPN).
    Assignable {
        /// Bank (the NRPN MSB).
        bank: U7,
        /// Index (the NRPN LSB).
        index: U7,
        /// Its value.
        value: ControlValue,
    },
    /// Relative Registered Controller.
    RelativeRegistered {
        /// Bank.
        bank: U7,
        /// Index.
        index: U7,
        /// The two's-complement change.
        delta: i32,
    },
    /// Relative Assignable Controller.
    RelativeAssignable {
        /// Bank.
        bank: U7,
        /// Index.
        index: U7,
        /// The two's-complement change.
        delta: i32,
    },
    /// Per-Note Pitch Bend, [`BendValue::CENTER`] centred.
    PerNotePitchBend {
        /// The note.
        note: NoteNumber,
        /// The bend.
        value: BendValue,
    },
    /// Note Off.
    NoteOff {
        /// The note.
        note: NoteNumber,
        /// The 16-bit release velocity.
        velocity: NoteVelocity,
        /// The attribute.
        attribute: Attribute,
    },
    /// Note On. Velocity 0 is a Note On (§7.4.2).
    NoteOn {
        /// The note.
        note: NoteNumber,
        /// The 16-bit velocity.
        velocity: NoteVelocity,
        /// The attribute.
        attribute: Attribute,
    },
    /// Polyphonic key pressure.
    PolyPressure {
        /// The note.
        note: NoteNumber,
        /// The pressure.
        value: ControlValue,
    },
    /// Control Change.
    ControlChange {
        /// The controller.
        controller: CCNumber,
        /// Its value.
        value: ControlValue,
    },
    /// Program Change, with an optional bank.
    ProgramChange {
        /// The program.
        program: U7,
        /// The bank, when the Bank Valid bit is set.
        bank: Option<Bank>,
    },
    /// Channel pressure.
    ChannelPressure(ControlValue),
    /// Pitch Bend, [`BendValue::CENTER`] centred.
    PitchBend(BendValue),
    /// Per-Note Management.
    PerNoteManagement {
        /// The note.
        note: NoteNumber,
        /// What it does.
        management: PerNoteManagement,
    },
}

impl Voice2 {
    /// A Note On with no attribute.
    #[inline]
    #[must_use]
    pub const fn note_on(note: NoteNumber, velocity: NoteVelocity) -> Self {
        Self::NoteOn {
            note,
            velocity,
            attribute: Attribute::None,
        }
    }

    /// A Note Off with no attribute.
    #[inline]
    #[must_use]
    pub const fn note_off(note: NoteNumber, velocity: NoteVelocity) -> Self {
        Self::NoteOff {
            note,
            velocity,
            attribute: Attribute::None,
        }
    }

    /// A Control Change.
    #[inline]
    #[must_use]
    pub const fn control_change(controller: CCNumber, value: ControlValue) -> Self {
        Self::ControlChange { controller, value }
    }

    /// Polyphonic key pressure.
    #[inline]
    #[must_use]
    pub const fn poly_pressure(note: NoteNumber, value: ControlValue) -> Self {
        Self::PolyPressure { note, value }
    }

    /// A Per-Note Pitch Bend.
    #[inline]
    #[must_use]
    pub const fn per_note_pitch_bend(note: NoteNumber, value: BendValue) -> Self {
        Self::PerNotePitchBend { note, value }
    }

    /// A Program Change with no bank.
    #[inline]
    #[must_use]
    pub const fn program_change(program: U7) -> Self {
        Self::ProgramChange {
            program,
            bank: None,
        }
    }

    /// A Registered Controller at the address `rpn`.
    #[inline]
    #[must_use]
    pub const fn registered(rpn: Rpn, value: ControlValue) -> Self {
        Self::Registered {
            bank: rpn.bank(),
            index: rpn.index(),
            value,
        }
    }

    /// A Relative Registered Controller at the address `rpn`.
    #[inline]
    #[must_use]
    pub const fn relative_registered(rpn: Rpn, delta: i32) -> Self {
        Self::RelativeRegistered {
            bank: rpn.bank(),
            index: rpn.index(),
            delta,
        }
    }

    /// An Assignable Controller.
    #[inline]
    #[must_use]
    pub const fn assignable(bank: U7, index: U7, value: ControlValue) -> Self {
        Self::Assignable { bank, index, value }
    }

    /// A Relative Assignable Controller.
    #[inline]
    #[must_use]
    pub const fn relative_assignable(bank: U7, index: U7, delta: i32) -> Self {
        Self::RelativeAssignable { bank, index, delta }
    }

    /// The note a message addresses: the one in byte 3 of a Note On or Off,
    /// Polyphonic Pressure, Per-Note Pitch Bend, a Registered or Assignable
    /// Per-Note Controller or Per-Note Management (M2-104 section 7.4). `None`
    /// for a channel-wide message.
    #[inline]
    #[must_use]
    pub const fn note(&self) -> Option<NoteNumber> {
        match *self {
            Self::RegisteredPerNote { note, .. }
            | Self::AssignablePerNote { note, .. }
            | Self::PerNotePitchBend { note, .. }
            | Self::NoteOff { note, .. }
            | Self::NoteOn { note, .. }
            | Self::PolyPressure { note, .. }
            | Self::PerNoteManagement { note, .. } => Some(note),
            Self::Registered { .. }
            | Self::Assignable { .. }
            | Self::RelativeRegistered { .. }
            | Self::RelativeAssignable { .. }
            | Self::ControlChange { .. }
            | Self::ProgramChange { .. }
            | Self::ChannelPressure(_)
            | Self::PitchBend(_) => None,
        }
    }
}

// ---- UMP Stream ------------------------------------------------------------

/// A Function Block number (`0..=31`). A reserved number read from the
/// wire is a [`Field::Reserved`](crate::Field::Reserved), not a value of
/// this type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(min = 0, max = 31))]
pub struct FunctionBlockId(u8);

/// How many Groups a Function Block spans (`1..=16`). A reserved count read
/// from the wire is a [`Field::Reserved`](crate::Field::Reserved).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(min = 1, max = 16))]
pub struct GroupSpan(u8);

/// How many Function Blocks an Endpoint Info Notification declares
/// (`0..=32`, M2-104 §7.1.2). A reserved count (`33..=127`) read from the
/// wire is a [`Field::Reserved`](crate::Field::Reserved),
/// not a value of this type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(min = 0, max = 32))]
pub struct FunctionBlockCount(u8);

impl FunctionBlockCount {
    /// The count of `blocks` blocks, or [`MAX`](Self::MAX) for more: an OS that
    /// lists more than an Endpoint holds is read as one that lists them all.
    #[must_use]
    pub fn saturating(blocks: usize) -> Self {
        u8::try_from(blocks)
            .ok()
            .and_then(Self::new)
            .unwrap_or(Self::MAX)
    }
}

/// A UMP version (Table 5).
///
/// Versions are ordered by major, then minor: a device that receives an
/// Endpoint Discovery compares the version it carries with its own to choose
/// how much of the message it reads (§7.1.1).
///
/// ```
/// use tutti_ump::UmpVersion;
///
/// assert!(UmpVersion::new(1, 0) < UmpVersion::V1_1);
/// assert!(UmpVersion::new(1, 255) < UmpVersion::new(2, 0));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct UmpVersion {
    /// Major. Declared first, so it orders before the minor.
    pub major: u8,
    /// Minor.
    pub minor: u8,
}

impl UmpVersion {
    /// UMP 1.1, the version of M2-104 v1.1 (Table 5).
    pub const V1_1: Self = Self::new(1, 1);

    /// The version `major.minor`.
    #[must_use]
    pub const fn new(major: u8, minor: u8) -> Self {
        Self { major, minor }
    }
}

/// Which notifications an Endpoint Discovery asks for (§7.1.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DiscoveryFilter {
    /// Endpoint Info.
    pub endpoint_info: bool,
    /// Device Identity.
    pub device_identity: bool,
    /// Endpoint Name.
    pub endpoint_name: bool,
    /// Product Instance Id.
    pub product_instance_id: bool,
    /// Stream Configuration.
    pub stream_configuration: bool,
}

/// An Endpoint Info Notification (§7.1.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct EndpointInfoNotification {
    /// The UMP version.
    pub version: UmpVersion,
    /// The Function Blocks never change.
    pub static_function_blocks: bool,
    /// How many Function Blocks: `0..=32` is defined, a `33..=127` read from
    /// the wire is a [`Field::Reserved`].
    pub function_blocks: Field<FunctionBlockCount>,
    /// Supports the MIDI 2.0 Protocol.
    pub midi2: bool,
    /// Supports the MIDI 1.0 Protocol.
    pub midi1: bool,
    /// Receives JR Timestamps.
    pub rx_jr: bool,
    /// Transmits JR Timestamps.
    pub tx_jr: bool,
}

/// A device's identity, as in a Device Inquiry reply (§7.1.3). Every byte is 7-bit.
///
/// The serde form is the plain derive over fields that each refuse what they
/// cannot hold (`ManufacturerId` and `U7` read back through their own checks).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DeviceIdentity {
    /// The manufacturer's SysEx id (on the wire, three bytes: `xx 00 00` or `00 xx yy`).
    pub manufacturer: ManufacturerId,
    /// The family id, LSB first.
    pub family: [U7; 2],
    /// The model id, LSB first.
    pub model: [U7; 2],
    /// The software revision.
    pub revision: SoftwareRevision,
}

/// A Device's Software Revision Level (§7.1.3): four bytes of 7 bits, "typically
/// the version of software or firmware but may also be the version of
/// hardware". The format is the Device's own; a product's version is
/// `major.minor.patch` in the first three bytes and a build number in the
/// fourth (`str::parse` reads one from an app's version text, such as
/// `CARGO_PKG_VERSION`).
///
/// ```
/// use tutti_ump::SoftwareRevision;
///
/// let revision = "1.2.3".parse::<SoftwareRevision>().unwrap();
/// assert_eq!(revision.get().map(|byte| byte.get()), [1, 2, 3, 0]);
/// assert!("1.128.0".parse::<SoftwareRevision>().is_err());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "[U7; 4]", into = "[U7; 4]"))]
pub struct SoftwareRevision([U7; 4]);

impl From<[U7; 4]> for SoftwareRevision {
    /// The four bytes as the wire carries them: a revision a peer declares in
    /// its own format.
    fn from(bytes: [U7; 4]) -> Self {
        Self(bytes)
    }
}

impl From<SoftwareRevision> for [U7; 4] {
    fn from(revision: SoftwareRevision) -> Self {
        revision.get()
    }
}

/// Why a text is not a [`SoftwareRevision`] (its `FromStr`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("not a software revision: `major.minor[.patch[.build]]`, each part 0 to 127")]
pub struct SoftwareRevisionError;

impl SoftwareRevision {
    /// The four bytes.
    #[must_use]
    pub const fn get(self) -> [U7; 4] {
        self.0
    }
}

impl FromStr for SoftwareRevision {
    type Err = SoftwareRevisionError;

    /// The app-facing entry: an app's own version text
    /// (`env!("CARGO_PKG_VERSION")`) becomes its revision. `major.minor`, `.patch` and `.build` after it
    /// if present (a part left out is 0), each 0 to 127. A pre-release or build
    /// suffix (`-` or `+` and what follows) is not part of the revision.
    fn from_str(version: &str) -> Result<Self, SoftwareRevisionError> {
        let core = version.split(['-', '+']).next().unwrap_or("");
        let mut bytes = [U7::masked(0); 4];
        let mut parts = core.split('.');
        for (i, byte) in bytes.iter_mut().enumerate() {
            match parts.next() {
                Some(part) if !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()) => {
                    *byte = part
                        .parse()
                        .ok()
                        .and_then(U7::new)
                        .ok_or(SoftwareRevisionError)?;
                }
                None if i >= 2 => {}
                _ => return Err(SoftwareRevisionError),
            }
        }
        match parts.next() {
            None => Ok(Self(bytes)),
            Some(_) => Err(SoftwareRevisionError),
        }
    }
}

/// The payload of Stream Configuration Request and Notification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct StreamConfig {
    /// The protocol.
    pub protocol: Field<Protocol>,
    /// Receive JR Timestamps.
    pub rx_jr: bool,
    /// Transmit JR Timestamps.
    pub tx_jr: bool,
}

/// Which Function Block a Discovery asks about (§7.1.7). A number above 31
/// other than `0xFF` is a [`Field::Reserved`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum BlockSelect {
    /// One block.
    One(FunctionBlockId),
    /// All of them (`0xFF`).
    All,
}

impl TryFrom<u8> for BlockSelect {
    type Error = Reserved;

    /// The selection a byte names: a block number `0..=31`, or `0xFF` for all;
    /// any other value is the reserved raw.
    fn try_from(raw: u8) -> Result<Self, Reserved> {
        match (raw, FunctionBlockId::new(raw)) {
            (0xFF, _) => Ok(Self::All),
            (_, Some(id)) => Ok(Self::One(id)),
            (n, None) => Err(Reserved::wire(n)),
        }
    }
}

impl From<BlockSelect> for u8 {
    fn from(select: BlockSelect) -> u8 {
        match select {
            BlockSelect::One(id) => id.get(),
            BlockSelect::All => 0xFF,
        }
    }
}

/// Which notifications a Function Block Discovery asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct BlockFilter {
    /// Function Block Info.
    pub info: bool,
    /// Function Block Name.
    pub name: bool,
}

/// A Function Block's connection direction (§7.1.8), from the device's own side; `0b00` is
/// reserved, a [`Field::Reserved`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum BlockDirection {
    /// Receives only (`0b01`).
    Input = 0b01,
    /// Transmits only (`0b10`).
    Output = 0b10,
    /// Both (`0b11`).
    Bidirectional = 0b11,
}

impl TryFrom<u8> for BlockDirection {
    type Error = Reserved;

    /// The direction a value names: `0b01` input, `0b10` output, `0b11`
    /// bidirectional, any other value the reserved raw.
    fn try_from(raw: u8) -> Result<Self, Reserved> {
        match raw {
            0b01 => Ok(Self::Input),
            0b10 => Ok(Self::Output),
            0b11 => Ok(Self::Bidirectional),
            n => Err(Reserved::wire(n)),
        }
    }
}

impl From<BlockDirection> for u8 {
    fn from(direction: BlockDirection) -> u8 {
        direction as u8
    }
}

/// The primary role a Function Block declares.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum UiHint {
    /// Unknown or undeclared.
    Unknown,
    /// Mainly a receiver.
    Receiver,
    /// Mainly a sender.
    Sender,
    /// Both.
    Both,
}

impl UiHint {
    /// The hint the two low bits of `raw` name (`0` unknown, `1` receiver, `2` sender, `3`
    /// both): the wire carries two bits, so the bits above them are not part of it.
    #[must_use]
    pub const fn masked(raw: u32) -> Self {
        match raw & 0x3 {
            0 => Self::Unknown,
            1 => Self::Receiver,
            2 => Self::Sender,
            _ => Self::Both,
        }
    }
}

/// Whether a Function Block is a MIDI 1.0 port; `0x03` is reserved, a [`Field::Reserved`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum Midi1Port {
    /// Not a MIDI 1.0 port (`0`).
    No = 0,
    /// A MIDI 1.0 port, bandwidth unrestricted (`1`).
    Unrestricted = 1,
    /// A MIDI 1.0 port restricted to 31.25 kbps (`2`).
    Restricted = 2,
}

impl TryFrom<u8> for Midi1Port {
    type Error = Reserved;

    /// The port status a value names: `0` not a port, `1` unrestricted, `2`
    /// restricted, any other value the reserved raw.
    fn try_from(raw: u8) -> Result<Self, Reserved> {
        match raw {
            0 => Ok(Self::No),
            1 => Ok(Self::Unrestricted),
            2 => Ok(Self::Restricted),
            n => Err(Reserved::wire(n)),
        }
    }
}

impl From<Midi1Port> for u8 {
    fn from(port: Midi1Port) -> u8 {
        port as u8
    }
}

/// A Function Block Info Notification (§7.1.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FunctionBlockInfo {
    /// Whether the block is active.
    pub active: bool,
    /// Which block.
    pub id: Field<FunctionBlockId>,
    /// Its direction.
    pub direction: Field<BlockDirection>,
    /// Its UI hint.
    pub ui_hint: UiHint,
    /// MIDI 1.0 port status.
    pub midi1: Field<Midi1Port>,
    /// The first Group it spans.
    pub first_group: Field<MidiGroup>,
    /// How many Groups it spans.
    pub groups_spanned: Field<GroupSpan>,
    /// The MIDI-CI message version: `None` is `0`, no MIDI-CI; a value above
    /// `0x1F` is reserved, as read. A reserved `0` writes as `0` and so reads
    /// back as `None`.
    pub midi_ci_version: Option<Field<CiVersion>>,
    /// Simultaneous SysEx 8 streams supported.
    pub max_sysex8_streams: Sysex8StreamCount,
}

/// UMP Stream messages (M2-104 §7.1). They address the endpoint, so they have
/// no Group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Stream {
    /// Endpoint Discovery.
    EndpointDiscovery {
        /// The sender's UMP version.
        version: UmpVersion,
        /// What it asks for.
        filter: DiscoveryFilter,
    },
    /// Endpoint Info Notification.
    EndpointInfo(EndpointInfoNotification),
    /// Device Identity Notification.
    DeviceIdentity(DeviceIdentity),
    /// Endpoint Name Notification: 14 UTF-8 bytes, zero-padded.
    EndpointName(Form, [u8; 14]),
    /// Product Instance Id Notification: 14 ASCII bytes, zero-padded.
    ProductInstanceId(Form, [u8; 14]),
    /// Stream Configuration Request.
    StreamConfigurationRequest(StreamConfig),
    /// Stream Configuration Notification.
    StreamConfigurationNotification(StreamConfig),
    /// Function Block Discovery.
    FunctionBlockDiscovery {
        /// The block asked about.
        block: Field<BlockSelect>,
        /// What it asks for.
        filter: BlockFilter,
    },
    /// Function Block Info Notification.
    FunctionBlockInfo(FunctionBlockInfo),
    /// Function Block Name Notification: 13 UTF-8 bytes, zero-padded.
    FunctionBlockName {
        /// Which block.
        block: Field<FunctionBlockId>,
        /// The packet's place.
        form: Form,
        /// The bytes.
        bytes: [u8; 13],
    },
    /// Start of Clip.
    StartOfClip,
    /// End of Clip.
    EndOfClip,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// M2-104 Appendix A, Table 22 (and M2-123 §8.2, Playing Position): the
    /// number of each defined controller. The
    /// exhaustive match makes a new variant fail to compile until it has a
    /// number here.
    const fn table_22(controller: RegisteredPerNoteController) -> u8 {
        use RegisteredPerNoteController as C;
        match controller {
            C::Modulation => 1,
            C::Breath => 2,
            C::Pitch => 3,
            C::Volume => 7,
            C::Balance => 8,
            C::Pan => 10,
            C::Expression => 11,
            C::PlayingPosition => 12,
            C::SoundVariation => 70,
            C::Timbre => 71,
            C::ReleaseTime => 72,
            C::AttackTime => 73,
            C::Brightness => 74,
            C::DecayTime => 75,
            C::VibratoRate => 76,
            C::VibratoDepth => 77,
            C::VibratoDelay => 78,
            C::SoundController10 => 79,
            C::ReverbSend => 91,
            C::Effects2Depth => 92,
            C::ChorusSend => 93,
            C::Effects4Depth => 94,
            C::Effects5Depth => 95,
        }
    }

    // `number` stays usable in a constant.
    const _: () = assert!(RegisteredPerNoteController::Pan.number() == 10);

    #[test]
    fn every_named_controller_has_its_table_22_number_and_reads_back() {
        for controller in RegisteredPerNoteController::NAMED {
            let number = table_22(controller);
            assert_eq!(controller.number(), number, "{controller:?}");
            assert_eq!(
                RegisteredPerNoteController::try_from(number),
                Ok(controller),
                "{controller:?}"
            );
        }
    }
}
