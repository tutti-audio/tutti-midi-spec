use core::fmt;

use tutti_midi_derive::TextEnum;
use tutti_units::Unit;

/// The priority of a controller: 1, the most important, to 5, hidden
/// (M2-117 §2.1.1.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(what = "a priority (1 to 5)", valid = |raw| raw >= 1 && raw <= 5))]
pub struct Priority(u8);

/// The significant bits of a 32-bit controller value: 1 to 32 (M2-117
/// Table 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(
    what = "a count of significant bits (1 to 32)",
    valid = |raw| raw >= 1 && raw <= 32
))]
pub struct NumSigBits(u8);

/// The number of steps of a stepped controller (M2-117 Table 5): at least 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(what = "a step count (at least 1)", valid = |raw| raw >= 1))]
pub struct StepCount(u32);

/// A JSON Pointer that names a parameter: at most 256 bytes (M2-117 Table 5).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ParamPath(crate::header::JsonPointer);

impl ParamPath {
    /// The most bytes a path takes, 256.
    pub const MAX_LEN: usize = 256;

    /// The text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

/// The path `text` spells: a JSON Pointer of at most [`MAX_LEN`](ParamPath::MAX_LEN)
/// bytes; [`ParamPathError::TooLong`] past that, and
/// [`ParamPathError::NotJsonPointer`] for text that is no JSON Pointer.
impl TryFrom<&str> for ParamPath {
    type Error = ParamPathError;

    fn try_from(text: &str) -> Result<Self, ParamPathError> {
        if text.len() > Self::MAX_LEN {
            return Err(ParamPathError::TooLong { len: text.len() });
        }
        crate::header::JsonPointer::new(text)
            .map(Self)
            .ok_or(ParamPathError::NotJsonPointer)
    }
}

/// Text that is no [`ParamPath`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum ParamPathError {
    /// More than [`ParamPath::MAX_LEN`] bytes (M2-117 Table 5).
    #[error("the path is {len} bytes, and at most {} fit", ParamPath::MAX_LEN)]
    TooLong {
        /// Its length in bytes.
        len: usize,
    },
    /// Not a JSON Pointer (RFC 6901).
    #[error("the path is no JSON Pointer")]
    NotJsonPointer,
}

impl fmt::Display for ParamPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The kind of a controller message (M2-117 Table 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
pub enum CtrlType {
    /// `cc`: Control Change.
    #[text("cc")]
    ControlChange,
    /// `chPress`: Channel Pressure.
    #[text("chPress")]
    ChannelPressure,
    /// `pPress`: Poly Pressure.
    #[text("pPress")]
    PolyPressure,
    /// `nrpn`: an Assignable Controller.
    #[text("nrpn")]
    Nrpn,
    /// `rpn`: a Registered Controller.
    #[text("rpn")]
    Rpn,
    /// `pBend`: Pitch Bend.
    #[text("pBend")]
    PitchBend,
    /// `pnrc`: a Per-Note Registered Controller (MIDI 2.0 only).
    #[text("pnrc")]
    PerNoteRegistered,
    /// `pnac`: a Per-Note Assignable Controller (MIDI 2.0 only).
    #[text("pnac")]
    PerNoteAssignable,
    /// `pnp`: Per-Note Pitch Bend (MIDI 2.0 only).
    #[text("pnp")]
    PerNotePitchBend,
}

/// The kind of value a controller sends or recognizes (M2-117 Table 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
pub enum CtrlValueKind {
    /// `absolute`: absolute values, the default.
    #[text("absolute")]
    Absolute,
    /// `relative`: relative values.
    #[text("relative")]
    Relative,
    /// `both`: absolute and relative values.
    #[text("both")]
    Both,
    /// `none`: no value. The name is the value M2-117 Table 5 gives the property.
    #[text("none")]
    None,
}

/// The control that suits a controller (M2-117 Table 5 `typeHint`, §2.1.1.2): the five values
/// of the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
pub enum TypeHint {
    /// `continuous`: a contiguous set of values.
    #[text("continuous")]
    Continuous,
    /// `momentary`: a binary switch that follows the control.
    #[text("momentary")]
    Momentary,
    /// `toggle`: a binary switch that alternates.
    #[text("toggle")]
    Toggle,
    /// `relative`: relative values.
    #[text("relative")]
    Relative,
    /// `valueSelect`: the control sends only the values of a CtrlMapList, so the entry shall set
    /// `ctrlMapId` (M2-117 §2.1.1.2).
    #[text("valueSelect")]
    ValueSelect,
}
