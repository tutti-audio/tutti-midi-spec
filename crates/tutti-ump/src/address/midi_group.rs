//! [`MidiGroup`]: one of the 16 Groups of a UMP Endpoint.
//!
//! A Group is a separate stream of up to 16 channels, like a MIDI 1.0 cable. Every UMP
//! packet carries a Group except Utility (type `0x0`) and UMP Stream (type `0xF`)
//! (M2-104 section 2.1.2). A Group number and a [`MidiChannel`](crate::midi1::MidiChannel)
//! number are different types so that swapping them does not compile:
//!
//! ```compile_fail
//! # use tutti_ump::MidiGroup;
//! # use tutti_ump::midi1::MidiChannel;
//! fn takes(_group: MidiGroup, _channel: MidiChannel) {}
//! takes(MidiChannel::new(3).unwrap(), MidiGroup::new(1).unwrap());
//! ```

use tutti_units::Unit;

/// One of the 16 Groups (virtual cables) in a UMP Endpoint.
///
/// A `MidiGroup` is a number from 0 to 15. [`MidiGroup::MIN`] is the first Group, the
/// only one a single-cable endpoint uses. There is no `Default`: name the Group you
/// mean. [`new`](Self::new) returns `None` for a larger number. Displayed, it is the
/// one-based number a person sees (0 is shown as 1). With the `serde` feature it is
/// serialized as the number 0 to 15, and deserializing a larger number fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 4))]
pub struct MidiGroup(u8);

impl tutti_midi_set::Slot for MidiGroup {
    type Bits = u16;

    const SLOTS: u16 = u16::MAX;

    fn position(self) -> u8 {
        self.get()
    }

    fn from_position(slot: u8) -> Option<Self> {
        MidiGroup::new(slot)
    }
}

impl MidiGroup {
    /// Returns the group number, 0 to 15, as a `usize` for indexing a table with one
    /// slot for each Group.
    #[inline]
    #[must_use]
    pub const fn index(self) -> usize {
        self.0 as usize
    }

    /// All sixteen, in order.
    ///
    /// ```
    /// use tutti_ump::MidiGroup;
    ///
    /// assert_eq!(MidiGroup::all().count(), 16);
    /// assert!(MidiGroup::all().map(MidiGroup::index).eq(0..16));
    /// ```
    #[inline]
    pub fn all() -> impl ExactSizeIterator<Item = MidiGroup> + DoubleEndedIterator + Clone {
        (Self::MIN.0..=Self::MAX.0).map(MidiGroup)
    }

    /// Creates a group from the number a person sees, 1 to 16, or returns `None`
    /// outside that range. [`MidiGroup::new`] takes the number as sent on the wire, 0
    /// to 15. [`Display`](core::fmt::Display) writes the one-based number back.
    ///
    /// ```
    /// use tutti_ump::MidiGroup;
    ///
    /// assert_eq!(MidiGroup::from_one_based(10), Some(MidiGroup::new(9).unwrap()));
    /// assert_eq!(MidiGroup::from_one_based(0), None);
    /// assert_eq!(MidiGroup::from_one_based(17), None);
    /// ```
    #[inline]
    #[must_use]
    pub const fn from_one_based(number: u8) -> Option<MidiGroup> {
        match number.checked_sub(1) {
            Some(raw) => Self::new(raw),
            None => None,
        }
    }
}

/// The 1-based number a person reads ([`from_one_based`](MidiGroup::from_one_based)'s): `MidiGroup::new(9).unwrap()` is
/// `10`. [`Debug`](core::fmt::Debug) keeps the wire number.
impl core::fmt::Display for MidiGroup {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        core::fmt::Display::fmt(&(u16::from(self.0) + 1), f)
    }
}

// Deliberately no infallible `From<u8> for MidiGroup`, and no conversion to or from
// `MidiChannel` in either direction. The `u8` case is `MidiChannel`'s
// reasoning: the conversion would mask or fail, and a lossy conversion inside
// a trait that promises not to lose data is what `ChannelLayout` refused a
// reverse `From` for. The `MidiChannel` case is stronger: a total, lossless `From` between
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
            MidiGroup::new(7).unwrap().get(),
            MidiChannel::new(7).unwrap().get()
        );
        assert_eq!(MidiGroup::new(16), None);
        assert_eq!(MidiChannel::new(16), None);
        assert_eq!(MidiGroup::MAX.get(), MidiChannel::MAX.get());
    }

    #[test]
    fn numbered_is_one_based_and_refuses_outside() {
        for n in 0..=255u8 {
            match MidiGroup::from_one_based(n) {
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
        let all: Vec<_> = MidiGroup::all().collect();
        assert_eq!(all.len(), usize::from(MidiGroup::MAX.get()) + 1);
        for (i, v) in all.iter().enumerate() {
            assert_eq!(v.index(), i);
            assert_eq!(usize::from(v.get()), i);
        }
    }
}
