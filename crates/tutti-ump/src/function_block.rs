//! The Function Blocks an Endpoint declares (M2-104 sections 6.1 and 7.1.8).

mod types;

pub use types::{Count, Direction, GroupSpan, Id, Midi1Bandwidth, UiHint};

/// The MIDI-CI message version a Function Block Info declares (M2-104 §7.1.8): `0` is no
/// MIDI-CI, and a value above `0x1F` is reserved, as read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum MidiCi {
    /// `0`: the block declares no MIDI-CI.
    None,
    /// A MIDI-CI message format version.
    Version(CiVersion),
    /// A value that is no version, as read.
    Reserved(Reserved),
}

impl MidiCi {
    /// The declaration a Function Block Info byte reads as.
    #[must_use]
    pub fn from_raw(raw: u8) -> Self {
        match (raw, Field::<CiVersion>::from_raw(raw)) {
            (0, _) => Self::None,
            (_, Field::Value(version)) => Self::Version(version),
            (_, Field::Reserved(reserved)) => Self::Reserved(reserved),
        }
    }

    /// The Function Block Info byte of the declaration.
    #[must_use]
    pub fn to_raw(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Version(version) => version.get(),
            Self::Reserved(reserved) => reserved.get(),
        }
    }
}

impl From<CiVersion> for MidiCi {
    fn from(version: CiVersion) -> Self {
        Self::Version(version)
    }
}

use crate::stream::BlockName;
use crate::sysex8;

use crate::{CiVersion, Field, MidiGroup, Reserved};

/// A Function Block Info Notification (§7.1.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Info {
    /// Whether the block is active.
    pub active: bool,
    /// Which block.
    pub id: Field<Id>,
    /// Its direction.
    pub direction: Field<Direction>,
    /// Its UI hint.
    pub ui_hint: UiHint,
    /// MIDI 1.0 port status: `None` is `0`, not a MIDI 1.0 port; `0x03` is reserved, as read.
    pub midi1: Option<Field<Midi1Bandwidth>>,
    /// The first Group it spans.
    pub first_group: Field<MidiGroup>,
    /// How many Groups it spans.
    pub groups_spanned: Field<GroupSpan>,
    /// The MIDI-CI message version it declares.
    pub midi_ci_version: MidiCi,
    /// Simultaneous SysEx 8 streams supported.
    pub max_sysex8_streams: sysex8::MaxStreams,
}

/// The first Group and the count of Groups a Function Block spans (M2-104 §7.1.8: First
/// Group `0x0` to `0xF`, Number of Groups Spanned 1 to 16).
///
/// The Groups are consecutive, which is §6.1.1's "Group numbers within a Function Block
/// are monotonically increasing", and none is past Group 16: the range is refused when
/// `first + span` would be.
///
/// ```
/// use tutti_ump::MidiGroup;
/// use tutti_ump::function_block::{GroupRange, GroupSpan};
///
/// let group = |n| MidiGroup::new(n).unwrap();
/// let span = |n| GroupSpan::new(n).unwrap();
/// assert!(GroupRange::new(group(14), span(2)).is_some());
/// assert!(GroupRange::new(group(15), span(2)).is_none());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "GroupRangeRepr"))]
pub struct GroupRange {
    first: MidiGroup,
    span: GroupSpan,
}

impl GroupRange {
    /// The `span` Groups from `first`, or `None` when the last would be past Group 16.
    #[must_use]
    pub const fn new(first: MidiGroup, span: GroupSpan) -> Option<Self> {
        if first.get() as u16 + span.get() as u16 <= 16 {
            Some(Self { first, span })
        } else {
            None
        }
    }

    /// The `span` Groups from Group 1: a span is at most 16, so the last is never past
    /// Group 16.
    #[must_use]
    pub const fn from_group_1(span: GroupSpan) -> Self {
        Self {
            first: MidiGroup::MIN,
            span,
        }
    }

    /// The one Group `group`.
    #[must_use]
    pub const fn single(group: MidiGroup) -> Self {
        Self {
            first: group,
            span: GroupSpan::MIN,
        }
    }

    /// The first Group.
    #[must_use]
    pub const fn first(self) -> MidiGroup {
        self.first
    }

    /// How many Groups.
    #[must_use]
    pub const fn span(self) -> GroupSpan {
        self.span
    }
}

/// The serde form of a [`GroupRange`], read back through [`GroupRange::new`].
#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
struct GroupRangeRepr {
    first: MidiGroup,
    span: GroupSpan,
}

#[cfg(feature = "serde")]
impl TryFrom<GroupRangeRepr> for GroupRange {
    type Error = Error;

    fn try_from(repr: GroupRangeRepr) -> Result<Self, Error> {
        Self::new(repr.first, repr.span).ok_or(Error::PastGroup16)
    }
}

/// A User Interface Hint that conflicts with the Function Block's direction (M2-104
/// §7.1.8: an Output block "shall not set the User Interface Hint field to declare that
/// 'Function Block is primarily a Receiver'", and an Input block's hint is no Sender
/// either).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
#[error("a {direction:?} Function Block cannot have the User Interface Hint {hint:?}")]
pub struct UiHintError {
    /// The block's direction.
    pub direction: Direction,
    /// The refused hint.
    pub hint: UiHint,
}

/// Why a Function Block Info Notification, or a stored block, is not a [`Block`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The Function Block number is reserved (past 31, M2-104 §7.1.8).
    #[error("the Function Block number is reserved ({0})")]
    ReservedId(Reserved),
    /// The Direction is reserved (`0b00`).
    #[error("the Direction is reserved ({0})")]
    ReservedDirection(Reserved),
    /// The MIDI 1.0 field is reserved (`0x03`).
    #[error("the MIDI 1.0 field is reserved ({0})")]
    ReservedMidi1(Reserved),
    /// The First Group is past Group 16.
    #[error("the First Group is reserved ({0})")]
    ReservedFirstGroup(Reserved),
    /// The Number of Groups Spanned is not 1 to 16.
    #[error("the Number of Groups Spanned is reserved ({0})")]
    ReservedGroupsSpanned(Reserved),
    /// The MIDI-CI Message Version/Format is not a version.
    #[error("the MIDI-CI Message Version/Format is reserved ({0})")]
    ReservedCiVersion(Reserved),
    /// The Groups the block spans run past Group 16.
    #[error("the Groups the Function Block spans run past Group 16")]
    PastGroup16,
    /// A MIDI 1.0 Port spans more than one Group (M2-104 §7.1.8: "Number of Groups Spanned
    /// shall be 1").
    #[error("a MIDI 1.0 Port spans one Group, not {0}")]
    PortSpansGroups(u8),
    /// The User Interface Hint conflicts with the Direction.
    #[error(transparent)]
    UiHint(#[from] UiHintError),
}

/// One Function Block of an Endpoint (M2-104 §6.1 and §7.1.8), without its number: the
/// number of a block is its position in the [`Endpoint`](crate::discovery::Endpoint).
///
/// A block is a [`Builder`]'s product, or [`new`](Self::new) for one with no
/// option set. What the spec forbids has no value: a MIDI 1.0 Port over several Groups, a
/// reserved Direction, MIDI 1.0 field or MIDI-CI version, Groups past Group 16, and a User
/// Interface Hint that conflicts with the Direction.
///
/// ```
/// use tutti_ump::MidiGroup;
/// use tutti_ump::stream::BlockName;
/// use tutti_ump::function_block::{GroupRange, GroupSpan};
///
/// use tutti_ump::function_block::{Builder, Direction};
///
/// let groups = GroupRange::new(MidiGroup::MIN, GroupSpan::new(4).unwrap()).unwrap();
/// let block = Builder::new(Direction::Bidirectional, groups)
///     .name(BlockName::new("Synth").unwrap())
///     .build()
///     .unwrap();
/// assert!(block.active());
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
    ui_hint: UiHint,
    midi_ci: Option<CiVersion>,
    max_sysex8_streams: sysex8::MaxStreams,
    name: BlockName,
}

/// A [`Block`] under construction: [`new`](Self::new) over its Direction and Groups,
/// the options chained, and the one check, that the User Interface Hint fits the Direction,
/// made by [`build`](Self::build) (or by [`discovery::Builder::build`](crate::discovery::Builder::build)
/// for a block handed to an Endpoint).
///
/// ```
/// use tutti_ump::MidiGroup;
/// use tutti_ump::function_block::UiHint;
///
/// use tutti_ump::function_block::{Builder, Direction};
///
/// let output = Builder::midi1_port(
///     Direction::Output,
///     MidiGroup::MIN,
///     tutti_ump::function_block::Midi1Bandwidth::Restricted,
/// );
/// assert!(output.ui_hint(UiHint::Sender).build().is_ok());
/// let refused = output.ui_hint(UiHint::Receiver).build().unwrap_err();
/// assert_eq!((refused.direction, refused.hint), (Direction::Output, UiHint::Receiver));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[must_use = "a Builder does nothing until `build`"]
pub struct Builder(Block);

impl Builder {
    /// A block over `groups` that is no MIDI 1.0 Port: active, hint unknown, no MIDI-CI, no
    /// SysEx 8 stream and an empty name.
    pub const fn new(direction: Direction, groups: GroupRange) -> Self {
        Self(Block::new(direction, groups))
    }

    /// A MIDI 1.0 Port: one Group (M2-104 §7.1.8: "If this is a MIDI 1.0 Port, then Number
    /// of Groups Spanned shall be 1"), with `bandwidth`. Otherwise as [`new`](Self::new).
    pub const fn midi1_port(
        direction: Direction,
        group: MidiGroup,
        bandwidth: Midi1Bandwidth,
    ) -> Self {
        let mut block = Block::new(direction, GroupRange::single(group));
        block.midi1 = Some(bandwidth);
        Self(block)
    }

    /// Whether the block is active (Function Block Active, §7.1.8); an Endpoint of static
    /// Function Blocks refuses an inactive one when it is built.
    pub const fn active(mut self, active: bool) -> Self {
        self.0.active = active;
        self
    }

    /// The User Interface Hint: checked against the Direction by [`build`](Self::build).
    pub const fn ui_hint(mut self, hint: UiHint) -> Self {
        self.0.ui_hint = hint;
        self
    }

    /// The MIDI-CI Message Version/Format the block supports (§7.1.8: a [`CiVersion`] is
    /// never `0x00`, which is "none or unknown" and written by a block with none).
    pub const fn midi_ci(mut self, version: CiVersion) -> Self {
        self.0.midi_ci = Some(version);
        self
    }

    /// The most simultaneous SysEx 8 Stream Ids it takes (`0`: no System Exclusive 8).
    pub const fn max_sysex8_streams(mut self, streams: sysex8::MaxStreams) -> Self {
        self.0.max_sysex8_streams = streams;
        self
    }

    /// The Function Block Name (an empty one is still answered, §7.1.9).
    pub const fn name(mut self, name: BlockName) -> Self {
        self.0.name = name;
        self
    }

    /// The block.
    ///
    /// # Errors
    ///
    /// A [`UiHintError`] for a hint that conflicts with the Direction: M2-104 §7.1.8's
    /// "Output" block "shall not set the User Interface Hint field to declare that
    /// 'Function Block is primarily a Receiver'", and the same for an Input block's
    /// Sender (its "nonsensical settings that conflict with the Direction field").
    pub const fn build(self) -> Result<Block, UiHintError> {
        match (self.0.direction, self.0.ui_hint) {
            (Direction::Output, UiHint::Receiver) | (Direction::Input, UiHint::Sender) => {
                Err(UiHintError {
                    direction: self.0.direction,
                    hint: self.0.ui_hint,
                })
            }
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
            ui_hint: UiHint::Unknown,
            midi_ci: None,
            max_sysex8_streams: sysex8::MaxStreams::new(0),
            name: BlockName::EMPTY,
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
    pub const fn active(&self) -> bool {
        self.active
    }

    /// The User Interface Hint.
    #[must_use]
    pub const fn ui_hint(&self) -> UiHint {
        self.ui_hint
    }

    /// The MIDI-CI version, `None` for none or unknown.
    #[must_use]
    pub const fn midi_ci(&self) -> Option<CiVersion> {
        self.midi_ci
    }

    /// The most simultaneous SysEx 8 Stream Ids.
    #[must_use]
    pub const fn max_sysex8_streams(&self) -> sysex8::MaxStreams {
        self.max_sysex8_streams
    }

    /// The Function Block Name.
    #[must_use]
    pub const fn name(&self) -> &BlockName {
        &self.name
    }

    /// Whether the fields agree with each other: a MIDI 1.0 Port spans one Group and the
    /// hint fits the direction.
    fn checked(&self) -> Result<(), Error> {
        if self.midi1.is_some() && self.groups.span.get() != 1 {
            return Err(Error::PortSpansGroups(self.groups.span.get()));
        }
        Builder::new(self.direction, self.groups)
            .ui_hint(self.ui_hint)
            .build()?;
        Ok(())
    }
}

/// The value of a field, or `error` of its reserved raw.
fn value<T: Copy>(field: Field<T>, error: fn(Reserved) -> Error) -> Result<T, Error> {
    match field {
        Field::Value(value) => Ok(value),
        Field::Reserved(reserved) => Err(error(reserved)),
    }
}

impl From<(Id, &Block)> for Info {
    /// The Function Block Info Notification of a block as number `id` (§7.1.8).
    fn from((id, block): (Id, &Block)) -> Self {
        Self {
            active: block.active,
            id: Field::Value(id),
            direction: Field::Value(block.direction),
            ui_hint: block.ui_hint,
            midi1: block.midi1.map(Field::Value),
            first_group: Field::Value(block.groups.first),
            groups_spanned: Field::Value(block.groups.span),
            midi_ci_version: block.midi_ci.map_or(MidiCi::None, MidiCi::Version),
            max_sysex8_streams: block.max_sysex8_streams,
        }
    }
}

impl TryFrom<Info> for (Id, Block) {
    type Error = Error;

    /// The block and number a Function Block Info Notification declares, with an empty name
    /// (the name is its own notification, §7.1.9).
    ///
    /// # Errors
    ///
    /// A [`Error`] naming the field that holds a reserved value, the Groups that run
    /// past Group 16, a MIDI 1.0 Port that spans more than one Group, or a User Interface
    /// Hint that conflicts with the Direction.
    fn try_from(info: Info) -> Result<Self, Error> {
        let id = value(info.id, Error::ReservedId)?;
        let direction = value(info.direction, Error::ReservedDirection)?;
        let midi1 = info
            .midi1
            .map(|port| value(port, Error::ReservedMidi1))
            .transpose()?;
        let first = value(info.first_group, Error::ReservedFirstGroup)?;
        let span = value(info.groups_spanned, Error::ReservedGroupsSpanned)?;
        let midi_ci = match info.midi_ci_version {
            MidiCi::None => None,
            MidiCi::Version(version) => Some(version),
            MidiCi::Reserved(reserved) => return Err(Error::ReservedCiVersion(reserved)),
        };
        let groups = GroupRange::new(first, span).ok_or(Error::PastGroup16)?;
        let block = Block {
            direction,
            groups,
            midi1,
            active: info.active,
            ui_hint: info.ui_hint,
            midi_ci,
            max_sysex8_streams: info.max_sysex8_streams,
            name: BlockName::EMPTY,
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
    ui_hint: UiHint,
    midi_ci: Option<CiVersion>,
    max_sysex8_streams: sysex8::MaxStreams,
    name: BlockName,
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
            ui_hint: repr.ui_hint,
            midi_ci: repr.midi_ci,
            max_sysex8_streams: repr.max_sysex8_streams,
            name: repr.name,
        };
        block.checked()?;
        Ok(block)
    }
}
