#[cfg(doc)]
use super::Metrical;
use tutti_ump::utility::TicksPerQuarterNote;
use tutti_units::{Beat, Real};

/// A time in a MIDI file, counted in whole ticks from the start.
///
/// A tick is the file's smallest step: a part of a quarter note, or of a second, as its division
/// says. Whole ticks mean a file written and read again keeps every event in place.
///
/// The arithmetic is checked: it returns `None` rather than overflow. [`Metrical::beat_at`] turns a
/// tick into a [`Beat`].
///
/// SMF 1.0 section 2.1 and M2-116 section 3.2: the delta-time and Delta Clockstamp unit.
///
/// # Examples
///
/// At 480 ticks to the quarter note:
///
/// ```
/// use tutti_midi_file::Tick;
/// use tutti_ump::utility::TicksPerQuarterNote;
///
/// let resolution = TicksPerQuarterNote::new(480).unwrap();
/// let third_beat = Tick::from_quarters(2, resolution).unwrap();
/// assert_eq!(third_beat.get(), 960);
/// assert_eq!(third_beat.checked_ticks_since(Tick::new(480)), Some(480));
/// assert_eq!(Tick::new(u64::MAX).checked_add(1), None);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Tick(u64);

impl Tick {
    /// The tick `count` ticks into the file.
    ///
    /// See [`Tick`](Tick#examples) for an example.
    #[inline]
    #[must_use]
    pub const fn new(count: u64) -> Self {
        Self(count)
    }

    /// The count of ticks from the start of the file.
    ///
    /// See [`Tick`](Tick#examples) for an example.
    #[inline]
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }

    /// Returns the tick that is `count` quarter notes into a file with
    /// `ticks_per_quarter` ticks per quarter note, or `None` on overflow.
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_ump::utility::TicksPerQuarterNote;
    ///
    /// assert_eq!(Tick::from_quarters(4, TicksPerQuarterNote::new(480).unwrap()), Some(Tick::new(1_920)));
    /// assert_eq!(Tick::from_quarters(u64::MAX, TicksPerQuarterNote::new(2).unwrap()), None);
    /// ```
    #[inline]
    #[must_use]
    pub const fn from_quarters(count: u64, ticks_per_quarter: TicksPerQuarterNote) -> Option<Self> {
        match count.checked_mul(ticks_per_quarter.get() as u64) {
            Some(ticks) => Some(Self(ticks)),
            None => None,
        }
    }

    /// `ticks` later, `None` when the tick is past `u64::MAX`.
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    ///
    /// assert_eq!(Tick::new(10).checked_add(5), Some(Tick::new(15)));
    /// assert_eq!(Tick::new(u64::MAX).checked_add(1), None);
    /// ```
    #[inline]
    #[must_use]
    pub const fn checked_add(self, ticks: u64) -> Option<Self> {
        match self.0.checked_add(ticks) {
            Some(tick) => Some(Self(tick)),
            None => None,
        }
    }

    /// Returns the number of ticks from `earlier` to `self`, or `None` if
    /// `earlier` is later.
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    ///
    /// assert_eq!(Tick::new(15).checked_ticks_since(Tick::new(10)), Some(5));
    /// assert_eq!(Tick::new(10).checked_ticks_since(Tick::new(15)), None);
    /// ```
    #[inline]
    #[must_use]
    pub const fn checked_ticks_since(self, earlier: Tick) -> Option<u64> {
        self.0.checked_sub(earlier.0)
    }

    /// Converts to a position in quarter notes (beats) for a file with
    /// `ticks_per_quarter` ticks per quarter note
    /// ([`Metrical::ticks_per_quarter_note`]).
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_units::Beat;
    /// use tutti_ump::utility::TicksPerQuarterNote;
    ///
    /// assert_eq!(Tick::new(720).to_beats(TicksPerQuarterNote::new(480).unwrap()), Beat::new(1.5));
    /// ```
    #[inline]
    #[must_use]
    pub fn to_beats(self, ticks_per_quarter: TicksPerQuarterNote) -> Beat {
        Beat::new(self.0 as f64 / f64::from(ticks_per_quarter.get()))
    }

    /// The tick nearest `beat` in a file of division `ticks_per_quarter`: the
    /// inverse of [`to_beats`](Self::to_beats).
    ///
    /// A beat between two ticks rounds to the nearer; exactly halfway rounds to
    /// the later. `None` for a beat before 0, NaN, or whose tick is past
    /// `u64::MAX`; nothing saturates. Past 2^53 ticks an `f64` beat no longer
    /// names every tick, and the nearest one it does name is returned.
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_units::Beat;
    /// use tutti_ump::utility::TicksPerQuarterNote;
    ///
    /// assert_eq!(Tick::from_beat(Beat::new(1.5), TicksPerQuarterNote::new(480).unwrap()), Some(Tick::new(720)));
    /// // 0.5 tick at 128 ticks per quarter rounds up.
    /// assert_eq!(Tick::from_beat(Beat::new(1.0 / 256.0), TicksPerQuarterNote::new(128).unwrap()), Some(Tick::new(1)));
    /// assert_eq!(Tick::from_beat(Beat::new(-1.0), TicksPerQuarterNote::new(480).unwrap()), None);
    /// ```
    #[inline]
    #[must_use]
    pub fn from_beat(beat: Beat, ticks_per_quarter: TicksPerQuarterNote) -> Option<Self> {
        // `round` takes a tie away from zero, which is later for a beat at or
        // after 0. A beat in (-0.5 tick, 0) is before 0 and is refused.
        let ticks = Real::round(beat.get() * f64::from(ticks_per_quarter.get()));
        // `u64::MAX as f64` is 2^64, the first value out of range.
        (beat.get() >= 0.0 && ticks < u64::MAX as f64).then_some(Self(ticks as u64))
    }
}
