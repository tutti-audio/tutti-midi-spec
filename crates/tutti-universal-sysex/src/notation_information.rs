//! Notation Information: messages that tell other devices the current bar number and time
//! signature while a performance plays.
//!
//! A sequencer sends them so that a score display or a drum machine can follow along. They are
//! MIDI System Exclusive (SysEx, MIDI's container for longer data) from M1 pp.54 to 56, of the
//! Universal Real Time kind, sub-ID#1 `03`. The Bar Number is sub-ID#2 `01`; the Time Signature
//! is `02` (immediate) or `42` (delayed).
//!
//! [`read()`](fn@crate::read) gives each as
//! [`NotationInformation`](crate::universal::RealTime::NotationInformation) of a [`Message`],
//! and [`payload`](crate::Addressed::payload) writes it back.
//!
//! # The time signature on the wire
//!
//! It is `ln nn dd cc bb [nn dd ...]` (M1 p.54): the data length, the numerator, the
//! denominator, the MIDI clocks in a metronome click, the notated 32nd notes in a MIDI quarter
//! note, and more `nn dd` pairs for a compound signature in one bar.
//!
//! The denominator is a power of 2: `dd` of 2 is a quarter note and 3 an eighth. A [`MeterPair`]
//! allows any data byte, more than [`tutti_music::TimeSignature`] does (a numerator of 1 to 64
//! over a note value of 1 to 64). [`tutti_music::TimeSignature::try_from`] converts a pair that
//! fits.

mod read;
mod write;

use tutti_midi1::{U7, U14, system};
use tutti_music::NoteValue;
use tutti_units::Unit;

use crate::bits::count_byte;
use crate::inline_list::InlineList;

pub(crate) use read::parse;

/// The most extra `nn dd` pairs a [`TimeSignature`] can have.
///
/// The length byte `ln` is at most 127, and is 4 plus 2 per pair (M1 p.55).
pub const MAX_ADDITIONAL_PAIRS: usize = 61;

/// A bar of the count-in (the clicks before the song), as how many bars before the last one:
/// `0` to `8191`.
///
/// M1 p.54: `01 40` is the first negative number, `00 00` the last bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(bits = 13))]
pub struct CountInBar(u16);

/// A bar number in the song, `1` to `8190` (M1 p.54: `01 00` to `7E 3F`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(min = 1, max = 8190))]
pub struct SongBar(u16);

/// Which bar the next MIDI clock starts (M1 p.54).
///
/// A MIDI clock is the timing tick sent 24 times a quarter note. The 14-bit field `aa aa`, least
/// significant byte first, is read as a signed number. The lowest value means not running,
/// negative ones count in, `0` is the last count-in bar, positive ones number the song's bars, and
/// the highest means an unknown bar (or past bar 8K).
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::notation_information::{BarNumber, CountInBar, SongBar};
/// use tutti_midi1::U14;
///
/// assert_eq!(BarNumber::from(U14::new(1).unwrap()), BarNumber::Song(SongBar::new(1).unwrap()));
/// assert_eq!(BarNumber::from(U14::new(0x2000).unwrap()), BarNumber::NotRunning);
/// // One bar before the last of the count-in is -1.
/// let count_in = BarNumber::CountIn(CountInBar::new(1).unwrap());
/// assert_eq!(count_in.raw().get(), 0x3FFF);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BarNumber {
    /// `00 40`: not running.
    NotRunning,
    /// `01 40` to `00 00`: a count-in bar, the last one being `00 00`.
    CountIn(CountInBar),
    /// `01 00` to `7E 3F`: bar `n` of the song.
    Song(SongBar),
    /// `7F 3F`: running, the bar number unknown.
    Unknown,
}

impl BarNumber {
    /// Returns the 14-bit field.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn raw(self) -> U14 {
        match self {
            Self::NotRunning => U14::masked(0x2000),
            Self::CountIn(bar) => U14::masked(0x4000 - bar.get()),
            Self::Song(bar) => U14::masked(bar.get()),
            Self::Unknown => U14::masked(0x1FFF),
        }
    }
}

impl BarNumber {
    /// Creates the number of bar `bar` of a running song, [`Unknown`](Self::Unknown) for one past
    /// the last that can be sent, or for `0`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::notation_information::{BarNumber, SongBar};
    ///
    /// assert_eq!(BarNumber::from_bar(8190), BarNumber::Song(SongBar::new(8190).unwrap()));
    /// assert_eq!(BarNumber::from_bar(8191), BarNumber::Unknown);
    /// ```
    #[must_use]
    pub fn from_bar(bar: u32) -> Self {
        u16::try_from(bar)
            .ok()
            .and_then(SongBar::new)
            .map_or(Self::Unknown, Self::Song)
    }
}

impl From<U14> for BarNumber {
    /// Reads a 14-bit field. Every value means something.
    fn from(raw: U14) -> Self {
        let n = raw.get();
        match (n, SongBar::new(n)) {
            (0x2000, _) => Self::NotRunning,
            (_, Some(bar)) => Self::Song(bar),
            (0x1FFF, _) => Self::Unknown,
            // Zero and the negative numbers `0x2001..=0x3FFF` count the bars in: `0x4000 - n`
            // bars before the last one, which is zero.
            _ => Self::CountIn(CountInBar::masked(0x4000u16.wrapping_sub(n))),
        }
    }
}

/// One `nn dd` pair of a time signature: beats per bar and the note that is one beat (M1 p.54).
///
/// # Examples
///
/// 7/8 has seven beats of an eighth note, `2^3`:
///
/// ```
/// use tutti_universal_sysex::notation_information::MeterPair;
/// use tutti_midi1::U7;
/// use tutti_music::TimeSignature;
///
/// let seven_eight = TimeSignature::from_numbers(7, 8).unwrap();
/// let pair = MeterPair::from(seven_eight);
/// assert_eq!((pair.numerator.get(), pair.denominator.get()), (7, 3));
/// assert_eq!(TimeSignature::try_from(pair), Ok(seven_eight));
///
/// // A 128th note is beyond what a TimeSignature allows.
/// let tiny = MeterPair { numerator: U7::new(4).unwrap(), denominator: U7::new(7).unwrap() };
/// assert!(TimeSignature::try_from(tiny).is_err());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MeterPair {
    /// `nn`: the number of beats.
    pub numerator: U7,
    /// `dd`: the note of one beat, as the power of 1/2 (2 is a quarter note).
    pub denominator: U7,
}

/// A pair that no [`TimeSignature`](tutti_music::TimeSignature) can be: the numerator is not `1`
/// to `64`, or the denominator's power is not `0` to `6`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("no time signature has {} beats of the note value 1/2^{}", .0.numerator.get(), .0.denominator.get())]
pub struct UnsupportedMeter(pub MeterPair);

impl TryFrom<MeterPair> for tutti_music::TimeSignature {
    type Error = UnsupportedMeter;

    /// Converts a pair whose numerator is `1` to `64` and whose denominator is `0` to `6` (a
    /// whole note to a 64th). Otherwise returns [`UnsupportedMeter`] with the pair.
    fn try_from(pair: MeterPair) -> Result<Self, UnsupportedMeter> {
        NoteValue::from_smf_exponent(pair.denominator.get())
            .and_then(|value| Self::from_numbers(u32::from(pair.numerator.get()), value.get()))
            .ok_or(UnsupportedMeter(pair))
    }
}

impl From<tutti_music::TimeSignature> for MeterPair {
    /// Converts a signature to its beats per bar and the power of its note value.
    fn from(signature: tutti_music::TimeSignature) -> Self {
        Self {
            numerator: count_byte(signature.beats_per_bar().get() as usize),
            denominator: count_byte(signature.note_value().to_smf_exponent().into()),
        }
    }
}

/// The data of a Time Signature message: the signature of the bar, and how a metronome counts it.
///
/// It is `ln nn dd cc bb [nn dd ...]` (M1 pp.54 and 55), used by both
/// [`Message::TimeSignatureImmediate`] and [`Message::TimeSignatureDelayed`].
///
/// # Examples
///
/// 6/8 with a click every dotted quarter note, 36 MIDI clocks:
///
/// ```
/// use tutti_universal_sysex::notation_information::{MeterPair, TimeSignature};
/// use tutti_midi1::U7;
/// use tutti_music::TimeSignature as Meter;
///
/// let six_eight = MeterPair::from(Meter::from_numbers(6, 8).unwrap());
/// let signature = TimeSignature::new(six_eight).with_clocks_per_click(U7::new(36).unwrap());
/// assert_eq!(signature.clocks_per_click.get(), 36);
/// assert_eq!(signature.thirty_seconds_per_quarter.get(), 8);
/// assert!(signature.additional().is_empty());
/// let beamed = signature.with_thirty_seconds_per_quarter(U7::new(12).unwrap());
/// assert_eq!(beamed.thirty_seconds_per_quarter.get(), 12);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TimeSignature {
    /// `nn dd`: the time signature.
    pub meter: MeterPair,
    /// `cc`: how many MIDI clocks a metronome click lasts.
    pub clocks_per_click: U7,
    /// `bb`: the notated 32nd notes in a MIDI quarter note (eight, usually).
    pub thirty_seconds_per_quarter: U7,
    additional: InlineList<MeterPair, MAX_ADDITIONAL_PAIRS>,
}

impl TimeSignature {
    /// Creates a signature of one `meter`, with a click every 24 MIDI clocks (a quarter note)
    /// and eight notated 32nd notes in a quarter note.
    ///
    /// Change those with [`with_clocks_per_click`](Self::with_clocks_per_click) and
    /// [`with_thirty_seconds_per_quarter`](Self::with_thirty_seconds_per_quarter).
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn new(meter: MeterPair) -> Self {
        Self {
            meter,
            clocks_per_click: U7::masked(system::Message::TIMING_CLOCKS_PER_QUARTER_NOTE),
            thirty_seconds_per_quarter: U7::masked(8),
            additional: InlineList::with_filler(meter),
        }
    }

    /// Returns this signature with `cc`, the MIDI clocks in a metronome click.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn with_clocks_per_click(mut self, clocks: U7) -> Self {
        self.clocks_per_click = clocks;
        self
    }

    /// Returns this signature with `bb`, the notated 32nd notes in a MIDI quarter note.
    ///
    /// It works like [`with_clocks_per_click`](Self::with_clocks_per_click).
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn with_thirty_seconds_per_quarter(mut self, notes: U7) -> Self {
        self.thirty_seconds_per_quarter = notes;
        self
    }

    /// Returns this signature with `pair` added, for a bar such as 3/8 + 2/8.
    ///
    /// Returns `None` if it already has [`MAX_ADDITIONAL_PAIRS`].
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::notation_information::{MeterPair, TimeSignature};
    /// use tutti_music::TimeSignature as Meter;
    ///
    /// let three = MeterPair::from(Meter::from_numbers(3, 8).unwrap());
    /// let two = MeterPair::from(Meter::from_numbers(2, 8).unwrap());
    /// let bar = TimeSignature::new(three).with_additional_pair(two).unwrap();
    /// assert_eq!(bar.additional(), [two]);
    /// ```
    #[must_use]
    pub fn with_additional_pair(mut self, pair: MeterPair) -> Option<Self> {
        self.additional
            .push_within_capacity(pair)
            .ok()
            .map(|()| self)
    }

    /// Returns the extra pairs, in order.
    #[must_use]
    pub fn additional(&self) -> &[MeterPair] {
        self.additional.as_slice()
    }
}

/// A Notation Information message.
///
/// Specification: M1 pp.54 to 56 and Table VIIa (T-9), sub-ID#1 `03` "Notation Information".
///
/// # Examples
///
/// Saying that the next clock starts bar 1:
///
/// ```
/// use tutti_universal_sysex::notation_information::{BarNumber, Message, SongBar};
/// use tutti_universal_sysex::universal::RealTime;
/// use tutti_universal_sysex::{Addressed, Recipient, Universal};
///
/// let message = Message::BarNumber(BarNumber::Song(SongBar::new(1).unwrap()));
/// let addressed = Addressed {
///     device_id: Recipient::AllCall,
///     message: Universal::RealTime(RealTime::NotationInformation(message)),
/// };
/// let bytes: Vec<u8> = addressed.payload().as_slice().iter().map(|b| b.get()).collect();
/// // Real Time, all devices, `03 01`, then 1 with the low byte first.
/// assert_eq!(bytes, [0x7F, 0x7F, 0x03, 0x01, 0x01, 0x00]);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Message {
    /// Bar Number (`03 01 aa aa`, M1 p.54): the next MIDI clock is the first of a bar.
    BarNumber(BarNumber),
    /// Time Signature (Immediate) (`03 02`): it takes effect on receipt, or on the next MIDI clock.
    TimeSignatureImmediate(TimeSignature),
    /// Time Signature (Delayed) (`03 42`): it takes effect on the next Bar Number, though it may be
    /// displayed at once.
    TimeSignatureDelayed(TimeSignature),
}

/// What takes effect, from a [`Tracker`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Change {
    /// The bar that starts here.
    Bar(BarNumber),
    /// The time signature from here.
    TimeSignature(TimeSignature),
}

/// Says when what a Notation Information message names takes effect.
///
/// Give it each message, and tell it of each MIDI clock or, where there are no clocks, each
/// Quarter Frame.
///
/// - A Bar Marker takes effect at the next clock, or Quarter Frame.
/// - An immediate Time Signature takes effect on receipt, or at the next clock when clocks run.
/// - A delayed Time Signature takes effect with the next Bar Marker.
///
/// Specification: M1 pp.54 and 55.
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::notation_information::{BarNumber, Change, Message, Tracker};
///
/// let mut tracker = Tracker::new();
/// let mut changes = Vec::new();
/// tracker.receive(Message::BarNumber(BarNumber::from_bar(5)), &mut changes);
/// assert!(changes.is_empty());
/// tracker.receive_clock(&mut changes);
/// assert_eq!(changes, [Change::Bar(BarNumber::from_bar(5))]);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Tracker {
    clocked: bool,
    next_bar: Option<BarNumber>,
    /// An immediate signature waiting for a clock.
    next_signature: Option<TimeSignature>,
    /// A delayed signature waiting for a Bar Marker.
    delayed_signature: Option<TimeSignature>,
}

impl Tracker {
    /// Creates a tracker that has heard neither a message nor a clock.
    ///
    /// See [`Tracker`] for an example.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes a message, and adds to `out` what takes effect on receipt.
    ///
    /// See [`Tracker`] for an example.
    pub fn receive(&mut self, message: Message, out: &mut impl Extend<Change>) {
        match message {
            Message::BarNumber(bar) => self.next_bar = Some(bar),
            Message::TimeSignatureImmediate(signature) if self.clocked => {
                self.next_signature = Some(signature);
            }
            Message::TimeSignatureImmediate(signature) => {
                out.extend([Change::TimeSignature(signature)]);
            }
            Message::TimeSignatureDelayed(signature) => self.delayed_signature = Some(signature),
        }
    }

    /// Takes a MIDI clock, and adds to `out` what takes effect at it.
    ///
    /// See [`Tracker`] for an example.
    pub fn receive_clock(&mut self, out: &mut impl Extend<Change>) {
        self.clocked = true;
        self.take_effect(out);
    }

    /// Takes an MTC Quarter Frame, which counts only where there are no MIDI clocks.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::notation_information::{BarNumber, Message, Tracker};
    ///
    /// let mut tracker = Tracker::new();
    /// let mut changes = Vec::new();
    /// tracker.receive(Message::BarNumber(BarNumber::from_bar(2)), &mut changes);
    /// tracker.receive_quarter_frame(&mut changes);
    /// assert_eq!(changes.len(), 1);
    /// ```
    pub fn receive_quarter_frame(&mut self, out: &mut impl Extend<Change>) {
        if !self.clocked {
            self.take_effect(out);
        }
    }

    /// Says that the MIDI clocks have ended.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::notation_information::Tracker;
    ///
    /// let mut tracker = Tracker::new();
    /// tracker.end_clocks();
    /// assert_eq!(tracker, Tracker::new());
    /// ```
    pub fn end_clocks(&mut self) {
        self.clocked = false;
    }

    fn take_effect(&mut self, out: &mut impl Extend<Change>) {
        if let Some(signature) = self.next_signature.take() {
            out.extend([Change::TimeSignature(signature)]);
        }
        if let Some(bar) = self.next_bar.take() {
            if let Some(signature) = self.delayed_signature.take() {
                out.extend([Change::TimeSignature(signature)]);
            }
            out.extend([Change::Bar(bar)]);
        }
    }
}
