use super::*;

/// A MIDI mode: Omni on or off, Poly or Mono (M2-108 §2.2). The numbers are
/// those of the Complete MIDI 1.0 Detailed Specification's modes, 1 to 4: `get` is the number
/// the property carries and `new` the mode a number names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum PeMidiMode {
    /// 1: Omni On, Poly.
    #[wire(1)]
    OmniOnPoly,
    /// 2: Omni On, Mono.
    #[wire(2)]
    OmniOnMono,
    /// 3: Omni Off, Poly.
    #[wire(3)]
    OmniOffPoly,
    /// 4: Omni Off, Mono.
    #[wire(4)]
    OmniOffMono,
}

/// A raw number that is not a MIDI mode: outside 1 to 4.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0} is not a MIDI mode (1 to 4)")]
#[non_exhaustive]
pub struct PeMidiModeError(i64);

impl PeMidiModeError {
    /// The number that is no MIDI mode.
    #[must_use]
    pub const fn get(self) -> i64 {
        self.0
    }
}

impl TryFrom<i64> for PeMidiMode {
    type Error = PeMidiModeError;

    fn try_from(number: i64) -> Result<Self, PeMidiModeError> {
        u8::try_from(number)
            .ok()
            .and_then(Self::new)
            .ok_or(PeMidiModeError(number))
    }
}

/// The kind of a Cluster of Channels (M2-105 Table 10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
#[text_enum(error = UnlistedTextError)]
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
#[text_enum(error = UnlistedTextError)]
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
#[text_enum(error = UnlistedTextError)]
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
    /// `none`: no value.
    #[text("none")]
    None,
}

/// The control that suits a controller, except `valueSelect`, which names a
/// map and so is a [`CtrlControl`](crate::CtrlControl) of its own (M2-117
/// §2.1.1.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
#[text_enum(error = UnlistedTextError)]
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
}
