//! Function Blocks: how a device says what its ports do.
//!
//! A connection carries up to 16 separate streams of notes, called *Groups*. A *Function Block* is
//! a named run of neighbouring Groups with a direction, such as "Synth, Groups 1 to 4, sends and
//! receives" (M2-104 sections 6.1 and 7.1.8).
//!
//! To describe your own block, make a [`Block`] and give it to an
//! [`Endpoint`](crate::discovery::Endpoint). [`Info`] is the message that describes a block, as
//! sent or received.

mod ci_version;
mod types;

pub use ci_version::MidiCiVersion;
pub use types::{Count, Direction, GroupsSpanned, Midi1Bandwidth, Number, UserInterfaceHint};

use alloc::string::String;

use crate::stream::FunctionBlockName;
use crate::sysex8;

use crate::Group;
use crate::reserved::MaybeReserved;
use crate::reserved::Reserved;

/// The message that describes one Function Block (Function Block Info, M2-104 section 7.1.8).
///
/// The fields are exactly as sent, so they may hold values the specification reserves. To check
/// them, convert it to a [`Block`] with `try_from`. The name travels in a separate message.
///
/// # Examples
///
/// What a block sends, and reading it back:
///
/// ```
/// use tutti_ump::function_block::{Block, Direction, GroupRange, Info, Number};
/// use tutti_ump::Group;
///
/// let block = Block::new(Direction::Input, GroupRange::single(Group::MIN));
/// let first = Number::new(0).unwrap();
/// let info = Info::from((first, &block));
/// assert_eq!(<(Number, Block)>::try_from(info), Ok((first, block)));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Info {
    /// Whether the block is in use.
    pub active: bool,
    /// Which block.
    pub number: MaybeReserved<Number>,
    /// Whether it receives, sends or both.
    pub direction: MaybeReserved<Direction>,
    /// Whether a user interface should treat it as mainly sending or receiving.
    pub user_interface_hint: UserInterfaceHint,
    /// The speed limit if it is a MIDI 1.0 port, or `None` if it is not one. `0x03` is reserved and
    /// kept as read.
    pub midi1: Option<MaybeReserved<Midi1Bandwidth>>,
    /// The first Group it covers.
    pub first_group: MaybeReserved<Group>,
    /// How many Groups it covers.
    pub groups_spanned: MaybeReserved<GroupsSpanned>,
    /// The version of MIDI-CI (the protocol devices use to negotiate features), or `None` for `0`.
    ///
    /// A value above `0x1F` is reserved and kept as read. A reserved `0` writes as `0`, so it reads
    /// back as `None`.
    pub midi_ci_version: Option<MaybeReserved<MidiCiVersion>>,
    /// How many System Exclusive 8 (large data) streams it takes at once.
    pub max_sysex8_streams: sysex8::MaxStreams,
}

/// A Function Block's description and name together, as a peer or an operating system reports it.
///
/// M2-104 sends the two apart (sections 7.1.8 and 7.1.9). Nothing is checked: the fields may hold
/// reserved values and the name is any text. To check the [`Info`], make a [`Block`] of it.
///
/// # Examples
///
/// ```
/// use tutti_ump::function_block::{Block, Direction, FunctionBlockInfo, GroupRange, Number};
/// use tutti_ump::Group;
///
/// let block = Block::new(Direction::Output, GroupRange::single(Group::MIN));
/// let report = FunctionBlockInfo::from((Number::new(0).unwrap(), &block));
/// // A block with no name reports none.
/// assert_eq!(report.name, None);
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FunctionBlockInfo {
    /// The description.
    pub info: Info,
    /// The name, or `None` if it has none.
    pub name: Option<String>,
}

impl From<(Number, &Block)> for FunctionBlockInfo {
    /// What an Endpoint reports of its block number `id`: an empty name is none.
    fn from((id, block): (Number, &Block)) -> Self {
        Self {
            info: Info::from((id, block)),
            name: Some(block.name().as_str())
                .filter(|name| !name.is_empty())
                .map(String::from),
        }
    }
}

/// The neighbouring Groups a Function Block covers: a first one and how many, 1 to 16.
///
/// Groups are numbered 0 to 15, and a range cannot run past the last (M2-104 sections 6.1.1 and
/// 7.1.8).
///
/// # Examples
///
/// Two Groups starting at the fifteenth fit, but not two starting at the last:
///
/// ```
/// use tutti_ump::Group;
/// use tutti_ump::function_block::{GroupRange, GroupsSpanned};
///
/// let group = |n| Group::new(n).unwrap();
/// let span = |n| GroupsSpanned::new(n).unwrap();
/// assert!(GroupRange::new(group(14), span(2)).is_some());
/// assert!(GroupRange::new(group(15), span(2)).is_none());
///
/// let one = GroupRange::single(group(3));
/// assert_eq!((one.first(), one.span().get()), (group(3), 1));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "GroupRangeRepr"))]
pub struct GroupRange {
    first: Group,
    span: GroupsSpanned,
}

impl GroupRange {
    /// Returns `span` Groups from `first`, or `None` if they would run past Group number 15.
    ///
    /// See the [type's example](Self#examples).
    #[must_use]
    pub const fn new(first: Group, span: GroupsSpanned) -> Option<Self> {
        if first.get() as u16 + span.get() as u16 <= 16 {
            Some(Self { first, span })
        } else {
            None
        }
    }

    /// Returns the range of just `group`.
    ///
    /// See the example on [`GroupRange`].
    #[must_use]
    pub const fn single(group: Group) -> Self {
        Self {
            first: group,
            span: GroupsSpanned::MIN,
        }
    }

    /// Returns the first Group.
    ///
    /// See the example on [`GroupRange`].
    #[must_use]
    pub const fn first(self) -> Group {
        self.first
    }

    /// Returns how many Groups.
    ///
    /// See the example on [`GroupRange`].
    #[must_use]
    pub const fn span(self) -> GroupsSpanned {
        self.span
    }
}

/// The serde form of a [`GroupRange`], read back through [`GroupRange::new`].
#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
struct GroupRangeRepr {
    first: Group,
    span: GroupsSpanned,
}

#[cfg(feature = "serde")]
impl TryFrom<GroupRangeRepr> for GroupRange {
    type Error = Error;

    fn try_from(repr: GroupRangeRepr) -> Result<Self, Error> {
        Self::new(repr.first, repr.span).ok_or(Error::OutOfRange)
    }
}

/// The error for a user interface hint that contradicts the block's direction.
///
/// An Output block cannot say it is mainly a receiver, and an Input block cannot say it is mainly
/// a sender (M2-104 section 7.1.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
#[error("a {direction:?} Function Block cannot have the User Interface Hint {hint:?}")]
pub struct UserInterfaceHintError {
    /// The block's direction.
    pub direction: Direction,
    /// The refused hint.
    pub hint: UserInterfaceHint,
}

/// The error for a description that does not make a valid [`Block`].
///
/// It comes from converting an [`Info`] (M2-104 section 7.1.8) and from deserializing a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The Function Block number is reserved (past 31).
    #[error("the Function Block number is reserved ({0})")]
    ReservedNumber(Reserved),
    /// The direction is reserved (`0b00`).
    #[error("the Direction is reserved ({0})")]
    ReservedDirection(Reserved),
    /// The MIDI 1.0 field is reserved (`0x03`).
    #[error("the MIDI 1.0 field is reserved ({0})")]
    ReservedMidi1(Reserved),
    /// The first Group is not 0 to 15.
    #[error("the First Group is reserved ({0})")]
    ReservedFirstGroup(Reserved),
    /// The number of Groups is not 1 to 16.
    #[error("the Number of Groups Spanned is reserved ({0})")]
    ReservedGroupsSpanned(Reserved),
    /// The MIDI-CI version is reserved.
    #[error("the MIDI-CI Message Version/Format is reserved ({0})")]
    ReservedCiVersion(Reserved),
    /// The Groups run past the last Group (number 15).
    #[error("the Groups the Function Block spans run past Group 16")]
    OutOfRange,
    /// A MIDI 1.0 port covers more than one Group.
    ///
    /// M2-104 section 7.1.8: "Number of Groups Spanned shall be 1".
    #[error("a MIDI 1.0 Port spans one Group, not {0}")]
    PortSpansGroups(u8),
    /// The user interface hint contradicts the direction.
    #[error(transparent)]
    UserInterfaceHint(#[from] UserInterfaceHintError),
}

/// One Function Block of a device: its direction, its Groups and its name.
///
/// Its number is its position in the [`Endpoint`](crate::discovery::Endpoint), so it is not stored
/// here. Make one with [`Block::new`], or with a [`Builder`] to set options (M2-104 sections 6.1
/// and 7.1.8).
///
/// A `Block` never holds what the specification forbids: a MIDI 1.0 port over several Groups, a
/// reserved value, Groups past the last one, or a hint that contradicts the direction.
///
/// # Examples
///
/// A synth on the first four Groups:
///
/// ```
/// use tutti_ump::function_block::{Builder, Direction, GroupRange, GroupsSpanned};
/// use tutti_ump::stream::FunctionBlockName;
/// use tutti_ump::Group;
///
/// let groups = GroupRange::new(Group::MIN, GroupsSpanned::new(4).unwrap()).unwrap();
/// let block = Builder::new(Direction::Bidirectional, groups)
///     .name(FunctionBlockName::new("Synth").unwrap())
///     .build()
///     .unwrap();
///
/// assert_eq!(block.direction(), Direction::Bidirectional);
/// assert_eq!(block.groups(), groups);
/// assert_eq!(block.name().as_str(), "Synth");
/// assert!(block.is_active() && block.receives());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "FunctionBlockRepr"))]
pub struct Block {
    direction: Direction,
    groups: GroupRange,
    midi1: Option<Midi1Bandwidth>,
    active: bool,
    user_interface_hint: UserInterfaceHint,
    midi_ci: Option<MidiCiVersion>,
    max_sysex8_streams: sysex8::MaxStreams,
    name: FunctionBlockName,
}

/// A builder for a [`Block`].
///
/// Start with the direction and Groups, chain the options, then call [`build`](Self::build), which
/// checks that the user interface hint fits the direction (M2-104 section 7.1.8). A builder given
/// to a [`discovery::Builder`](crate::discovery::Builder) is checked when the Endpoint is built.
///
/// # Examples
///
/// An old-style MIDI 1.0 output port with every option set. It can say that it mainly sends:
///
/// ```
/// use tutti_ump::function_block::{
///     Builder, Direction, GroupRange, Midi1Bandwidth, MidiCiVersion, UserInterfaceHint,
/// };
/// use tutti_ump::stream::FunctionBlockName;
/// use tutti_ump::sysex8::MaxStreams;
/// use tutti_ump::Group;
///
/// let output = Builder::midi1_port(Direction::Output, Group::MIN, Midi1Bandwidth::Restricted);
/// let block = output
///     .active(true)
///     .user_interface_hint(UserInterfaceHint::Sender)
///     .midi_ci(MidiCiVersion::new(2).unwrap()) // MIDI-CI 1.2
///     .max_sysex8_streams(MaxStreams::new(2))
///     .name(FunctionBlockName::new("Out").unwrap())
///     .build()
///     .unwrap();
/// assert_eq!(block.midi1(), Some(Midi1Bandwidth::Restricted));
/// assert_eq!(block.max_sysex8_streams(), MaxStreams::new(2));
///
/// // An output cannot say that it mainly receives.
/// let refused = output.user_interface_hint(UserInterfaceHint::Receiver).build().unwrap_err();
/// assert_eq!((refused.direction, refused.hint), (Direction::Output, UserInterfaceHint::Receiver));
///
/// // A new block with no options is active and has no name.
/// let plain = Builder::new(Direction::Input, GroupRange::single(Group::MIN)).build().unwrap();
/// assert_eq!(plain.name().as_str(), "");
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[must_use = "a Builder does nothing until `build`"]
pub struct Builder(Block);

impl Builder {
    /// Creates a builder for a block over `groups` with every option at its default (see
    /// [`Block::new`]).
    ///
    /// See the example on [`Builder`].
    pub const fn new(direction: Direction, groups: GroupRange) -> Self {
        Self(Block::new(direction, groups))
    }

    /// Creates a builder for a MIDI 1.0 port on one `group`, with `bandwidth`.
    ///
    /// M2-104 section 7.1.8: "If this is a MIDI 1.0 Port, then Number of Groups Spanned shall be
    /// 1". Everything else is as in [`new`](Self::new).
    ///
    /// See the example on [`Builder`].
    pub const fn midi1_port(direction: Direction, group: Group, bandwidth: Midi1Bandwidth) -> Self {
        let mut block = Block::new(direction, GroupRange::single(group));
        block.midi1 = Some(bandwidth);
        Self(block)
    }

    /// Sets whether the block is in use (Function Block Active, section 7.1.8). An Endpoint with
    /// static blocks refuses an inactive one.
    ///
    /// See the example on [`Builder`].
    pub const fn active(mut self, active: bool) -> Self {
        self.0.active = active;
        self
    }

    /// Sets the hint, which [`build`](Self::build) checks against the direction.
    ///
    /// See the example on [`Builder`].
    pub const fn user_interface_hint(mut self, hint: UserInterfaceHint) -> Self {
        self.0.user_interface_hint = hint;
        self
    }

    /// Sets the MIDI-CI version the block supports (section 7.1.8). Left unset, it is sent as `0`,
    /// "none or unknown".
    ///
    /// See the example on [`Builder`].
    pub const fn midi_ci(mut self, version: MidiCiVersion) -> Self {
        self.0.midi_ci = Some(version);
        self
    }

    /// Sets how many SysEx 8 streams it takes at once (`0` for none).
    ///
    /// See the example on [`Builder`].
    pub const fn max_sysex8_streams(mut self, streams: sysex8::MaxStreams) -> Self {
        self.0.max_sysex8_streams = streams;
        self
    }

    /// Sets the block's name. An empty one is still sent when asked for (section 7.1.9).
    ///
    /// See the example on [`Builder`].
    pub const fn name(mut self, name: FunctionBlockName) -> Self {
        self.0.name = name;
        self
    }

    /// Returns the block.
    ///
    /// # Errors
    ///
    /// Returns [`UserInterfaceHintError`] if the hint contradicts the direction. M2-104 section
    /// 7.1.8: an "Output" block "shall not set the User Interface Hint field to declare that
    /// 'Function Block is primarily a Receiver'", and an Input block likewise for Sender. The
    /// specification calls these "nonsensical settings that conflict with the Direction field".
    ///
    /// See the [type's example](Self#examples).
    pub const fn build(self) -> Result<Block, UserInterfaceHintError> {
        match (self.0.direction, self.0.user_interface_hint) {
            (Direction::Output, UserInterfaceHint::Receiver)
            | (Direction::Input, UserInterfaceHint::Sender) => Err(UserInterfaceHintError {
                direction: self.0.direction,
                hint: self.0.user_interface_hint,
            }),
            _ => Ok(self.0),
        }
    }
}

impl From<Block> for Builder {
    /// The builder of a block that is already built, to change an option of it.
    fn from(block: Block) -> Self {
        Self(block)
    }
}

impl Block {
    /// Creates a block over `groups`.
    ///
    /// It is active, is not a MIDI 1.0 port, has no hint, no MIDI-CI, no SysEx 8 streams and an
    /// empty name. [`Builder`] sets the options.
    ///
    /// See the example on [`Block`].
    #[must_use]
    pub const fn new(direction: Direction, groups: GroupRange) -> Self {
        Self {
            direction,
            groups,
            midi1: None,
            active: true,
            user_interface_hint: UserInterfaceHint::Unknown,
            midi_ci: None,
            max_sysex8_streams: sysex8::MaxStreams::new(0),
            name: FunctionBlockName::EMPTY,
        }
    }

    /// Returns the direction.
    #[must_use]
    pub const fn direction(&self) -> Direction {
        self.direction
    }

    /// Returns the Groups it covers.
    #[must_use]
    pub const fn groups(&self) -> GroupRange {
        self.groups
    }

    /// Returns the speed limit if it is a MIDI 1.0 port, or `None` if it is not.
    #[must_use]
    pub const fn midi1(&self) -> Option<Midi1Bandwidth> {
        self.midi1
    }

    /// Returns `true` if the direction is Input or Bidirectional.
    #[must_use]
    pub const fn receives(&self) -> bool {
        self.direction.receives()
    }

    /// Returns `true` if the block is in use.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.active
    }

    /// Returns the user interface hint.
    #[must_use]
    pub const fn user_interface_hint(&self) -> UserInterfaceHint {
        self.user_interface_hint
    }

    /// Returns the MIDI-CI version, or `None` for none or unknown.
    #[must_use]
    pub const fn midi_ci(&self) -> Option<MidiCiVersion> {
        self.midi_ci
    }

    /// Returns how many SysEx 8 streams it takes at once.
    #[must_use]
    pub const fn max_sysex8_streams(&self) -> sysex8::MaxStreams {
        self.max_sysex8_streams
    }

    /// Returns the name.
    #[must_use]
    pub const fn name(&self) -> &FunctionBlockName {
        &self.name
    }

    /// Whether the fields agree with each other: a MIDI 1.0 Port spans one Group and the
    /// hint fits the direction.
    fn checked(&self) -> Result<(), Error> {
        if self.midi1.is_some() && self.groups.span.get() != 1 {
            return Err(Error::PortSpansGroups(self.groups.span.get()));
        }
        Builder::new(self.direction, self.groups)
            .user_interface_hint(self.user_interface_hint)
            .build()?;
        Ok(())
    }
}

/// The value of a field, or `error` of its reserved raw.
fn value<T: Copy>(field: MaybeReserved<T>, error: fn(Reserved) -> Error) -> Result<T, Error> {
    match field {
        MaybeReserved::Value(value) => Ok(value),
        MaybeReserved::Reserved(reserved) => Err(error(reserved)),
    }
}

impl From<(Number, &Block)> for Info {
    /// The Function Block Info Notification of a block as number `id` (section 7.1.8).
    fn from((id, block): (Number, &Block)) -> Self {
        Self {
            active: block.active,
            number: MaybeReserved::Value(id),
            direction: MaybeReserved::Value(block.direction),
            user_interface_hint: block.user_interface_hint,
            midi1: block.midi1.map(MaybeReserved::Value),
            first_group: MaybeReserved::Value(block.groups.first),
            groups_spanned: MaybeReserved::Value(block.groups.span),
            midi_ci_version: block.midi_ci.map(MaybeReserved::Value),
            max_sysex8_streams: block.max_sysex8_streams,
        }
    }
}

impl TryFrom<Info> for (Number, Block) {
    type Error = Error;

    /// Returns the number and block that a Function Block Info describes, with an empty name (the
    /// name is its own message, section 7.1.9).
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] naming a field with a reserved value, or saying that the Groups run
    /// past the last one, a MIDI 1.0 port covers more than one Group, or the hint contradicts the
    /// direction.
    fn try_from(info: Info) -> Result<Self, Error> {
        let id = value(info.number, Error::ReservedNumber)?;
        let direction = value(info.direction, Error::ReservedDirection)?;
        let midi1 = info
            .midi1
            .map(|port| value(port, Error::ReservedMidi1))
            .transpose()?;
        let first = value(info.first_group, Error::ReservedFirstGroup)?;
        let span = value(info.groups_spanned, Error::ReservedGroupsSpanned)?;
        let midi_ci = info
            .midi_ci_version
            .map(|version| value(version, Error::ReservedCiVersion))
            .transpose()?;
        let groups = GroupRange::new(first, span).ok_or(Error::OutOfRange)?;
        let block = Block {
            direction,
            groups,
            midi1,
            active: info.active,
            user_interface_hint: info.user_interface_hint,
            midi_ci,
            max_sysex8_streams: info.max_sysex8_streams,
            name: FunctionBlockName::EMPTY,
        };
        block.checked()?;
        Ok((id, block))
    }
}

/// The serde form of a [`Block`], read back through its own checks.
#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
struct FunctionBlockRepr {
    direction: Direction,
    groups: GroupRange,
    midi1: Option<Midi1Bandwidth>,
    active: bool,
    user_interface_hint: UserInterfaceHint,
    midi_ci: Option<MidiCiVersion>,
    max_sysex8_streams: sysex8::MaxStreams,
    name: FunctionBlockName,
}

#[cfg(feature = "serde")]
impl TryFrom<FunctionBlockRepr> for Block {
    type Error = Error;

    fn try_from(repr: FunctionBlockRepr) -> Result<Self, Error> {
        let block = Self {
            direction: repr.direction,
            groups: repr.groups,
            midi1: repr.midi1,
            active: repr.active,
            user_interface_hint: repr.user_interface_hint,
            midi_ci: repr.midi_ci,
            max_sysex8_streams: repr.max_sysex8_streams,
            name: repr.name,
        };
        block.checked()?;
        Ok(block)
    }
}
