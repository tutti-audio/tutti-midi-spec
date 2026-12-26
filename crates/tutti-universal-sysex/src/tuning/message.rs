//! The tuning messages (sub-ID#1 `08`): the rows of CA-020's sub-ID#2 table, by class.

use tutti_midi_set::Set;
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_music::PitchClass;
use tutti_units::Cents;

use super::frequency::FRACTION_STEPS;
use super::{KeyChanges, KeyTable, Name};

/// How much to raise or lower each of the twelve note names, C to B.
///
/// `Offsets<U7>` is the 1-byte form and `Offsets<U14>` the finer 2-byte form. The values are as
/// they appear in the message (CA-021); [`offset`](Offsets::offset) reads them in cents (hundredths
/// of a semitone).
///
/// # Examples
///
/// Lower every E by 14 cents, as in a just major third:
///
/// ```
/// use tutti_midi1::U7;
/// use tutti_music::PitchClass;
/// use tutti_universal_sysex::tuning::Offsets;
///
/// let mut offsets = Offsets::<U7>::ZERO;
/// offsets.0[4] = U7::new(64 - 14).unwrap(); // E is the fifth name from C
/// assert_eq!(offsets.offset(PitchClass::ALL[4]).get(), -14.0);
/// assert_eq!(offsets.offset(PitchClass::ALL[0]).get(), 0.0);
/// ```
///
/// Specification: CA-021, section "SCALE/OCTAVE TUNING 1-BYTE FORM".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Offsets<T>(pub [T; 12]);

impl Offsets<U7> {
    /// No change: equal temperament.
    pub const ZERO: Self = Self([U7::new(0x40).unwrap(); 12]);

    /// Returns the offset of `class` in cents: `00` is -64, `40` is 0 and `7F` is +63, a cent a
    /// step.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn offset(&self, class: PitchClass) -> Cents {
        // The twelve offsets run C to B, the order of `semitones_above_c`.
        let index = usize::from(class.semitones_above_c());
        Cents::new(f64::from(self.0[index].get()) - 64.0)
    }
}

impl Offsets<U14> {
    /// No change: equal temperament.
    pub const ZERO: Self = Self([U14::CENTER; 12]);

    /// Returns the offset of `class` in cents: `00 00` is -100, `40 00` is 0 and `7F 7F` is +100,
    /// in steps of 0.012207 cents (200 cents over 16,384).
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn offset(&self, class: PitchClass) -> Cents {
        let index = usize::from(class.semitones_above_c());
        Cents::new((f64::from(self.0[index].get()) - 8192.0) * 200.0 / f64::from(FRACTION_STEPS))
    }
}

/// Retuning single keys of a program in a bank (`08 07`, both classes).
///
/// The message always names its bank:
///
/// ```compile_fail,E0308
/// use tutti_midi1::U7;
/// use tutti_universal_sysex::tuning::{SingleNoteTuningChangeBank, KeyChanges};
///
/// let _ = SingleNoteTuningChangeBank { bank: None, program: U7::new(0).unwrap(), changes: KeyChanges::new() };
/// ```
///
/// The form with no bank is Real Time only ([`RealTime::NoteChange`]):
///
/// ```compile_fail,E0599
/// use tutti_universal_sysex::tuning::NonRealTime;
///
/// let _ = NonRealTime::NoteChange;
/// ```
///
/// Specification: MIDI Tuning Updated Specification, section "SINGLE NOTE TUNING CHANGE
/// (REAL-TIME) (BANK)".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SingleNoteTuningChangeBank {
    /// The bank.
    pub bank: U7,
    /// The tuning program.
    pub program: U7,
    /// The keys and their new pitches.
    pub changes: KeyChanges,
}

/// Nudging the twelve note names on some channels (Scale/Octave Tuning, `08 08` and `08 09`,
/// both classes). `T` is the width of the offsets.
///
/// Specification: CA-021, section "SCALE/OCTAVE TUNING 1-BYTE FORM".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ScaleOctave<T> {
    /// The channels it applies to.
    pub channels: Set<MidiChannel>,
    /// The offset of each note name.
    pub offsets: Offsets<T>,
}

/// A tuning message set up ahead of the notes (`7E`, sub-ID#1 `08`).
///
/// Notes that are sounding keep their pitch; the next Note On has the new tuning. There is one
/// variant per row of CA-020's sub-ID#2 table that this class has.
// Copy, and read on the audio thread: boxing the table or the changes would allocate there.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NonRealTime {
    /// Asking for a whole tuning program (`08 00`); the instrument answers with a Bulk Tuning Dump.
    BulkTuningDumpRequest {
        /// Which tuning program.
        program: U7,
    },
    /// A whole tuning (`08 01`, Bulk Tuning Dump Reply).
    BulkDumpReply {
        /// The tuning program.
        program: U7,
        /// The tuning's name.
        name: Name,
        /// Its 128 words.
        table: KeyTable,
    },
    /// Asking for a program of a bank (`08 03`).
    BulkTuningDumpRequestBank {
        /// The bank.
        bank: U7,
        /// The tuning program.
        program: U7,
    },
    /// A whole tuning of a bank's program (`08 04`, Key-Based Tuning Dump).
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
    /// A stored scale, coarse form (`08 05`).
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
    /// A stored scale, fine form (`08 06`).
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
    /// Retuning single keys (`08 07`).
    SingleNoteTuningChangeWithBank(SingleNoteTuningChangeBank),
    /// Scale/Octave Tuning, coarse form (`08 08`).
    ScaleOctaveTuning1Byte(ScaleOctave<U7>),
    /// Scale/Octave Tuning, fine form (`08 09`).
    ScaleOctaveTuning2Byte(ScaleOctave<U14>),
}

/// A tuning message to apply at once (`7F`, sub-ID#1 `08`): sounding notes follow the change.
///
/// There is one variant per row of CA-020's sub-ID#2 table that this class has.
///
/// # Examples
///
/// Retune key 60 of program 0 while it sounds:
///
/// ```
/// use tutti_midi1::U7;
/// use tutti_midi1::channel_voice::NoteNumber;
/// use tutti_universal_sysex::tuning::{FrequencyData, KeyChange, KeyChanges, RealTime};
/// use tutti_universal_sysex::universal;
/// use tutti_universal_sysex::{Addressed, Recipient, Universal};
///
/// let key = NoteNumber::new(60).unwrap();
/// let mut changes = KeyChanges::new();
/// let frequency = FrequencyData::equal_tempered(NoteNumber::new(61).unwrap());
/// changes.push_within_capacity(KeyChange { key, frequency }).unwrap();
/// let message = Addressed {
///     device_id: Recipient::AllCall,
///     message: Universal::RealTime(universal::RealTime::MidiTuningStandard(
///         RealTime::NoteChange { program: U7::MIN, changes },
///     )),
/// };
/// let bytes: Vec<u8> = message.payload().as_slice().iter().map(|byte| byte.get()).collect();
/// assert_eq!(bytes, [0x7F, 0x7F, 0x08, 0x02, 0x00, 1, 60, 61, 0, 0]);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RealTime {
    /// Retuning single keys, with no bank (`08 02`, Single Note Tuning Change).
    NoteChange {
        /// The tuning program.
        program: U7,
        /// The keys and their words.
        changes: KeyChanges,
    },
    /// Retuning single keys of a bank's program (`08 07`).
    SingleNoteTuningChangeWithBank(SingleNoteTuningChangeBank),
    /// Scale/Octave Tuning, coarse form (`08 08`).
    ScaleOctaveTuning1Byte(ScaleOctave<U7>),
    /// Scale/Octave Tuning, fine form (`08 09`).
    ScaleOctaveTuning2Byte(ScaleOctave<U14>),
}
