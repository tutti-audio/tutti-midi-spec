//! The messages of sub-ID#1 `08`: the rows of CA-020's sub-ID#2 table, by class.

use tutti_midi_set::Set;
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_music::PitchClass;
use tutti_units::Cents;

use super::frequency::FRACTION_STEPS;
use super::{KeyChanges, KeyTable, Name};

/// The twelve offsets of a Scale/Octave Tuning message or dump, C to B, as they appear in the message (CA-021: a single octave calibrated in small fractions of an equal-tempered half-step):
/// `Offsets<U7>` is the 1-byte form and `Offsets<U14>` the 2-byte form.
///
/// Specification: CA-021, section "SCALE/OCTAVE TUNING 1-BYTE FORM".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Offsets<T>(pub [T; 12]);

impl Offsets<U7> {
    /// No offset: equal temperament.
    pub const ZERO: Self = Self([U7::new(0x40).unwrap(); 12]);

    /// The offset of `class`, in cents: `00` is -64 cents, `40` is 0 and `7F` is +63, a cent a
    /// step.
    #[must_use]
    pub fn offset(&self, class: PitchClass) -> Cents {
        // The twelve offsets run C to B, the order of `semitones_above_c`.
        let index = usize::from(class.semitones_above_c());
        Cents::new(f64::from(self.0[index].get()) - 64.0)
    }
}

impl Offsets<U14> {
    /// No offset: equal temperament.
    pub const ZERO: Self = Self([U14::new(0x2000).unwrap(); 12]);

    /// The offset of `class`, in cents: `00 00` is -100 cents, `40 00` is 0, `7F 7F` is +100 (200
    /// cents divided by 16,384, 0.012207 cents a step).
    #[must_use]
    pub fn offset(&self, class: PitchClass) -> Cents {
        let index = usize::from(class.semitones_above_c());
        Cents::new((f64::from(self.0[index].get()) - 8192.0) * 200.0 / f64::from(FRACTION_STEPS))
    }
}

/// Single Note Tuning Change with Bank Select (`08 07`, both classes): the bank and tuning program
/// whose keys change, and the changes.
///
/// The row always names its bank:
///
/// ```compile_fail,E0308
/// use tutti_midi1::U7;
/// use tutti_universal_sysex::tuning::{SingleNoteTuningChangeBank, KeyChanges};
///
/// let _ = SingleNoteTuningChangeBank { bank: None, program: U7::new(0).unwrap(), changes: KeyChanges::new() };
/// ```
///
/// and the non-real-time class has no bankless Single Note Tuning Change; that form is real time
/// ([`RealTime::NoteChange`]):
///
/// ```compile_fail,E0599
/// use tutti_universal_sysex::tuning::NonRealTime;
///
/// let _ = NonRealTime::NoteChange;
/// ```
///
/// Specification: MIDI Tuning Updated Specification, section "SINGLE NOTE TUNING CHANGE (REAL-TIME) (BANK)".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SingleNoteTuningChangeBank {
    /// The bank.
    pub bank: U7,
    /// The tuning program.
    pub program: U7,
    /// The keys and their words.
    pub changes: KeyChanges,
}

/// Scale/Octave Tuning (`08 08` and `08 09`, both classes): offsets for the channels `channels`
/// names, in the width `T` of the row.
///
/// Specification: CA-021, section "SCALE/OCTAVE TUNING 1-BYTE FORM".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ScaleOctave<T> {
    /// The channels it is for.
    pub channels: Set<MidiChannel>,
    /// The twelve offsets.
    pub offsets: Offsets<T>,
}

/// A Non-Real Time MIDI Tuning Standard message (`7E`, sub-ID#1 `08`): one variant per row of
/// CA-020's sub-ID#2 table that class has. A setup message: sounding notes keep their pitch and
/// the next Note On has the tuning.
// Copy, and read on the audio thread: boxing the table or the changes would allocate there.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NonRealTime {
    /// Bulk Tuning Dump Request (`08 00`): the receiving instrument answers with the Bulk Tuning
    /// Dump Reply.
    BulkTuningDumpRequest {
        /// The tuning program.
        program: U7,
    },
    /// Bulk Tuning Dump Reply (`08 01`): all 128 keys.
    BulkDumpReply {
        /// The tuning program.
        program: U7,
        /// The tuning's name.
        name: Name,
        /// Its 128 words.
        table: KeyTable,
    },
    /// Bulk Tuning Dump Request (Bank) (`08 03`).
    BulkTuningDumpRequestBank {
        /// The bank.
        bank: U7,
        /// The tuning program.
        program: U7,
    },
    /// Key-Based Tuning Dump (`08 04`): all 128 keys of a bank's program.
    KeyBasedTuningDump {
        /// The bank.
        bank: U7,
        /// The tuning program.
        program: U7,
        /// The tuning's name.
        name: Name,
        /// Its 128 words.
        table: KeyTable,
    },
    /// Scale/Octave Tuning Dump, 1 byte (`08 05`).
    ScaleOctaveTuningDump1Byte {
        /// The bank.
        bank: U7,
        /// The tuning program.
        program: U7,
        /// The tuning's name.
        name: Name,
        /// The twelve offsets.
        offsets: Offsets<U7>,
    },
    /// Scale/Octave Tuning Dump, 2 byte (`08 06`).
    ScaleOctaveTuningDump2Byte {
        /// The bank.
        bank: U7,
        /// The tuning program.
        program: U7,
        /// The tuning's name.
        name: Name,
        /// The twelve offsets.
        offsets: Offsets<U14>,
    },
    /// Single Note Tuning Change with Bank Select (`08 07`).
    SingleNoteTuningChangeWithBank(SingleNoteTuningChangeBank),
    /// Scale/Octave Tuning, 1 byte (`08 08`).
    ScaleOctaveTuning1Byte(ScaleOctave<U7>),
    /// Scale/Octave Tuning, 2 byte (`08 09`).
    ScaleOctaveTuning2Byte(ScaleOctave<U14>),
}

/// A Real Time MIDI Tuning Standard message (`7F`, sub-ID#1 `08`): one variant per row of CA-020's
/// sub-ID#2 table that class has. Sounding notes follow the change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RealTime {
    /// Note Change (`08 02`): the Single Note Tuning Change without a bank.
    NoteChange {
        /// The tuning program.
        program: U7,
        /// The keys and their words.
        changes: KeyChanges,
    },
    /// Single Note Tuning Change with Bank Select (`08 07`).
    SingleNoteTuningChangeWithBank(SingleNoteTuningChangeBank),
    /// Scale/Octave Tuning, 1 byte (`08 08`).
    ScaleOctaveTuning1Byte(ScaleOctave<U7>),
    /// Scale/Octave Tuning, 2 byte (`08 09`).
    ScaleOctaveTuning2Byte(ScaleOctave<U14>),
}
