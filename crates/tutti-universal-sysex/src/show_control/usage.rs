//! The common uses the specification gives to the values of a command: the lighting controls of
//! SET (section 5), and the cue data values of a go level and of a switch box (section 6.8).

use tutti_midi1::{U7, U14};

use super::{Refusal, StatusCode};

/// What one of the standard generic control numbers of lighting stands for (MSC section 5, SET).
///
/// Each number counts from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum LightingFunction {
    /// A submaster, `0` to `127`.
    Submaster(u8),
    /// One of the two masters of a playback: playbacks `0` to `31`, masters `0` and `1`.
    PlaybackMaster {
        /// The playback.
        playback: u8,
        /// Which of its two masters.
        master: u8,
    },
    /// The speed of a playback, `0` to `31`.
    PlaybackSpeed(u8),
    /// The master of a chase sequence, `0` to `31`.
    ChaseMaster(u8),
    /// The speed master of a chase sequence, `0` to `31`.
    ChaseSpeed(u8),
    /// The grand master of all channels.
    GrandMaster,
    /// The speed of all fades.
    FadeSpeed,
    /// The level of a channel, `0` to `511`.
    Channel(u16),
}

/// The first control number of each run of the table.
const PLAYBACK_MASTERS: u16 = 128;
const PLAYBACK_SPEEDS: u16 = 192;
const CHASE_MASTERS: u16 = 224;
const CHASE_SPEEDS: u16 = 256;
const GRAND_MASTER: u16 = 510;
const FADE_SPEED: u16 = 511;
const CHANNELS: u16 = 512;

impl LightingFunction {
    /// Returns what control number `control` stands for, or `None` if the table gives it
    /// nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U14;
    /// use tutti_universal_sysex::show_control::LightingFunction;
    ///
    /// // 130 and 131 are the two masters of the second playback.
    /// let master = LightingFunction::from_control(U14::new(131).unwrap());
    /// assert_eq!(master, Some(LightingFunction::PlaybackMaster { playback: 1, master: 1 }));
    /// ```
    #[must_use]
    pub fn from_control(control: U14) -> Option<Self> {
        let number = control.get();
        // Each run of the table is shorter than 256.
        let past = |first: u16| u8::try_from(number - first).ok();
        Some(match number {
            0..PLAYBACK_MASTERS => Self::Submaster(past(0)?),
            PLAYBACK_MASTERS..PLAYBACK_SPEEDS => Self::PlaybackMaster {
                playback: past(PLAYBACK_MASTERS)? / 2,
                master: past(PLAYBACK_MASTERS)? % 2,
            },
            PLAYBACK_SPEEDS..CHASE_MASTERS => Self::PlaybackSpeed(past(PLAYBACK_SPEEDS)?),
            CHASE_MASTERS..CHASE_SPEEDS => Self::ChaseMaster(past(CHASE_MASTERS)?),
            CHASE_SPEEDS..288 => Self::ChaseSpeed(past(CHASE_SPEEDS)?),
            GRAND_MASTER => Self::GrandMaster,
            FADE_SPEED => Self::FadeSpeed,
            CHANNELS..1024 => Self::Channel(number - CHANNELS),
            _ => return None,
        })
    }

    /// Returns the control number of this function, or `None` if an index is past its run.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::show_control::LightingFunction;
    ///
    /// assert_eq!(LightingFunction::GrandMaster.control().map(|c| c.get()), Some(510));
    /// assert_eq!(LightingFunction::Channel(512).control(), None);
    /// ```
    #[must_use]
    pub fn control(self) -> Option<U14> {
        let within = |index: u16, first: u16, count: u16| (index < count).then(|| first + index);
        let number = match self {
            Self::Submaster(index) => within(index.into(), 0, 128),
            Self::PlaybackMaster { playback, master } => (playback < 32 && master < 2)
                .then(|| PLAYBACK_MASTERS + 2 * u16::from(playback) + u16::from(master)),
            Self::PlaybackSpeed(index) => within(index.into(), PLAYBACK_SPEEDS, 32),
            Self::ChaseMaster(index) => within(index.into(), CHASE_MASTERS, 32),
            Self::ChaseSpeed(index) => within(index.into(), CHASE_SPEEDS, 32),
            Self::GrandMaster => Some(GRAND_MASTER),
            Self::FadeSpeed => Some(FADE_SPEED),
            Self::Channel(index) => within(index, CHANNELS, 512),
        }?;
        U14::new(number)
    }
}

/// The level a lighting cue goes to, carried in `d1` and `d2` (MSC section 6.8.1).
///
/// # Examples
///
/// ```
/// use tutti_midi1::U7;
/// use tutti_universal_sysex::show_control::{GoLevel, StatusCode};
///
/// let half = GoLevel::new(128);
/// assert_eq!(GoLevel::from_data(half.to_data()), Ok(half));
/// // 256 and above are no level.
/// let over = [0, 2, 0, 0].map(|byte| U7::new(byte).unwrap());
/// assert_eq!(GoLevel::from_data(over).map_err(|r| r.status()), Err(StatusCode::INVALID_D1));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GoLevel(u8);

impl GoLevel {
    /// Level 255: the cue goes on.
    pub const ON: Self = Self(255);
    /// Level 0: the cue goes off.
    pub const OFF: Self = Self(0);

    /// Returns the level `level`, `0` (off) to `255` (on).
    #[must_use]
    pub const fn new(level: u8) -> Self {
        Self(level)
    }

    /// The level.
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }

    /// Reads the level of the data values `d1` to `d4`; `d3` and `d4` are not used, and so are
    /// not looked at.
    ///
    /// # Errors
    ///
    /// Returns "invalid d1" if `d1 + 128 * d2` is over 255.
    pub fn from_data(data: [U7; 4]) -> Result<Self, Refusal> {
        let level = U14::from_msb_lsb(data[1], data[0]).get();
        u8::try_from(level)
            .map(Self)
            .map_err(|_| Refusal::INVALID_D1)
    }

    /// Returns the data values `d1` to `d4` that carry the level.
    #[must_use]
    pub fn to_data(self) -> [U7; 4] {
        let level = U14::masked(u16::from(self.0));
        [level.lsb(), level.msb(), U7::MIN, U7::MIN]
    }
}

/// What a switch box does with the switch of a cue: `d3` (MSC section 6.8.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SwitchAction {
    /// `1`: close the switch.
    Close,
    /// `2`: open the switch.
    Open,
    /// `3`: check that the switch is closed.
    TestClosed,
    /// `4`: check that the switch is open.
    TestOpen,
    /// `10`: reset the latch.
    ResetLatch,
    /// `11`: check that the latch is set.
    TestLatch,
    /// `20`: operate the cue light.
    CueLight,
}

impl SwitchAction {
    const fn code(self) -> u8 {
        match self {
            Self::Close => 1,
            Self::Open => 2,
            Self::TestClosed => 3,
            Self::TestOpen => 4,
            Self::ResetLatch => 10,
            Self::TestLatch => 11,
            Self::CueLight => 20,
        }
    }

    /// Returns why the device aborts when the test fails, or `None` if the action tests nothing.
    #[must_use]
    pub const fn failed_test(self) -> Option<Refusal> {
        match self {
            Self::TestClosed | Self::TestOpen | Self::TestLatch => {
                Refusal::new(StatusCode::DEADMAN_INTERLOCK_NOT_ESTABLISHED)
            }
            _ => None,
        }
    }
}

/// The switch a cue of a switch box is about: its number in `d1` and `d2`, and what to do with
/// it in `d3` (MSC section 6.8.2).
///
/// # Examples
///
/// ```
/// use tutti_midi1::U14;
/// use tutti_universal_sysex::show_control::{Switch, SwitchAction};
///
/// let test = Switch { number: U14::new(130).unwrap(), action: SwitchAction::TestClosed };
/// assert_eq!(test.to_data().map(|byte| byte.get()), [2, 1, 3, 0]);
/// assert_eq!(Switch::from_data(test.to_data()), Ok(test));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Switch {
    /// The switch.
    pub number: U14,
    /// What to do with it.
    pub action: SwitchAction,
}

impl Switch {
    /// Reads the switch of the data values `d1` to `d4`; `d4` is not used, and so is not looked
    /// at.
    ///
    /// # Errors
    ///
    /// Returns "invalid d3" if `d3` is no action the specification names.
    pub fn from_data(data: [U7; 4]) -> Result<Self, Refusal> {
        let action = match data[2].get() {
            1 => SwitchAction::Close,
            2 => SwitchAction::Open,
            3 => SwitchAction::TestClosed,
            4 => SwitchAction::TestOpen,
            10 => SwitchAction::ResetLatch,
            11 => SwitchAction::TestLatch,
            20 => SwitchAction::CueLight,
            _ => return Err(Refusal::INVALID_D3),
        };
        Ok(Self {
            number: U14::from_msb_lsb(data[1], data[0]),
            action,
        })
    }

    /// Returns the data values `d1` to `d4` that carry the switch.
    #[must_use]
    pub fn to_data(self) -> [U7; 4] {
        [
            self.number.lsb(),
            self.number.msb(),
            U7::masked(self.action.code()),
            U7::MIN,
        ]
    }
}
