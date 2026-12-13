//! The Function Blocks an Endpoint declares (M2-104 sections 6.1 and 7.1.8).

use crate::stream::{
    BlockDirection, BlockName, FunctionBlockId, FunctionBlockInfo, GroupSpan, Midi1Bandwidth,
    UiHint,
};
use crate::sysex::Sysex8StreamCount;
use crate::{CiVersion, Field, MidiGroup, Reserved};

/// The first Group and the count of Groups a Function Block spans (M2-104 §7.1.8: First
/// Group `0x0` to `0xF`, Number of Groups Spanned 1 to 16).
///
/// The Groups are consecutive, which is §6.1.1's "Group numbers within a Function Block
/// are monotonically increasing", and none is past Group 16: the range is refused when
/// `first + span` would be.
///
/// ```
/// use tutti_ump::MidiGroup;
/// use tutti_ump::stream::{GroupRange, GroupSpan};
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
    type Error = BlockError;

    fn try_from(repr: GroupRangeRepr) -> Result<Self, BlockError> {
        Self::new(repr.first, repr.span).ok_or(BlockError::PastGroup16)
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
    pub direction: BlockDirection,
    /// The refused hint.
    pub hint: UiHint,
}

/// Why a Function Block Info Notification, or a stored block, is not a [`FunctionBlock`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum BlockError {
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
/// number of a block is its position in the [`Endpoint`](crate::stream::Endpoint).
///
/// A block is a [`FunctionBlockBuilder`]'s product, or [`new`](Self::new) for one with no
/// option set. What the spec forbids has no value: a MIDI 1.0 Port over several Groups, a
/// reserved Direction, MIDI 1.0 field or MIDI-CI version, Groups past Group 16, and a User
/// Interface Hint that conflicts with the Direction.
///
/// ```
/// use tutti_ump::MidiGroup;
/// use tutti_ump::stream::{
///     BlockDirection, BlockName, FunctionBlock, FunctionBlockBuilder, GroupRange, GroupSpan,
/// };
///
/// let groups = GroupRange::new(MidiGroup::MIN, GroupSpan::new(4).unwrap()).unwrap();
/// let block = FunctionBlockBuilder::new(BlockDirection::Bidirectional, groups)
///     .name(BlockName::new("Synth").unwrap())
///     .build()
///     .unwrap();
/// assert!(block.active());
/// assert_eq!(block.groups(), groups);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "FunctionBlockRepr"))]
pub struct FunctionBlock {
    direction: BlockDirection,
    groups: GroupRange,
    midi1: Option<Midi1Bandwidth>,
    active: bool,
    ui_hint: UiHint,
    midi_ci: Option<CiVersion>,
    max_sysex8_streams: Sysex8StreamCount,
    name: BlockName,
}

/// A [`FunctionBlock`] under construction: [`new`](Self::new) over its Direction and Groups,
/// the options chained, and the one check, that the User Interface Hint fits the Direction,
/// made by [`build`](Self::build) (or by [`EndpointBuilder::build`](super::EndpointBuilder::build)
/// for a block handed to an Endpoint).
///
/// ```
/// use tutti_ump::MidiGroup;
/// use tutti_ump::stream::{BlockDirection, FunctionBlockBuilder, UiHint};
///
/// let output = FunctionBlockBuilder::midi1_port(
///     BlockDirection::Output,
///     MidiGroup::MIN,
///     tutti_ump::stream::Midi1Bandwidth::Restricted,
/// );
/// assert!(output.ui_hint(UiHint::Sender).build().is_ok());
/// let refused = output.ui_hint(UiHint::Receiver).build().unwrap_err();
/// assert_eq!((refused.direction, refused.hint), (BlockDirection::Output, UiHint::Receiver));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[must_use = "a FunctionBlockBuilder does nothing until `build`"]
pub struct FunctionBlockBuilder(FunctionBlock);

impl FunctionBlockBuilder {
    /// A block over `groups` that is no MIDI 1.0 Port: active, hint unknown, no MIDI-CI, no
    /// SysEx 8 stream and an empty name.
    pub const fn new(direction: BlockDirection, groups: GroupRange) -> Self {
        Self(FunctionBlock::new(direction, groups))
    }

    /// A MIDI 1.0 Port: one Group (M2-104 §7.1.8: "If this is a MIDI 1.0 Port, then Number
    /// of Groups Spanned shall be 1"), with `bandwidth`. Otherwise as [`new`](Self::new).
    pub const fn midi1_port(
        direction: BlockDirection,
        group: MidiGroup,
        bandwidth: Midi1Bandwidth,
    ) -> Self {
        let mut block = FunctionBlock::new(direction, GroupRange::single(group));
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
    pub const fn max_sysex8_streams(mut self, streams: Sysex8StreamCount) -> Self {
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
    pub const fn build(self) -> Result<FunctionBlock, UiHintError> {
        match (self.0.direction, self.0.ui_hint) {
            (BlockDirection::Output, UiHint::Receiver)
            | (BlockDirection::Input, UiHint::Sender) => Err(UiHintError {
                direction: self.0.direction,
                hint: self.0.ui_hint,
            }),
            _ => Ok(self.0),
        }
    }
}

impl From<FunctionBlock> for FunctionBlockBuilder {
    /// The builder of a block that is already built, to change an option of it.
    fn from(block: FunctionBlock) -> Self {
        Self(block)
    }
}

impl FunctionBlock {
    /// A block over `groups` that is no MIDI 1.0 Port: active, hint unknown, no MIDI-CI, no
    /// SysEx 8 stream and an empty name. [`FunctionBlockBuilder`] sets the options.
    #[must_use]
    pub const fn new(direction: BlockDirection, groups: GroupRange) -> Self {
        Self {
            direction,
            groups,
            midi1: None,
            active: true,
            ui_hint: UiHint::Unknown,
            midi_ci: None,
            max_sysex8_streams: Sysex8StreamCount::new(0),
            name: BlockName::EMPTY,
        }
    }

    /// The Direction.
    #[must_use]
    pub const fn direction(&self) -> BlockDirection {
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
    pub const fn max_sysex8_streams(&self) -> Sysex8StreamCount {
        self.max_sysex8_streams
    }

    /// The Function Block Name.
    #[must_use]
    pub const fn name(&self) -> &BlockName {
        &self.name
    }

    /// The Function Block Info Notification of this block as number `id` (§7.1.8).
    #[must_use]
    pub fn info(&self, id: FunctionBlockId) -> FunctionBlockInfo {
        FunctionBlockInfo {
            active: self.active,
            id: Field::Value(id),
            direction: Field::Value(self.direction),
            ui_hint: self.ui_hint,
            midi1: self.midi1.map(Field::Value),
            first_group: Field::Value(self.groups.first),
            groups_spanned: Field::Value(self.groups.span),
            midi_ci_version: self.midi_ci.map(Field::Value),
            max_sysex8_streams: self.max_sysex8_streams,
        }
    }

    /// The block and number a Function Block Info Notification declares, with an empty name
    /// (the name is its own notification, §7.1.9).
    ///
    /// # Errors
    ///
    /// A [`BlockError`] naming the field that holds a reserved value, the Groups that run
    /// past Group 16, a MIDI 1.0 Port that spans more than one Group, or a User Interface
    /// Hint that conflicts with the Direction.
    pub fn from_info(info: &FunctionBlockInfo) -> Result<(FunctionBlockId, Self), BlockError> {
        let id = value(info.id, BlockError::ReservedId)?;
        let direction = value(info.direction, BlockError::ReservedDirection)?;
        let midi1 = info
            .midi1
            .map(|port| value(port, BlockError::ReservedMidi1))
            .transpose()?;
        let first = value(info.first_group, BlockError::ReservedFirstGroup)?;
        let span = value(info.groups_spanned, BlockError::ReservedGroupsSpanned)?;
        let midi_ci = info
            .midi_ci_version
            .map(|version| value(version, BlockError::ReservedCiVersion))
            .transpose()?;
        let groups = GroupRange::new(first, span).ok_or(BlockError::PastGroup16)?;
        let block = Self {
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

    /// Whether the fields agree with each other: a MIDI 1.0 Port spans one Group and the
    /// hint fits the direction.
    fn checked(&self) -> Result<(), BlockError> {
        if self.midi1.is_some() && self.groups.span.get() != 1 {
            return Err(BlockError::PortSpansGroups(self.groups.span.get()));
        }
        FunctionBlockBuilder::new(self.direction, self.groups)
            .ui_hint(self.ui_hint)
            .build()?;
        Ok(())
    }
}

/// The value of a field, or `error` of its reserved raw.
fn value<T: Copy>(field: Field<T>, error: fn(Reserved) -> BlockError) -> Result<T, BlockError> {
    match field {
        Field::Value(value) => Ok(value),
        Field::Reserved(reserved) => Err(error(reserved)),
    }
}

/// The serde form of a [`FunctionBlock`], read back through its own checks.
#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
struct FunctionBlockRepr {
    direction: BlockDirection,
    groups: GroupRange,
    midi1: Option<Midi1Bandwidth>,
    active: bool,
    ui_hint: UiHint,
    midi_ci: Option<CiVersion>,
    max_sysex8_streams: Sysex8StreamCount,
    name: BlockName,
}

#[cfg(feature = "serde")]
impl TryFrom<FunctionBlockRepr> for FunctionBlock {
    type Error = BlockError;

    fn try_from(repr: FunctionBlockRepr) -> Result<Self, BlockError> {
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
