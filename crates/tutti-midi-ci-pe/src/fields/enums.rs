use super::*;
use tutti_midi1::channel_mode;

/// A raw number that is not a MIDI mode: outside 1 to 4.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[error("{0} is not a MIDI mode (1 to 4)")]
#[non_exhaustive]
pub struct ModeError(i64);

impl ModeError {
    /// The number that is no MIDI mode.
    #[must_use]
    pub const fn get(self) -> i64 {
        self.0
    }
}

/// The MIDI mode a property's number names (M2-108 §2.2): the numbers are those of the Complete
/// MIDI 1.0 Detailed Specification's modes, 1 to 4.
///
/// # Errors
///
/// [`ModeError`] for a number outside 1 to 4.
pub fn midi_mode(number: i64) -> Result<channel_mode::Mode, ModeError> {
    u8::try_from(number)
        .ok()
        .and_then(channel_mode::Mode::new)
        .ok_or(ModeError(number))
}

/// The kind of a Cluster of Channels (M2-105 Table 10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
pub enum ClusterKind {
    /// `other`: any Cluster.
    #[text("other")]
    Other,
    /// `profile`: a Cluster of a MIDI-CI Profile, MPE's included.
    #[text("profile")]
    Profile,
    /// `mpe1`: an MPE zone of MPE 1.x, not the Profile.
    #[text("mpe1")]
    Mpe1,
}

/// The kind of a controller message (M2-117 Table 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
pub enum CtrlKind {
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
