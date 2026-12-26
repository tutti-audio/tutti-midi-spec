//! [`MidiChannel`]: which of a group's 16 channels a message is for.
//!
//! Channels are 0 to 15 on the wire, and hardware usually shows them as 1 to 16. It is a different
//! type from `Group` (in `tutti-ump`), so the two cannot be swapped by mistake.

use tutti_units::Unit;

/// One of the 16 channels a message can be sent on.
///
/// The wire number is 0 to 15 (the Voice Channel `nnnn` of Table II, coded as N-1). Users see 1 to
/// 16: [`from_one_based`](Self::from_one_based) takes that, and `Display` writes it.
///
/// [`new`](Self::new) refuses a larger number, and [`masked`](Self::masked) keeps the low bits.
/// With `serde` it is the bare number, checked again when read.
///
/// # Examples
///
/// Channel 10, where General MIDI plays drums:
///
/// ```
/// use tutti_midi1::MidiChannel;
///
/// let drums = MidiChannel::from_one_based(10).unwrap();
/// assert_eq!(drums.get(), 9);
/// assert_eq!(drums.to_string(), "10");
/// assert_eq!(MidiChannel::new(16), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 4))]
pub struct MidiChannel(u8);

impl tutti_midi_set::Slot for MidiChannel {
    type Bits = u16;

    const SLOTS: u16 = u16::MAX;

    fn position(self) -> u8 {
        self.get()
    }

    fn from_position(slot: u8) -> Option<Self> {
        MidiChannel::new(slot)
    }
}

impl MidiChannel {
    /// Returns the wire number, 0 to 15, as an index into an array of 16.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::MidiChannel;
    ///
    /// let mut volume = [100u8; 16];
    /// volume[MidiChannel::MAX.index()] = 0;
    /// assert_eq!(volume[15], 0);
    /// ```
    #[inline]
    #[must_use]
    pub const fn index(self) -> usize {
        self.0 as usize
    }

    /// Returns an iterator over all 16 channels, lowest first.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::MidiChannel;
    ///
    /// assert_eq!(MidiChannel::all().count(), 16);
    /// assert!(MidiChannel::all().map(MidiChannel::index).eq(0..16));
    /// ```
    #[inline]
    pub fn all() -> impl ExactSizeIterator<Item = MidiChannel> + DoubleEndedIterator + Clone {
        (Self::MIN.0..=Self::MAX.0).map(MidiChannel)
    }

    /// Returns the channel a user calls `number` (1 to 16), or `None` for any other number.
    ///
    /// [`new`](Self::new) takes the wire number, 0 to 15.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::MidiChannel;
    ///
    /// assert_eq!(MidiChannel::from_one_based(10), MidiChannel::new(9));
    /// assert_eq!(MidiChannel::from_one_based(0), None);
    /// assert_eq!(MidiChannel::from_one_based(17), None);
    /// ```
    #[inline]
    #[must_use]
    pub const fn from_one_based(number: u8) -> Option<MidiChannel> {
        match number.checked_sub(1) {
            Some(raw) => Self::new(raw),
            None => None,
        }
    }

    /// Returns the number users see, 1 to 16.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::MidiChannel;
    ///
    /// assert_eq!(MidiChannel::MIN.one_based(), 1);
    /// assert_eq!(MidiChannel::MAX.one_based(), 16);
    /// ```
    #[inline]
    #[must_use]
    pub const fn one_based(self) -> u8 {
        self.0 + 1
    }
}

/// Writes the number users see: `MidiChannel::new(9).unwrap()` is `10`.
///
/// `Debug` keeps the wire number.
impl core::fmt::Display for MidiChannel {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        core::fmt::Display::fmt(&self.one_based(), f)
    }
}

// Deliberately no infallible `From<u8> for MidiChannel`: the conversion would mask or
// fail, and a lossy conversion does not belong in a trait that promises not to
// lose data.

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_display_number_is_one_based() {
        assert_eq!(MidiChannel::MIN.to_string(), "1");
        assert_eq!(MidiChannel::MAX.to_string(), "16");
    }

    #[test]
    fn numbered_is_one_based_and_refuses_outside() {
        for n in 0..=255u8 {
            match MidiChannel::from_one_based(n) {
                Some(v) => {
                    assert!((1..=16).contains(&n));
                    assert_eq!(v.get(), n - 1);
                    assert_eq!(v.to_string(), n.to_string());
                }
                None => assert!(n == 0 || n > 16),
            }
        }
    }

    #[test]
    fn display_is_numbered_and_debug_is_the_wire() {
        assert_eq!(MidiChannel::new(9).unwrap().to_string(), "10");
        assert_eq!(
            format!("{:?}", MidiChannel::new(9).unwrap()),
            "MidiChannel(9)"
        );
    }

    #[test]
    fn all_is_every_value_in_order_and_index_is_its_position() {
        let all: Vec<_> = MidiChannel::all().collect();
        assert_eq!(all.len(), usize::from(MidiChannel::MAX.get()) + 1);
        for (i, v) in all.iter().enumerate() {
            assert_eq!(v.index(), i);
            assert_eq!(usize::from(v.get()), i);
        }
    }
}
