//! What General MIDI adds to the universal receiver's chase of the tuning state: the channels
//! it leaves in equal temperament.

use tutti_midi_set::Set;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::parameter_number::Rpn;
use tutti_units::Semitones;
use tutti_universal_sysex::receiver::TUNING_DUMP_PACKETS;
use tutti_universal_sysex::tuning::{Capacity, NonRealTime, Offsets, ScaleOctave};

use super::*;

/// The SysEx7 packets of a Scale/Octave Tuning message of the one byte form: 19 bytes.
const ONE_BYTE_OCTAVE_PACKETS: usize = 4;
/// The tuning programs a receiver with room for `tuning` keeps.
pub(super) const fn programs(tuning: Capacity) -> usize {
    tuning.banks().get() as usize * tuning.programs().get() as usize
}

/// The most packets that return the tunings of a receiver with room for `tuning`.
pub(super) const fn return_packets(tuning: Capacity) -> usize {
    programs(tuning) * TUNING_DUMP_PACKETS + ONE_BYTE_OCTAVE_PACKETS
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
