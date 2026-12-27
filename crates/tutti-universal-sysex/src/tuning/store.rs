//! [`Store`], what a receiver remembers of the tuning messages: the tuning programs, and each
//! channel's Scale/Octave offsets.
//!
//! A key's *offset* is how far it sounds from equal temperament, in semitones: the stored pitch
//! minus the key number, plus the channel's Scale/Octave offset for the key's note name. Nothing
//! here is in hertz, so the reference pitch (A440 at note 69) is the Master Tuning's alone. Which
//! sounding notes follow a change is the receiver's to decide (`receiver::Receiver`, feature
//! `receiver`).
//!
//! # What is stored
//!
//! Each program is a table of 128 pitches and a 16-character name. A dump stores both; a Single
//! Note Tuning Change keeps the name. A program no dump has named is [`Name::BLANK`].
//!
//! Every program starts in equal temperament (RP-020: the initial tuning, in Bank 0H and Preset
//! 0H). A message with no bank byte (the original Bulk Tuning Dump and Single Note Tuning Change)
//! is for bank 0.
//!
//! The Scale/Octave offsets belong to channels, not programs. Each message offsets from the
//! original preset, not from the modified tuning, so it replaces the channel's twelve offsets.
//!
//! # How many programs
//!
//! MTS allows up to 128 programs; an instrument may have fewer, and ignores a program or bank
//! number it has none for. You choose with a [`Capacity`]; the default is one bank of 128 programs,
//! about 64 KiB. A message for a missing bank or program changes nothing and is counted
//! ([`Store::losses`]).

use alloc::boxed::Box;
use alloc::vec;

use tutti_midi_set::Set;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::{MidiChannel, U7};
use tutti_music::PitchClass;
use tutti_units::{Cents, Losses, Semitones, Unit};

use super::{FrequencyData, KeyChanges, KeyTable, Name, NonRealTime, RealTime};

/// A number of tuning banks, or of programs in a bank: 1 to 128.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(what = "within 1..=128", valid = |raw| raw >= 1 && raw <= 128))]
pub struct Count(u8);

/// How many tuning banks, and programs in each, a [`Store`] has room for.
///
/// With `serde` it is saved as its two counts, each checked through [`Count`] when read back. A
/// count left out is that of [`DEFAULT`](Capacity::DEFAULT).
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::tuning::{Capacity, Count};
///
/// let room = Capacity::new(Count::new(2).unwrap(), Count::new(128).unwrap());
/// assert_eq!((room.banks().get(), room.programs().get()), (2, 128));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct Capacity {
    banks: Count,
    programs: Count,
}

impl Capacity {
    /// One bank of 128 programs.
    pub const DEFAULT: Self = Self::new(Count::new(1).unwrap(), Count::new(128).unwrap());

    /// Creates room for `banks` banks of `programs` programs each.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn new(banks: Count, programs: Count) -> Self {
        Self { banks, programs }
    }

    /// Returns the number of banks.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn banks(self) -> Count {
        self.banks
    }

    /// Returns the number of programs in a bank.
    ///
    /// See [the type's example](Self#examples).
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

/// A tuning bank or program there is no room for (see [`Capacity`]).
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
    /// The pitches of one tuning program.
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

/// The tuning programs and each channel's Scale/Octave offsets.
///
/// All its memory is set aside in [`new`](Self::new); nothing else allocates. See
/// [`tuning`](super) for more. A dump stores a name and 128 pitches for a program.
///
/// # Examples
///
/// A new store plays equal temperament. A real-time message retunes a key:
///
/// ```
/// use tutti_midi1::channel_voice::NoteNumber;
/// use tutti_midi1::{MidiChannel, U7};
/// use tutti_universal_sysex::tuning::{
///     Capacity, FrequencyData, KeyChange, KeyChanges, KeyTable, Name, NonRealTime, RealTime, Store,
/// };
///
/// let mut store = Store::new(Capacity::DEFAULT);
/// assert_eq!(store.table(U7::MIN, U7::MIN), Some(&KeyTable::equal_temperament()));
///
/// let key = NoteNumber::new(60).unwrap();
/// let mut changes = KeyChanges::new();
/// let frequency = FrequencyData::equal_tempered(NoteNumber::new(61).unwrap());
/// changes.push_within_capacity(KeyChange { key, frequency }).unwrap();
/// store.apply_real_time(&RealTime::NoteChange { program: U7::MIN, changes });
/// assert_eq!(store.offset(U7::MIN, U7::MIN, MidiChannel::MIN, key).get(), 1.0);
///
/// // There is one bank by default, so bank 1 is refused.
/// assert!(store.select_bank(U7::MIN));
/// assert!(!store.select_bank(U7::new(1).unwrap()));
/// assert!(store.select_program(U7::MAX));
///
/// let name = Name::new([U7::new(b'A').unwrap(); 16]);
/// assert_eq!(store.set_name(U7::MIN, U7::MIN, name), Ok(()));
/// assert_eq!(store.name(U7::MIN, U7::MIN), Some(name));
/// assert_eq!(store.program_offset(U7::MIN, U7::MIN, key).get(), 1.0);
/// assert_eq!(store.scale_octave_offset(MidiChannel::MIN, key).get(), 0.0);
///
/// // A dump stores a whole program.
/// let table = KeyTable::equal_temperament();
/// let dump = NonRealTime::BulkDumpReply { program: U7::MIN, name, table };
/// assert!(store.apply_non_real_time(&dump).is_some());
/// assert_eq!(store.program_offset(U7::MIN, U7::MIN, key).get(), 0.0);
/// ```
#[derive(Clone, Debug)]
pub struct Store {
    capacity: Capacity,
    /// `banks * programs` tables, a bank's programs together.
    tables: Box<[KeyTable]>,
    /// Each table's name.
    names: Box<[Name]>,
    /// Whether each table was stored to: each other is as [`new`](Self::new) makes it.
    stored: Box<[bool]>,
    /// Each channel's Scale/Octave offsets, C to B.
    offsets: [[Semitones; 12]; 16],
    /// Messages for a bank or program there is no room for.
    refused: Losses,
}

impl Store {
    /// Creates a store with every program in equal temperament and no channel offset.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn new(capacity: Capacity) -> Self {
        let n = usize::from(capacity.banks.get()) * usize::from(capacity.programs.get());
        Self {
            capacity,
            tables: vec![KeyTable::equal_temperament(); n].into_boxed_slice(),
            names: vec![Name::BLANK; n].into_boxed_slice(),
            offsets: [[Semitones::new(0.0); 12]; 16],
            stored: vec![false; n].into_boxed_slice(),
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
            stored,
            refused: _,
        } = from;
        if *capacity != self.capacity {
            return false;
        }
        self.tables.copy_from_slice(tables);
        self.names.copy_from_slice(names);
        self.stored.copy_from_slice(stored);
        self.offsets = *offsets;
        true
    }

    /// Makes every table, name and channel offset what [`new`](Self::new) makes them, keeping
    /// what was [refused](Self::losses). It does not allocate.
    #[cfg(feature = "receiver")]
    pub(crate) fn clear(&mut self) {
        self.clear_tunings();
        self.clear_offsets();
    }

    /// Puts every program that was stored to back to equal temperament and [`Name::BLANK`],
    /// writing no other. Says whether there was one.
    #[cfg(feature = "receiver")]
    pub(crate) fn clear_tunings(&mut self) -> bool {
        let mut cleared = false;
        let tables = self.tables.iter_mut().zip(self.names.iter_mut());
        for ((table, name), stored) in tables.zip(self.stored.iter_mut()) {
            if core::mem::take(stored) {
                *table = KeyTable::equal_temperament();
                *name = Name::BLANK;
                cleared = true;
            }
        }
        cleared
    }

    /// Returns `true` if `other` has the same tables, names and channel offsets.
    #[cfg(feature = "receiver")]
    pub(crate) fn has_same_tunings(&self, other: &Self) -> bool {
        self.tables == other.tables && self.names == other.names && self.offsets == other.offsets
    }

    /// Returns the room it was made with.
    #[must_use]
    pub fn capacity(&self) -> Capacity {
        self.capacity
    }

    /// Returns how many messages were [refused](Losses::refused) for a bank or program there is no
    /// room for. They changed nothing (MTS: such a message is ignored).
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

    /// Returns whether a Tuning Bank Select (RPN 4) of `bank` can be taken, and counts a refusal.
    ///
    /// See [the type's example](Self#examples).
    pub fn select_bank(&mut self, bank: U7) -> bool {
        let has = self.has_bank(bank);
        if !has {
            self.refused += Losses::refused(1);
        }
        has
    }

    /// Returns whether a Tuning Program Select (RPN 3) of `program` can be taken, and counts a
    /// refusal.
    ///
    /// See [the type's example](Self#examples).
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

    /// Returns the table of `program` of `bank`, or `None` if there is no room for it.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn table(&self, bank: U7, program: U7) -> Option<&KeyTable> {
        self.index(bank, program).map(|i| &self.tables[i])
    }

    /// Returns the name of `program` of `bank`, or `None` if there is no room for it.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn name(&self, bank: U7, program: U7) -> Option<Name> {
        self.index(bank, program).map(|i| self.names[i])
    }

    /// Names `program` of `bank`: the name a dump of it carries.
    ///
    /// See [the type's example](Self#examples).
    ///
    /// # Errors
    ///
    /// Returns [`NoSuchTuning`] if there is no room for that bank or program. It is not counted,
    /// since you get the error.
    pub fn set_name(&mut self, bank: U7, program: U7, name: Name) -> Result<(), NoSuchTuning> {
        let i = self
            .index(bank, program)
            .ok_or(NoSuchTuning { bank, program })?;
        self.mark(i);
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
        self.mark(i);
        Some(&mut self.tables[i])
    }

    fn mark(&mut self, i: usize) {
        if let Some(stored) = self.stored.get_mut(i) {
            *stored = true;
        }
    }

    /// Whether a table or a name was put into `program` of `bank`, by a message or by
    /// [`set_table`](Self::set_table) or [`set_name`](Self::set_name), since the store was new
    /// or a receiver last
    #[cfg_attr(
        feature = "receiver",
        doc = "[cleared its tunings](crate::receiver::Receiver::clear_tunings)."
    )]
    #[cfg_attr(not(feature = "receiver"), doc = "cleared its tunings.")]
    ///
    /// A program that was not is in equal temperament and has no name. `false` for a program
    /// there is no room for.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U7;
    /// use tutti_universal_sysex::tuning::{Capacity, KeyTable, Store};
    ///
    /// let mut store = Store::new(Capacity::DEFAULT);
    /// assert!(!store.is_stored(U7::MIN, U7::MIN));
    /// store.set_table(U7::MIN, U7::MIN, KeyTable::equal_temperament())?;
    /// assert!(store.is_stored(U7::MIN, U7::MIN));
    /// # Ok::<(), tutti_universal_sysex::tuning::NoSuchTuning>(())
    /// ```
    #[must_use]
    pub fn is_stored(&self, bank: U7, program: U7) -> bool {
        self.index(bank, program)
            .is_some_and(|i| self.stored.get(i) == Some(&true))
    }

    /// Replaces the table of `program` of `bank`, with your own tunings.
    ///
    /// Its name becomes [`Name::BLANK`] until [`set_name`](Self::set_name) gives it one.
    ///
    /// # Errors
    ///
    /// Returns [`NoSuchTuning`] if there is no room for that bank or program. It is not counted,
    /// since you get the error.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U7;
    /// use tutti_universal_sysex::tuning::{Capacity, KeyTable, Store};
    ///
    /// let mut store = Store::new(Capacity::DEFAULT);
    /// assert!(store.set_table(U7::MIN, U7::MIN, KeyTable::default()).is_ok());
    /// // The default has one bank.
    /// assert!(store.set_table(U7::new(1).unwrap(), U7::MIN, KeyTable::default()).is_err());
    /// ```
    pub fn set_table(
        &mut self,
        bank: U7,
        program: U7,
        table: KeyTable,
    ) -> Result<(), NoSuchTuning> {
        let i = self
            .index(bank, program)
            .ok_or(NoSuchTuning { bank, program })?;
        self.mark(i);
        self.tables[i] = table;
        self.names[i] = Name::BLANK;
        Ok(())
    }

    /// Removes every channel's Scale/Octave offsets.
    pub fn clear_offsets(&mut self) {
        self.offsets = [[Semitones::new(0.0); 12]; 16];
    }

    /// Returns how far `key` sounds from equal temperament on `channel`, with `bank` and `program`
    /// selected.
    ///
    /// It is the program's offset plus the channel's Scale/Octave offset. See
    /// [the type's example](Self#examples).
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

    /// Returns the program's part of [`offset`](Self::offset).
    ///
    /// It is 0 for a "no change" pitch or a program there is no room for.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn program_offset(&self, bank: U7, program: U7, key: NoteNumber) -> Semitones {
        self.table(bank, program)
            .and_then(|t| t.get(key).pitch())
            .map_or(Semitones::new(0.0), |pitch| {
                pitch - Semitones::new(f64::from(key.get()))
            })
    }

    /// Returns the channel's part of [`offset`](Self::offset), for the note name of `key`.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn scale_octave_offset(&self, channel: MidiChannel, key: NoteNumber) -> Semitones {
        self.offsets[channel.index()][usize::from(key.get() % 12)]
    }

    /// Stores what a Real Time message carries, and returns what changed, or `None` if nothing did.
    ///
    /// Use the result to move the sounding notes. See [the type's example](Self#examples).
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

    /// Stores what a Non-Real Time message carries, and returns what changed.
    ///
    /// Such a change moves no sounding note (CA-020, CA-021). `None` means nothing was stored: a
    /// dump request asks for a reply, which is not the store's to give.
    ///
    /// See [the type's example](Self#examples).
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
