//! The System Common and System Real Time messages (MIDI 1.0 Detailed Specification, System
//! Common Messages, System Real Time Messages, Tables I, V and VI).

use tutti_units::{Beat, Real};

use tutti_units::Unit;

use crate::data_types::U4;
use crate::{U7, U14};

/// The Message Type of a MIDI Time Code Quarter Frame: `0` to `7`, the three bits `nnn` above its
/// nibble, which say which digit of the time code the nibble is ("0 = Frame count LS nibble" to
/// "7 = Hours count MS nibble and SMPTE Type"; MIDI 1.0 Detailed Specification, MTC Quarter Frame,
/// Table V; RP-004/008, MIDI Time Code).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 3))]
pub struct MessageType(u8);

/// One MIDI Time Code Quarter Frame (System Common `F1`, data byte `0nnndddd`; MIDI 1.0 Detailed
/// Specification, MTC Quarter Frame, Table V; RP-004/008, MIDI Time Code): the Message Type `nnn` it
/// is and the nibble `dddd` of the time code it carries. Eight of them in a cycle state one
/// position.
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
    /// The Quarter Frame a data byte `0nnndddd` carries: every seven-bit value is one.
    #[must_use]
    pub const fn from_data(data: U7) -> Self {
        Self(data)
    }

    /// The Quarter Frame of `message_type` carrying `nibble`.
    #[must_use]
    pub const fn new(message_type: MessageType, nibble: U4) -> Self {
        Self(U7::masked(message_type.get() << 4 | nibble.get()))
    }

    /// The data byte, `0nnndddd`.
    #[must_use]
    pub const fn data(self) -> U7 {
        self.0
    }

    /// The Message Type: `0` is the frame count's LS nibble, `7` the hours count's MS nibble and
    /// the SMPTE Type.
    #[must_use]
    pub const fn message_type(self) -> MessageType {
        MessageType::masked(self.0.get() >> 4)
    }

    /// The four bits of time code it carries, `0` to `15`.
    #[must_use]
    pub const fn nibble(self) -> U4 {
        U4::masked(self.0.get())
    }
}

/// A System Message: System Common or System Real Time (MIDI 1.0 Detailed Specification, Table I
/// "System Messages").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Message {
    /// System Common messages (`F1` to `F6`).
    Common(Common),
    /// System Real Time messages (`F8` to `FF`).
    RealTime(RealTime),
}

/// The System Common messages (MIDI 1.0 Detailed Specification, System Common Messages, Table V).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Common {
    /// MIDI Time Code Quarter Frame (`F1`).
    QuarterFrame(QuarterFrame),
    /// Song Position Pointer (`F2`), in MIDI beats.
    SongPositionPointer(U14),
    /// Song Select (`F3`).
    SongSelect(U7),
    /// Tune Request (`F6`).
    TuneRequest,
}

/// The System Real Time messages (MIDI 1.0 Detailed Specification, System Real Time Messages,
/// Table VI).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum RealTime {
    /// Timing Clock (`F8`).
    TimingClock,
    /// Start (`FA`).
    Start,
    /// Continue (`FB`).
    Continue,
    /// Stop (`FC`).
    Stop,
    /// Active Sensing (`FE`).
    ActiveSensing,
    /// Reset (`FF`; M1 Table VI "System Reset", M2-104 Table 17 "Reset").
    Reset,
}

impl Message {
    /// How many Timing Clock messages make a quarter note (MIDI 1.0
    /// Detailed Specification, System Real Time Messages).
    pub const TIMING_CLOCKS_PER_QUARTER_NOTE: u8 = 24;

    /// MIDI beats in one quarter-note beat: a MIDI beat is a sixteenth note, 6 Timing Clocks
    /// of the 24 in a quarter (MIDI 1.0 Detailed Specification, Song Position Pointer).
    const MIDI_BEATS_PER_QUARTER_NOTE: f64 = 4.0;

    /// Returns the Song Position Pointer for `beat`: the sixteenth notes that have elapsed from
    /// the start, so a position inside a sixteenth is the count before it (MIDI 1.0 Detailed
    /// Specification, Song Position Pointer: the number of MIDI beats that have elapsed).
    /// Returns `None` if `beat` is negative, not a number, or 16384 sixteenths or later.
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
