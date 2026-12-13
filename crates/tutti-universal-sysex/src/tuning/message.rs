//! [`OctaveOffsets`] and [`TuningMessage`]: the messages of sub-ID#1 `08`.

use tutti_midi_set::MidiSet;
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_music::PitchClass;
use tutti_units::Cents;

use super::frequency::FRACTION_STEPS;
use super::{KeyChanges, KeyTable, TuningName};
use crate::universal::Timing;

/// The twelve offsets of a Scale/Octave Tuning message, C to B, in the form the
/// wire gave them (CA-021: a single octave calibrated in small fractions of an
/// equal-tempered half-step).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum OctaveOffsets {
    /// The 1-byte form: `00` is -64 cents, `40` is 0 and `7F` is +63, a cent a
    /// step.
    Cents([U7; 12]),
    /// The 2-byte form (the first byte the most significant): `00 00` is -100
    /// cents, `40 00` is 0, `7F 7F` is +100 (200 cents divided by 16,384, 0.012207 cents a step).
    Fine([U14; 12]),
}

impl OctaveOffsets {
    /// No offset: equal temperament, in the 1-byte form.
    pub const ZERO: Self = Self::Cents([U7::new(0x40).unwrap(); 12]);

    /// The offset of `class`, in cents.
    #[must_use]
    pub fn offset(&self, class: PitchClass) -> Cents {
        // The twelve offsets run C to B, the order of `semitones_above_c`.
        let index = usize::from(class.semitones_above_c());
        match self {
            Self::Cents(bytes) => Cents::new(f64::from(bytes[index].get()) - 64.0),
            Self::Fine(words) => Cents::new(
                (f64::from(words[index].get()) - 8192.0) * 200.0 / f64::from(FRACTION_STEPS),
            ),
        }
    }
}

/// A MIDI Tuning Standard message (sub-ID#1 `08`).
///
/// A message that has no bank byte on the wire (the original Bulk Tuning Dump,
/// Request and Single Note Tuning Change) has `bank: None`.
// Copy, and read on the audio thread: boxing the table or the changes would allocate there.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TuningMessage {
    /// Bulk Tuning Dump Request (`08 00`) or its bank form (`08 03`): the
    /// receiving instrument answers with the bulk tuning dump.
    DumpRequest {
        /// The bank, if the message names one.
        bank: Option<U7>,
        /// The tuning program.
        program: U7,
    },
    /// Bulk Tuning Dump (`08 01`) or Key-Based Tuning Dump (`08 04`): all 128
    /// keys.
    KeyDump {
        /// The bank, if the message names one (`08 04`).
        bank: Option<U7>,
        /// The tuning program.
        program: U7,
        /// The tuning's name.
        name: TuningName,
        /// Its 128 words.
        table: KeyTable,
    },
    /// Scale/Octave Tuning Dump, 1 byte (`08 05`) or 2 byte (`08 06`).
    OctaveDump {
        /// The bank.
        bank: U7,
        /// The tuning program.
        program: U7,
        /// The tuning's name.
        name: TuningName,
        /// The twelve offsets.
        offsets: OctaveOffsets,
    },
    /// Single Note Tuning Change, non-real time (`08 07`): the tuning changes
    /// and sounding notes keep their pitch. It names its bank; the bankless
    /// form is real time ([`RealTimeNoteChange`](Self::RealTimeNoteChange)).
    ///
    /// ```compile_fail,E0308
    /// use tutti_universal_sysex::{KeyChanges, TuningMessage};
    /// use tutti_midi1::U7;
    ///
    /// let _ = TuningMessage::NoteChange {
    ///     bank: None,
    ///     program: U7::new(0).unwrap(),
    ///     changes: KeyChanges::new(),
    /// };
    /// ```
    NoteChange {
        /// The bank.
        bank: U7,
        /// The tuning program.
        program: U7,
        /// The keys and their words.
        changes: KeyChanges,
    },
    /// Single Note Tuning Change, real time (`08 02`, or `08 07` with a bank):
    /// sounding notes follow.
    RealTimeNoteChange {
        /// The bank, if the message names one (`08 07`).
        bank: Option<U7>,
        /// The tuning program.
        program: U7,
        /// The keys and their words.
        changes: KeyChanges,
    },
    /// Scale/Octave Tuning, 1 byte (`08 08`) or 2 byte (`08 09`), real time or
    /// non-real time: offsets for the channels `channels` names.
    OctaveTuning {
        /// Whether sounding notes follow.
        timing: Timing,
        /// The channels it is for.
        channels: MidiSet<MidiChannel>,
        /// The twelve offsets.
        offsets: OctaveOffsets,
    },
}
