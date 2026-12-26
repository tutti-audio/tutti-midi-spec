//! The settings for a device's time code generator: command, set up and tally.
//!
//! A *time code generator* writes time code, the running clock that keeps machines in step. A
//! *tally* is the device's report of the last command and how it went. See RP-013, Commands and
//! Information Fields according to Type: Generator.

use tutti_midi_derive::WireEnum;
use tutti_midi1::U7;

use super::CommandSuccess;
use super::values::InformationFieldName;
use crate::bits::Bits;
use crate::mtc::Rate;
use tutti_units::Hz;

/// What GENERATOR COMMAND (`4A`, RP-013 p.31) asks for.
///
/// The GENERATOR COMMAND TALLY field reports it back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum Action {
    /// `00`: stop the generator.
    #[wire(0x00)]
    Stop,
    /// `01`: start running, locked to the frames of the reference that the set up names.
    #[wire(0x01)]
    Run,
    /// `02`: copy the source time code, or *jam* (restart from the source's time).
    #[wire(0x02)]
    CopyJam,
}

/// GENERATOR COMMAND TALLY (`5B`, RP-013 p.68).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Tally {
    /// The most recent command.
    pub command: Action,
    /// `c`: the external frame sync reference was lost.
    pub frame_sync_lost: bool,
    /// `b`: the source time code was lost during copy or jam.
    pub source_lost: bool,
    /// How the command went.
    pub success: CommandSuccess,
}

/// What the generator takes its frame timing from while running (`nnn` of GENERATOR SET UP, RP-013
/// p.68).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum RunReference {
    /// `000`: the internal crystal clock, standard.
    #[wire(0)]
    Standard,
    /// `001`: an external frame reference, defined locally.
    #[wire(1)]
    External,
    /// `010`: the internal crystal, drop A.
    #[wire(2)]
    DropA,
    /// `011`: the internal crystal, drop B.
    #[wire(3)]
    DropB,
    /// `111`: as defined locally (write only).
    #[wire(7)]
    Local,
}

/// What the generator takes its frame timing from in copy or jam mode (`yyy` of GENERATOR SET UP,
/// RP-013 p.68).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum JamReference {
    /// `000`: the frame edges of the source time code.
    #[wire(0)]
    SourceFrameEdges,
    /// `001`: an external frame reference, defined locally.
    #[wire(1)]
    External,
    /// `111`: as defined locally (write only).
    #[wire(7)]
    Local,
}

/// What copy or jam does when the source stops (RP-013 p.68).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum JamMode {
    /// `00`: stop when the source stops.
    #[wire(0)]
    StopWithSource,
    /// `01`: keep running when the source stops.
    #[wire(1)]
    FreeRun,
}

/// GENERATOR SET UP (`5C`, RP-013 p.68).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SetUp {
    /// The frame reference to use while running.
    pub run: RunReference,
    /// The frame reference for copy or jam mode.
    pub jam: JamReference,
    /// The time code to copy or jam: `01` selected time code, `02` selected master code, `7F` as
    /// defined locally.
    pub source: InformationFieldName,
    /// What happens when the source stops.
    pub mode: JamMode,
}

impl RunReference {
    /// Returns the frame rate the generator's internal crystal runs at, for a time code of type
    /// `rate`, or `None` for a reference that is not the crystal.
    ///
    /// Specification: RP-013 p.69, the internal crystal rate table.
    ///
    /// # Examples
    ///
    /// The drop A crystal runs 30 frame code a thousandth slow:
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::generator::RunReference;
    /// use tutti_universal_sysex::mtc::Rate;
    ///
    /// let hz = |reference: RunReference| reference.crystal_rate(Rate::Fps30).unwrap().get();
    /// assert_eq!(hz(RunReference::Standard), 30.0);
    /// assert_eq!(hz(RunReference::DropA), 30_000.0 / 1001.0);
    /// assert_eq!(RunReference::External.crystal_rate(Rate::Fps30), None);
    /// ```
    #[must_use]
    pub fn crystal_rate(self, rate: Rate) -> Option<Hz> {
        use Rate::{Fps24, Fps25, Fps30, Fps30DropFrame};
        const NTSC: f64 = 1000.0 / 1001.0;
        let hz = match (self, rate) {
            (Self::Standard | Self::DropA, Fps24) => 24.0,
            (Self::Standard | Self::DropA, Fps25) => 25.0,
            (Self::Standard, Fps30) => 30.0,
            (Self::Standard | Self::DropA | Self::DropB, Fps30DropFrame)
            | (Self::DropA | Self::DropB, Fps30) => 30.0 * NTSC,
            (Self::DropB, Fps24) => 24.0 * NTSC,
            (Self::DropB, Fps25) => 25.0 * NTSC,
            (Self::External | Self::Local, _) => return None,
        };
        Some(Hz::new(hz))
    }
}

impl Tally {
    /// The status byte: `0 0 c b 0 sss` with the sync flag in bit 5 and the source flag in bit 4.
    pub(super) fn status(self) -> U7 {
        Bits::zero()
            .with_flag(5, self.frame_sync_lost)
            .with_flag(4, self.source_lost)
            .with_field(0, 3, self.success.get())
            .byte()
    }

    /// The flags and success of a status byte, `None` when a reserved bit is set.
    pub(super) fn flags(byte: U7) -> Option<(bool, bool, CommandSuccess)> {
        let bits = Bits::new(byte);
        if bits.is_set(3) || bits.is_set(6) {
            return None;
        }
        Some((
            bits.is_set(5),
            bits.is_set(4),
            CommandSuccess::new(bits.field(0, 3))?,
        ))
    }
}

impl SetUp {
    /// The reference byte: the jam reference in bits 4 to 6, the sequence reference in bits 0 to 2.
    pub(super) fn reference(self) -> U7 {
        Bits::zero()
            .with_field(4, 3, self.jam.get())
            .with_field(0, 3, self.run.get())
            .byte()
    }

    /// The sequence and jam references of a byte, `None` when a reserved bit is set or one is
    /// undefined.
    pub(super) fn references(byte: U7) -> Option<(RunReference, JamReference)> {
        let bits = Bits::new(byte);
        if bits.is_set(3) || bits.is_set(7) {
            return None;
        }
        Some((
            RunReference::new(bits.field(0, 3))?,
            JamReference::new(bits.field(4, 3))?,
        ))
    }
}
