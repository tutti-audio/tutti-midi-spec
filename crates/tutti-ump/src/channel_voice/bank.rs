//! A Program Change's bank (M2-104 section 7.4.9).

use tutti_midi1::U7;

/// A Program Change's bank (§7.4.9), present when the Bank Valid bit is set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Bank {
    /// Bank MSB.
    pub msb: U7,
    /// Bank LSB.
    pub lsb: U7,
}
