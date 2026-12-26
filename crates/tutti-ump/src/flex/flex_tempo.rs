//! [`SetTempo`]: the Set Tempo field of a Flex Data message.

use tutti_units::{Bpm, Seconds};

/// 10-nanosecond units in one second.
const TEN_NS_UNITS_PER_SECOND: f64 = 100_000_000.0;

/// 10-nanosecond units in one microsecond.
const TEN_NS_UNITS_PER_MICRO: u32 = 100;

/// The tempo of a Set Tempo message: how long one quarter note lasts, in units of 10
/// nanoseconds.
///
/// So a beat lasts `get() / 1e8` seconds, and 50 000 000 is 120 beats per minute (BPM).
///
/// M2-104 section 7.5.3.
///
/// # Examples
///
/// ```
/// use tutti_ump::flex::SetTempo;
/// use tutti_units::Bpm;
///
/// // Half a second per quarter note is 120 BPM.
/// assert_eq!(SetTempo::new(50_000_000).bpm(), Bpm::new(120.0));
/// assert_eq!(SetTempo::new(0).bpm(), None);
/// ```
///
/// # Range
///
/// Every `u32` can be in a packet, and `0` gives no tempo. The slowest tempo is 1.39698 BPM and
/// the fastest, one unit, is 6e9 BPM.
///
/// It is not ordered, because a larger number is a slower tempo; compare [`bpm`](Self::bpm).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct SetTempo(u32);

impl SetTempo {
    /// Creates a tempo from 10 ns units per quarter note.
    ///
    /// # Examples
    ///
    /// See the example on [`SetTempo`].
    #[must_use]
    pub const fn new(units: u32) -> Self {
        Self(units)
    }

    /// Returns the number of 10 ns units per quarter note.
    ///
    /// See the example on [`SetTempo`].
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }

    /// Creates a tempo from microseconds per quarter note, as a MIDI file stores it (its Set Tempo
    /// meta event, `FF 51`).
    ///
    /// Returns `None` for 0, and for more than about 42.9 seconds, which does not fit. Nothing is
    /// clamped.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::flex::SetTempo;
    ///
    /// assert_eq!(SetTempo::from_micros_per_quarter(500_000), Some(SetTempo::new(50_000_000)));
    /// assert_eq!(SetTempo::from_micros_per_quarter(0), None);
    /// assert_eq!(SetTempo::from_micros_per_quarter(u32::MAX), None);
    /// ```
    #[must_use]
    pub const fn from_micros_per_quarter(micros: u32) -> Option<Self> {
        match micros.checked_mul(TEN_NS_UNITS_PER_MICRO) {
            Some(units) if units != 0 => Some(Self(units)),
            _ => None,
        }
    }

    /// Creates a tempo from beats per minute, rounded to the nearest 10 ns.
    ///
    /// Returns `None` for a tempo under 1.39698 BPM or over 6e9 BPM. Nothing is clamped.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::flex::SetTempo;
    /// use tutti_units::Bpm;
    ///
    /// let bpm = Bpm::new(120.0).unwrap();
    /// assert_eq!(SetTempo::from_bpm(bpm).map(SetTempo::get), Some(50_000_000));
    /// assert_eq!(SetTempo::from_bpm(bpm).and_then(SetTempo::bpm), Some(bpm));
    /// assert_eq!(SetTempo::from_bpm(Bpm::new(1.0).unwrap()), None);
    /// ```
    #[must_use]
    pub fn from_bpm(bpm: Bpm) -> Option<Self> {
        let units = libm::round(bpm.to_beat_period().get() * TEN_NS_UNITS_PER_SECOND);
        // A field of `1..=u32::MAX`: the range `bpm` reads back as a tempo.
        (1.0..=f64::from(u32::MAX))
            .contains(&units)
            .then_some(Self(units as u32))
    }

    /// Returns the tempo in beats per minute, or `None` for 0.
    ///
    /// # Examples
    ///
    /// See the example on [`SetTempo`].
    #[must_use]
    pub fn bpm(self) -> Option<Bpm> {
        (self.0 != 0)
            .then(|| {
                Bpm::from_beat_period(Seconds::new(f64::from(self.0) / TEN_NS_UNITS_PER_SECOND))
            })
            .flatten()
    }
}
