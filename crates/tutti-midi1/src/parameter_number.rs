//! Registered and Non-Registered Parameter Numbers (MIDI 1.0 Detailed Specification, Registered
//! and Non-Registered Parameter Numbers, Table IIIa): the [`Rpn`] and [`Nrpn`] a Data Entry
//! follows, the [`DataEntry`] it carries, and the data of Pitch Bend Sensitivity, Channel
//! Tuning ([`channel_tuning`]) and the Modulation Depth Range ([`modulation_depth_range`]).

pub mod channel_tuning;
mod data_step;
pub mod modulation_depth_range;
mod pitch_bend_sensitivity;

pub use data_step::DataStep;
pub use pitch_bend_sensitivity::{Cents, PitchBendSensitivity};

use crate::{U7, U14};

/// The address of a Registered Parameter Number (RPN): a 7-bit bank (the Parameter Number MSB)
/// and a 7-bit index (the Parameter Number LSB). A device is told which parameter a following
/// Data Entry sets by sending the address in controllers 101 and 100 (MIDI 1.0 Detailed
/// Specification, Registered and Non-Registered Parameter Numbers, Table IIIa; UMP specification
/// M2-104, section 7.4.7, calls it a Registered Controller).
///
/// The addresses of the controllers this crate types are named constants; any other address is
/// [`new`](Self::new).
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
    /// RPN #00/00, **Channel Pitch Bend Sensitivity**. Its data is the classic
    /// MSB semitones, LSB cents form, not the per-note 7.25 fixed point.
    pub const PITCH_BEND_SENSITIVITY: Self = registered(0, 0);

    /// Registered parameter 0/1, Channel Fine Tuning: 14 bits centred at `0x2000`, 100 cents over
    /// the half range.
    pub const CHANNEL_FINE_TUNING: Self = registered(0, 1);

    /// RPN #00/02, **Channel Coarse Tuning** (RP-022): the data MSB is semitones
    /// centred at 64; the LSB is not used.
    pub const CHANNEL_COARSE_TUNING: Self = registered(0, 2);

    /// RPN #00/03, **Tuning Program Select** (MIDI Tuning Standard): the data
    /// MSB is the tuning program, 0 to 127 (the tuning spec numbers them 1 to
    /// 128).
    pub const TUNING_PROGRAM_SELECT: Self = registered(0, 3);

    /// RPN #00/04, **Tuning Bank Select** (MIDI Tuning Standard): the data MSB
    /// is the tuning bank, 0 to 127.
    pub const TUNING_BANK_SELECT: Self = registered(0, 4);

    /// RPN #00/05, **Modulation Depth Range** (CA-026): scales the effective
    /// range of the Modulation Wheel (CC 1). The MSB is semitones and the LSB
    /// 100/128 cent, as GM2 section 3.4.4 words it.
    pub const MODULATION_DEPTH_RANGE: Self = registered(0, 5);

    /// RPN #00/06, the **MPE Configuration Message** (RP-053; M2-104 lists it as
    /// RPN 0x0006, "MPE MCM"). Its data is the member-channel count of the zone
    /// the message's channel names; `0` disables the zone.
    pub const MPE_CONFIGURATION_MESSAGE: Self = registered(0, 6);

    /// RPN #00/07, **Sensitivity of Per-Note Pitch Bend** (M2-104 section
    /// 7.4.13.1). Its data is a 7.25 fixed-point semitone range, shared by every
    /// note number on the channel.
    pub const SENSITIVITY_OF_PER_NOTE_PITCH_BEND: Self = registered(0, 7);

    /// The RPN Null Function, bank and index both `0x7F`: the number that selects no
    /// parameter, which a MIDI 2.0 Protocol translation does not carry (M2-104 Appendix
    /// D.3.3).
    pub const NULL: Self = Self::new(U7::new(0x7F).unwrap(), U7::new(0x7F).unwrap());

    /// The address of `bank` and `index`.
    #[inline]
    #[must_use]
    pub const fn new(bank: U7, index: U7) -> Self {
        Self { bank, index }
    }

    /// Whether this is the Null Function, [`NULL`](Self::NULL).
    #[inline]
    #[must_use]
    pub const fn is_null(self) -> bool {
        self.bank.get() == 0x7F && self.index.get() == 0x7F
    }

    /// The bank (the RPN MSB).
    #[inline]
    #[must_use]
    pub const fn bank(self) -> U7 {
        self.bank
    }

    /// The index (the RPN LSB).
    #[inline]
    #[must_use]
    pub const fn index(self) -> U7 {
        self.index
    }

    /// This address with `bank` as its bank (the RPN MSB) and the index kept.
    #[inline]
    #[must_use]
    pub const fn with_bank(self, bank: U7) -> Self {
        Self::new(bank, self.index)
    }

    /// This address with `index` as its index (the RPN LSB) and the bank kept.
    #[inline]
    #[must_use]
    pub const fn with_index(self, index: U7) -> Self {
        Self::new(self.bank, index)
    }
}

/// The address of a Non-Registered Parameter Number (NRPN): a 7-bit bank (the Parameter Number
/// MSB) and a 7-bit index (the Parameter Number LSB), sent in controllers 99 and 98. The
/// specification gives the addresses no meaning: each device assigns them (MIDI 1.0 Detailed
/// Specification, Registered and Non-Registered Parameter Numbers; M2-104, section 7.4.7, calls it an Assignable
/// Controller).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Nrpn {
    bank: U7,
    index: U7,
}

impl Nrpn {
    /// The NRPN Null Function, bank and index both `0x7F`: the number that selects no
    /// parameter, which a MIDI 2.0 Protocol translation does not carry (M2-104 Appendix
    /// D.3.3).
    pub const NULL: Self = Self::new(U7::new(0x7F).unwrap(), U7::new(0x7F).unwrap());

    /// The address of `bank` and `index`.
    #[inline]
    #[must_use]
    pub const fn new(bank: U7, index: U7) -> Self {
        Self { bank, index }
    }

    /// Whether this is the Null Function, [`NULL`](Self::NULL).
    #[inline]
    #[must_use]
    pub const fn is_null(self) -> bool {
        self.bank.get() == 0x7F && self.index.get() == 0x7F
    }

    /// The bank (the NRPN MSB).
    #[inline]
    #[must_use]
    pub const fn bank(self) -> U7 {
        self.bank
    }

    /// The index (the NRPN LSB).
    #[inline]
    #[must_use]
    pub const fn index(self) -> U7 {
        self.index
    }

    /// This address with `bank` as its bank (the NRPN MSB) and the index kept.
    #[inline]
    #[must_use]
    pub const fn with_bank(self, bank: U7) -> Self {
        Self::new(bank, self.index)
    }

    /// This address with `index` as its index (the NRPN LSB) and the bank kept.
    #[inline]
    #[must_use]
    pub const fn with_index(self, index: U7) -> Self {
        Self::new(self.bank, index)
    }
}

/// The Data Entry value of a parameter number: two 7-bit fields, Data Entry's MSB and LSB
/// (MIDI 1.0 Detailed Specification, Registered and Non-Registered Parameter Numbers, Table III
/// "Data entry MSB"; M2-104 section 7.4.7.1, M2-115 section 4.1).
/// The pitch bend range is whole semitones and cents, the modulation depth range
/// semitones and 100/128 cents, the channel tuning a 14-bit value or its MSB.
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
    /// The data of `msb` and `lsb`.
    #[must_use]
    pub const fn new(msb: U7, lsb: U7) -> Self {
        Self { msb, lsb }
    }

    /// The data of a 14-bit value `MSB << 7 | LSB`.
    #[must_use]
    pub const fn from_u14(value: U14) -> Self {
        Self {
            msb: value.msb(),
            lsb: value.lsb(),
        }
    }

    /// The fields as the 14-bit value `MSB << 7 | LSB`.
    #[must_use]
    pub const fn to_u14(self) -> U14 {
        U14::from_msb_lsb(self.msb, self.lsb)
    }

    /// The most significant field.
    #[must_use]
    pub const fn msb(self) -> U7 {
        self.msb
    }

    /// The least significant field.
    #[must_use]
    pub const fn lsb(self) -> U7 {
        self.lsb
    }
}

impl From<U14> for DataEntry {
    /// The entry of a 14-bit value, as [`from_u14`](DataEntry::from_u14).
    fn from(value: U14) -> Self {
        Self::from_u14(value)
    }
}

impl From<DataEntry> for U14 {
    /// The entry as one 14-bit value, as [`to_u14`](DataEntry::to_u14).
    fn from(entry: DataEntry) -> Self {
        entry.to_u14()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each constant against the number the spec gives it, in one table
    /// (M2-104 sections 7.4.7 and 7.4.13.1: bank, index).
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
