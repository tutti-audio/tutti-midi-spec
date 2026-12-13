//! GENERATOR COMMAND, GENERATOR SET UP and their tally: the time code generator's fields
//! (RP-013, Commands and Information Fields according to Type: Generator).

use tutti_midi_derive::WireEnum;
use tutti_midi1::U7;

use super::MmcCommandSuccess;
use super::values::MmcName;
use crate::bits::Bits;

/// The action of GENERATOR COMMAND (`4A`, RP-013 p.31) and the command
/// GENERATOR COMMAND TALLY reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum GeneratorAction {
    /// `00`.
    #[wire(0x00)]
    Stop,
    /// `01`: run, frame locked as the set up says.
    #[wire(0x01)]
    Run,
    /// `02`: copy or jam the source time code.
    #[wire(0x02)]
    CopyJam,
}

/// GENERATOR COMMAND TALLY (`5B`, RP-013 p.68).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GeneratorTally {
    /// The most recent command.
    pub command: GeneratorAction,
    /// `c`: the external frame sync reference was lost.
    pub frame_sync_lost: bool,
    /// `b`: the source time code was lost during copy or jam.
    pub source_lost: bool,
    /// How the command fared.
    pub success: MmcCommandSuccess,
}

/// The frame sync reference for run mode (`nnn` of GENERATOR SET UP, RP-013 p.68).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum RunReference {
    /// `000`: internal crystal, standard.
    #[wire(0)]
    Standard,
    /// `001`: a locally defined external frame reference.
    #[wire(1)]
    External,
    /// `010`: internal crystal, drop A.
    #[wire(2)]
    DropA,
    /// `011`: internal crystal, drop B.
    #[wire(3)]
    DropB,
    /// `111`: as locally defined (write only).
    #[wire(7)]
    Local,
}

/// The frame sync reference for copy or jam (`yyy` of GENERATOR SET UP, RP-013 p.68).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum JamReference {
    /// `000`: the time code source's frame edges.
    #[wire(0)]
    SourceFrameEdges,
    /// `001`: a locally defined external frame reference.
    #[wire(1)]
    External,
    /// `111`: as locally defined (write only).
    #[wire(7)]
    Local,
}

/// The copy or jam mode of GENERATOR SET UP (RP-013 p.68).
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
pub struct GeneratorSetUp {
    /// The reference for run mode.
    pub run: RunReference,
    /// The reference for copy or jam mode.
    pub jam: JamReference,
    /// The source of copy or jam: `01` selected time code, `02` selected
    /// master code, `7F` as defined locally.
    pub source: MmcName,
    /// What a vanished source does to the generator.
    pub mode: JamMode,
}

impl GeneratorTally {
    /// The status byte: `0 0 c b 0 sss` with the sync flag in bit 5 and the source flag in bit 4.
    pub(super) fn status(self) -> U7 {
        Bits::zero()
            .with_flag(5, self.frame_sync_lost)
            .with_flag(4, self.source_lost)
            .with_field(0, 3, self.success.get())
            .byte()
    }

    /// The flags and success of a status byte, `None` when a reserved bit is set.
    pub(super) fn flags(byte: U7) -> Option<(bool, bool, MmcCommandSuccess)> {
        let bits = Bits::of(byte);
        if bits.flag(3) || bits.flag(6) {
            return None;
        }
        Some((
            bits.flag(5),
            bits.flag(4),
            MmcCommandSuccess::new(bits.field(0, 3))?,
        ))
    }
}

impl GeneratorSetUp {
    /// The reference byte: the jam reference in bits 4 to 6, the run reference in bits 0 to 2.
    pub(super) fn reference(self) -> U7 {
        Bits::zero()
            .with_field(4, 3, self.jam.get())
            .with_field(0, 3, self.run.get())
            .byte()
    }

    /// The run and jam references of a byte, `None` when a reserved bit is set or one is undefined.
    pub(super) fn references(byte: U7) -> Option<(RunReference, JamReference)> {
        let bits = Bits::of(byte);
        if bits.flag(3) || bits.flag(7) {
            return None;
        }
        Some((
            RunReference::new(bits.field(0, 3))?,
            JamReference::new(bits.field(4, 3))?,
        ))
    }
}
