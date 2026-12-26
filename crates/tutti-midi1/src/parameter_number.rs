//! Parameters addressed by number, such as how far the pitch wheel bends.
//!
//! A device is told which parameter comes next, then sends its value with *Data Entry*. MIDI calls
//! these Registered Parameter Numbers ([`Rpn`], with meanings fixed by the specification) and
//! Non-Registered ones ([`Nrpn`], with meanings each maker picks). (MIDI 1.0 Detailed
//! Specification, Table IIIa.)
//!
//! This module also reads the data of Pitch Bend Sensitivity, [`channel_tuning`],
//! [`modulation_depth_range`] and [`three_dimensional_sound`] (RP-049).

pub mod channel_tuning;
mod data_step;
pub mod modulation_depth_range;
mod pitch_bend_sensitivity;
pub mod three_dimensional_sound;
mod write;

pub use data_step::DataStep;
pub use pitch_bend_sensitivity::{Cents, PitchBendSensitivity};
pub use write::registered_messages;

use crate::{U7, U14};

/// The address of a Registered Parameter Number: a 7-bit bank and a 7-bit index.
///
/// The device picks the parameter from controllers 101 (bank) and 100 (index), then takes a Data
/// Entry value (MIDI 1.0 Table IIIa). M2-104 section 7.4.7 calls it a Registered Controller.
///
/// The parameters this crate knows have named constants. Any other is made with [`new`](Self::new).
///
/// # Examples
///
/// ```
/// use tutti_midi1::parameter_number::Rpn;
/// use tutti_midi1::U7;
///
/// let rpn = Rpn::new(U7::new(0).unwrap(), U7::new(7).unwrap());
/// assert_eq!(rpn, Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Rpn {
    bank: U7,
    index: U7,
}

/// The address of the literal `bank` and `index`, which a constant checks at compile time.
const fn registered(bank: u8, index: u8) -> Rpn {
    Rpn::new(U7::new(bank).unwrap(), U7::new(index).unwrap())
}

impl Rpn {
    /// RPN 0/0, how far the pitch wheel bends.
    ///
    /// Its data is semitones in the high byte and cents in the low byte, not the per-note 7.25
    /// fixed point.
    pub const PITCH_BEND_SENSITIVITY: Self = registered(0, 0);

    /// RPN 0/1, fine tuning: 14 bits centred at `0x2000`, 100 cents either way.
    pub const CHANNEL_FINE_TUNING: Self = registered(0, 1);

    /// RPN 0/2, tuning in whole semitones (RP-022): the high byte, centred at 64. The low byte is
    /// unused.
    pub const CHANNEL_COARSE_TUNING: Self = registered(0, 2);

    /// RPN 0/3, which tuning program to use (MIDI Tuning Standard): the high byte, 0 to 127
    /// (numbered 1 to 128 there).
    pub const TUNING_PROGRAM_SELECT: Self = registered(0, 3);

    /// RPN 0/4, which tuning bank to use (MIDI Tuning Standard): the high byte, 0 to 127.
    pub const TUNING_BANK_SELECT: Self = registered(0, 4);

    /// RPN 0/5, how far the modulation wheel (controller 1) reaches (CA-026).
    ///
    /// The high byte is semitones and the low byte 100/128 cent steps (GM2 section 3.4.4).
    pub const MODULATION_DEPTH_RANGE: Self = registered(0, 5);

    /// RPN 0/6, the MPE Configuration Message (RP-053; M2-104 lists it as RPN 0x0006, "MPE MCM").
    ///
    /// Its data is the number of member channels of the zone the message's channel names; 0 turns
    /// the zone off.
    pub const MPE_CONFIGURATION_MESSAGE: Self = registered(0, 6);

    /// RPN 0/7, how far Per-Note Pitch Bend reaches (M2-104 section 7.4.13.1).
    ///
    /// Its data is a 7.25 fixed-point semitone range, shared by every note on the channel.
    pub const SENSITIVITY_OF_PER_NOTE_PITCH_BEND: Self = registered(0, 7);

    /// The RPN Null Function, 127/127: it selects no parameter.
    ///
    /// A MIDI 2.0 Protocol translation does not carry it (M2-104 Appendix D.3.3).
    pub const NULL: Self = Self::new(U7::new(0x7F).unwrap(), U7::new(0x7F).unwrap());

    /// Creates the address of `bank` and `index`.
    ///
    /// See [`Rpn`] for an example.
    #[inline]
    #[must_use]
    pub const fn new(bank: U7, index: U7) -> Self {
        Self { bank, index }
    }

    /// Returns `true` for the Null Function, [`NULL`](Self::NULL).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::{U7, parameter_number::Rpn};
    ///
    /// assert!(Rpn::NULL.is_null());
    /// assert!(!Rpn::PITCH_BEND_SENSITIVITY.is_null());
    /// let tuned = Rpn::PITCH_BEND_SENSITIVITY.with_index(U7::new(1).unwrap());
    /// assert_eq!(tuned, Rpn::CHANNEL_FINE_TUNING);
    /// assert_eq!(tuned.index().get(), 1);
    /// assert_eq!(tuned.with_bank(U7::new(3).unwrap()).bank().get(), 3);
    /// ```
    #[inline]
    #[must_use]
    pub const fn is_null(self) -> bool {
        self.bank.get() == 0x7F && self.index.get() == 0x7F
    }

    /// Returns the bank (the RPN high byte).
    ///
    /// See [`Rpn::is_null`](Self::is_null) for an example.
    #[inline]
    #[must_use]
    pub const fn bank(self) -> U7 {
        self.bank
    }

    /// Returns the index (the RPN low byte).
    ///
    /// See [`Rpn::is_null`](Self::is_null) for an example.
    #[inline]
    #[must_use]
    pub const fn index(self) -> U7 {
        self.index
    }

    /// Returns this address with a different bank.
    ///
    /// See [`is_null`](Self::is_null) for an example.
    #[inline]
    #[must_use]
    pub const fn with_bank(self, bank: U7) -> Self {
        Self::new(bank, self.index)
    }

    /// Returns this address with a different index.
    ///
    /// See [`is_null`](Self::is_null) for an example.
    #[inline]
    #[must_use]
    pub const fn with_index(self, index: U7) -> Self {
        Self::new(self.bank, index)
    }
}

/// The address of a Non-Registered Parameter Number: a 7-bit bank and a 7-bit index.
///
/// It is sent in controllers 99 (bank) and 98 (index), and each device decides what it means (MIDI
/// 1.0 Table IIIa; M2-104 section 7.4.7 calls it an Assignable Controller).
///
/// # Examples
///
/// ```
/// use tutti_midi1::{U7, parameter_number::Nrpn};
///
/// let [bank, index] = U7::array([1, 8]).unwrap();
/// let nrpn = Nrpn::new(bank, index);
/// assert_eq!((nrpn.bank(), nrpn.index()), (bank, index));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Nrpn {
    bank: U7,
    index: U7,
}

impl Nrpn {
    /// The NRPN Null Function, 127/127: it selects no parameter.
    ///
    /// A MIDI 2.0 Protocol translation does not carry it (M2-104 Appendix D.3.3).
    pub const NULL: Self = Self::new(U7::new(0x7F).unwrap(), U7::new(0x7F).unwrap());

    /// Creates the address of `bank` and `index`.
    ///
    /// See [`Nrpn`] for an example.
    #[inline]
    #[must_use]
    pub const fn new(bank: U7, index: U7) -> Self {
        Self { bank, index }
    }

    /// Returns `true` for the Null Function, [`NULL`](Self::NULL).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::{U7, parameter_number::Nrpn};
    ///
    /// assert!(Nrpn::NULL.is_null());
    /// let other = Nrpn::NULL.with_index(U7::MIN);
    /// assert!(!other.is_null());
    /// assert_eq!(other.with_bank(U7::MIN), Nrpn::new(U7::MIN, U7::MIN));
    /// ```
    #[inline]
    #[must_use]
    pub const fn is_null(self) -> bool {
        self.bank.get() == 0x7F && self.index.get() == 0x7F
    }

    /// Returns the bank (the NRPN high byte).
    ///
    /// See [`Nrpn`](Nrpn#examples) for an example.
    #[inline]
    #[must_use]
    pub const fn bank(self) -> U7 {
        self.bank
    }

    /// Returns the index (the NRPN low byte).
    ///
    /// See [`Nrpn`](Nrpn#examples) for an example.
    #[inline]
    #[must_use]
    pub const fn index(self) -> U7 {
        self.index
    }

    /// Returns this address with a different bank.
    ///
    /// See [`is_null`](Self::is_null) for an example.
    #[inline]
    #[must_use]
    pub const fn with_bank(self, bank: U7) -> Self {
        Self::new(bank, self.index)
    }

    /// Returns this address with a different index.
    ///
    /// See [`is_null`](Self::is_null) for an example.
    #[inline]
    #[must_use]
    pub const fn with_index(self, index: U7) -> Self {
        Self::new(self.bank, index)
    }
}

/// The value of a parameter: the two Data Entry bytes, high and low.
///
/// What the two bytes mean depends on the parameter. The pitch bend range is semitones and cents;
/// the modulation depth range is semitones and 100/128 cent steps; channel tuning is one 14-bit
/// value or its high byte (MIDI 1.0 Table III; M2-104 section 7.4.7.1; M2-115 section 4.1).
///
/// # Examples
///
/// ```
/// use tutti_midi1::parameter_number::DataEntry;
/// use tutti_midi1::U7;
///
/// let data = DataEntry::new(U7::new(2).unwrap(), U7::new(50).unwrap());
/// assert_eq!((data.msb().get(), data.lsb().get()), (2, 50));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DataEntry {
    msb: U7,
    lsb: U7,
}

impl DataEntry {
    /// Creates the value from its high byte `msb` and low byte `lsb`.
    ///
    /// # Examples
    ///
    /// See [`DataEntry`](DataEntry#examples) for an example.
    #[must_use]
    pub const fn new(msb: U7, lsb: U7) -> Self {
        Self { msb, lsb }
    }

    /// Creates the value from one 14-bit number, `high << 7 | low`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::{U14, parameter_number::DataEntry};
    ///
    /// let data = DataEntry::from_u14(U14::new(0x2001).unwrap());
    /// assert_eq!((data.msb().get(), data.lsb().get()), (0x40, 1));
    /// assert_eq!(data.to_u14(), U14::new(0x2001).unwrap());
    /// ```
    #[must_use]
    pub const fn from_u14(value: U14) -> Self {
        Self {
            msb: value.msb(),
            lsb: value.lsb(),
        }
    }

    /// Returns the two bytes as one 14-bit number, `high << 7 | low`.
    ///
    /// See [`from_u14`](Self::from_u14) for an example.
    #[must_use]
    pub const fn to_u14(self) -> U14 {
        U14::from_msb_lsb(self.msb, self.lsb)
    }

    /// Returns the high byte.
    ///
    /// See [`DataEntry`](DataEntry#examples) for an example.
    #[must_use]
    pub const fn msb(self) -> U7 {
        self.msb
    }

    /// Returns the low byte.
    ///
    /// See [`DataEntry`](DataEntry#examples) for an example.
    #[must_use]
    pub const fn lsb(self) -> U7 {
        self.lsb
    }
}

impl From<U14> for DataEntry {
    /// The same as [`from_u14`](DataEntry::from_u14).
    fn from(value: U14) -> Self {
        Self::from_u14(value)
    }
}

impl From<DataEntry> for U14 {
    /// The same as [`to_u14`](DataEntry::to_u14).
    fn from(entry: DataEntry) -> Self {
        entry.to_u14()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each constant against the number the spec gives it, in one table
    /// (M2-104 sections 7.4.7 and 7.4.13.1: bank, index).
    /// Spec: m1/p.t3a#1
    #[test]
    fn the_named_addresses_are_the_specs_numbers() {
        let table = [
            (Rpn::PITCH_BEND_SENSITIVITY, 0u8, 0u8),
            (Rpn::CHANNEL_FINE_TUNING, 0, 1),
            (Rpn::CHANNEL_COARSE_TUNING, 0, 2),
            (Rpn::TUNING_PROGRAM_SELECT, 0, 3),
            (Rpn::TUNING_BANK_SELECT, 0, 4),
            (Rpn::MODULATION_DEPTH_RANGE, 0, 5),
            (Rpn::MPE_CONFIGURATION_MESSAGE, 0, 6),
            (Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND, 0, 7),
        ];
        for (rpn, bank, index) in table {
            assert_eq!((rpn.bank().get(), rpn.index().get()), (bank, index));
        }
    }

    #[test]
    fn the_null_function_is_seven_f_seven_f() {
        assert_eq!(
            (Rpn::NULL.bank().get(), Rpn::NULL.index().get()),
            (0x7F, 0x7F)
        );
        assert_eq!(
            (Nrpn::NULL.bank().get(), Nrpn::NULL.index().get()),
            (0x7F, 0x7F)
        );
        assert!(Rpn::NULL.is_null() && Nrpn::NULL.is_null());
        let u7 = |v| U7::new(v).unwrap();
        assert!(!Rpn::new(u7(0x7F), u7(0x7E)).is_null());
        assert!(!Rpn::new(u7(0x7E), u7(0x7F)).is_null());
        assert!(!Nrpn::new(u7(0), u7(0x7F)).is_null());
        assert!(!Rpn::PITCH_BEND_SENSITIVITY.is_null());
    }

    #[test]
    fn new_keeps_both_halves() {
        let rpn = Rpn::new(U7::new(0x12).unwrap(), U7::new(0x34).unwrap());
        assert_eq!((rpn.bank().get(), rpn.index().get()), (0x12, 0x34));
        assert_ne!(
            rpn,
            Rpn::new(U7::new(0x34).unwrap(), U7::new(0x12).unwrap())
        );
    }

    #[test]
    fn data_entry_is_two_data_bytes_and_a_u14() {
        let data = DataEntry::from_u14(U14::new(0x2001).unwrap());
        assert_eq!((data.msb().get(), data.lsb().get()), (0x40, 1));
        assert_eq!(data.to_u14(), U14::new(0x2001).unwrap());
    }
}
