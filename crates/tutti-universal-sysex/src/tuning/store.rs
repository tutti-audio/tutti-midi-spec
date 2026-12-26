//! What a receiver stores of the MIDI Tuning Standard: the tuning programs, and each
//! channel's Scale/Octave offsets.
//!
//! A key's tuning is its **offset** from equal temperament, in semitones: the stored word's
//! pitch ([`FrequencyData::pitch`], semitones above note 0) minus the key number, plus the
//! channel's Scale/Octave offset for the key's pitch class ([`Store::offset`]). Nothing here
//! is in Hz, so the reference (A440 at note 69) is the Master Tuning's alone. Which sounding
//! notes follow a change, and which channels take no key tuning, are the receiver's to decide
//! (`receiver::Receiver`, behind the `receiver` feature).
//!
//! # What is stored
//!
//! Each program is a table of 128 words and a 16-character name. A dump stores both; a
//! Single Note Tuning Change keeps the name; a program no dump has named has
//! [`Name::BLANK`].
//!
//! MTS asks for 128 tuning programs as a maximum: an instrument may have fewer, and ignores a
//! Tuning Program or Bank number it has none for. So the capacity is a [`Capacity`], banks and
//! programs a bank, chosen when the [`Store`] is made (default one bank of 128 programs,
//! 64 KiB of tables: the specification's temporary copies of tuning tables are one 512-byte
//! table a program here). A message for a bank or program beyond it changes nothing and is
//! counted ([`Store::losses`]).
//!
//! Every program starts as equal temperament (RP-020: the initial tuning is equal
//! temperament, in Bank 0H and Preset 0H). A message with no bank byte (the original Bulk
//! Tuning Dump and Single Note Tuning Change) is for bank 0: the specification gives it no
//! bank to name.
//!
//! The Scale/Octave offsets are per channel, not per program: the message offsets the tuning
//! from the currently selected preset, and each message offsets from the original preset, not
//! from the modified tuning, so a message replaces the channel's twelve offsets.

use alloc::boxed::Box;
use alloc::vec;

use tutti_midi_set::Set;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::{MidiChannel, U7};
use tutti_music::PitchClass;
use tutti_units::{Cents, Losses, Semitones, Unit};

use super::{FrequencyData, KeyChanges, KeyTable, Name, NonRealTime, RealTime};

/// A count of tuning banks, or of programs in a bank: 1 to 128, since a bank and a program
/// are 7-bit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(what = "within 1..=128", valid = |raw| raw >= 1 && raw <= 128))]
pub struct Count(u8);

/// How many tuning banks, and programs a bank, a [`Store`] has room for.
///
/// With `serde` it saves as its two counts, each read back through [`Count`]'s check, and a count
/// left out is that of [`DEFAULT`](Capacity::DEFAULT).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct Capacity {
    banks: Count,
    programs: Count,
}

impl Capacity {
    /// One bank of all 128 programs.
    pub const DEFAULT: Self = Self::new(Count::new(1).unwrap(), Count::new(128).unwrap());

    /// `banks` banks of `programs` programs each.
    #[must_use]
    pub const fn new(banks: Count, programs: Count) -> Self {
        Self { banks, programs }
    }

    /// The number of banks.
    #[must_use]
    pub const fn banks(self) -> Count {
        self.banks
    }

    /// The number of programs in a bank.
    #[must_use]
    pub const fn programs(self) -> Count {
        self.programs
    }
}

impl Default for Capacity {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// A tuning bank or program there is no room for ([`Capacity`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("no tuning program {} in bank {}", .program.get(), .bank.get())]
pub struct NoSuchTuning {
    /// The bank asked for.
    pub bank: U7,
    /// The program asked for.
    pub program: U7,
}

/// What a message changed in a [`Store`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Changed {
    /// The keys of one tuning program.
    Program {
        /// Its bank.
        bank: U7,
        /// The program.
        program: U7,
    },
    /// The Scale/Octave offsets of these channels.
    Channels(Set<MidiChannel>),
}

/// The offsets of a Scale/Octave message, C to B, as `offset` reads each class.
fn twelve(offset: impl Fn(PitchClass) -> Cents) -> [Semitones; 12] {
    PitchClass::ALL.map(|class| offset(class).to_semitones())
}

/// The table a Scale/Octave Tuning Dump stores: equal temperament with the offsets on each
/// pitch class.
fn octave_table(offsets: [Semitones; 12]) -> KeyTable {
    let mut table = KeyTable::equal_temperament();
    for k in 0..128u8 {
        let key = NoteNumber::from(U7::masked(k));
        let offset = offsets[usize::from(k % 12)];
        table.set(
            key,
            FrequencyData::nearest(Semitones::new(f64::from(k)) + offset),
        );
    }
    table
}

/// The tuning programs and the channels' Scale/Octave offsets. See the module docs.
///
/// All of it is allocated in [`new`](Self::new); nothing else allocates.
///
/// ```
/// use tutti_midi1::channel_voice::NoteNumber;
/// use tutti_midi1::{MidiChannel, U7};
/// use tutti_universal_sysex::tuning::{Capacity, KeyTable, Store};
///
/// let store = Store::new(Capacity::DEFAULT);
/// assert_eq!(store.table(U7::MIN, U7::MIN), Some(&KeyTable::equal_temperament()));
/// let key = NoteNumber::new(60).unwrap();
/// assert_eq!(store.offset(U7::MIN, U7::MIN, MidiChannel::MIN, key).get(), 0.0);
/// ```
#[derive(Clone, Debug)]
pub struct Store {
    capacity: Capacity,
    /// `banks * programs` tables, a bank's programs together.
    tables: Box<[KeyTable]>,
    /// Each table's name.
    names: Box<[Name]>,
    /// Each channel's Scale/Octave offsets, C to B.
    offsets: [[Semitones; 12]; 16],
    /// Messages for a bank or program there is no room for.
    refused: Losses,
}

impl Store {
    /// Every program in equal temperament and no channel offset.
    #[must_use]
    pub fn new(capacity: Capacity) -> Self {
        let n = usize::from(capacity.banks.get()) * usize::from(capacity.programs.get());
        Self {
            capacity,
            tables: vec![KeyTable::equal_temperament(); n].into_boxed_slice(),
            names: vec![Name::BLANK; n].into_boxed_slice(),
            offsets: [[Semitones::new(0.0); 12]; 16],
            refused: Losses::ZERO,
        }
    }

    /// Takes every table, name and channel offset of `from`, keeping what was
    /// [refused](Self::losses) here. `false`, and nothing changes, when `from` has another
    /// [`Capacity`]. It does not allocate.
    #[cfg(feature = "receiver")]
    #[must_use]
    pub(crate) fn restore(&mut self, from: &Self) -> bool {
        let Self {
            capacity,
            tables,
            names,
            offsets,
            refused: _,
        } = from;
        if *capacity != self.capacity {
            return false;
        }
        self.tables.copy_from_slice(tables);
        self.names.copy_from_slice(names);
        self.offsets = *offsets;
        true
    }

    /// The room it was made with.
    #[must_use]
    pub fn capacity(&self) -> Capacity {
        self.capacity
    }

    /// The messages [refused](Losses::refused) for a bank or program there is no room for,
    /// which changed nothing (MTS: such a message is ignored).
    #[must_use]
    pub fn losses(&self) -> Losses {
        self.refused
    }

    fn has_bank(&self, bank: U7) -> bool {
        bank.get() < self.capacity.banks.get()
    }

    fn has_program(&self, program: U7) -> bool {
        program.get() < self.capacity.programs.get()
    }

    /// Whether a Tuning Bank Select (RPN 4) of `bank` can be taken; a refusal is counted.
    pub fn select_bank(&mut self, bank: U7) -> bool {
        let has = self.has_bank(bank);
        if !has {
            self.refused += Losses::refused(1);
        }
        has
    }

    /// Whether a Tuning Program Select (RPN 3) of `program` can be taken; a refusal is
    /// counted.
    pub fn select_program(&mut self, program: U7) -> bool {
        let has = self.has_program(program);
        if !has {
            self.refused += Losses::refused(1);
        }
        has
    }

    fn index(&self, bank: U7, program: U7) -> Option<usize> {
        (self.has_bank(bank) && self.has_program(program)).then(|| {
            usize::from(bank.get()) * usize::from(self.capacity.programs.get())
                + usize::from(program.get())
        })
    }

    /// The table of `program` of `bank`, if there is room for it.
    #[must_use]
    pub fn table(&self, bank: U7, program: U7) -> Option<&KeyTable> {
        self.index(bank, program).map(|i| &self.tables[i])
    }

    /// The name of `program` of `bank`, if there is room for it.
    #[must_use]
    pub fn name(&self, bank: U7, program: U7) -> Option<Name> {
        self.index(bank, program).map(|i| self.names[i])
    }

    /// Names `program` of `bank`: the name a dump of it carries.
    ///
    /// # Errors
    ///
    /// [`NoSuchTuning`] when there is no room for that bank or program. It is not counted, the
    /// caller has it.
    pub fn set_name(&mut self, bank: U7, program: U7, name: Name) -> Result<(), NoSuchTuning> {
        let i = self
            .index(bank, program)
            .ok_or(NoSuchTuning { bank, program })?;
        self.names[i] = name;
        Ok(())
    }

    /// The name and table a dump request for `program` of `bank` is answered with: each key's
    /// stored word, or equal temperament's for a "no change" word, which is the pitch the key
    /// plays. `None`, counted, when there is no room for that bank or program.
    #[cfg(feature = "receiver")]
    pub(crate) fn requested(&mut self, bank: U7, program: U7) -> Option<(Name, KeyTable)> {
        let Some(i) = self.index(bank, program) else {
            self.refused += Losses::refused(1);
            return None;
        };
        let mut table = KeyTable::equal_temperament();
        for (key, &word) in (0..).map_while(NoteNumber::new).zip(self.tables[i].words()) {
            table.set(key, word);
        }
        Some((self.names[i], table))
    }

    /// The table of `bank` and `program`, to change; counted when there is none.
    fn table_mut(&mut self, bank: U7, program: U7) -> Option<&mut KeyTable> {
        let Some(i) = self.index(bank, program) else {
            self.refused += Losses::refused(1);
            return None;
        };
        Some(&mut self.tables[i])
    }

    /// Replaces the table of `program` of `bank`: the instrument's initial tunings, or a
    /// host's. Its name is [`Name::BLANK`] until [`set_name`](Self::set_name) gives it one.
    ///
    /// # Errors
    ///
    /// [`NoSuchTuning`] when there is no room for that bank or program. It is not counted, the
    /// caller has it.
    pub fn set_table(
        &mut self,
        bank: U7,
        program: U7,
        table: KeyTable,
    ) -> Result<(), NoSuchTuning> {
        let i = self
            .index(bank, program)
            .ok_or(NoSuchTuning { bank, program })?;
        self.tables[i] = table;
        self.names[i] = Name::BLANK;
        Ok(())
    }

    /// Sets every channel's Scale/Octave offsets to none.
    pub fn clear_offsets(&mut self) {
        self.offsets = [[Semitones::new(0.0); 12]; 16];
    }

    /// How far `key` sounds from its equal-tempered pitch on `channel`, which has `bank` and
    /// `program` selected: the stored word's offset (none for a "no change" word or a program
    /// there is no room for) plus the channel's Scale/Octave offset.
    #[must_use]
    pub fn offset(
        &self,
        bank: U7,
        program: U7,
        channel: MidiChannel,
        key: NoteNumber,
    ) -> Semitones {
        self.program_offset(bank, program, key) + self.scale_octave_offset(channel, key)
    }

    /// The tuning program's part of [`offset`](Self::offset): how far the word `program` of
    /// `bank` stores for `key` is from the key's equal-tempered pitch. 0 for a "no change"
    /// word or a program there is no room for.
    #[must_use]
    pub fn program_offset(&self, bank: U7, program: U7, key: NoteNumber) -> Semitones {
        self.table(bank, program)
            .and_then(|t| t.get(key).pitch())
            .map_or(Semitones::new(0.0), |pitch| {
                pitch - Semitones::new(f64::from(key.get()))
            })
    }

    /// The Scale/Octave part of [`offset`](Self::offset): the offset of `key`'s pitch class on
    /// `channel`.
    #[must_use]
    pub fn scale_octave_offset(&self, channel: MidiChannel, key: NoteNumber) -> Semitones {
        self.offsets[channel.index()][usize::from(key.get() % 12)]
    }

    /// Stores what a Real Time message carries, and says what changed, so the receiver can
    /// move the sounding notes it reaches. `None` if it stored nothing.
    pub fn apply_real_time(&mut self, message: &RealTime) -> Option<Changed> {
        match message {
            // The form with no bank byte is for bank 0.
            RealTime::NoteChange { program, changes } => {
                self.change_keys(U7::MIN, *program, changes)
            }
            RealTime::SingleNoteTuningChangeWithBank(change) => {
                self.change_keys(change.bank, change.program, &change.changes)
            }
            RealTime::ScaleOctaveTuning1Byte(tuning) => {
                Some(self.set_offsets(tuning.channels, twelve(|c| tuning.offsets.offset(c))))
            }
            RealTime::ScaleOctaveTuning2Byte(tuning) => {
                Some(self.set_offsets(tuning.channels, twelve(|c| tuning.offsets.offset(c))))
            }
        }
    }

    /// Stores what a Non-Real Time message carries, which moves no sounding note (CA-020,
    /// CA-021). `None` if it stored nothing: a Bulk Tuning Dump Request asks for a reply,
    /// which is not the store's.
    pub fn apply_non_real_time(&mut self, message: &NonRealTime) -> Option<Changed> {
        match message {
            NonRealTime::BulkTuningDumpRequest { .. }
            | NonRealTime::BulkTuningDumpRequestBank { .. } => None,
            NonRealTime::BulkDumpReply {
                program,
                name,
                table,
            } => self.dump(U7::MIN, *program, *name, table),
            NonRealTime::KeyBasedTuningDump {
                bank,
                program,
                name,
                table,
            } => self.dump(*bank, *program, *name, table),
            NonRealTime::ScaleOctaveTuningDump1Byte {
                bank,
                program,
                name,
                offsets,
            } => self.octave_dump(*bank, *program, *name, twelve(|c| offsets.offset(c))),
            NonRealTime::ScaleOctaveTuningDump2Byte {
                bank,
                program,
                name,
                offsets,
            } => self.octave_dump(*bank, *program, *name, twelve(|c| offsets.offset(c))),
            NonRealTime::SingleNoteTuningChangeWithBank(change) => {
                self.change_keys(change.bank, change.program, &change.changes)
            }
            NonRealTime::ScaleOctaveTuning1Byte(tuning) => {
                Some(self.set_offsets(tuning.channels, twelve(|c| tuning.offsets.offset(c))))
            }
            NonRealTime::ScaleOctaveTuning2Byte(tuning) => {
                Some(self.set_offsets(tuning.channels, twelve(|c| tuning.offsets.offset(c))))
            }
        }
    }

    /// A dump stores its name and its 128 words; a "no change" word leaves the key as it was.
    fn dump(&mut self, bank: U7, program: U7, name: Name, table: &KeyTable) -> Option<Changed> {
        let stored = self.table_mut(bank, program)?;
        for (key, &word) in (0..).map_while(NoteNumber::new).zip(table.words()) {
            stored.set(key, word);
        }
        self.set_name(bank, program, name).ok()?;
        Some(Changed::Program { bank, program })
    }

    fn octave_dump(
        &mut self,
        bank: U7,
        program: U7,
        name: Name,
        offsets: [Semitones; 12],
    ) -> Option<Changed> {
        *self.table_mut(bank, program)? = octave_table(offsets);
        self.set_name(bank, program, name).ok()?;
        Some(Changed::Program { bank, program })
    }

    /// Scale/Octave Tuning replaces the offsets of each channel it names.
    fn set_offsets(&mut self, channels: Set<MidiChannel>, offsets: [Semitones; 12]) -> Changed {
        for channel in channels.iter() {
            self.offsets[channel.index()] = offsets;
        }
        Changed::Channels(channels)
    }

    /// A Single Note Tuning Change: the table's keys take their words.
    fn change_keys(&mut self, bank: U7, program: U7, changes: &KeyChanges) -> Option<Changed> {
        let stored = self.table_mut(bank, program)?;
        for change in changes.as_slice() {
            stored.set(change.key, change.frequency);
        }
        Some(Changed::Program { bank, program })
    }
}

#[cfg(test)]
mod tests;
