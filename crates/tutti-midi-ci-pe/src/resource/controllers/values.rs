use core::fmt;

use tutti_midi_derive::TextEnum;
use tutti_units::Unit;

/// How important a controller is: 1 is the most, 5 is hidden (M2-117 §2.1.1.1).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::resource::controllers::Priority;
///
/// assert_eq!(Priority::new(1).unwrap().get(), 1);
/// assert_eq!(Priority::new(6), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(what = "a priority (1 to 5)", valid = |raw| raw >= 1 && raw <= 5))]
pub struct Priority(u8);

/// How many bits of a 32-bit controller value matter: 1 to 32 (M2-117 Table 5).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::resource::controllers::NumSigBits;
///
/// assert_eq!(NumSigBits::new(14).unwrap().get(), 14);
/// assert_eq!(NumSigBits::new(33), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(
    what = "a count of significant bits (1 to 32)",
    valid = |raw| raw >= 1 && raw <= 32
))]
pub struct NumSigBits(u8);

/// How many steps a stepped controller has, at least 1 (M2-117 Table 5).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::resource::controllers::StepCount;
///
/// assert_eq!(StepCount::new(2).unwrap().get(), 2);
/// assert_eq!(StepCount::new(0), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(what = "a step count (at least 1)", valid = |raw| raw >= 1))]
pub struct StepCount(u32);

/// A path naming a parameter in a tree, at most 256 bytes (M2-117 Table 5).
///
/// It is a JSON Pointer: names separated by `/`.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::resource::controllers::ParamPath;
///
/// assert_eq!(ParamPath::try_from("/filter/cutoff").unwrap().as_str(), "/filter/cutoff");
/// assert!(ParamPath::try_from("filter").is_err());
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ParamPath(crate::header::JsonPointer);

impl ParamPath {
    /// The most bytes a path takes.
    pub const MAX_LEN: usize = 256;

    /// Returns the text of the path.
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

    /// Reads a path.
    ///
    /// # Errors
    ///
    /// Returns [`ParamPathError::TooLong`] past [`MAX_LEN`](ParamPath::MAX_LEN) bytes, and
    /// [`ParamPathError::NotJsonPointer`] if the text is not a JSON Pointer.
    fn try_from(text: &str) -> Result<Self, ParamPathError> {
        if text.len() > Self::MAX_LEN {
            return Err(ParamPathError::TooLong { len: text.len() });
        }
        crate::header::JsonPointer::new(text)
            .map(Self)
            .ok_or(ParamPathError::NotJsonPointer)
    }
}

/// Text that is not a [`ParamPath`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum ParamPathError {
    /// More than [`ParamPath::MAX_LEN`] bytes (M2-117 Table 5).
    #[error("the path is {len} bytes, and at most {} fit", ParamPath::MAX_LEN)]
    TooLong {
        /// The length in bytes.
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

/// The kind of controller message, as `ctrlType` names it (M2-117 Table 5).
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
///
/// A *relative* value says how far to move, not where to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
pub enum CtrlValueKind {
    /// `absolute`: values that say where to be. The default.
    #[text("absolute")]
    Absolute,
    /// `relative`: values that say how far to move.
    #[text("relative")]
    Relative,
    /// `both`: absolute and relative.
    #[text("both")]
    Both,
    /// `none`: no value, as M2-117 Table 5 spells it.
    #[text("none")]
    None,
}

/// What sort of control suits a controller on a screen (M2-117 Table 5 `typeHint`, §2.1.1.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
pub enum TypeHint {
    /// `continuous`: a smooth range, such as a slider.
    #[text("continuous")]
    Continuous,
    /// `momentary`: a switch that is on only while pressed.
    #[text("momentary")]
    Momentary,
    /// `toggle`: a switch that flips each time.
    #[text("toggle")]
    Toggle,
    /// `relative`: relative values.
    #[text("relative")]
    Relative,
    /// `valueSelect`: a choice among the values of a `CtrlMapList`.
    ///
    /// The entry shall then set `ctrlMapId` (M2-117 §2.1.1.2).
    #[text("valueSelect")]
    ValueSelect,
}
