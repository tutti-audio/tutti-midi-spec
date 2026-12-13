//! The System Common and System Real Time messages (M2-104 section 7.6).

use tutti_units::{Beat, Real};

use tutti_units::Unit;

use crate::{U4, U7, U14};

/// Which of the eight pieces of a MIDI Time Code cycle a Quarter Frame carries: `0` to `7`, the
/// three bits above its nibble (MIDI 1.0 Detailed Specification, MIDI Time Code).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 3))]
pub struct QuarterFramePiece(u8);

/// One MIDI Time Code Quarter Frame (System Common `F1`, data byte `0nnn dddd`): the piece of
/// the cycle it is and the nibble of the time code it carries. Eight of them in a cycle state
/// one position.
///
/// ```
/// use tutti_midi1::U7;
/// use tutti_midi1::system::QuarterFrame;
///
/// let frame = QuarterFrame::from_data(U7::new(0x35).unwrap());
/// assert_eq!(frame.piece().get(), 3);
/// assert_eq!(frame.nibble().get(), 5);
/// assert_eq!(frame.data().get(), 0x35);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct QuarterFrame(U7);

impl QuarterFrame {
    /// The Quarter Frame a data byte `0nnn dddd` carries: every seven-bit value is one.
    #[must_use]
    pub const fn from_data(data: U7) -> Self {
        Self(data)
    }

    /// The Quarter Frame of `piece` carrying `nibble`.
    #[must_use]
    pub const fn new(piece: QuarterFramePiece, nibble: U4) -> Self {
        Self(U7::masked(piece.get() << 4 | nibble.get()))
    }

    /// The data byte, `0nnn dddd`.
    #[must_use]
    pub const fn data(self) -> U7 {
        self.0
    }

    /// Which piece of the cycle: `0` is the frames' low nibble, `7` the hours' high nibble over
    /// the rate code.
    #[must_use]
    pub const fn piece(self) -> QuarterFramePiece {
        QuarterFramePiece::masked(self.0.get() >> 4)
    }

    /// The four bits of time code it carries, `0` to `15`.
    #[must_use]
    pub const fn nibble(self) -> U4 {
        U4::masked(self.0.get())
    }
}

/// System Common and System Real Time messages (M2-104 §7.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum System {
    /// System Common messages (`F1` to `F6`).
    Common(Common),
    /// System Real Time messages (`F8` to `FF`).
    RealTime(RealTime),
}

/// The System Common messages (MIDI 1.0 Detailed Specification, System Common Messages).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Common {
    /// MIDI Time Code Quarter Frame (`F1`).
    QuarterFrame(QuarterFrame),
    /// Song Position Pointer (`F2`), in MIDI beats.
    SongPosition(U14),
    /// Song Select (`F3`).
    SongSelect(U7),
    /// Tune Request (`F6`).
    TuneRequest,
}

/// The System Real Time messages (MIDI 1.0 Detailed Specification, System Real Time Messages).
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
    /// Reset (`FF`).
    Reset,
}

impl System {
    /// How many Timing Clock messages make a quarter note (MIDI 1.0
    /// Detailed Specification, System Real Time Messages).
    pub const TIMING_CLOCKS_PER_QUARTER: u32 = 24;

    /// MIDI beats in one quarter-note beat: a MIDI beat is a sixteenth note, 6 Timing Clocks
    /// of the 24 in a quarter (MIDI 1.0 Detailed Specification, Song Position Pointer).
    const MIDI_BEATS_PER_BEAT: f64 = 4.0;

    /// The Song Position Pointer that names `beat`: sixteenths from the start, rounded to
    /// the nearest (MIDI 1.0 Detailed Specification, Song Position Pointer: a 14-bit count
    /// of MIDI beats). `None` for a beat the field cannot hold: before the start (however
    /// slightly: a position before the start is refused, never rounded up to it), NaN or
    /// infinite, or past the 14-bit field (the largest position is 16383 sixteenths, a beat
    /// short of 4096).
    ///
    /// ```
    /// use tutti_midi1::system::System;
    /// use tutti_units::Beat;
    ///
    /// assert_eq!(System::song_position(Beat::new(2.0)).map(|p| p.get()), Some(8));
    /// assert_eq!(System::song_position(Beat::new(-1.0)), None);
    /// assert_eq!(System::song_position(Beat::new(4096.0)), None);
    /// ```
    #[must_use]
    pub fn song_position(beat: Beat) -> Option<U14> {
        if beat.get() < 0.0 {
            return None;
        }
        let midi_beats = Real::round(beat.get() * Self::MIDI_BEATS_PER_BEAT);
        // NaN and the infinities fail the range test; the cast is of a whole number in the
        // field.
        if !(0.0..=f64::from(U14::MAX.get())).contains(&midi_beats) {
            return None;
        }
        U14::new(midi_beats as u16)
    }
}
