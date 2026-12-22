//! Function Blocks: the named, directional sets of consecutive Groups that an Endpoint uses
//! to describe what its ports do (M2-104 sections 6.1 and 7.1.8).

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

/// The message in which an Endpoint describes one Function Block: its number, direction,
/// Groups, and optional MIDI-CI and SysEx 8 support (M2-104 section 7.1.8).
///
/// The fields are exactly as sent, so they may hold reserved values; to check them, build a
/// [`Block`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Info {
    /// Whether the block is active.
    pub active: bool,
    /// Which block.
    pub number: MaybeReserved<Number>,
    /// Its direction.
    pub direction: MaybeReserved<Direction>,
    /// A hint to a user interface about whether the block mainly sends or receives.
    pub user_interface_hint: UserInterfaceHint,
    /// `None` if the block is not a MIDI 1.0 port; otherwise the port's bandwidth limit (`0x03` is
    /// reserved and kept as read).
    pub midi1: Option<MaybeReserved<Midi1Bandwidth>>,
    /// The first Group it spans.
    pub first_group: MaybeReserved<Group>,
    /// How many Groups it spans.
    pub groups_spanned: MaybeReserved<GroupsSpanned>,
    /// The MIDI-CI message version: `None` is `0`, no MIDI-CI; a value above
    /// `0x1F` is reserved, as read. A reserved `0` writes as `0` and so reads
    /// back as `None`.
    pub midi_ci_version: Option<MaybeReserved<MidiCiVersion>>,
    /// Simultaneous SysEx 8 streams supported.
    pub max_sysex8_streams: sysex8::MaxStreams,
}

/// What a peer or an operating system reports of a Function Block: its [`Info`] and its name, which
/// M2-104 sends apart (sections 7.1.8 and 7.1.9).
///
/// Nothing is checked, so the fields may hold reserved values and the name is any text; to check
/// the [`Info`], make a [`Block`] of it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FunctionBlockInfo {
    /// The Function Block Info Notification.
    pub info: Info,
    /// The name, or `None` where there is none.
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

/// The consecutive Groups a Function Block uses: a first Group and a count from 1 to 16.
///
/// The range cannot run past the last Group (Group number 15, the sixteenth Group): [`new`](Self::new)
/// returns `None` when `first + span` would. (M2-104 section 7.1.8; the Groups of a block
/// increase by one, section 6.1.1.)
///
/// ```
/// use tutti_ump::Group;
/// use tutti_ump::function_block::{GroupRange, GroupsSpanned};
///
/// let group = |n| Group::new(n).unwrap();
/// let span = |n| GroupsSpanned::new(n).unwrap();
/// assert!(GroupRange::new(group(14), span(2)).is_some());
/// assert!(GroupRange::new(group(15), span(2)).is_none());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "GroupRangeRepr"))]
pub struct GroupRange {
    first: Group,
    span: GroupsSpanned,
}

impl GroupRange {
    /// The `span` Groups from `first`, or `None` when the last would be past Group 16.
    #[must_use]
    pub const fn new(first: Group, span: GroupsSpanned) -> Option<Self> {
        if first.get() as u16 + span.get() as u16 <= 16 {
            Some(Self { first, span })
        } else {
            None
        }
    }

    /// The one Group `group`.
    #[must_use]
    pub const fn single(group: Group) -> Self {
        Self {
            first: group,
            span: GroupsSpanned::MIN,
        }
    }

    /// The first Group.
    #[must_use]
    pub const fn first(self) -> Group {
        self.first
    }

    /// How many Groups.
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

/// A User Interface Hint that contradicts the block's direction: an Output block cannot say
/// it is mainly a receiver, and an Input block cannot say it is mainly a sender (M2-104
/// section 7.1.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
#[error("a {direction:?} Function Block cannot have the User Interface Hint {hint:?}")]
pub struct UserInterfaceHintError {
    /// The block's direction.
    pub direction: Direction,
    /// The refused hint.
    pub hint: UserInterfaceHint,
}

/// The error returned when an [`Info`] message, or a deserialized block, does not describe a
/// valid [`Block`].
///
/// M2-104 section 7.1.8 (Function Block Info Notification).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The Function Block number is reserved (past 31, M2-104 section 7.1.8).
    #[error("the Function Block number is reserved ({0})")]
    ReservedNumber(Reserved),
    /// The Direction is reserved (`0b00`).
    #[error("the Direction is reserved ({0})")]
    ReservedDirection(Reserved),
    /// The MIDI 1.0 field is reserved (`0x03`).
    #[error("the MIDI 1.0 field is reserved ({0})")]
    ReservedMidi1(Reserved),
    /// The First Group is not 0 to 15.
    #[error("the First Group is reserved ({0})")]
    ReservedFirstGroup(Reserved),
    /// The Number of Groups Spanned is not 1 to 16.
    #[error("the Number of Groups Spanned is reserved ({0})")]
    ReservedGroupsSpanned(Reserved),
    /// The MIDI-CI Message Version/Format is not a version.
    #[error("the MIDI-CI Message Version/Format is reserved ({0})")]
    ReservedCiVersion(Reserved),
    /// The Groups the block spans run past the last Group (number 15).
    #[error("the Groups the Function Block spans run past Group 16")]
    OutOfRange,
    /// A MIDI 1.0 Port spans more than one Group (M2-104 section 7.1.8: "Number of Groups Spanned
    /// shall be 1").
    #[error("a MIDI 1.0 Port spans one Group, not {0}")]
    PortSpansGroups(u8),
    /// The User Interface Hint conflicts with the Direction.
    #[error(transparent)]
    UserInterfaceHint(#[from] UserInterfaceHintError),
}

/// One Function Block of an Endpoint (M2-104 section 6.1 and section 7.1.8), without its number: the
/// number of a block is its position in the [`Endpoint`](crate::discovery::Endpoint).
///
/// Create a block with [`Block::new`], or with a [`Builder`] to set options. What the spec forbids has no value: a MIDI 1.0 Port over several Groups, a
/// reserved Direction, MIDI 1.0 field or MIDI-CI version, Groups past Group 16, and a User
/// Interface Hint that conflicts with the Direction.
///
/// ```
/// use tutti_ump::Group;
/// use tutti_ump::stream::FunctionBlockName;
/// use tutti_ump::function_block::{GroupRange, GroupsSpanned};
///
/// use tutti_ump::function_block::{Builder, Direction};
///
/// let groups = GroupRange::new(Group::MIN, GroupsSpanned::new(4).unwrap()).unwrap();
/// let block = Builder::new(Direction::Bidirectional, groups)
///     .name(FunctionBlockName::new("Synth").unwrap())
///     .build()
///     .unwrap();
/// assert!(block.is_active());
/// assert_eq!(block.groups(), groups);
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

/// A [`Block`] under construction: [`new`](Self::new) over its Direction and Groups,
/// the options chained, and the one check, that the User Interface Hint fits the Direction,
/// made by [`build`](Self::build). A [`discovery::Builder`](crate::discovery::Builder) checks
/// the builder you give it when the Endpoint is built.
///
/// M2-104 section 7.1.8 (Function Block Info Notification).
///
/// ```
/// use tutti_ump::Group;
/// use tutti_ump::function_block::UserInterfaceHint;
///
/// use tutti_ump::function_block::{Builder, Direction};
///
/// let output = Builder::midi1_port(
///     Direction::Output,
///     Group::MIN,
///     tutti_ump::function_block::Midi1Bandwidth::Restricted,
/// );
/// assert!(output.user_interface_hint(UserInterfaceHint::Sender).build().is_ok());
/// let refused = output.user_interface_hint(UserInterfaceHint::Receiver).build().unwrap_err();
/// assert_eq!((refused.direction, refused.hint), (Direction::Output, UserInterfaceHint::Receiver));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[must_use = "a Builder does nothing until `build`"]
pub struct Builder(Block);

impl Builder {
    /// Starts a builder for a block over `groups` with every option unset (see
    /// [`Block::new`]); chain the options, then call [`build`](Self::build).
    pub const fn new(direction: Direction, groups: GroupRange) -> Self {
        Self(Block::new(direction, groups))
    }

    /// A MIDI 1.0 Port: one Group (M2-104 section 7.1.8: "If this is a MIDI 1.0 Port, then Number
    /// of Groups Spanned shall be 1"), with `bandwidth`. Otherwise as [`new`](Self::new).
    pub const fn midi1_port(direction: Direction, group: Group, bandwidth: Midi1Bandwidth) -> Self {
        let mut block = Block::new(direction, GroupRange::single(group));
        block.midi1 = Some(bandwidth);
        Self(block)
    }

    /// Whether the block is active (Function Block Active, section 7.1.8); an Endpoint of static
    /// Function Blocks refuses an inactive one when it is built.
    pub const fn active(mut self, active: bool) -> Self {
        self.0.active = active;
        self
    }

    /// The User Interface Hint: checked against the Direction by [`build`](Self::build).
    pub const fn user_interface_hint(mut self, hint: UserInterfaceHint) -> Self {
        self.0.user_interface_hint = hint;
        self
    }

    /// The MIDI-CI Message Version/Format the block supports (section 7.1.8: a [`MidiCiVersion`] is
    /// never `0x00`, which is "none or unknown" and written by a block with none).
    pub const fn midi_ci(mut self, version: MidiCiVersion) -> Self {
        self.0.midi_ci = Some(version);
        self
    }

    /// The most simultaneous SysEx 8 Stream Ids it takes (`0`: no System Exclusive 8).
    pub const fn max_sysex8_streams(mut self, streams: sysex8::MaxStreams) -> Self {
        self.0.max_sysex8_streams = streams;
        self
    }

    /// The Function Block Name (an empty one is still answered, section 7.1.9).
    pub const fn name(mut self, name: FunctionBlockName) -> Self {
        self.0.name = name;
        self
    }

    /// The block.
    ///
    /// # Errors
    ///
    /// A [`UserInterfaceHintError`] for a hint that conflicts with the Direction: M2-104 section 7.1.8's
    /// "Output" block "shall not set the User Interface Hint field to declare that
    /// 'Function Block is primarily a Receiver'", and the same for an Input block's
    /// Sender (its "nonsensical settings that conflict with the Direction field").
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
    /// A block over `groups` that is no MIDI 1.0 Port: active, hint unknown, no MIDI-CI, no
    /// SysEx 8 stream and an empty name. [`Builder`] sets the options.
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

    /// The Direction.
    #[must_use]
    pub const fn direction(&self) -> Direction {
        self.direction
    }

    /// The Groups it spans.
    #[must_use]
    pub const fn groups(&self) -> GroupRange {
        self.groups
    }

    /// The bandwidth of the MIDI 1.0 Port it is, `None` when it is no port.
    #[must_use]
    pub const fn midi1(&self) -> Option<Midi1Bandwidth> {
        self.midi1
    }

    /// Whether the block receives: its direction is Input or Bidirectional.
    #[must_use]
    pub const fn receives(&self) -> bool {
        self.direction.receives()
    }

    /// Whether it is active.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.active
    }

    /// The User Interface Hint.
    #[must_use]
    pub const fn user_interface_hint(&self) -> UserInterfaceHint {
        self.user_interface_hint
    }

    /// The MIDI-CI version, `None` for none or unknown.
    #[must_use]
    pub const fn midi_ci(&self) -> Option<MidiCiVersion> {
        self.midi_ci
    }

    /// The most simultaneous SysEx 8 Stream Ids.
    #[must_use]
    pub const fn max_sysex8_streams(&self) -> sysex8::MaxStreams {
        self.max_sysex8_streams
    }

    /// The Function Block Name.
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

    /// The block and number a Function Block Info Notification declares, with an empty name
    /// (the name is its own notification, section 7.1.9).
    ///
    /// # Errors
    ///
    /// A [`Error`] naming the field that holds a reserved value, the Groups that sequence
    /// past Group 16, a MIDI 1.0 Port that spans more than one Group, or a User Interface
    /// Hint that conflicts with the Direction.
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
