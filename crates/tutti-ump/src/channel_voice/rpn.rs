//! The addresses of a Registered and an Assignable Parameter Number.

use crate::channel_voice::ControlValue;
use tutti_midi1::{U7, U14};

/// The address of a Registered Controller (RPN): a 7-bit bank and a 7-bit
/// index (M2-104 section 7.4.7): what a
/// [`crate::midi2::ChannelVoice::Registered`] carries.
///
/// The addresses of the controllers this crate types are named constants; any other address is
/// [`new`](Self::new).
///
/// ```
/// use tutti_ump::channel_voice::{ControlValue, Rpn};
/// use tutti_midi1::U7;
///
/// let message = tutti_ump::midi2::ChannelVoice::Registered {
///     controller: Rpn::new(U7::new(0).unwrap(), U7::new(7).unwrap()),
///     value: ControlValue::new(24 << 25),
/// };
/// let tutti_ump::midi2::ChannelVoice::Registered { controller, .. } = message else { unreachable!() };
/// assert_eq!(controller, Rpn::PER_NOTE_PITCH_BEND_SENSITIVITY);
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

    /// RPN #00/01, **Channel Fine Tuning** (RP-022 renamed it from Master Fine
    /// Tuning): 14 bits centred at `0x2000`, 100 cents over the half range.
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
    pub const MPE_CONFIGURATION: Self = registered(0, 6);

    /// RPN #00/07, **Sensitivity of Per-Note Pitch Bend** (M2-104 section
    /// 7.4.13.1). Its data is a 7.25 fixed-point semitone range, shared by every
    /// note number on the channel.
    pub const PER_NOTE_PITCH_BEND_SENSITIVITY: Self = registered(0, 7);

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

/// The address of an Assignable Controller (NRPN): a 7-bit bank and a 7-bit
/// index (M2-104 section 7.4.7), what a
/// [`crate::midi2::ChannelVoice::Assignable`] carries. The spec gives
/// the addresses no meaning: a device assigns them.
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

/// The data of a Registered Controller whose value is two 7-bit fields (M2-104
/// section 7.4.7.1, M2-115 section 4.1): the MSB in the top 7 bits of the 32-bit
/// MIDI 2.0 value, the LSB in the 7 below, and the 18 bits under them unused.
/// The pitch bend range is whole semitones and cents, the modulation depth range
/// semitones and 100/128 cents, the channel tuning a 14-bit value or its MSB.
///
/// ```
/// use tutti_ump::channel_voice::RegisteredData;
/// use tutti_midi1::U7;
///
/// let data = RegisteredData::new(U7::new(2).unwrap(), U7::new(50).unwrap());
/// assert_eq!(data.to_word(), 2 << 25 | 50 << 18);
/// assert_eq!(RegisteredData::from_word(data.to_word()), data);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RegisteredData {
    msb: U7,
    lsb: U7,
}

impl RegisteredData {
    /// The data of `msb` and `lsb`.
    #[must_use]
    pub const fn new(msb: U7, lsb: U7) -> Self {
        Self { msb, lsb }
    }

    /// The two fields of a 32-bit value; the 18 bits below them are ignored.
    #[must_use]
    pub const fn from_word(word: u32) -> Self {
        Self {
            msb: U7::masked((word >> 25) as u8),
            lsb: U7::masked((word >> 18) as u8),
        }
    }

    /// The 32-bit value, zero-extended below the fields.
    #[must_use]
    pub const fn to_word(self) -> u32 {
        (self.msb.get() as u32) << 25 | (self.lsb.get() as u32) << 18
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
        U14::from_halves(self.msb, self.lsb)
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

/// The data of a Registered Controller as the 32-bit value of its message
/// (M2-104 section 7.4.7.1): the fields in the top 14 bits, [`to_word`](RegisteredData::to_word).
///
/// A controller whose data is the MSB alone (Coarse Tuning, Tuning Program
/// Change, Tuning Bank Select, the MPE member count) is `RegisteredData::new(msb,
/// U7::MIN)`: the spec has the MSB "in the most significant 7 bits" and the
/// bits below "undefined and shall be ignored", which a sender writes as zeros.
///
/// ```
/// use tutti_ump::channel_voice::{ControlValue, RegisteredData};
/// use tutti_midi1::U7;
///
/// // Coarse Tuning of 64 is the MSB alone: 0x40 << 25.
/// let coarse = RegisteredData::new(U7::new(0x40).unwrap(), U7::MIN);
/// assert_eq!(ControlValue::from(coarse), ControlValue::CENTER);
/// ```
impl From<RegisteredData> for ControlValue {
    #[inline]
    fn from(data: RegisteredData) -> Self {
        Self::new(data.to_word())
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
            (Rpn::MPE_CONFIGURATION, 0, 6),
            (Rpn::PER_NOTE_PITCH_BEND_SENSITIVITY, 0, 7),
        ];
        for (rpn, bank, index) in table {
            assert_eq!((rpn.bank().get(), rpn.index().get()), (bank, index));
        }
    }

    /// Spec: m2-104/d.3.3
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

    /// The two fields are the top 14 bits, and the 18 bits under them are ignored.
    /// Spec: m2-104/7.4.7.1#1
    #[test]
    fn registered_data_reads_the_top_fourteen_bits() {
        let data = RegisteredData::from_word(0xFFFF_FFFF);
        assert_eq!((data.msb().get(), data.lsb().get()), (127, 127));
        assert_eq!(data.to_u14(), U14::MAX);
        assert_eq!(
            RegisteredData::from_u14(U14::new(0x2001).unwrap()).to_word(),
            0x2001 << 18
        );
        assert_eq!(RegisteredData::from_word(0x0003_FFFF).to_word(), 0);
    }

    /// The MSB sits in the top 7 bits and the LSB in the 7 below, the rest zero.
    /// Spec: m2-104/7.4.7.1#2
    #[test]
    fn registered_data_is_a_control_value_in_the_top_fourteen_bits() {
        let u7 = |v| U7::new(v).unwrap();
        // Pitch Bend Range of 12 semitones: "HCUs in the most significant 7 bits".
        assert_eq!(
            ControlValue::from(RegisteredData::new(u7(12), U7::MIN)).get(),
            0x1800_0000
        );
        // Then cents in the next 7 bits.
        assert_eq!(
            ControlValue::from(RegisteredData::new(u7(0), u7(1))).get(),
            0x0004_0000
        );
        assert_eq!(
            ControlValue::from(RegisteredData::new(U7::MAX, U7::MAX)).get(),
            0xFFFC_0000
        );
    }
}
