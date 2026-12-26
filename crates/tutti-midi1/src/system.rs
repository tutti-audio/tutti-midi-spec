//! The messages for the whole device: System Common and System Real Time (MIDI 1.0 Detailed
//! Specification, Tables I, V and VI).
//!
//! System Common carries song position and time code. System Real Time carries the clock, start and
//! stop.

use tutti_units::{Beat, Real};

use tutti_units::Unit;

use crate::data_types::U4;
use crate::{U7, U14};

/// Which piece of a time code a Quarter Frame carries, 0 to 7.
///
/// It is the three bits `nnn` above the nibble: 0 is the frame count's low nibble, and 7 is the
/// hours count's high nibble and SMPTE Type (MIDI 1.0 Detailed Specification, MTC Quarter Frame,
/// Table V; RP-004/008, MIDI Time Code).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 3))]
pub struct MessageType(u8);

/// One eighth of a time code position, as MIDI Time Code sends it.
///
/// MIDI Time Code tells where a recording is, four bits at a time, so eight of these make one
/// position. Each is System Common `F1` with a data byte `0nnndddd`: a [`MessageType`] and a
/// nibble (RP-004/008, MIDI Time Code).
///
/// # Examples
///
/// Reading a data byte:
///
/// ```
/// use tutti_midi1::U7;
/// use tutti_midi1::system::QuarterFrame;
///
/// let frame = QuarterFrame::from_data(U7::new(0x35).unwrap());
/// assert_eq!(frame.message_type().get(), 3);
/// assert_eq!(frame.nibble().get(), 5);
/// assert_eq!(frame.data().get(), 0x35);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct QuarterFrame(U7);

impl QuarterFrame {
    /// Creates the Quarter Frame a data byte `0nnndddd` carries.
    ///
    /// Every 7-bit value is one.
    ///
    /// # Examples
    ///
    /// See [`QuarterFrame`](QuarterFrame#examples) for an example.
    #[must_use]
    pub const fn from_data(data: U7) -> Self {
        Self(data)
    }

    /// Creates the Quarter Frame of `message_type` carrying `nibble`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::data_types::U4;
    /// use tutti_midi1::system::{MessageType, QuarterFrame};
    ///
    /// let frame = QuarterFrame::new(MessageType::new(3).unwrap(), U4::new(5).unwrap());
    /// assert_eq!(frame.data().get(), 0x35);
    /// ```
    #[must_use]
    pub const fn new(message_type: MessageType, nibble: U4) -> Self {
        Self(U7::masked(message_type.get() << 4 | nibble.get()))
    }

    /// Returns the data byte, `0nnndddd`.
    ///
    /// See [`QuarterFrame`](QuarterFrame#examples) for an example.
    #[must_use]
    pub const fn data(self) -> U7 {
        self.0
    }

    /// Returns the Message Type, which says which piece of the time code this is.
    ///
    /// See [`QuarterFrame`](QuarterFrame#examples) for an example.
    #[must_use]
    pub const fn message_type(self) -> MessageType {
        MessageType::masked(self.0.get() >> 4)
    }

    /// Returns the four bits of time code it carries, 0 to 15.
    ///
    /// See [`QuarterFrame`](QuarterFrame#examples) for an example.
    #[must_use]
    pub const fn nibble(self) -> U4 {
        U4::masked(self.0.get())
    }
}

/// A message for the whole device: System Common or System Real Time (MIDI 1.0 Detailed
/// Specification, Table I).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Message {
    /// System Common messages (`F1` to `F6`).
    Common(Common),
    /// System Real Time messages (`F8` to `FF`), which keep a clock.
    RealTime(RealTime),
}

/// The System Common messages (MIDI 1.0 Detailed Specification, Table V).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Common {
    /// A piece of MIDI Time Code (`F1`).
    QuarterFrame(QuarterFrame),
    /// Where to continue a song from, in sixteenth notes from its start (`F2`, MIDI beats).
    SongPositionPointer(U14),
    /// Which song to play (`F3`).
    SongSelect(U7),
    /// Asks analog synthesizers to tune themselves (`F6`).
    TuneRequest,
}

/// The System Real Time messages (MIDI 1.0 Detailed Specification, Table VI).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum RealTime {
    /// A clock tick, 24 to a quarter note (`F8`).
    TimingClock,
    /// Start playing from the beginning (`FA`).
    Start,
    /// Continue from where it stopped (`FB`).
    Continue,
    /// Stop playing (`FC`).
    Stop,
    /// "I am still connected" (`FE`); see [`active_sensing`](crate::active_sensing).
    ActiveSensing,
    /// Reset the device (`FF`; M1 Table VI "System Reset", M2-104 Table 17 "Reset").
    Reset,
}

impl Message {
    /// How many Timing Clock messages make a quarter note (MIDI 1.0 Detailed Specification, System
    /// Real Time Messages).
    pub const TIMING_CLOCKS_PER_QUARTER_NOTE: u8 = 24;

    /// MIDI beats in one quarter-note beat: a MIDI beat is a sixteenth note, 6 Timing Clocks
    /// of the 24 in a quarter (MIDI 1.0 Detailed Specification, Song Position Pointer).
    const MIDI_BEATS_PER_QUARTER_NOTE: f64 = 4.0;

    /// Returns the Song Position Pointer for a musical position, in sixteenth notes from the start.
    ///
    /// A position inside a sixteenth counts the ones before it (MIDI 1.0 Detailed Specification,
    /// Song Position Pointer: the number of MIDI beats that have elapsed). Returns `None` if `beat`
    /// is negative, not a number, or 16384 sixteenths or later.
    ///
    /// # Examples
    ///
    /// Two quarter notes are eight sixteenths:
    ///
    /// ```
    /// use tutti_midi1::system::Message;
    /// use tutti_units::Beat;
    ///
    /// assert_eq!(Message::song_position(Beat::new(2.0)).map(|p| p.get()), Some(8));
    /// assert_eq!(Message::song_position(Beat::new(-1.0)), None);
    /// assert_eq!(Message::song_position(Beat::new(4096.0)), None);
    /// ```
    #[must_use]
    pub fn song_position(beat: Beat) -> Option<U14> {
        if beat.get() < 0.0 {
            return None;
        }
        let midi_beats = Real::floor(beat.get() * Self::MIDI_BEATS_PER_QUARTER_NOTE);
        // NaN and the infinities fail the range test; the cast is of a whole number in the
        // field.
        if !(0.0..=f64::from(U14::MAX.get())).contains(&midi_beats) {
            return None;
        }
        U14::new(midi_beats as u16)
    }
}
