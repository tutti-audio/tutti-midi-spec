//! The name of a Profile, its five-byte Profile ID (M2-101 §7.3.1, Table 19; M2-102 §2.2).

use tutti_midi1::U7;
use tutti_midi1::sysex::ManufacturerId;

/// The first Profile Id byte of a Standard Defined Profile (§7.3.1).
const STANDARD_BYTE: u8 = 0x7E;

/// The Id of a Profile defined by the MIDI organizations: bank, number, version and level
/// (M2-102 §2.2, Table 5).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::profile_configuration::id::StandardDefined;
/// use tutti_midi1::U7;
///
/// let byte = |n| U7::new(n).unwrap();
/// let id = StandardDefined::new(byte(0x31), byte(0), byte(1), byte(2));
/// assert_eq!((id.bank(), id.number()), (byte(0x31), byte(0)));
/// assert_eq!((id.version(), id.level()), (byte(1), byte(2)));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StandardDefined {
    bank: U7,
    number: U7,
    version: U7,
    level: U7,
}

impl StandardDefined {
    /// Creates the Id from its four bytes. Any values are accepted: each Profile's specification
    /// says what they mean, and `level` is its Profile Level (M2-102 §3.2).
    ///
    /// See the [`StandardDefined`] example.
    #[must_use]
    pub const fn new(bank: U7, number: U7, version: U7, level: U7) -> Self {
        Self {
            bank,
            number,
            version,
            level,
        }
    }

    /// Returns the Profile Number Bank (byte 2).
    ///
    /// See the [`StandardDefined`] example.
    #[must_use]
    pub const fn bank(self) -> U7 {
        self.bank
    }

    /// Returns the Profile Number (byte 3).
    ///
    /// See the [`StandardDefined`] example.
    #[must_use]
    pub const fn number(self) -> U7 {
        self.number
    }

    /// Returns the Profile Version (byte 4).
    ///
    /// See the [`StandardDefined`] example.
    #[must_use]
    pub const fn version(self) -> U7 {
        self.version
    }

    /// Returns the Profile Level (byte 5).
    ///
    /// See the [`StandardDefined`] example.
    #[must_use]
    pub const fn level(self) -> U7 {
        self.level
    }

    /// The Level that asks for the best the receiver has: `0x7F`, "Highest Possible" (M2-102 §3.2,
    /// Table 13).
    pub const HIGHEST_POSSIBLE_LEVEL: U7 = U7::new(0x7F).unwrap();

    /// Returns this Profile asking for the highest Level the receiver has.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci::profile_configuration::id::StandardDefined;
    /// use tutti_midi1::U7;
    ///
    /// let one = U7::new(1).unwrap();
    /// let level_one = StandardDefined::new(U7::MIN, U7::MIN, one, one);
    /// assert!(!level_one.is_highest_possible_level());
    /// assert!(level_one.with_highest_possible_level().is_highest_possible_level());
    /// ```
    #[must_use]
    pub const fn with_highest_possible_level(self) -> Self {
        Self::new(
            self.bank,
            self.number,
            self.version,
            Self::HIGHEST_POSSIBLE_LEVEL,
        )
    }

    /// Returns `true` if this asks for the highest Level, not one Level.
    ///
    /// See the example on [`with_highest_possible_level`](Self::with_highest_possible_level).
    #[must_use]
    pub const fn is_highest_possible_level(self) -> bool {
        self.level.get() == Self::HIGHEST_POSSIBLE_LEVEL.get()
    }
}

/// A manufacturer's own Profile: its System Exclusive id and two bytes of its own (M2-101 §7.3.1,
/// Table 19).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::profile_configuration::id::ManufacturerSpecific;
/// use tutti_midi1::U7;
/// use tutti_midi1::sysex::ManufacturerId;
///
/// // 0x7D is the id set aside for experiments.
/// let maker = ManufacturerId::try_from([U7::new(0x7D).unwrap(), U7::MIN, U7::MIN]).unwrap();
/// let info = [U7::new(1).unwrap(), U7::new(2).unwrap()];
/// let id = ManufacturerSpecific::new(maker, info).unwrap();
/// assert_eq!((id.manufacturer(), id.info()), (maker, info));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ManufacturerSpecific {
    manufacturer: ManufacturerId,
    info: [U7; 2],
}

impl ManufacturerSpecific {
    /// Creates a manufacturer's Profile Id, or returns `None` for the manufacturer id `7E`.
    ///
    /// A first byte of `0x7E` means a Standard Defined Profile, so it could not be read back.
    ///
    /// See the [`ManufacturerSpecific`] example.
    #[must_use]
    pub fn new(manufacturer: ManufacturerId, info: [U7; 2]) -> Option<Self> {
        (manufacturer != ManufacturerId::UNIVERSAL_NON_REAL_TIME)
            .then_some(Self { manufacturer, info })
    }

    /// Returns the manufacturer's System Exclusive id.
    ///
    /// See the [`ManufacturerSpecific`] example.
    #[must_use]
    pub const fn manufacturer(self) -> ManufacturerId {
        self.manufacturer
    }

    /// Returns the two bytes the manufacturer chose.
    ///
    /// See the [`ManufacturerSpecific`] example.
    #[must_use]
    pub const fn info(self) -> [U7; 2] {
        self.info
    }
}

/// The name of a Profile: five bytes, either a standard one or a manufacturer's (M2-101 §7.3.1).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::profile_configuration::id::Id;
///
/// let bytes = [0x7E, 0x31, 0x00, 0x01, 0x01];
/// let id = Id::from_bytes(bytes).unwrap();
/// // A first byte of 0x7E is a standard Profile.
/// assert!(matches!(id, Id::Standard(_)));
/// assert_eq!(id.to_bytes(), bytes);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Id {
    /// Adopted by AMEI and MA, the MIDI organizations.
    Standard(StandardDefined),
    /// A manufacturer's own.
    Manufacturer(ManufacturerSpecific),
}

impl Id {
    /// Returns `true` if turning on `other` satisfies a request for `self`.
    ///
    /// It does if they are equal, or if `self` asks for the highest Level (M2-102 Table 13) and
    /// `other` is some Level of the same standard Profile.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci::profile_configuration::id::Id;
    ///
    /// let level_1 = Id::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap();
    /// let highest = Id::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x7F]).unwrap();
    /// assert!(highest.is_met_by(level_1));
    /// assert!(!level_1.is_met_by(highest));
    /// ```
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

    /// Returns the five bytes as they are sent.
    ///
    /// See the [`Id`] example.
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

    /// Returns the Id of five bytes, or `None` for a byte of 128 or more, or a bad manufacturer id
    /// (a one-byte id is followed by two zeroes, §7.3.1).
    ///
    /// See the [`Id`] example.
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
