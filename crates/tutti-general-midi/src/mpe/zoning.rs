//! What the zones do with a message, for the receiver and for a chase's record of what a
//! target was told: each is a [`Device`] under the same rules.

use tutti_midi_receiver::PutBack;
use tutti_midi_receiver::{self as channel_voice, ChannelItem, ChannelValue, DataController};
use tutti_midi1::MidiChannel;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::{DataEntry, PitchBendSensitivity, Rpn};
use tutti_midi1::receiver as midi1;
use tutti_mpe::zone::Kind;
use tutti_mpe::{Layout, mcm};
use tutti_ump::midi2::ChannelVoice;
use tutti_universal_sysex::{Addressed, Universal, universal};

use super::{CHANNELS, general_midi_voice_under_zone};
use crate::channel::Role;

/// A General MIDI 2 receiver, or a record of one.
pub(super) trait Device {
    type Id: Copy + Eq + core::hash::Hash;

    /// The receiver of channel messages, which has what each channel was told.
    fn settings(&self) -> &channel_voice::Receiver<Self::Id>;

    fn read(
        &mut self,
        channel: MidiChannel,
        message: ChannelVoice,
        id: Self::Id,
        choose: impl FnOnce(midi1::KeysDown<'_, Self::Id, channel_voice::NoteData>) -> Option<Self::Id>,
    ) -> Option<Self::Id>;

    /// Reads a Universal message, and says whether it was a System message that reset.
    fn read_universal(&mut self, heard: Addressed) -> (Option<Addressed>, bool);

    fn set_manager(&mut self, channel: MidiChannel, manager: Option<MidiChannel>);
    fn clear_channel(&mut self, channel: MidiChannel);
    fn copy_channel(&mut self, from: MidiChannel, to: MidiChannel);
    fn return_item(&mut self, channel: MidiChannel, item: ChannelItem);
    fn set_pitch_bend_sensitivity(&mut self, channel: MidiChannel, range: PitchBendSensitivity);
    fn set_role(&mut self, channel: MidiChannel, role: Role);
    fn set_mono(&mut self, channel: MidiChannel, mono: bool);
    fn reset_controllers(&mut self, channel: MidiChannel);
    /// Counts an MPE Configuration Message among the put-backs.
    fn count_put_back(&mut self, kind: PutBack);

    /// Ends the notes of `channel`, which a Mono Mode zone does before a new one.
    fn stop_notes_of(&mut self, channel: MidiChannel);

    /// The zones, or their sensitivities, changed.
    fn report_zones(&mut self) {}

    /// `channel` was cleared because its zone changed.
    fn report_reset(&mut self, _channel: MidiChannel) {}
}

/// The zones over `device`.
pub(super) struct Zoning<'a, D, L> {
    pub(super) device: D,
    pub(super) zones: &'a mut Option<L>,
    pub(super) monophonic: &'a mut [bool; CHANNELS],
    /// The most Member Channels each zone had since the device was last put back: the
    /// channels a later, narrower zone left were put back to their start.
    pub(super) widest: &'a mut [u8; 2],
}

/// The Member Channels of each zone of `layout`, Lower and Upper.
pub(super) fn member_counts<L: Layout>(layout: Option<L>) -> [u8; 2] {
    KINDS.map(|kind| {
        let manager = kind.manager_channel();
        let members = MidiChannel::all().filter(|&channel| {
            channel != manager
                && layout.and_then(|zones| zones.manager_of(channel)) == Some(manager)
        });
        members.fold(0, |count, _| count + 1)
    })
}

/// Both kinds of zone, in the order of what is kept for each.
pub(super) const KINDS: [Kind; 2] = [Kind::Lower, Kind::Upper];

impl<D: Device, L: Layout> Zoning<'_, D, L> {
    /// The zones with the sensitivities their channels have now.
    pub(super) fn layout(&self) -> Option<L> {
        layout_of(*self.zones, self.device.settings())
    }

    pub(super) fn receive(
        &mut self,
        channel: MidiChannel,
        message: ChannelVoice,
        id: D::Id,
        choose: impl FnOnce(midi1::KeysDown<'_, D::Id, channel_voice::NoteData>) -> Option<D::Id>,
    ) -> Option<D::Id> {
        if let ChannelVoice::RegisteredController { controller, value } = message
            && let Ok(configuration) =
                mcm::Message::try_from((channel, controller, DataEntry::from(value)))
        {
            // Also one that turns off a zone there is none of.
            self.device.count_put_back(match configuration.kind() {
                Kind::Lower => PutBack::LowerZone,
                Kind::Upper => PutBack::UpperZone,
            });
            if let Some(layout) = L::apply_configuration(self.layout(), configuration) {
                self.apply(layout);
                return None;
            }
        }
        let Some((layout, manager)) = self
            .zones
            .and_then(|layout| Some((layout, layout.manager_of(channel)?)))
        else {
            return self.device.read(channel, message, id, choose);
        };
        let monophonic = self.monophonic[manager.index()];
        let voice = layout.filter_received(channel, monophonic, message)?;
        let member = channel != manager;
        match voice {
            ChannelVoice::NoteOn { .. } => {
                // The layout's Mono Mode is for the whole zone, so it does not go to the
                // receiver below, which would keep it for this one channel.
                if monophonic && member {
                    self.device.stop_notes_of(channel);
                }
                self.device.read(channel, voice, id, choose)
            }
            // Each channel's own, and the Manager Channel's reach its Member Channels' notes
            // by the rule below.
            ChannelVoice::NoteOff { .. }
            | ChannelVoice::PolyPressure { .. }
            | ChannelVoice::PitchBend(_)
            | ChannelVoice::ChannelPressure(_) => self.device.read(channel, voice, id, choose),
            ChannelVoice::ControlChange { controller, .. }
                if controller == ControllerNumber::SOUND_CONTROLLER_5 =>
            {
                self.device.read(channel, voice, id, choose)
            }
            // The channel it came on takes it first, and the layout says which have it then.
            ChannelVoice::RegisteredController { controller, .. }
            | ChannelVoice::RelativeRegisteredController { controller, .. }
                if controller == Rpn::PITCH_BEND_SENSITIVITY =>
            {
                let mut zones = self.layout()?;
                self.device.read(channel, voice, id, |_| None);
                let range = self.device.settings().channel(channel);
                let sensitivity = PitchBendSensitivity::nearest(range.pitch_bend_sensitivity());
                zones.set_pitch_bend_sensitivity(channel, sensitivity);
                self.set_sensitivities(&zones);
                self.device.report_zones();
                None
            }
            _ => {
                if let ChannelVoice::ControlChange { controller, .. } = voice
                    && let Some(monophonic) = layout.mode_switch(channel, controller)
                {
                    self.monophonic[manager.index()] = monophonic;
                }
                self.fan_out(manager, channel, voice, id);
                None
            }
        }
    }

    pub(super) fn receive_universal(&mut self, heard: Addressed) -> Option<Addressed> {
        if let Universal::RealTime(universal::RealTime::ControllerDestinationSetting(message)) =
            heard.message
            && let Some(manager) = self
                .zones
                .and_then(|zones| zones.manager_of(message.channel))
        {
            let whole_zone = message.channel == manager;
            for each in MidiChannel::all() {
                let named = if whole_zone {
                    self.zones.and_then(|zones| zones.manager_of(each)) == Some(manager)
                } else {
                    each == message.channel
                };
                if named {
                    let mut message = message;
                    message.channel = each;
                    let message = universal::RealTime::ControllerDestinationSetting(message);
                    self.device.read_universal(Addressed {
                        device_id: heard.device_id,
                        message: Universal::RealTime(message),
                    });
                }
            }
            return None;
        }
        let zones = self.layout();
        let (reply, reset) = self.device.read_universal(heard);
        if reset {
            // Every channel was put back, those of the wider zones before among them.
            *self.widest = member_counts(zones);
        }
        if reset && let Some(zones) = zones {
            // A System message resets every channel. The zones stay, so their channels stay
            // Melody Channels in Poly or Mono Mode as the layout says.
            for channel in MidiChannel::all() {
                if let Some(manager) = zones.manager_of(channel) {
                    self.monophonic[manager.index()] = zones.is_monophonic(manager);
                    self.make_zone_channel(channel);
                }
            }
            self.set_sensitivities(&zones);
        }
        reply
    }

    /// Takes `layout`: a channel that is under another Manager Channel than before, or enters
    /// or leaves a zone, is cleared, and one that enters follows its Manager Channel.
    pub(super) fn apply(&mut self, layout: Option<L>) {
        let old = *self.zones;
        *self.zones = layout;
        for (widest, members) in self.widest.iter_mut().zip(member_counts(layout)) {
            *widest = (*widest).max(members);
        }
        self.device.report_zones();
        let manager_in =
            |zones: Option<L>, channel| zones.and_then(|zones| zones.manager_of(channel));
        let moved = |channel| manager_in(old, channel) != manager_in(layout, channel);
        for channel in MidiChannel::all().filter(|&channel| moved(channel)) {
            self.device.set_manager(channel, None);
            self.device.clear_channel(channel);
            self.device.report_reset(channel);
        }
        for channel in MidiChannel::all() {
            if let Some(manager) = manager_in(layout, channel) {
                self.device.set_manager(channel, Some(manager));
            }
            if manager_in(layout, channel) == Some(channel) {
                let configured = layout.is_some_and(|zones| zones.is_monophonic(channel));
                let was = old.is_some_and(|zones| zones.is_monophonic(channel));
                // A zone that stays keeps the mode a message gave it.
                if moved(channel) || configured != was {
                    self.monophonic[channel.index()] = configured;
                }
            }
        }
        let Some(zones) = layout else {
            return;
        };
        for channel in MidiChannel::all().filter(|&channel| moved(channel)) {
            if zones.manager_of(channel).is_some() {
                self.make_zone_channel(channel);
            }
        }
        for channel in MidiChannel::all().filter(|&channel| moved(channel)) {
            if let Some(manager) = zones.manager_of(channel)
                && manager != channel
            {
                self.follow_manager(manager, channel);
            }
        }
        self.set_sensitivities(&zones);
    }

    /// Gives a Member Channel what its Manager Channel has, but for the bend, pressure and
    /// third dimension that are each channel's own.
    fn follow_manager(&mut self, manager: MidiChannel, channel: MidiChannel) {
        self.device.copy_channel(manager, channel);
        let timbre = DataController::new(ControllerNumber::SOUND_CONTROLLER_5);
        let own = [
            Some(ChannelItem::Value(ChannelValue::PitchBend)),
            Some(ChannelItem::Value(ChannelValue::Pressure)),
            timbre.map(ChannelItem::Controller),
        ];
        for item in own.into_iter().flatten() {
            self.device.return_item(channel, item);
        }
    }

    fn set_sensitivities(&mut self, zones: &L) {
        for channel in MidiChannel::all() {
            let Some(sensitivity) = zones.pitch_bend_sensitivity(channel) else {
                continue;
            };
            let state = self.device.settings().channel(channel);
            if PitchBendSensitivity::nearest(state.pitch_bend_sensitivity()) != sensitivity {
                self.device.set_pitch_bend_sensitivity(channel, sensitivity);
            }
        }
    }

    /// A channel of a zone is a Melody Channel, and its Mono Mode is the zone's.
    fn make_zone_channel(&mut self, channel: MidiChannel) {
        self.device.set_role(channel, Role::Melody);
        self.device.set_mono(channel, false);
    }

    /// Gives `message`, on a channel of the zone of `manager`, to the channels it is for.
    fn fan_out(
        &mut self,
        manager: MidiChannel,
        channel: MidiChannel,
        message: ChannelVoice,
        id: D::Id,
    ) {
        let Some(voice) = general_midi_voice_under_zone(message) else {
            return;
        };
        let controller = match voice {
            ChannelVoice::ControlChange { controller, .. } => Some(controller),
            _ => None,
        };
        // PortamentoControl starts a glide of the channel's next note.
        if channel == manager && controller != Some(ControllerNumber::PORTAMENTO_CONTROL) {
            for each in MidiChannel::all() {
                if self.zones.and_then(|zones| zones.manager_of(each)) == Some(manager) {
                    self.device.read(each, voice, id, |_| None);
                }
            }
        } else if controller == Some(ControllerNumber::RESET_ALL_CONTROLLERS) {
            self.device.reset_controllers(channel);
        } else {
            self.device.read(channel, voice, id, |_| None);
        }
    }
}

/// `zones` with the sensitivities that `state`'s channels have.
pub(super) fn layout_of<Id: Copy + Eq + core::hash::Hash, L: Layout>(
    zones: Option<L>,
    state: &channel_voice::Receiver<Id>,
) -> Option<L> {
    let mut layout = zones?;
    for channel in MidiChannel::all() {
        if layout.manager_of(channel).is_some() {
            let range = state.channel(channel).pitch_bend_sensitivity();
            let sensitivity = PitchBendSensitivity::nearest(range);
            layout.set_pitch_bend_sensitivity(channel, sensitivity);
        }
    }
    Some(layout)
}
