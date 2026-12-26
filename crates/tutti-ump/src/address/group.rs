//! [`Group`]: one of the 16 Groups of a UMP Endpoint.
//!
//! A Group number and a [`MidiChannel`](crate::midi1::MidiChannel) number are different types,
//! so that swapping them does not compile:
//!
//! ```compile_fail
//! # use tutti_ump::Group;
//! # use tutti_ump::midi1::MidiChannel;
//! fn takes(_group: Group, _channel: MidiChannel) {}
//! takes(MidiChannel::new(3).unwrap(), Group::new(1).unwrap());
//! ```

use tutti_units::Unit;

/// One of the 16 virtual cables that a MIDI 2.0 connection carries.
///
/// Each Group has its own 16 channels. Every packet names its Group, except Utility and UMP
/// Stream packets (M2-104 section 2.1.2).
///
/// The number is 0 to 15, and [`new`](Self::new) returns `None` for a larger one. There is no
/// `Default`, so you always say which Group you mean. With the `serde` feature it is saved as
/// that number, and reading a larger one fails.
///
/// # Examples
///
/// ```
/// use tutti_ump::Group;
///
/// let group = Group::new(9).unwrap();
/// assert_eq!(group.get(), 9);
/// // People count Groups from 1.
/// assert_eq!(group.to_string(), "10");
/// assert_eq!(Group::new(16), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 4))]
pub struct Group(u8);

impl tutti_midi_set::Slot for Group {
    type Bits = u16;

    const SLOTS: u16 = u16::MAX;

    fn position(self) -> u8 {
        self.get()
    }

    fn from_position(slot: u8) -> Option<Self> {
        Group::new(slot)
    }
}

impl Group {
    /// Returns the number, 0 to 15, as a `usize` for indexing a table with one slot per Group.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Group;
    ///
    /// let mut notes_per_group = [0; 16];
    /// notes_per_group[Group::new(3).unwrap().index()] += 1;
    /// assert_eq!(notes_per_group[3], 1);
    /// ```
    #[inline]
    #[must_use]
    pub const fn index(self) -> usize {
        self.0 as usize
    }

    /// Returns all 16 Groups in order.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Group;
    ///
    /// assert_eq!(Group::all().count(), 16);
    /// assert!(Group::all().map(Group::index).eq(0..16));
    /// ```
    #[inline]
    pub fn all() -> impl ExactSizeIterator<Item = Group> + DoubleEndedIterator + Clone {
        (Self::MIN.0..=Self::MAX.0).map(Group)
    }

    /// Creates a Group from the number a person sees, 1 to 16.
    ///
    /// Returns `None` outside that range. [`Group::new`] takes the number as it is sent, 0 to 15.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Group;
    ///
    /// assert_eq!(Group::from_one_based(10), Some(Group::new(9).unwrap()));
    /// assert_eq!(Group::from_one_based(0), None);
    /// assert_eq!(Group::from_one_based(17), None);
    /// ```
    #[inline]
    #[must_use]
    pub const fn from_one_based(number: u8) -> Option<Group> {
        match number.checked_sub(1) {
            Some(raw) => Self::new(raw),
            None => None,
        }
    }
}

/// Writes the number counted from 1: `Group::new(9)` is `10`. `Debug` keeps the number as sent.
impl core::fmt::Display for Group {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        core::fmt::Display::fmt(&(u16::from(self.0) + 1), f)
    }
}

// Deliberately no infallible `From<u8> for Group`, and no conversion to or from
// `MidiChannel` in either direction. The `u8` case is `MidiChannel`'s
// reasoning: the conversion would mask or fail, and a lossy conversion does not
// belong in a trait that promises not to lose data. The `MidiChannel` case is stronger: a total, lossless `From` between
// them would compile, and would silently reinstate exactly the transposition
// this type exists to reject.

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_and_a_channel_are_indistinguishable_by_value() {
        use tutti_midi1::MidiChannel;
        // This is the premise that makes the separate type necessary, not a
        // property of it: the two fields have identical width, identical
        // masking, and identical range, so *nothing in the value* can tell a
        // transposed argument from a correct one. Only the type system can.
        // The compile-time half of this is the `compile_fail` doctest in the
        // module docs above, which a `#[test]` cannot express.
        assert_eq!(
            Group::new(7).unwrap().get(),
            MidiChannel::new(7).unwrap().get()
        );
        assert_eq!(Group::new(16), None);
        assert_eq!(MidiChannel::new(16), None);
        assert_eq!(Group::MAX.get(), MidiChannel::MAX.get());
    }

    #[test]
    fn numbered_is_one_based_and_refuses_outside() {
        for n in 0..=255u8 {
            match Group::from_one_based(n) {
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
    fn all_is_every_value_in_order_and_index_is_its_position() {
        let all: Vec<_> = Group::all().collect();
        assert_eq!(all.len(), usize::from(Group::MAX.get()) + 1);
        for (i, v) in all.iter().enumerate() {
            assert_eq!(v.index(), i);
            assert_eq!(usize::from(v.get()), i);
        }
    }
}
