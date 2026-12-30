//! What the device is told of itself: Downloadable Sounds and Scalable Polyphony.

use tutti_midi_receiver::PutBack;
use tutti_midi_receiver::{
    ChannelSettings, Reset, ResetList, ResetLists, ResetSetting, ResetValues, Unlisted,
};
use tutti_midi_set::Set;
use tutti_midi1::MidiChannel;
use tutti_midi1::U7;
use tutti_midi1::channel_voice::{Message as Midi1, NoteNumber};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::DataEntry;
use tutti_ump::midi2::{BendValue, ChannelVoice, ControlValue, Velocity};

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

const fn seven_bits(value: u8) -> Reset {
    Reset::To(ControlValue::from_u7(U7::new(value).unwrap()))
}

const fn msb(value: u8) -> DataEntry {
    DataEntry::new(U7::new(value).unwrap(), U7::MIN)
}

/// The power-on values of a DLS device (DLS Level 2.2 section 1.11): what DLS On sets, and what
/// Reset All Controllers with data 127 returns in [DLS mode](Receiver::dls), where the other
/// controllers go back to where the channel started. DLS On leaves those, the program, the
/// other pedals and the parameters as they are. The list's Null parameter selection is not in
/// it: DLS On sends RPN 127/127, and Reset All Controllers makes it null by itself.
pub static DLS_POWER_ON: ResetList = ResetList {
    controllers: &[
        (ControllerNumber::MODULATION_WHEEL, seven_bits(0)),
        (ControllerNumber::CHANNEL_VOLUME, seven_bits(100)),
        (ControllerNumber::PAN, seven_bits(64)),
        (ControllerNumber::EXPRESSION, seven_bits(127)),
        (ControllerNumber::DAMPER_PEDAL, seven_bits(0)),
        (ControllerNumber::EFFECTS_1_DEPTH, seven_bits(40)),
        (ControllerNumber::EFFECTS_3_DEPTH, seven_bits(0)),
    ],
    parameters: &[],
    settings: &[
        ResetSetting::ChannelPressure(ControlValue::MIN),
        ResetSetting::PitchBend(BendValue::CENTER),
        ResetSetting::PitchBendSensitivity(msb(2)),
        ResetSetting::FineTuning(msb(64)),
        ResetSetting::CoarseTuning(msb(64)),
    ],
    unlisted: Unlisted::Start,
    values: ResetValues::Max,
};

/// What Reset All Controllers with data 0 does in [DLS mode](Receiver::dls) (DLS Level 2.2
/// section 1.9.1): every controller goes to its default except Volume and Pan. A receiver
/// takes it after [`DLS_POWER_ON`], so it also answers the data values DLS gives no meaning.
pub static DLS_RESET: ResetList = ResetList {
    controllers: &[
        (ControllerNumber::CHANNEL_VOLUME, Reset::Keep),
        (ControllerNumber::PAN, Reset::Keep),
        (ControllerNumber::MODULATION_WHEEL, seven_bits(0)),
        (ControllerNumber::EXPRESSION, seven_bits(127)),
        (ControllerNumber::DAMPER_PEDAL, seven_bits(0)),
        (ControllerNumber::EFFECTS_1_DEPTH, seven_bits(40)),
        (ControllerNumber::EFFECTS_3_DEPTH, seven_bits(0)),
    ],
    parameters: &[],
    settings: &[],
    unlisted: Unlisted::Start,
    values: ResetValues::Any,
};

/// How many [`ResetList`]s a channel can have of its own: DLS mode takes the other places.
const OWN_LISTS: usize = 2;

impl<Id: Copy + Eq + core::hash::Hash> Receiver<Id> {
    /// Returns what the Downloadable Sounds messages told.
    ///
    /// DLS On also gives every channel the values of [`DLS_POWER_ON`] and a null registered
    /// parameter selection, and [`take_changes`](Self::take_changes) names what that moved. No
    /// note ends. In DLS mode Reset All Controllers follows [`DLS_POWER_ON`] and
    /// [`DLS_RESET`] in place of the recommended practice RP-015 alone.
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
        match message {
            dls::Message::On => {
                self.told.dls = true;
                self.channel_voice
                    .count_put_back(PutBack::DownloadableSounds);
            }
            dls::Message::Off => self.told.dls = true,
            dls::Message::VoiceAllocationOn | dls::Message::VoiceAllocationOff => {
                self.told.voice_allocation = true;
            }
        }
        self.changes.dls = true;
        self.follow_dls_lists();
        if message == dls::Message::On {
            for channel in MidiChannel::all() {
                self.power_on(channel);
            }
        }
    }

    /// Gives every channel its Reset All Controllers lists: the app's, then the mode's.
    pub(super) fn follow_dls_lists(&mut self) {
        for channel in MidiChannel::all() {
            self.follow_lists(channel);
        }
    }

    fn follow_lists(&mut self, channel: MidiChannel) {
        let mut lists = self.app_lists[channel.index()];
        if self.dls != Dls::Off {
            // The app has at most two of the four places.
            let _ = lists.push(&DLS_POWER_ON);
            let _ = lists.push(&DLS_RESET);
        }
        self.channel_voice.set_reset_lists(channel, lists);
    }

    /// Has Reset All Controllers on `channel` follow `lists`, the lists of the Profiles that are
    /// on there ([`channel_voice::Receiver::set_reset_lists`](tutti_midi_receiver::Receiver::set_reset_lists)).
    /// In [DLS mode](Self::dls), [`DLS_POWER_ON`] and [`DLS_RESET`] follow them, so a list
    /// given here decides first. They are not part of a [`Checkpoint`](super::Checkpoint), and
    /// a reset keeps them.
    ///
    /// A channel has room for two lists of its own, and the two of DLS mode.
    ///
    /// # Errors
    ///
    /// Gives back the third of `lists`, and changes nothing.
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
    /// use tutti_midi_receiver::{ResetLists, ResetList, ResetValues, Unlisted};
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    ///
    /// static LIST: ResetList = ResetList {
    ///     controllers: &[],
    ///     parameters: &[],
    ///     settings: &[],
    ///     unlisted: Unlisted::Rp015,
    ///     values: ResetValues::Any,
    /// };
    /// let mut lists = ResetLists::NONE;
    /// lists.push(&LIST).unwrap();
    /// receiver.set_reset_lists(MidiChannel::MIN, lists)?;
    /// assert_eq!(receiver.reset_lists(MidiChannel::MIN), lists);
    /// # Ok::<(), &ResetList>(())
    /// ```
    pub fn set_reset_lists(
        &mut self,
        channel: MidiChannel,
        lists: ResetLists,
    ) -> Result<(), &'static ResetList> {
        if let Some(third) = lists.iter().nth(OWN_LISTS) {
            return Err(third);
        }
        self.app_lists[channel.index()] = lists;
        self.follow_lists(channel);
        Ok(())
    }

    /// Returns the lists [`set_reset_lists`](Self::set_reset_lists) gave `channel`. Those of
    /// DLS mode are not among them.
    ///
    /// See the example on [`set_reset_lists`](Self::set_reset_lists).
    #[must_use]
    pub fn reset_lists(&self, channel: MidiChannel) -> ResetLists {
        self.app_lists[channel.index()]
    }

    /// Gives `channel` the values of [`DLS_POWER_ON`], naming what that moved in the changes.
    fn power_on(&mut self, channel: MidiChannel) {
        let start = self.config.channel_voice.start;
        let before = self.channel_voice.items(channel);
        let mut to = before.settings;
        to.set_named(&DLS_POWER_ON, &start);
        for item in DLS_POWER_ON.items().iter() {
            self.return_base_item(channel, item, &to);
        }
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
        let mut named = !moved.is_empty();
        // A number the channel is no longer told of, or is now, whatever its value.
        for number in (0..128).filter_map(ControllerNumber::new) {
            let told = |of: &ChannelSettings| (of.last_received(number), of.controller(number));
            if told(&before.settings) != told(&after.settings) {
                self.changes.base.controllers.insert(number);
                named = true;
            }
        }
        if named {
            self.changes.base.channels.insert(channel);
        }
        let routed = self.controller_destinations(channel).control_change;
        if let Some(number) = routed.and_then(|it| ControllerNumber::new(it.controller.get()))
            && DLS_POWER_ON
                .controllers
                .iter()
                .any(|&(named, _)| named == number)
        {
            self.return_position(channel, &to);
        }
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
