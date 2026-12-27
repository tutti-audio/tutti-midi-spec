//! What the device is told of itself: Downloadable Sounds and Scalable Polyphony.

use tutti_midi_receiver::{ChannelItem, ChannelSettings, ChannelValue, DataController};
use tutti_midi_set::Set;
use tutti_midi1::MidiChannel;
use tutti_midi1::U7;
use tutti_midi1::channel_voice::{Message as Midi1, NoteNumber};
use tutti_midi1::control_change::ControllerNumber;
use tutti_ump::midi2::{ChannelVoice, Velocity};

use super::Receiver;
use crate::dls;
use crate::scalable_polyphony::MipTable;

/// What the Downloadable Sounds messages told (DLS Level 2.2 section 1.16).
///
/// The receiver keeps the mode; choosing a voice by it is the instrument's to do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Dls {
    /// No DLS On since the start, a reset, or DLS Off.
    #[default]
    Off,
    /// DLS On.
    On {
        /// Voices go to channels by [`DLS_CHANNEL_PRIORITY`]: so at DLS On, until Voice
        /// Allocation Off.
        static_priority: bool,
    },
}

/// The channels from the one whose notes keep their voices longest to the first to lose them,
/// while [`Dls::On`] has static priority: channel 10, then 1 to 9, then 11 to 16 (DLS section
/// 1.4.5).
pub const DLS_CHANNEL_PRIORITY: [MidiChannel; 16] = {
    let order = [9, 0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 12, 13, 14, 15];
    let mut channels = [MidiChannel::MIN; 16];
    let mut at = 0;
    while at < 16 {
        channels[at] = MidiChannel::new(order[at]).unwrap();
        at += 1;
    }
    channels
};

/// The pedals and switches, which a DLS On lifts.
const SWITCHES: [ControllerNumber; 6] = [
    ControllerNumber::DAMPER_PEDAL,
    ControllerNumber::PORTAMENTO_ON_OFF,
    ControllerNumber::SOSTENUTO,
    ControllerNumber::SOFT_PEDAL,
    ControllerNumber::LEGATO_FOOTSWITCH,
    ControllerNumber::HOLD_2,
];

impl<Id: Copy + Eq> Receiver<Id> {
    /// Returns what the Downloadable Sounds messages told.
    ///
    /// DLS On also returns every channel to how it started, its pedals up and its registered
    /// parameter selection null (DLS section 1.11), and [`take_changes`](Self::take_changes)
    /// names what that moved. No note ends.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::receiver as midi1;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_ump::Group;
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// use tutti_universal_sysex::receiver::Dls;
    /// use tutti_universal_sysex::{Addressed, Recipient, Universal, dls, universal};
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    ///
    /// receiver.receive_universal(Addressed {
    ///     device_id: Recipient::AllCall,
    ///     message: Universal::NonRealTime(universal::NonRealTime::Dls(dls::Message::On)),
    /// });
    /// assert_eq!(receiver.dls(), Dls::On { static_priority: true });
    /// assert!(receiver.take_changes().dls);
    /// ```
    #[must_use]
    pub fn dls(&self) -> Dls {
        self.dls
    }

    /// Whether `channel` is muted by the last Scalable Polyphony table: it starts no note.
    /// No channel is before a table, or after a reset.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_ump::Group;
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// use tutti_universal_sysex::scalable_polyphony::{ChannelMip, MipTable, MipValue};
    /// use tutti_universal_sysex::{Addressed, Recipient, Universal, universal};
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let [first, second] = [0, 1].map(|channel| MidiChannel::new(channel).unwrap());
    ///
    /// let pair = ChannelMip { channel: first, polyphony: MipValue::new(8).unwrap() };
    /// let table = MipTable::new().with_pair(pair).unwrap();
    /// receiver.receive_universal(Addressed {
    ///     device_id: Recipient::AllCall,
    ///     message: Universal::RealTime(universal::RealTime::ScalablePolyphony(table)),
    /// });
    /// assert!(!receiver.is_muted(first));
    /// assert!(receiver.is_muted(second));
    /// ```
    #[must_use]
    pub fn is_muted(&self, channel: MidiChannel) -> bool {
        self.mip
            .as_ref()
            .is_some_and(|table| table.is_muted(channel, self.config.polyphony))
    }

    pub(super) fn apply_dls(&mut self, message: dls::Message) {
        let dls = match (message, self.dls) {
            (dls::Message::On, _) => Dls::On {
                static_priority: true,
            },
            (dls::Message::Off, _) => Dls::Off,
            // Voice Allocation is nothing to a device that is not in DLS mode.
            (dls::Message::VoiceAllocationOff, Dls::On { .. }) => Dls::On {
                static_priority: false,
            },
            (dls::Message::VoiceAllocationOn, Dls::On { .. }) => Dls::On {
                static_priority: true,
            },
            (dls::Message::VoiceAllocationOff | dls::Message::VoiceAllocationOn, Dls::Off) => {
                return;
            }
        };
        self.dls = dls;
        self.changes.dls = true;
        if message == dls::Message::On {
            for channel in MidiChannel::all() {
                self.return_to_start(channel);
            }
        }
    }

    /// Returns `channel` to the settings it started with and lifts its pedals, naming what that
    /// moved in the changes.
    fn return_to_start(&mut self, channel: MidiChannel) {
        let start = self.config.channel_voice.start;
        let program = self.program(channel);
        let before = self.channel_voice.items(channel);
        for switch in SWITCHES {
            if let Some(data) = DataController::new(switch) {
                self.return_base_item(channel, ChannelItem::Controller(data), &start);
            }
        }
        let parameters = self.channel_voice.parameters(channel).next().is_some();
        self.channel_voice.reset_channel(channel, &start);
        self.take_events();
        // RPN 127/127, the null (DLS section 1.11).
        for number in [101, 100] {
            if let Some(controller) = ControllerNumber::new(number) {
                let null = Midi1::ControlChange {
                    controller,
                    value: U7::MAX,
                };
                let _ = self.channel_voice.translate(channel, null);
            }
        }
        let after = self.channel_voice.items(channel);
        let moved = after.differences(&before);
        self.changes.base.items |= moved;
        self.changes.tuning |= moved.iter().any(|item| {
            matches!(
                item,
                ChannelItem::Value(ChannelValue::TuningBank | ChannelValue::TuningProgram)
            )
        });
        let mut named = !moved.is_empty();
        // A number the channel is no longer told of, or is now, whatever its value.
        for number in (0..128).filter_map(ControllerNumber::new) {
            let told = |of: &ChannelSettings| (of.last_told(number), of.controller(number));
            if told(&before.settings) != told(&after.settings) {
                self.changes.base.controllers.insert(number);
                named = true;
            }
        }
        if named {
            self.changes.base.channels.insert(channel);
        }
        if parameters {
            self.changes.base.channels.insert(channel);
            self.changes.base.parameters.insert(channel);
        }
        if self.follow_program(channel, program) {
            self.changes.keys.insert(channel);
        }
        self.return_position(channel, &start);
        self.apply_routing(channel);
    }

    /// Takes a Scalable Polyphony table: the channels it newly mutes have their keys let up, as
    /// by their Note Offs (SP-MIDI section 3.5.2).
    pub(super) fn apply_mip(&mut self, table: MipTable) {
        let before: Set<MidiChannel> = MidiChannel::all()
            .filter(|&channel| self.is_muted(channel))
            .collect();
        self.mip = Some(table);
        self.changes.mip = true;
        for channel in MidiChannel::all() {
            if !before.contains(channel) && self.is_muted(channel) {
                self.let_up(channel);
            }
        }
    }

    /// A Note Off for every key of `channel` that is down.
    fn let_up(&mut self, channel: MidiChannel) {
        // The keys with no sound first: on a Mono channel, letting the sounding one up first
        // would give its sound to another.
        for sounding in [false, true] {
            for key in (0..128).filter_map(NoteNumber::new) {
                let notes = self.channel_voice.channel_notes();
                let sounds = notes
                    .sounding_notes()
                    .any(|(_, on, at)| on == channel && at == key);
                if sounds != sounding {
                    continue;
                }
                let mut down = notes.keys_down(channel).filter(|down| down.key == key);
                let Some(id) = down.next().map(|down| down.id) else {
                    continue;
                };
                for _ in 0..=down.count() {
                    let off = ChannelVoice::note_off(key, Velocity::CENTER);
                    self.channel_voice.receive(channel, off, id, |_| None);
                    self.take_events();
                }
            }
        }
    }
}
