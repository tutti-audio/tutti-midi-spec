//! How a chase writes the MIDI Tuning Standard's state: the tuning programs, each Channel's
//! Scale/Octave offsets and its tuning selection.
//!
//! Each is written with the message of fewest SysEx7 packets that a receiver takes it from. The
//! Non-Real Time ones are used, which move no sounding note (CA-020, CA-021).

use tutti_midi_set::Set;
use tutti_midi1::U14;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::parameter_number::Rpn;
use tutti_units::{Cents, Semitones};
use tutti_universal_sysex::tuning::{
    Capacity, KeyChange, KeyChanges, KeyTable, Name, NonRealTime, Offsets, ScaleOctave,
    SingleNoteTuningChangeBank,
};

use super::*;

/// The SysEx7 packets of a Key-Based Tuning Dump (`08 04`): 407 bytes.
pub(super) const DUMP_PACKETS: usize = 68;
/// The most SysEx7 packets of a Scale/Octave Tuning message: the two byte form's 31 bytes.
pub(super) const OCTAVE_PACKETS: usize = 6;
/// The SysEx7 packets of a Scale/Octave Tuning message of the one byte form: 19 bytes.
const ONE_BYTE_OCTAVE_PACKETS: usize = 4;
/// The most keys a Single Note Tuning Change names in fewer packets than a dump takes: its 7
/// bytes and 4 a key.
const MOST_CHANGES: usize = 99;

/// The tuning programs a receiver with room for `tuning` keeps.
pub(super) const fn programs(tuning: Capacity) -> usize {
    tuning.banks().get() as usize * tuning.programs().get() as usize
}

/// The most packets that return the tunings of a receiver with room for `tuning`.
pub(super) const fn return_packets(tuning: Capacity) -> usize {
    programs(tuning) * DUMP_PACKETS + ONE_BYTE_OCTAVE_PACKETS
}

/// Every bank and program of `tuning`.
fn every_program(tuning: Capacity) -> impl Iterator<Item = (U7, U7)> {
    (0..tuning.banks().get()).flat_map(move |bank| {
        (0..tuning.programs().get())
            .filter_map(move |program| Some((U7::new(bank)?, U7::new(program)?)))
    })
}

/// The whole number of `0..=most` nearest `steps`, found by halving.
fn nearest(steps: f64, most: u16) -> u16 {
    let (mut low, mut high) = (0, most);
    while low < high {
        let middle = low + (high - low) / 2;
        if f64::from(middle) + 0.5 < steps {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    low
}

/// The one byte offsets that are `offsets`, if any are.
fn one_byte(offsets: [Semitones; 12]) -> Option<Offsets<U7>> {
    let mut steps = Offsets::<U7>::ZERO;
    for (step, offset) in steps.0.iter_mut().zip(offsets) {
        let near = nearest(offset.get() * 100.0 + 64.0, u16::from(U7::MAX.get()));
        *step = u8::try_from(near).ok().and_then(U7::new)?;
    }
    let exact =
        steps.0.iter().zip(offsets).all(|(step, offset)| {
            Cents::new(f64::from(step.get()) - 64.0).to_semitones() == offset
        });
    exact.then_some(steps)
}

/// The two byte offsets nearest `offsets`.
fn two_byte(offsets: [Semitones; 12]) -> Offsets<U14> {
    Offsets(offsets.map(|offset| {
        let steps = offset.get() * 100.0 * 16_384.0 / 200.0 + 8192.0;
        U14::new(nearest(steps, U14::MAX.get())).unwrap_or(U14::CENTER)
    }))
}

impl<Id: Copy + Eq> Receiver<Id> {
    /// Whether `program` of `bank` moves any key off equal temperament.
    pub(super) fn retunes(&self, bank: U7, program: U7) -> bool {
        let store = self.universal.tuning();
        (0..128)
            .filter_map(NoteNumber::new)
            .any(|key| store.program_offset(bank, program, key) != Semitones::new(0.0))
    }

    fn chase_tuning_message(&self, message: NonRealTime, emit: &mut impl FnMut(Ump)) {
        let message = universal::NonRealTime::MidiTuningStandard(message);
        self.chase_universal(Universal::NonRealTime(message), emit);
    }

    /// Writes each tuning program that is not as a fresh receiver has it, and program 0 of bank
    /// 0 only when `first`.
    pub(super) fn chase_programs(&self, first: bool, emit: &mut impl FnMut(Ump)) {
        for (bank, program) in every_program(self.universal.tuning().capacity()) {
            if first || (bank, program) != (U7::MIN, U7::MIN) {
                self.chase_program_tuning(bank, program, emit);
            }
        }
    }

    /// Writes `program` of `bank`, if a fresh receiver does not have it so.
    pub(super) fn chase_program_tuning(&self, bank: U7, program: U7, emit: &mut impl FnMut(Ump)) {
        let store = self.universal.tuning();
        let (Some(table), Some(name)) = (store.table(bank, program), store.name(bank, program))
        else {
            return;
        };
        let mut changed = [false; 128];
        for (key, changed) in (0..).zip(&mut changed) {
            if let Some(key) = NoteNumber::new(key) {
                *changed = store.program_offset(bank, program, key) != Semitones::new(0.0);
            }
        }
        let name = (name != Name::BLANK).then_some(name);
        if name.is_none() && !changed.contains(&true) {
            return;
        }
        let keys =
            (0..).zip(&changed).filter_map(
                |(key, &changed)| {
                    if changed { NoteNumber::new(key) } else { None }
                },
            );
        self.chase_keys_of_program(bank, program, name, keys, table, emit);
    }

    /// Writes the words of `keys` of `table` into `program` of `bank`: as a dump with `name`, or
    /// when there is none as whichever of a Single Note Tuning Change and a dump with a blank
    /// name is shorter.
    pub(super) fn chase_keys_of_program(
        &self,
        bank: U7,
        program: U7,
        name: Option<Name>,
        keys: impl Iterator<Item = NoteNumber> + Clone,
        table: &KeyTable,
        emit: &mut impl FnMut(Ump),
    ) {
        if name.is_none() && keys.clone().count() <= MOST_CHANGES {
            let mut changes = KeyChanges::new();
            for key in keys {
                let change = KeyChange {
                    key,
                    frequency: table.get(key),
                };
                // Under the list's 127.
                if changes.push_within_capacity(change).is_err() {
                    break;
                }
            }
            let change = SingleNoteTuningChangeBank {
                bank,
                program,
                changes,
            };
            let message = NonRealTime::SingleNoteTuningChangeWithBank(change);
            self.chase_tuning_message(message, emit);
        } else {
            let message = NonRealTime::KeyBasedTuningDump {
                bank,
                program,
                name: name.unwrap_or(Name::BLANK),
                table: *table,
            };
            self.chase_tuning_message(message, emit);
        }
    }

    /// Writes each Channel's Scale/Octave offsets that are not zero, one message for the
    /// Channels of one tuning.
    pub(super) fn chase_octaves(&self, emit: &mut impl FnMut(Ump)) {
        let store = self.universal.tuning();
        let offsets = |channel| {
            let mut offsets = [Semitones::new(0.0); 12];
            for (key, offset) in (0..).zip(&mut offsets) {
                if let Some(key) = NoteNumber::new(key) {
                    *offset = store.scale_octave_offset(channel, key);
                }
            }
            offsets
        };
        let mut written = Set::<MidiChannel>::EMPTY;
        for channel in MidiChannel::all() {
            let tuning = offsets(channel);
            if written.contains(channel) || tuning == [Semitones::new(0.0); 12] {
                continue;
            }
            let channels: Set<MidiChannel> = MidiChannel::all()
                .filter(|&other| offsets(other) == tuning)
                .collect();
            written = written.union(channels);
            let message = match one_byte(tuning) {
                Some(offsets) => {
                    NonRealTime::ScaleOctaveTuning1Byte(ScaleOctave { channels, offsets })
                }
                None => NonRealTime::ScaleOctaveTuning2Byte(ScaleOctave {
                    channels,
                    offsets: two_byte(tuning),
                }),
            };
            self.chase_tuning_message(message, emit);
        }
    }

    /// Writes the Scale/Octave Tuning of no offset for `channels`.
    pub(super) fn chase_no_octaves(&self, channels: Set<MidiChannel>, emit: &mut impl FnMut(Ump)) {
        let offsets = Offsets::<U7>::ZERO;
        let message = NonRealTime::ScaleOctaveTuning1Byte(ScaleOctave { channels, offsets });
        self.chase_tuning_message(message, emit);
    }

    /// Selects tuning program 0 again on each Channel that has it and does not play equal
    /// temperament, where the chase of the channel voice messages writes no selection.
    pub(super) fn chase_selections(&self, emit: &mut impl FnMut(Ump)) {
        let equal = self.universal.equal_tempered();
        let voice = self.universal.channel_voice_receiver();
        for channel in MidiChannel::all() {
            let state = voice.channel(channel);
            if equal.contains(channel)
                || state.tuning_program() != U7::MIN
                || state.tuning_bank() != U7::MIN
            {
                continue;
            }
            let address = Address {
                group: self.group,
                channel,
            };
            let select = ChannelVoice::RegisteredController {
                controller: Rpn::TUNING_PROGRAM_SELECT,
                value: ControlValue::MIN,
            };
            emit(Message::Midi2ChannelVoice(address, select).into());
        }
    }
}
