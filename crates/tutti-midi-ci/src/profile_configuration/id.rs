//! The Profile ID (M2-101 §7.3.1, Table 19; M2-102 §2.2).

use tutti_midi1::U7;
use tutti_midi1::sysex::ManufacturerId;

/// The first Profile Id byte of a Standard Defined Profile (§7.3.1).
const STANDARD_BYTE: u8 = 0x7E;

/// A Standard Defined Profile's Id (M2-102 §2.2, Table 5): the Profile Number
/// Bank, Profile Number, Profile Version and Profile Level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StandardDefined {
    bank: U7,
    number: U7,
    version: U7,
    level: U7,
}

impl StandardDefined {
    /// Creates a Standard Defined Profile Id from its four bytes. Every combination is
    /// accepted; what each means is defined by the Profile's own specification. `level` is
    /// the Profile Level defined by that specification (M2-102 §3.2).
    #[must_use]
    pub const fn new(bank: U7, number: U7, version: U7, level: U7) -> Self {
        Self {
            bank,
            number,
            version,
            level,
        }
    }

    /// The Profile Number Bank (byte 2).
    #[must_use]
    pub const fn bank(self) -> U7 {
        self.bank
    }

    /// The Profile Number (byte 3).
    #[must_use]
    pub const fn number(self) -> U7 {
        self.number
    }

    /// The Profile Version (byte 4).
    #[must_use]
    pub const fn version(self) -> U7 {
        self.version
    }

    /// The Profile Level (byte 5).
    #[must_use]
    pub const fn level(self) -> U7 {
        self.level
    }

    /// The Level a Set Profile On names to ask for the highest one the receiver
    /// offers: `0x7F`, "Highest Possible" (M2-102 §3.2, Table 13).
    pub const HIGHEST_POSSIBLE_LEVEL: U7 = U7::new(0x7F).unwrap();

    /// Returns this Profile with its Level set to [`HIGHEST_POSSIBLE_LEVEL`](Self::HIGHEST_POSSIBLE_LEVEL), so
    /// that a Set Profile On naming it asks for the highest Level the receiver supports.
    #[must_use]
    pub const fn with_highest_possible_level(self) -> Self {
        Self::new(
            self.bank,
            self.number,
            self.version,
            Self::HIGHEST_POSSIBLE_LEVEL,
        )
    }

    /// Returns `true` if this names "Highest Possible" (Level `0x7F`) and not one Level.
    #[must_use]
    pub const fn is_highest_possible_level(self) -> bool {
        self.level.get() == Self::HIGHEST_POSSIBLE_LEVEL.get()
    }
}

/// A manufacturer's own Profile (M2-101 §7.3.1, Table 19): its System Exclusive
/// id in bytes 1 to 3 and `Manufacturer Specific Info` in bytes 4 and 5.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ManufacturerSpecific {
    manufacturer: ManufacturerId,
    info: [U7; 2],
}

impl ManufacturerSpecific {
    /// A manufacturer's Profile, or `None` for the id `7E`: a first byte of `0x7E`
    /// is a Standard Defined Profile, so a manufacturer with that id could not be
    /// read back.
    #[must_use]
    pub fn new(manufacturer: ManufacturerId, info: [U7; 2]) -> Option<Self> {
        (manufacturer != ManufacturerId::UNIVERSAL_NON_REAL_TIME)
            .then_some(Self { manufacturer, info })
    }

    /// The manufacturer's System Exclusive id.
    #[must_use]
    pub const fn manufacturer(self) -> ManufacturerId {
        self.manufacturer
    }

    /// The two bytes of `Manufacturer Specific Info`: up to 16384 different
    /// Manufacturer Profile numbers.
    #[must_use]
    pub const fn info(self) -> [U7; 2] {
        self.info
    }
}

/// A Profile Id, five bytes (M2-101 §7.3.1): a Standard Defined Profile (first
/// byte `0x7E`) or a manufacturer's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Id {
    /// Adopted by AMEI and MA.
    Standard(StandardDefined),
    /// A manufacturer's own.
    Manufacturer(ManufacturerSpecific),
}

impl Id {
    /// Returns `true` if a Set Profile On naming `self` is satisfied by enabling `other`: `other` is
    /// `self`, or `self` asks for the highest Level (Level `0x7F`, M2-102 Table
    /// 13) and `other` is a Level of the same Standard Defined Profile (bank,
    /// number and version).
    #[must_use]
    pub fn is_met_by(self, other: Self) -> bool {
        match (self, other) {
            (Self::Standard(requested), Self::Standard(level))
                if requested.is_highest_possible_level() =>
            {
                requested.bank == level.bank
                    && requested.number == level.number
                    && requested.version == level.version
            }
            _ => self == other,
        }
    }

    /// The five wire bytes.
    #[must_use]
    pub fn to_bytes(self) -> [u8; 5] {
        match self {
            Self::Standard(p) => [
                STANDARD_BYTE,
                p.bank.get(),
                p.number.get(),
                p.version.get(),
                p.level.get(),
            ],
            Self::Manufacturer(p) => {
                let [a, b, c] = p.manufacturer.to_bytes().map(U7::get);
                [a, b, c, p.info[0].get(), p.info[1].get()]
            }
        }
    }

    /// The Profile Id of five wire bytes, or `None` for a byte with its top bit
    /// set, or a manufacturer id that is not one (a one-byte id is followed by
    /// two zeroes, §7.3.1).
    #[must_use]
    pub fn from_bytes(bytes: [u8; 5]) -> Option<Self> {
        let [a, b, c, d, e] = bytes.map(U7::new);
        let (a, b, c, d, e) = (a?, b?, c?, d?, e?);
        if a.get() == STANDARD_BYTE {
            return Some(Self::Standard(StandardDefined::new(b, c, d, e)));
        }
        let manufacturer = ManufacturerId::try_from([a, b, c]).ok()?;
        Some(Self::Manufacturer(ManufacturerSpecific::new(
            manufacturer,
            [d, e],
        )?))
    }
}

impl From<StandardDefined> for Id {
    fn from(profile: StandardDefined) -> Self {
        Self::Standard(profile)
    }
}

impl From<ManufacturerSpecific> for Id {
    fn from(profile: ManufacturerSpecific) -> Self {
        Self::Manufacturer(profile)
    }
}
