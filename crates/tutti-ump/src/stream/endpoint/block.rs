//! The Function Blocks an Endpoint declares (M2-104 sections 6.1 and 7.1.8).

use crate::stream::{
    BlockDirection, BlockName, FunctionBlockId, FunctionBlockInfo, GroupSpan, Midi1Port, UiHint,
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

/// How a Function Block that is a MIDI 1.0 Port restricts its bandwidth (M2-104 §7.1.8's
/// MIDI 1.0 field: `0x01` and `0x02`; `0x00` is no port and `0x03` is reserved).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Midi1Bandwidth {
    /// "Yes - Don't restrict Bandwidth" (`0x01`).
    Unrestricted,
    /// "Yes - Restrict Bandwidth to 31.25Kbps" (`0x02`).
    Restricted,
}

impl From<Midi1Bandwidth> for Midi1Port {
    fn from(bandwidth: Midi1Bandwidth) -> Self {
        match bandwidth {
            Midi1Bandwidth::Unrestricted => Self::Unrestricted,
            Midi1Bandwidth::Restricted => Self::Restricted,
        }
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
/// A block is built with [`new`](Self::new) over its Groups, or [`midi1_port`](Self::midi1_port)
/// over one, and the chained options set the rest; what the spec forbids has no value:
/// a MIDI 1.0 Port over several Groups, a reserved Direction, MIDI 1.0 field or MIDI-CI
/// version, and Groups past Group 16 are unwritable, and a User Interface Hint that
/// conflicts with the Direction is refused by [`ui_hint`](Self::ui_hint).
///
/// ```
/// use tutti_ump::MidiGroup;
/// use tutti_ump::stream::{BlockDirection, BlockName, FunctionBlock, GroupRange, GroupSpan};
///
/// let groups = GroupRange::new(MidiGroup::MIN, GroupSpan::new(4).unwrap()).unwrap();
/// let block = FunctionBlock::new(BlockDirection::Bidirectional, groups)
///     .name(BlockName::new("Synth").unwrap());
/// assert!(block.is_active());
/// assert_eq!(block.groups(), groups);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "FunctionBlockRepr"))]
pub struct FunctionBlock {
    direction: BlockDirection,
    groups: GroupRange,
    midi1: Midi1Port,
    active: bool,
    ui_hint: UiHint,
    midi_ci: Option<CiVersion>,
    max_sysex8_streams: Sysex8StreamCount,
    name: BlockName,
}

impl FunctionBlock {
    /// A block over `groups` that is no MIDI 1.0 Port: active, hint unknown, no MIDI-CI, no
    /// SysEx 8 stream and an empty name.
    #[must_use]
    pub const fn new(direction: BlockDirection, groups: GroupRange) -> Self {
        Self {
            direction,
            groups,
            midi1: Midi1Port::No,
            active: true,
            ui_hint: UiHint::Unknown,
            midi_ci: None,
            max_sysex8_streams: Sysex8StreamCount::new(0),
            name: BlockName::EMPTY,
        }
    }

    /// A MIDI 1.0 Port: one Group (M2-104 §7.1.8: "If this is a MIDI 1.0 Port, then Number
    /// of Groups Spanned shall be 1"), with `bandwidth`. Otherwise as [`new`](Self::new).
    #[must_use]
    pub const fn midi1_port(
        direction: BlockDirection,
        group: MidiGroup,
        bandwidth: Midi1Bandwidth,
    ) -> Self {
        let midi1 = match bandwidth {
            Midi1Bandwidth::Unrestricted => Midi1Port::Unrestricted,
            Midi1Bandwidth::Restricted => Midi1Port::Restricted,
        };
        Self {
            midi1,
            ..Self::new(direction, GroupRange::single(group))
        }
    }

    /// Whether the block is active (Function Block Active, §7.1.8); an Endpoint of static
    /// Function Blocks refuses an inactive one when it is built.
    #[must_use]
    pub const fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// The User Interface Hint.
    ///
    /// # Errors
    ///
    /// A [`UiHintError`] for a hint that conflicts with the Direction: M2-104 §7.1.8's
    /// "Output" block "shall not set the User Interface Hint field to declare that
    /// 'Function Block is primarily a Receiver'", and the same for an Input block's
    /// Sender (its "nonsensical settings that conflict with the Direction field").
    pub const fn ui_hint(mut self, hint: UiHint) -> Result<Self, UiHintError> {
        match (self.direction, hint) {
            (BlockDirection::Output, UiHint::Receiver)
            | (BlockDirection::Input, UiHint::Sender) => Err(UiHintError {
                direction: self.direction,
                hint,
            }),
            _ => {
                self.ui_hint = hint;
                Ok(self)
            }
        }
    }

    /// The MIDI-CI Message Version/Format the block supports (§7.1.8: a [`CiVersion`] is
    /// never `0x00`, which is "none or unknown" and written by a block with none).
    #[must_use]
    pub const fn midi_ci(mut self, version: CiVersion) -> Self {
        self.midi_ci = Some(version);
        self
    }

    /// The most simultaneous SysEx 8 Stream Ids it takes (`0`: no System Exclusive 8).
    #[must_use]
    pub const fn max_sysex8_streams(mut self, streams: Sysex8StreamCount) -> Self {
        self.max_sysex8_streams = streams;
        self
    }

    /// The Function Block Name (an empty one is still answered, §7.1.9).
    #[must_use]
    pub const fn name(mut self, name: BlockName) -> Self {
        self.name = name;
        self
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

    /// Whether it is a MIDI 1.0 Port, and its bandwidth.
    #[must_use]
    pub const fn midi1(&self) -> Midi1Port {
        self.midi1
    }

    /// Whether it is active.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.active
    }

    /// Whether the block receives: its direction is Input or Bidirectional.
    #[must_use]
    pub const fn receives(&self) -> bool {
        self.direction.receives()
    }

    /// The User Interface Hint.
    #[must_use]
    pub const fn hint(&self) -> UiHint {
        self.ui_hint
    }

    /// The MIDI-CI version, `None` for none or unknown.
    #[must_use]
    pub const fn ci_version(&self) -> Option<CiVersion> {
        self.midi_ci
    }

    /// The most simultaneous SysEx 8 Stream Ids.
    #[must_use]
    pub const fn sysex8_streams(&self) -> Sysex8StreamCount {
        self.max_sysex8_streams
    }

    /// The Function Block Name.
    #[must_use]
    pub const fn block_name(&self) -> &BlockName {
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
            midi1: Field::Value(self.midi1),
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
        let midi1 = value(info.midi1, BlockError::ReservedMidi1)?;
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
        if self.midi1 != Midi1Port::No && self.groups.span.get() != 1 {
            return Err(BlockError::PortSpansGroups(self.groups.span.get()));
        }
        Self::new(self.direction, self.groups).ui_hint(self.ui_hint)?;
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
    midi1: Midi1Port,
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
