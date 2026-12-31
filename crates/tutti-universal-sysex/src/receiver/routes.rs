//! Controller Destination Setting (CA-022): what each Channel's pressures and its one routed
//! Control Change do, and the pitch they give its notes.

use tutti_midi_receiver::{ChannelItem, ChannelSettings, DataController, RoutedTimbre};
use tutti_midi_set::Set;
use tutti_midi1::MidiChannel;
use tutti_midi1::control_change::ControllerNumber;
use tutti_ump::midi2::ControlValue;
use tutti_units::{Normalized, RoundFrom, Semitones};

use super::Receiver;
use crate::controller_destination_setting::{
    self as setting, ControlChange, Modulation, Ranges, Routing,
};

/// What the messages gave one Channel, and where its routed controller is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Route {
    channel_pressure: Ranges,
    poly_pressure: Ranges,
    control: Option<Control>,
}

/// The routed Control Change. Its position is kept here: the Channel's settings do not take it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Control {
    number: setting::ControllerNumber,
    ranges: Ranges,
    position: ControlValue,
}

impl Route {
    pub(super) fn controller(self) -> Option<ControllerNumber> {
        ControllerNumber::new(self.control?.number.get())
    }
}

/// What a Channel's routing does to the pitch of its notes, each part given to the channel voice
/// receiver where it combines it: Channel Pressure's and Control Change 74's with those of a
/// Manager Channel, what another controller adds to all the Channel's notes, and what Poly
/// Pressure adds to one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct RoutedPitch {
    control: Semitones,
    pressure_at_full: Semitones,
    timbre: Option<RoutedTimbre>,
    poly_at_full: Semitones,
}

impl RoutedPitch {
    pub(super) const NONE: Self = Self {
        control: Semitones::new(0.0),
        pressure_at_full: Semitones::new(0.0),
        timbre: None,
        poly_at_full: Semitones::new(0.0),
    };
}

impl<Id: Copy + Eq + core::hash::Hash> Receiver<Id> {
    /// Returns what Channel Pressure, Poly Pressure and the routed Control Change of `channel`
    /// do, as the latest Controller Destination Setting messages said. It is the default for a
    /// channel [not routed](Self::set_routed_channels).
    ///
    /// # Examples
    ///
    /// Route a channel's pressure to a whole octave of pitch:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_ump::Group;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// use tutti_ump::reserved::MaybeReserved;
    /// use tutti_universal_sysex::controller_destination_setting::{
    ///     ControlSource, ControlledParameter, Destination, Message,
    /// };
    /// use tutti_universal_sysex::universal::RealTime;
    /// use tutti_universal_sysex::{Addressed, Recipient, Universal};
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::MIN;
    ///
    /// let octave = Destination {
    ///     parameter: MaybeReserved::Value(ControlledParameter::Pitch),
    ///     range: U7::new(0x4C).unwrap(),
    /// };
    /// let message = Message::new(ControlSource::ChannelPressure, channel)
    ///     .with_destination(octave)
    ///     .unwrap();
    /// receiver.receive_universal(Addressed {
    ///     device_id: Recipient::AllCall,
    ///     message: Universal::RealTime(RealTime::ControllerDestinationSetting(message)),
    /// });
    /// let routing = receiver.controller_destinations(channel);
    /// assert_eq!(routing.channel_pressure.pitch_offset(), Semitones::new(12.0));
    /// assert!(receiver.take_changes().routes.contains(channel));
    /// ```
    #[must_use]
    pub fn controller_destinations(&self, channel: MidiChannel) -> Routing {
        if !self.routed.contains(channel) {
            return Routing::default();
        }
        let route = self.routes[channel.index()];
        Routing {
            channel_pressure: route.channel_pressure,
            poly_pressure: route.poly_pressure,
            control_change: route.control.map(|control| ControlChange {
                controller: control.number,
                ranges: control.ranges,
                position: control.position,
            }),
        }
    }

    /// Returns what the Controller Destination Settings add to note `id` besides its pitch,
    /// which the note has in [its own](tutti_midi_receiver::Receiver::note_pitch), or `None` for a
    /// note the receiver keeps nothing of. Each source is the note's: with a Manager Channel
    /// ([`set_manager`](Self::set_manager)) its Channel Pressure and Control Change 74 are what
    /// its two channels give it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::{MidiChannel, receiver as midi1, channel_voice::NoteNumber};
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{ChannelVoice, Velocity};
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let key = NoteNumber::new(60).unwrap();
    /// let on = ChannelVoice::note_on(key, Velocity::CENTER);
    /// receiver.receive(MidiChannel::MIN, on, 1, |_| None);
    /// let modulation = receiver.note_modulation(1).unwrap();
    /// assert_eq!(modulation.filter_cutoff.get(), 0.0);
    /// ```
    #[must_use]
    pub fn note_modulation(&self, id: Id) -> Option<Modulation> {
        let parts = self.channel_voice.note_pressure_parts(id)?;
        let routing = self.controller_destinations(parts.channel);
        Some(routing.modulation(
            Normalized::round_from(parts.channel_pressure),
            Normalized::round_from(parts.poly_pressure),
            // Where Control Change 74 is the routed one.
            self.channel_voice.note_routed_timbre(id),
        ))
    }

    /// Returns the value `controller` of `channel` acts at: the one the channel has, but for a
    /// routed controller and its LSB, which do the work of their destinations alone
    /// (General MIDI 2 section 4.6.2) and so act at the channel's start for their own.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_midi1::control_change::ControllerNumber;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_ump::Group;
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// # let receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let volume = ControllerNumber::CHANNEL_VOLUME;
    /// let start = ChannelSettings::DEFAULT.controller(volume);
    /// assert_eq!(receiver.acting_controller(MidiChannel::MIN, volume), start);
    /// ```
    #[must_use]
    pub fn acting_controller(
        &self,
        channel: MidiChannel,
        controller: ControllerNumber,
    ) -> ControlValue {
        let settings = if self.is_routed_controller(channel, controller) {
            self.channel_voice.start(channel)
        } else {
            self.channel_voice.channel(channel)
        };
        settings.controller(controller)
    }

    /// Returns the settings of `channel` as they act: the ones it has, but for a routed
    /// controller and its LSB, which are at the channel's start for their own, as
    /// [`acting_controller`](Self::acting_controller) reads them one at a time (General MIDI 2
    /// section 4.6.2).
    ///
    /// An instrument that reads a channel's volume, pan or sends reads them here, so that a
    /// controller which now does other work does not also do its old one.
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
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// # let receiver = Receiver::<u32>::new(Group::MIN, config);
    /// // Nothing is routed, so the settings act as they are.
    /// let acting = receiver.acting_channel(MidiChannel::MIN);
    /// assert_eq!(acting, *receiver.channel_voice_receiver().channel(MidiChannel::MIN));
    /// ```
    #[must_use]
    pub fn acting_channel(&self, channel: MidiChannel) -> ChannelSettings {
        let mut settings = *self.channel_voice.channel(channel);
        if let Some(routed) = self.routed_controller(channel) {
            settings.copy_controller(self.channel_voice.start(channel), routed);
        }
        settings
    }

    /// Takes away what Controller Destination Setting messages gave `channel`: its pressures
    /// do nothing, and the routed Control Change does its own job again, from its start value.
    ///
    /// Turning a MIDI-CI Profile on does this to the Channels it is turned on for (M2-102
    /// section 3.6.1), so call it when your Profile responder says one was turned on.
    /// [`take_changes`](Self::take_changes) names what moved: the routing, the controller, and
    /// the notes' pitch.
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
    /// # use tutti_universal_sysex::controller_destination_setting::Routing;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// receiver.clear_controller_destinations(MidiChannel::MIN);
    /// assert_eq!(receiver.controller_destinations(MidiChannel::MIN), Routing::default());
    /// ```
    pub fn clear_controller_destinations(&mut self, channel: MidiChannel) {
        self.begin();
        let index = channel.index();
        let before = core::mem::take(&mut self.routes[index]);
        if before == Route::default() {
            return;
        }
        if let Some(routed) = before.controller() {
            self.return_controller(channel, routed);
        }
        self.changes.routes.insert(channel);
        self.apply_routing(channel);
    }

    /// Sets which channels take a Controller Destination Setting: all of them at first. The
    /// others ignore the message and their controllers do their own jobs.
    ///
    /// General MIDI 2 leaves its rhythm channels out (section 4.6). What a channel was given
    /// stays and returns with it.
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
    /// use tutti_midi_set::Set;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    ///
    /// let drums = MidiChannel::new(9).unwrap();
    /// let others: Set<MidiChannel> = MidiChannel::all().filter(|&c| c != drums).collect();
    /// receiver.set_routed_channels(others);
    /// assert!(!receiver.routed_channels().contains(drums));
    /// ```
    pub fn set_routed_channels(&mut self, channels: Set<MidiChannel>) {
        self.begin();
        let before = self.routed;
        self.routed = channels;
        for channel in MidiChannel::all() {
            if before.contains(channel) != channels.contains(channel) {
                // One with no routing reads the same either way.
                if self.routes[channel.index()] != Route::default() {
                    self.changes.routes.insert(channel);
                }
                self.return_routed_pedal(channel);
                self.apply_routing(channel);
            }
        }
    }

    /// Returns the channels [`set_routed_channels`](Self::set_routed_channels) set.
    ///
    /// See the example on [`set_routed_channels`](Self::set_routed_channels).
    #[must_use]
    pub fn routed_channels(&self) -> Set<MidiChannel> {
        self.routed
    }

    /// The routed controller of `channel` and its position, where that is not the value the
    /// channel voice receiver has for it: a chase and a report write it besides.
    pub(super) fn routed_position(
        &self,
        channel: MidiChannel,
    ) -> Option<(ControllerNumber, ControlValue)> {
        let control = self.controller_destinations(channel).control_change?;
        let number = ControllerNumber::new(control.controller.get())?;
        let kept = self.channel_voice.channel(channel).controller(number);
        (control.position != kept).then_some((number, control.position))
    }

    pub(super) fn apply_destinations(&mut self, message: &setting::Message) {
        let channel = message.channel;
        if !self.routed.contains(channel) {
            return;
        }
        let ranges = Ranges::from_destinations(message.destinations());
        let index = channel.index();
        match message.source {
            setting::ControlSource::ChannelPressure => {
                self.routes[index].channel_pressure = ranges;
                self.told.channel_pressure.insert(channel);
            }
            setting::ControlSource::PolyKeyPressure => {
                self.routes[index].poly_pressure = ranges;
                self.told.poly_pressure.insert(channel);
            }
            setting::ControlSource::ControlChange(number) => {
                let before = self.routes[index];
                let position = match before.control {
                    Some(control) if control.number == number => control.position,
                    // Where the controller was while it did its own job.
                    _ => ControllerNumber::new(number.get()).map_or(ControlValue::MIN, |number| {
                        self.channel_voice.channel(channel).controller(number)
                    }),
                };
                self.told.unsure_routes.remove(channel);
                if before
                    .controller()
                    .is_none_or(|old| old.get() != number.get())
                {
                    self.told.position.remove(channel);
                }
                self.routes[index].control = Some(Control {
                    number,
                    ranges,
                    position,
                });
                // General MIDI 2 section 4.6.2: one controller at a time, and the one routed
                // before goes back to its own job at its start.
                if let Some(old) = before.controller()
                    && old.get() != number.get()
                {
                    self.return_controller(channel, old);
                }
                self.return_routed_pedal(channel);
            }
        }
        self.changes.routes.insert(channel);
        self.apply_routing(channel);
    }

    fn return_controller(&mut self, channel: MidiChannel, controller: ControllerNumber) {
        let Some(data) = DataController::new(controller) else {
            return;
        };
        let item = ChannelItem::Controller(data);
        let start = *self.channel_voice.start(channel);
        let before = self.channel_voice.channel(channel).controller(controller);
        self.return_base_item(channel, item, &start);
        if self.channel_voice.channel(channel).controller(controller) != before {
            self.changes.base.channels.insert(channel);
            self.changes.base.items.insert(item);
            self.changes.base.controllers.insert(controller);
        }
    }

    /// Whether `controller` is the Control Change `channel` routes, or its LSB.
    pub(super) fn is_routed_controller(
        &self,
        channel: MidiChannel,
        controller: ControllerNumber,
    ) -> bool {
        self.routed_controller(channel)
            .is_some_and(|routed| controller == routed || routed.lsb() == Some(controller))
    }

    /// The Control Change that does its destinations' work alone on `channel`.
    fn routed_controller(&self, channel: MidiChannel) -> Option<ControllerNumber> {
        let routes = self.routed.contains(channel);
        routes
            .then(|| self.routes[channel.index()].controller())
            .flatten()
    }

    /// Takes a Control Change the channel routes, which does its destinations' work alone
    /// (General MIDI 2 section 4.6.2). Returns `false` for one not routed, which the channel
    /// voice receiver is still to read.
    pub(super) fn take_routed(
        &mut self,
        channel: MidiChannel,
        controller: ControllerNumber,
        value: ControlValue,
    ) -> bool {
        if !self.is_routed_controller(channel, controller) {
            return false;
        }
        if let Some(control) = &mut self.routes[channel.index()].control
            && control.number.get() == controller.get()
        {
            control.position = value;
            self.told.position.insert(channel);
            self.told.unsure_positions.remove(channel);
            self.changes.routes.insert(channel);
        }
        self.changes.base.channels.insert(channel);
        self.changes.base.controllers.insert(controller);
        self.apply_routing(channel);
        true
    }

    /// Brings the routed controller's position to what a Reset All Controllers of `value` makes
    /// of that controller.
    pub(super) fn reset_position(&mut self, channel: MidiChannel, value: ControlValue) {
        let Some(number) = self.routes[channel.index()].controller() else {
            return;
        };
        let mut settings = *self.channel_voice.channel(channel);
        let Some(control) = &mut self.routes[channel.index()].control else {
            return;
        };
        settings.set_controller(number, control.position);
        settings.reset_by(
            &self.channel_voice.reset_lists(channel),
            value,
            self.channel_voice.start(channel),
        );
        let position = settings.controller(number);
        if position != control.position {
            control.position = position;
            self.changes.routes.insert(channel);
        }
    }

    /// Puts the routed controller's position at what `values` gives it.
    pub(super) fn return_position(&mut self, channel: MidiChannel, values: &ChannelSettings) {
        let Some(number) = self.routes[channel.index()].controller() else {
            return;
        };
        if let Some(control) = &mut self.routes[channel.index()].control
            && control.position != values.controller(number)
        {
            control.position = values.controller(number);
            self.changes.routes.insert(channel);
        }
    }

    /// Gives `channel`'s notes the pitch its routing adds, where that is another than it added
    /// last.
    pub(super) fn apply_routing(&mut self, channel: MidiChannel) {
        let routing = self.controller_destinations(channel);
        let mut pitch = RoutedPitch {
            pressure_at_full: routing.channel_pressure.pitch_offset(),
            poly_at_full: routing.poly_pressure.pitch_offset(),
            ..RoutedPitch::NONE
        };
        if let Some(routed) = routing.control_change {
            let at_full = routed.ranges.pitch_offset();
            if routed.controller.get() == ControllerNumber::SOUND_CONTROLLER_5.get() {
                pitch.timbre = Some(RoutedTimbre {
                    pitch_at_full: at_full,
                    position: routed.position,
                });
            } else {
                pitch.control = at_full * Normalized::round_from(routed.position).get();
            }
        }
        let index = channel.index();
        let applied = self.routed_pitch[index];
        self.routed_pitch[index] = pitch;
        if pitch.control != applied.control {
            self.channel_voice.set_pitch_control(channel, pitch.control);
            self.take_events();
        }
        if pitch.pressure_at_full != applied.pressure_at_full {
            self.channel_voice
                .set_channel_pressure_pitch_control(channel, pitch.pressure_at_full);
            self.take_events();
        }
        if pitch.timbre != applied.timbre {
            self.channel_voice.set_routed_timbre(channel, pitch.timbre);
            self.take_events();
        }
        if pitch.poly_at_full != applied.poly_at_full {
            self.channel_voice
                .set_poly_key_pressure_pitch_control(channel, pitch.poly_at_full);
            self.take_events();
        }
    }
}
