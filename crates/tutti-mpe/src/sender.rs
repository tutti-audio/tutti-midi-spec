//! Turns ordinary MIDI 2.0 notes into MPE, to drive an MPE synthesizer.
//!
//! In MIDI 2.0 each note can already bend on its own. An MPE synthesizer expects each note on a
//! channel of its own instead. [`Sender`] gives every note such a *Member Channel* and sends the
//! note's pitch, pressure and timbre there.
//!
//! # Examples
//!
//! See [`Sender`].
//!
//! # Zones
//!
//! Give the sender its zones with [`configure`](Sender::configure), which also tells the
//! synthesizer about them. When something else set the zones up, such as the MIDI-CI MPE Profile
//! (M2-120), give them with [`set_layout`](Sender::set_layout). The rules of each are a
//! [`Layout`].
//!
//! # Choosing a channel
//!
//! Which channel a note gets is decided by a [`MemberChoice`] (M1-100 Appendix A.3):
//! [`LeastActive`] by default, [`IdleLongest`], or your own.

use alloc::boxed::Box;
use alloc::vec::Vec;

use tutti_midi_receiver::{NoteControl, NoteEvent, PerNoteCapacity, PerNoteState};
use tutti_midi_set::Set;
use tutti_midi1::channel_voice::Message as Midi1;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::control_change::{ChannelState, ControllerNumber, StateValue};
use tutti_midi1::parameter_number::{DataEntry, PitchBendSensitivity, Rpn};
use tutti_midi1::system::{self, RealTime};
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::function_block::GroupsSpanned;
use tutti_ump::midi2::{
    Attribute, BendValue, ChannelVoice, ControlValue, Pitch, RegisteredPerNoteController, Velocity,
};
use tutti_ump::reserved::MaybeReserved;
use tutti_ump::translation::Translator;
use tutti_ump::{Address, Group as UmpGroup, Message, Ump};
use tutti_units::{Bipolar, RoundFrom, Semitones};

use crate::zone::{Configuration, Kind, MemberCount};
use crate::{Layout, Zones, mcm};

mod member_choice;
mod mode;

pub use member_choice::{Candidate, IdleLongest, LeastActive, MemberChoice};
pub use mode::{MemberMode, ModeError};

const CHANNELS: usize = 16;
const GROUPS: usize = 16;
/// The most Member Channels a zone has.
const MAX_MEMBERS: usize = 15;

/// The per-note controller of MPE's third dimension of control (M2-120 section
/// 4.5), the one a receiver makes of Control Change 74 on a Member.
const THIRD_DIMENSION: u8 = ControllerNumber::SOUND_CONTROLLER_5.get();

/// Takes MIDI 2.0 messages and sends them on as MPE.
///
/// The sender suits a synthesizer set up for MPE 1.1 (M1-100), or one with the MIDI-CI MPE Profile
/// (M2-120) turned on. It takes MIDI 2.0 or MIDI 1.0 input. Its output is MIDI 2.0 Channel Voice,
/// which [`Message::to_midi1`](tutti_ump::Message::to_midi1) turns into MIDI 1.0.
///
/// It is meant for an ordinary thread, not a real-time audio callback: it allocates. To undo
/// input you fed but did not send, restore a clone made before.
///
/// # Examples
///
/// Set up a zone, then feed a note:
///
/// ```
/// use tutti_midi1::MidiChannel;
/// use tutti_midi1::channel_voice::NoteNumber;
/// use tutti_mpe::Zones;
/// use tutti_mpe::sender::Sender;
/// use tutti_mpe::zone::{Configuration, Kind, MemberCount};
/// use tutti_ump::midi2::{Attribute, ChannelVoice, Velocity};
/// use tutti_ump::{Address, Group, Message};
///
/// let mut sender = Sender::<Zones>::new();
/// let lower = Configuration::new(Kind::Lower, MemberCount::new(7).unwrap());
/// let mut out = Vec::new();
/// sender.configure(Group::MIN, Some(Zones::from_zone(lower.into())), |ump| out.push(ump));
/// assert_eq!(out.len(), 1); // The MPE Configuration Message.
///
/// let note_on = ChannelVoice::NoteOn {
///     note: NoteNumber::new(60).unwrap(),
///     velocity: Velocity::CENTER,
///     attribute: Attribute::NoAttributeData,
/// };
/// let message = Message::Midi2ChannelVoice(Address::from(MidiChannel::MIN), note_on);
/// assert!(sender.feed(message.into(), |ump| out.push(ump)));
/// // The note went to a Member Channel, not the Manager Channel 0 it came in on.
/// let Ok(Message::Midi2ChannelVoice(address, sent)) = out.last().unwrap().decode() else {
///     panic!()
/// };
/// assert_eq!(sent, note_on);
/// assert_eq!(address.channel.get(), 1);
///
/// // The synthesizer refused the zone: the next message sends it again, first.
/// sender.resend_configuration(Group::MIN);
/// out.clear();
/// sender.feed(message.into(), |ump| out.push(ump));
/// assert!(out.len() > 1);
/// ```
///
/// # Outside a zone
///
/// A Group with no zone, and a channel in none, pass through unchanged. The MPE Configuration
/// Message is the exception, below.
///
/// # Notes and channels
///
/// A note takes the Member Channel the [`MemberChoice`] picks (M1-100 Appendix A.3 leaves this
/// to the sender): [`LeastActive`] unless [`with_choice`](Self::with_choice) names another. A
/// key struck again stays on its channel. Any channel of a zone can be a source of notes, the
/// Manager too.
///
/// When a Member Channel plays several notes, it holds the last change of any of them. A note
/// that joins one changes nothing on the channel.
///
/// # Pitch
///
/// A Member Channel's Pitch Bend is the whole bend of its note. It adds up:
///
/// - the source channel's Pitch Bend, over its range (RPN 0/0);
/// - the note's Per-Note Pitch Bend, over its range (RPN 0/7);
/// - a pitch given by a Note On attribute or Registered Per-Note Controller 3
///   ([`PerNoteState`] has the rules).
///
/// A bend past the zone's range is sent as the end of the range.
///
/// # The Manager's own values
///
/// A source on the Manager Channel speaks for the whole zone (M1-100 sections 2.2.6 to 2.2.8).
/// Its Pitch Bend, Channel Pressure and Control Change 74 go out on the Manager Channel, and
/// are not added to any Member's. Its own notes take no channel values on their Members. Its
/// bend range (RPN 0/0) goes to the Manager Channel.
///
/// Where the zone has one range for both, as in the MPE Profile (M2-120 section 3.5), the range
/// covers the Manager source's too. Its bend is then sent as the part of the wider range that
/// gives the same pitch.
///
/// The zone's bend range is the widest Per-Note Pitch Bend range of its source channels, and at
/// least the range the zone was set with, in whole semitones up to 96. It is sent on every
/// Member Channel the layout lets take it (M1-100 section 2.2.5), else on the Manager Channel
/// (the MPE Profile's one range, M2-120 section 3.5).
///
/// # Pressure and timbre
///
/// A Member's Channel Pressure is the greater of its note's and its source channel's. Its
/// Control Change 74 is its note's (Assignable Per-Note Controller 74), else its source
/// channel's, else the centre.
///
/// Both are sent before the Note On (M1-100 section 2.4) and again as they change, in the form
/// [`Layout::filter_transmitted`] gives, and not at all when it gives none.
///
/// # Other messages
///
/// Any other message is sent on the Manager Channel as it is, when the Manager is its source and
/// the layout lets it. From a Member Channel nothing is sent: it would act on one source channel
/// of many, and a zone has one Manager.
///
/// - All Sound Off and All Notes Off from a Member become Note Offs of its notes.
/// - The Manager's All Sound Off goes to every Member Channel, since an MPE 1.1 Manager Channel
///   is not sent it (M1-100 Appendix E).
/// - What the layout forbids the Manager Channel is never sent (for MPE 1.1, M1-100 Appendix E's
///   Omni On, Mono Mode On and Poly Mode On).
/// - Per-note controllers that MPE has no message for are never sent.
///
/// # A configuration message in the input
///
/// An MPE Configuration Message from a source (RPN 0/6 on Channel 1 or 16, M1-100 section 2.2.1)
/// reconfigures the synthesizer it reaches, so the sender follows it. The zones of
/// [`configure`](Self::configure), or of [`set_layout`](Self::set_layout), become what the
/// message makes of them ([`Layout::apply_configuration`]). The message is sent on as it is, on
/// whichever channel it names, a Member of the other zone included. The notes of a channel that
/// joined or left a zone are forgotten, and the bend range is sent again (section 2.2.5).
///
/// While the Group has a layout whose rules have no such message, such as the MIDI-CI MPE
/// Profile's (M2-120 section 2.2), it is not sent. From a MIDI 1.0 source the message is
/// complete at its Data Entry MSB.
///
/// # System Reset
///
/// A System Reset (`FF`) puts its Group back as a new sender has it, and is sent on. It returns
/// a device to its power-up condition (MIDI 1.0 Detailed Specification, System Reset), and a
/// sender powers up with no zone:
///
/// - The zones of [`configure`](Self::configure) and of [`set_layout`](Self::set_layout) go.
///   Give them again if you want them. No MPE Configuration Message is sent, since M1-100 has no
///   rule by which a reset configures zones.
/// - Sounding notes are forgotten with no Note Off.
/// - What the source channels were told, and half-received MIDI 1.0 controller sequences, are
///   forgotten.
///
/// Other Groups keep their state.
#[derive(Clone, Debug)]
pub struct Sender<L = Zones, C = LeastActive> {
    choice: C,
    /// Reads a source's MIDI 1.0 messages, whose controllers are sequences of several.
    translator: Box<Translator>,
    /// What each channel of each Group was told, in a zone or not.
    sources: Box<[[Source; CHANNELS]; GROUPS]>,
    groups: [GroupState<L>; GROUPS],
}

impl<L: Layout, C: MemberChoice + Default> Default for Sender<L, C> {
    fn default() -> Self {
        Self::with_choice(C::default())
    }
}

impl<L: Layout> Sender<L> {
    /// Creates a sender with no zone, which passes everything through.
    ///
    /// Notes get the channel [`LeastActive`] picks. See [the type's example](Self#examples).
    #[must_use]
    pub fn new() -> Self {
        Self::with_choice(LeastActive)
    }
}

impl<L: Layout, C: MemberChoice> Sender<L, C> {
    /// Creates a sender with no zone, where `choice` picks each note's Member Channel.
    ///
    /// See [`MemberChoice`] for an example.
    #[must_use]
    pub fn with_choice(choice: C) -> Self {
        Self {
            choice,
            translator: Box::new(Translator::new()),
            sources: Box::new([[Source::DEFAULT; CHANNELS]; GROUPS]),
            groups: [const { GroupState::NONE }; GROUPS],
        }
    }

    /// Takes zones on `group` that something else put in force, such as the MIDI-CI MPE Profile.
    ///
    /// No MPE Configuration Message is sent for them. Use [`configure`](Self::configure) when the
    /// sender should set up the synthesizer itself.
    ///
    /// The notes of a zone that went away, or whose channels changed, are forgotten, since the
    /// synthesizer stops them (M1-100 section 2.2.3, M2-120 section 3.3). A zone that stays keeps
    /// its notes, even if its range or message forms changed. A zone's bend range is sent before
    /// its first note.
    ///
    /// # Together with `configure`
    ///
    /// While a Group has such a layout, the zones of [`configure`](Self::configure) are kept and
    /// not used. When the layout goes (`None`), they apply again, and their Configuration Messages
    /// are sent ahead of the next packet fed on the Group. Each zone is sent one, since the
    /// synthesizer's state is no longer known.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_mpe::Zones;
    /// use tutti_mpe::sender::Sender;
    /// use tutti_mpe::zone::{Configuration, Kind, MemberCount};
    /// use tutti_ump::Group;
    ///
    /// let mut sender = Sender::<Zones>::new();
    /// let lower = Configuration::new(Kind::Lower, MemberCount::new(7).unwrap());
    /// sender.set_layout(Group::MIN, Some(Zones::from_zone(lower.into())));
    /// assert!(sender.is_alternate_translation_active(Group::MIN));
    /// sender.set_layout(Group::MIN, None);
    /// assert!(!sender.is_alternate_translation_active(Group::MIN));
    /// ```
    pub fn set_layout(&mut self, group: UmpGroup, layout: Option<L>) {
        let state = &mut self.groups[group.index()];
        state.layout = layout;
        state.unconfirmed |= layout.is_some() && state.configured.is_some();
        self.apply(group);
    }

    /// Returns whether `group` has MPE zones, so that input in them is translated and not passed
    /// on.
    ///
    /// The MIDI 2.0 specification calls this an Alternate Translation Mode and has a product tell
    /// its user when one is active (M2-104 Appendix D.4 and D.4.2). It is so whether the zones came
    /// from [`set_layout`](Self::set_layout), [`configure`](Self::configure) or a Configuration
    /// Message in the input.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_mpe::Zones;
    /// use tutti_mpe::sender::Sender;
    /// use tutti_mpe::zone::{Configuration, Kind, MemberCount};
    /// use tutti_ump::Group;
    ///
    /// let mut sender = Sender::<Zones>::new();
    /// assert!(!sender.is_alternate_translation_active(Group::MIN));
    /// let lower = Configuration::new(Kind::Lower, MemberCount::new(7).unwrap());
    /// sender.configure(Group::MIN, Some(Zones::from_zone(lower.into())), |_| {});
    /// assert!(sender.is_alternate_translation_active(Group::MIN));
    /// ```
    #[must_use]
    pub fn is_alternate_translation_active(&self, group: UmpGroup) -> bool {
        self.groups[group.index()].active().is_some()
    }

    /// Sets the MPE 1.1 zones of `group`, and calls `out` with the messages that tell the
    /// synthesizer.
    ///
    /// Each zone that starts or changes its Member Channels gets an MPE Configuration Message
    /// (M1-100 section 2.2.1). Each zone that goes away gets one with no Member Channels. A zone
    /// that stays the same keeps its notes and gets no message.
    ///
    /// The notes of a zone that went away, or whose channels changed, are forgotten, since the
    /// synthesizer stops them (section 2.2.3). A zone's Member Channel bend range is sent before
    /// its first note. While the Group has a layout from [`set_layout`](Self::set_layout), these
    /// zones are kept and nothing is sent.
    ///
    /// See [the type's example](Self#examples).
    pub fn configure(&mut self, group: UmpGroup, zones: Option<Zones>, mut out: impl FnMut(Ump)) {
        self.groups[group.index()].zones = zones;
        self.apply(group);
        self.send_configuration(group, &mut out);
    }

    /// Takes the zones in use on `group` from what it was given.
    fn apply(&mut self, group: UmpGroup) {
        let sources = &self.sources[group.index()];
        let state = &mut self.groups[group.index()];
        match state.active() {
            None => state.playing = None,
            Some(active) => match &mut state.playing {
                Some(playing) => playing.set_active(active, sources),
                none => none
                    .insert(Box::new(Playing::new(active)))
                    .set_active(active, sources),
            },
        }
    }

    /// Sends the zones of `group` again, ahead of the next packet fed on it.
    ///
    /// Call it when the synthesizer may not have the zones it was sent, for instance after the
    /// device refused a Configuration Message. Both sides get their zone, or no zone, again. The
    /// notes of the Group's zones are forgotten, since the synthesizer stops them (M1-100 section
    /// 2.2.3).
    ///
    /// See [the type's example](Self#examples).
    pub fn resend_configuration(&mut self, group: UmpGroup) {
        self.groups[group.index()].unconfirmed = true;
    }

    /// Calls `out` with the MPE Configuration Messages that take what the receiver of `group`
    /// was configured with to the zones of [`configure`](Self::configure). Nothing is sent
    /// while the Group has a layout of [`set_layout`](Self::set_layout).
    fn send_configuration(&mut self, group: UmpGroup, out: &mut impl FnMut(Ump)) {
        let state = &mut self.groups[group.index()];
        if state.layout.is_some() {
            return;
        }
        let wanted = state.zones;
        let unconfirmed = core::mem::take(&mut state.unconfirmed);
        if unconfirmed {
            configuration_messages(None, wanted, group, out);
            state.playing = None;
        } else {
            configuration_messages(Some(state.configured), wanted, group, out);
        }
        state.configured = wanted;
        if unconfirmed {
            self.apply(group);
        }
    }

    /// Sends channel values again, for a synthesizer that may have lost them.
    ///
    /// Each Member Channel gets its values again at its next change or note, and each zone its bend
    /// range. Nothing is sent by this call.
    pub fn resend(&mut self) {
        for playing in self.groups.iter_mut().filter_map(|g| g.playing.as_mut()) {
            playing.resend();
        }
    }

    /// Takes one input packet and calls `out` with each packet to send for it, in order.
    ///
    /// Returns `false` for a message in a zone that MPE never sends; `out` is not called for that
    /// message. `true` with no call means the message changes no sounding note.
    ///
    /// # What happens to each packet
    ///
    /// - A channel message in a zone is translated. A MIDI 1.0 message follows the rules of the
    ///   MIDI 2.0 one it means ([`Translator`]).
    /// - A System Reset first returns its Group to power-up (see [`Sender`]), then passes.
    /// - An MPE Configuration Message changes the sender's zones, or gives `false` (see
    ///   [`Sender`]).
    /// - Anything else that is not a channel message, or is on a channel in no zone, passes
    ///   unchanged.
    ///
    /// Zones waiting to be sent again are written first. See [the type's example](Sender#examples).
    pub fn feed(&mut self, packet: Ump, mut out: impl FnMut(Ump)) -> bool {
        let address = match packet.decode() {
            Ok(Message::Midi1ChannelVoice(address, _) | Message::Midi2ChannelVoice(address, _)) => {
                address
            }
            Ok(Message::System(group, system::Message::RealTime(RealTime::Reset))) => {
                self.power_up(group);
                out(packet);
                return true;
            }
            _ => {
                out(packet);
                return true;
            }
        };
        let meant = self.midi2_meaning(packet, address);
        self.send_configuration(address.group, &mut out);
        let sources = &mut self.sources[address.group.index()];
        let source = &mut sources[address.channel.index()];
        let meant = meant.map(|voice| L::control_change_form(source.resolve_relative(voice)));
        if let Some(voice) = meant {
            source.observe(voice);
        }
        if let Some(voice) = meant
            && let Some(message) = configuration_message(address.channel, voice)
        {
            let taken = self.take_configuration(address.group, message);
            if taken {
                out(Message::midi2(address, voice).into());
            }
            return taken;
        }
        let playing = self.groups[address.group.index()].playing.as_mut();
        let found = playing.and_then(|p| Some((p.zone_of(address.channel)?, p)));
        let Some((zone, playing)) = found else {
            out(packet);
            return true;
        };
        let mut send = send_on_group(address.group, &mut out);
        let choice = &mut self.choice;
        meant.is_none_or(|voice| {
            playing.route(&zone, sources, address.channel, voice, choice, &mut send)
        })
    }

    /// Takes everything kept of `group` to what a new sender has.
    fn power_up(&mut self, group: UmpGroup) {
        self.translator.reset_group(group);
        self.sources[group.index()] = [Source::DEFAULT; CHANNELS];
        self.groups[group.index()] = GroupState::NONE;
    }

    /// What `packet` of `address` means in MIDI 2.0, or `None` while it is part of a sequence
    /// not yet complete. An MPE Configuration Message is complete at its Data Entry MSB, since
    /// the LSB has no function (M1-100 section 2.2.1).
    fn midi2_meaning(&mut self, packet: Ump, address: Address) -> Option<ChannelVoice> {
        let mut meant = self.translator.push(packet).packet();
        let data_entry = matches!(
            packet.decode(),
            Ok(Message::Midi1ChannelVoice(
                _,
                Midi1::ControlChange {
                    controller: ControllerNumber::DATA_ENTRY_MSB,
                    ..
                }
            ))
        );
        let manager = [Kind::Lower, Kind::Upper]
            .map(Kind::manager_channel)
            .contains(&address.channel);
        if data_entry
            && manager
            && self.translator.selected_registered(address) == Some(Rpn::MPE_CONFIGURATION_MESSAGE)
        {
            meant = meant.or_else(|| self.translator.flush_channel(address));
        }
        match meant?.decode() {
            Ok(Message::Midi2ChannelVoice(_, voice)) => Some(voice),
            _ => None,
        }
    }

    /// Takes the zones of `group` to what `message` makes of the receiver's, and returns whether
    /// the rules in force have such a message.
    fn take_configuration(&mut self, group: UmpGroup, message: mcm::Message) -> bool {
        let state = &mut self.groups[group.index()];
        if let Some(layout) = state.layout {
            let Some(layout) = L::apply_configuration(Some(layout), message) else {
                return false;
            };
            state.layout = layout;
            // With no zone left, those kept for when the layout goes are not the receiver's.
            if layout.is_none() {
                state.zones = None;
                state.configured = None;
                state.unconfirmed = false;
            }
        } else {
            state.zones = Zones::apply(state.zones, message);
            state.configured = state.zones;
        }
        self.apply(group);
        if let Some(playing) = &mut self.groups[group.index()].playing {
            // The receiver set the sensitivities of the message's zone anew (section 2.2.5).
            playing.ranges[message.kind().manager_channel().index()] = None;
        }
        true
    }
}

/// The MPE Configuration Message `voice` is on `channel`, if it is one.
fn configuration_message(channel: MidiChannel, voice: ChannelVoice) -> Option<mcm::Message> {
    let ChannelVoice::RegisteredController { controller, value } = voice else {
        return None;
    };
    mcm::Message::try_from((channel, controller, DataEntry::from(value))).ok()
}

/// What one Group was given and uses.
#[derive(Clone, Debug)]
struct GroupState<L> {
    /// The layout something else put in force, which takes precedence.
    layout: Option<L>,
    /// The MPE 1.1 zones an application chose.
    zones: Option<Zones>,
    /// The MPE 1.1 zones the receiver was sent Configuration Messages for.
    configured: Option<Zones>,
    /// The receiver may not hold `configured`: the next configuration tells
    /// each side what it is.
    unconfirmed: bool,
    /// What plays in the zones in use, if there are any.
    playing: Option<Box<Playing<L>>>,
}

impl<L: Layout> GroupState<L> {
    const NONE: Self = Self {
        layout: None,
        zones: None,
        configured: None,
        unconfirmed: false,
        playing: None,
    };

    /// The zones in use: the layout's, else the configured ones.
    fn active(&self) -> Option<Active<L>> {
        self.layout
            .map(Active::Layout)
            .or_else(|| self.zones.map(Active::Zones))
    }
}

/// The zones in use on a Group, with their rules.
#[derive(Clone, Copy, Debug)]
enum Active<L> {
    /// A layout of [`Sender::set_layout`].
    Layout(L),
    /// The zones of [`Sender::configure`].
    Zones(Zones),
}

impl<L: Layout> Active<L> {
    fn manager_of(&self, channel: MidiChannel) -> Option<MidiChannel> {
        match self {
            Self::Layout(layout) => layout.manager_of(channel),
            Self::Zones(zones) => zones.manager_of(channel),
        }
    }

    fn pitch_bend_sensitivity(&self, channel: MidiChannel) -> Option<PitchBendSensitivity> {
        match self {
            Self::Layout(layout) => layout.pitch_bend_sensitivity(channel),
            Self::Zones(zones) => Layout::pitch_bend_sensitivity(zones, channel),
        }
    }

    fn filter_transmitted(
        &self,
        channel: MidiChannel,
        voice: ChannelVoice,
    ) -> Option<ChannelVoice> {
        match self {
            Self::Layout(layout) => layout.filter_transmitted(channel, voice),
            Self::Zones(zones) => zones.filter_transmitted(channel, voice),
        }
    }

    /// The forms `channel` is sent the three controls of a note in.
    fn forms(&self, channel: MidiChannel) -> [Option<ChannelVoice>; 3] {
        [
            ChannelVoice::PitchBend(BendValue::CENTER),
            ChannelVoice::ChannelPressure(ControlValue::MIN),
            timbre_message(ControlValue::CENTER),
        ]
        .map(|voice| self.filter_transmitted(channel, voice))
    }
}

/// CC 74, which MPE uses for the third dimension.
const fn timbre_message(value: ControlValue) -> ChannelVoice {
    ChannelVoice::ControlChange {
        controller: ControllerNumber::SOUND_CONTROLLER_5,
        value,
    }
}

/// A zone as the sender plays in it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PlayedZone {
    /// Whether [`Sender::set_layout`] gave it, and not [`Sender::configure`].
    from_layout: bool,
    manager: MidiChannel,
    members: Set<MidiChannel>,
    /// The bend range the zone starts with.
    range: Semitones,
    /// The channels the bend range is sent on.
    range_channels: Set<MidiChannel>,
}

impl PlayedZone {
    /// The zone of `manager` in `active`, or `None` when it has no Member Channel.
    fn new<L: Layout>(active: &Active<L>, manager: MidiChannel) -> Option<Self> {
        let members: Set<MidiChannel> = MidiChannel::all()
            .filter(|&c| c != manager && active.manager_of(c) == Some(manager))
            .collect();
        let range = active.pitch_bend_sensitivity(members.first()?)?.range();
        let sensitivity = ChannelVoice::RegisteredController {
            controller: Rpn::PITCH_BEND_SENSITIVITY,
            value: ControlValue::MIN,
        };
        let mut range_channels: Set<MidiChannel> = members
            .into_iter()
            .filter(|&c| active.filter_transmitted(c, sensitivity).is_some())
            .collect();
        if range_channels.is_empty() {
            range_channels.insert(manager);
        }
        Some(Self {
            from_layout: matches!(active, Active::Layout(_)),
            manager,
            members,
            range,
            range_channels,
        })
    }

    /// What a zone keeps its notes by: another range or other forms do not
    /// stop them (M1-100 section 2.2.3, M2-120 section 3.3).
    /// Whether the zone's one bend range is the Manager's too (M2-120 section 3.5).
    fn has_one_range(&self) -> bool {
        self.range_channels.contains(self.manager)
    }

    fn identity(&self) -> (bool, MidiChannel, Set<MidiChannel>) {
        (self.from_layout, self.manager, self.members)
    }
}

/// The MPE Configuration Messages (M1-100 section 2.2.1) in `group` that take a
/// receiver configured with the zones `had` to `want`, the ones that turn a zone
/// off first, then the lower zone's before the upper's: a zone that takes the
/// channels of one that goes never overlaps it. `had` is `None` when what the
/// receiver has is not known, and each side is then told what it is.
fn configuration_messages(
    had: Option<Option<Zones>>,
    want: Option<Zones>,
    group: UmpGroup,
    out: &mut impl FnMut(Ump),
) {
    let members = |zones: Option<Zones>, kind| -> Option<MemberCount> {
        let zone = *zones?.zone(kind)?;
        Some(zone.configuration().member_count())
    };
    let messages = [Kind::Lower, Kind::Upper].map(|kind| {
        let want = members(want, kind);
        if had.is_some_and(|had| members(had, kind) == want) {
            return None;
        }
        Some(match want {
            Some(count) => mcm::Message::Configure(Configuration::new(kind, count)),
            None => mcm::Message::Deactivate(kind),
        })
    });
    let off = messages
        .into_iter()
        .flatten()
        .filter(|m| matches!(m, mcm::Message::Deactivate(_)));
    let on = messages
        .into_iter()
        .flatten()
        .filter(|m| matches!(m, mcm::Message::Configure(_)));
    for message in off.chain(on) {
        let (channel, voice) = message.to_channel_voice();
        out(Message::midi2(Address { group, channel }, voice).into());
    }
}

/// The zone each channel of a Group is in.
#[derive(Clone, Copy, Debug)]
struct ByChannel([Option<PlayedZone>; CHANNELS]);

impl ByChannel {
    fn new<L: Layout>(active: &Active<L>) -> Self {
        let mut by_channel = [None; CHANNELS];
        for manager in MidiChannel::all().filter(|&c| active.manager_of(c) == Some(c)) {
            if let Some(zone) = PlayedZone::new(active, manager) {
                for channel in core::iter::once(manager).chain(zone.members) {
                    by_channel[channel.index()] = Some(zone);
                }
            }
        }
        Self(by_channel)
    }

    fn zone_of(&self, channel: MidiChannel) -> Option<&PlayedZone> {
        self.0[channel.index()].as_ref()
    }
}

/// Sends a MIDI 2.0 message on a channel of `group` through `out`.
fn send_on_group(
    group: UmpGroup,
    out: &mut impl FnMut(Ump),
) -> impl FnMut(MidiChannel, ChannelVoice) {
    move |channel, voice| out(Message::midi2(Address { group, channel }, voice).into())
}

/// What a source channel was last told of what its notes take from it.
#[derive(Clone, Copy, Debug)]
struct Source {
    bend: BendValue,
    /// Pitch Bend Sensitivity (RPN 0/0): semitones and cents.
    bend_range: PitchBendSensitivity,
    /// Sensitivity of Per-Note Pitch Bend (RPN 0/7), Q7.25 semitones; `None`
    /// until told, which is the MPE Member default.
    note_range: Option<ControlValue>,
    pressure: ControlValue,
    brightness: Option<ControlValue>,
}

impl Source {
    const DEFAULT: Self = Self {
        bend: BendValue::CENTER,
        bend_range: PitchBendSensitivity::from_semitones(const { U7::new(2).unwrap() }),
        note_range: None,
        pressure: ControlValue::MIN,
        brightness: None,
    };

    /// The word of the per-note sensitivity (RPN 0/7).
    fn note_range_word(&self) -> ControlValue {
        self.note_range.unwrap_or_else(|| {
            let default = crate::Zone::MEMBER_CHANNEL_DEFAULT.to_data_entry();
            ControlValue::from(default)
        })
    }

    /// The per-note sensitivity (RPN 0/7) in semitones.
    fn note_semitones(&self) -> Semitones {
        Pitch::from_q7_25(self.note_range_word().get()).to_semitones()
    }

    /// `voice`, a change of a bend range by a delta as the range it makes
    /// (M2-104 section 7.4.8), which stops at either end.
    fn resolve_relative(&self, voice: ChannelVoice) -> ChannelVoice {
        let ChannelVoice::RelativeRegisteredController { controller, data } = voice else {
            return voice;
        };
        let now = match controller {
            Rpn::PITCH_BEND_SENSITIVITY => ControlValue::from(self.bend_range.to_data_entry()),
            Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND => self.note_range_word(),
            _ => return voice,
        };
        ChannelVoice::RegisteredController {
            controller,
            value: now.saturating_add_signed(data),
        }
    }

    fn observe(&mut self, voice: ChannelVoice) {
        match voice {
            ChannelVoice::PitchBend(value) => self.bend = value,
            ChannelVoice::ChannelPressure(value) => self.pressure = value,
            ChannelVoice::ControlChange {
                controller: ControllerNumber::SOUND_CONTROLLER_5,
                value,
            } => self.brightness = Some(value),
            ChannelVoice::ControlChange {
                controller: ControllerNumber::RESET_ALL_CONTROLLERS,
                ..
            } => {
                self.bend = BendValue::CENTER;
                self.pressure = ControlValue::MIN;
            }
            ChannelVoice::RegisteredController { controller, value } => {
                if controller == Rpn::PITCH_BEND_SENSITIVITY {
                    // Cents of 100 or more are no cents: the entry is refused.
                    if let Ok(range) = PitchBendSensitivity::try_from(DataEntry::from(value)) {
                        self.bend_range = range;
                    }
                } else if controller == Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND {
                    self.note_range = Some(value);
                }
            }
            _ => {}
        }
    }
}

/// A sounding note of a zone.
#[derive(Clone, Copy, Debug)]
struct Note {
    id: u32,
    source: MidiChannel,
    key: NoteNumber,
    /// The Member it plays on.
    member: MidiChannel,
    told: Told,
}

/// What a note was told of itself, apart from its channel.
#[derive(Clone, Copy, Debug)]
struct Told {
    /// Its sounding pitch from its key's.
    pitch: Semitones,
    pressure: ControlValue,
    brightness: Option<ControlValue>,
}

impl Told {
    const DEFAULT: Self = Self {
        pitch: Semitones::new(0.0),
        pressure: ControlValue::MIN,
        brightness: None,
    };
}

impl Note {
    /// The source channel and key, which no other sounding note has.
    fn source_key(&self) -> (MidiChannel, NoteNumber) {
        (self.source, self.key)
    }

    fn apply_control(&mut self, control: NoteControl) {
        match control {
            NoteControl::Pitch { key, per_note_bend } => {
                let from_key = (key + per_note_bend).get() - f64::from(self.key.get());
                self.told.pitch = Semitones::new(from_key);
            }
            NoteControl::Pressure(value) => self.told.pressure = value,
            NoteControl::Assignable(THIRD_DIMENSION, value)
            | NoteControl::Registered(RegisteredPerNoteController::SoundController5, value) => {
                self.told.brightness = Some(value);
            }
            NoteControl::Assignable(..) | NoteControl::Registered(..) => {}
        }
    }

    /// The note has no value of its own for `control` any more, so its source channel's
    /// counts again.
    fn clear_control(&mut self, control: NoteControl) {
        match control {
            // A pitch has nothing to fall back on but its key's, which `control` has.
            NoteControl::Pitch { .. } => self.apply_control(control),
            NoteControl::Pressure(_) => self.told.pressure = ControlValue::MIN,
            NoteControl::Assignable(THIRD_DIMENSION, _)
            | NoteControl::Registered(RegisteredPerNoteController::SoundController5, _) => {
                self.told.brightness = None;
            }
            NoteControl::Assignable(..) | NoteControl::Registered(..) => {}
        }
    }

    /// What the Member that plays this note of `source` is told, in a zone of `range`.
    fn expression(&self, source: &Source, range: BendRange) -> Expression {
        let Told {
            pitch,
            pressure,
            brightness,
        } = self.told;
        let channel = source.bend_range.range() * Bipolar::round_from(source.bend).get();
        let bend = (pitch + channel).get() / f64::from(range.0);
        Expression {
            bend: BendValue::round_from(Bipolar::clamped(bend)),
            pressure: pressure.max(source.pressure),
            brightness: brightness
                .or(source.brightness)
                .unwrap_or(ControlValue::CENTER),
        }
    }
}

/// The three values of a note an MPE Member carries.
#[derive(Clone, Copy, Debug)]
struct Expression {
    bend: BendValue,
    pressure: ControlValue,
    brightness: ControlValue,
}

/// A zone's bend range: whole semitones, 1 to 96 (M1-100 section 2.2.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct BendRange(u8);

impl BendRange {
    /// The narrowest range that spans `range`.
    fn covering(range: Semitones) -> Self {
        let whole = (1..96).find(|&n| f64::from(n) >= range.get());
        Self(whole.unwrap_or(96))
    }

    /// The range as a Pitch Bend Sensitivity's data.
    const fn data(self) -> DataEntry {
        DataEntry::new(U7::masked(self.0), U7::MIN)
    }
}

/// One Member Channel: what it plays and what it was last sent.
#[derive(Clone, Copy, Debug)]
struct Member {
    /// How many notes the channel plays.
    notes: u16,
    /// The tick the channel was last given a note: of the least loaded, the
    /// oldest takes the next note.
    started: u32,
    /// The tick the channel was last freed: the longest idle is reused first.
    released: u32,
    /// `None` for what the receiver was not told.
    bend: Option<BendValue>,
    pressure: Option<ControlValue>,
    brightness: Option<ControlValue>,
}

impl Member {
    const IDLE: Self = Self {
        notes: 0,
        started: 0,
        released: 0,
        bend: None,
        pressure: None,
        brightness: None,
    };

    /// Sends what of `expression` the channel does not hold yet, in the form
    /// `form` gives each message: what it gives none is not sent, and not kept
    /// either.
    fn tell(
        &mut self,
        channel: MidiChannel,
        expression: Expression,
        form: impl Fn(ChannelVoice) -> Option<ChannelVoice>,
        send: &mut impl FnMut(MidiChannel, ChannelVoice),
    ) {
        let Expression {
            bend,
            pressure,
            brightness,
        } = expression;
        if let Some(voice) = form(ChannelVoice::PitchBend(bend))
            && self.bend.replace(bend) != Some(bend)
        {
            send(channel, voice);
        }
        if let Some(voice) = form(timbre_message(brightness))
            && self.brightness.replace(brightness) != Some(brightness)
        {
            send(channel, voice);
        }
        if let Some(voice) = form(ChannelVoice::ChannelPressure(pressure))
            && self.pressure.replace(pressure) != Some(pressure)
        {
            send(channel, voice);
        }
    }
}

/// One Group's zones and what plays in them.
#[derive(Clone, Debug)]
struct Playing<L> {
    active: Active<L>,
    zones: ByChannel,
    /// The bend range each zone's receiver was sent, by Manager Channel.
    ranges: [Option<BendRange>; CHANNELS],
    members: [Member; CHANNELS],
    notes: Vec<Note>,
    per_note: PerNoteState<u32>,
    /// The id the next note is given.
    next: u32,
    tick: u32,
}

impl<L: Layout> Playing<L> {
    fn new(active: Active<L>) -> Self {
        Self {
            active,
            zones: ByChannel::new(&active),
            ranges: [None; CHANNELS],
            members: [Member::IDLE; CHANNELS],
            notes: Vec::new(),
            per_note: PerNoteState::new(
                GroupsSpanned::MIN,
                crate::Zone::MEMBER_CHANNEL_DEFAULT.range(),
                PerNoteCapacity::DEFAULT,
            ),
            next: 0,
            tick: 0,
        }
    }

    /// Takes the zones of `active`, and what the channels were told outside a zone. The
    /// notes of a zone whose channels changed are forgotten.
    fn set_active(&mut self, active: Active<L>, sources: &[Source; CHANNELS]) {
        let zones = ByChannel::new(&active);
        let had = core::mem::replace(&mut self.zones, zones);
        let before = core::mem::replace(&mut self.active, active);
        // A zone is the same while it has its channels: another range or other
        // forms do not stop its notes.
        let channels =
            |zones: &ByChannel, channel| zones.zone_of(channel).map(PlayedZone::identity);
        let changed = |channel| channels(&had, channel) != channels(&zones, channel);
        while self.end(|n| changed(n.source)).is_some() {}
        for channel in MidiChannel::all() {
            if changed(channel) {
                self.ranges[channel.index()] = None;
                self.members[channel.index()] = Member::IDLE;
            } else if had.zone_of(channel) != zones.zone_of(channel)
                || before.forms(channel) != active.forms(channel)
            {
                // Another range or other forms: the zone's notes are told again in
                // them at its next event.
                self.ranges[channel.index()] = None;
                let member = &mut self.members[channel.index()];
                member.bend = None;
                member.pressure = None;
                member.brightness = None;
            }
            let value = sources[channel.index()].note_range_word();
            let controller = Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND;
            self.apply_per_note(
                channel,
                ChannelVoice::RegisteredController { controller, value },
            );
        }
    }

    /// Takes the receiver to hold nothing it was told.
    fn resend(&mut self) {
        self.ranges = [None; CHANNELS];
        for member in &mut self.members {
            member.bend = None;
            member.pressure = None;
            member.brightness = None;
        }
    }

    /// The zone `channel` is in.
    fn zone_of(&self, channel: MidiChannel) -> Option<PlayedZone> {
        self.zones.zone_of(channel).copied()
    }

    /// The bend range of `zone`, which its sources need, sent on the channels
    /// that take it when the receiver has another.
    fn fit_range(
        &mut self,
        zone: &PlayedZone,
        sources: &[Source; CHANNELS],
        send: &mut impl FnMut(MidiChannel, ChannelVoice),
    ) -> BendRange {
        let mut range = MidiChannel::all()
            .filter(|c| self.zone_of(*c) == Some(*zone))
            .map(|c| BendRange::covering(sources[c.index()].note_semitones()))
            .fold(BendRange::covering(zone.range), BendRange::max);
        if zone.has_one_range() {
            let manager = sources[zone.manager.index()].bend_range.range();
            range = range.max(BendRange::covering(manager));
        }
        let sent = &mut self.ranges[zone.manager.index()];
        if sent.replace(range) != Some(range) {
            let voice = ChannelVoice::RegisteredController {
                controller: Rpn::PITCH_BEND_SENSITIVITY,
                value: ControlValue::from(range.data()),
            };
            for channel in zone.range_channels {
                send(channel, voice);
            }
        }
        range
    }

    /// Tells the Members of the notes of `zone` that `changed` what they now sound
    /// like, where it is not what they hold.
    fn tell(
        &mut self,
        zone: &PlayedZone,
        sources: &[Source; CHANNELS],
        changed: impl Fn(&Note) -> bool,
        send: &mut impl FnMut(MidiChannel, ChannelVoice),
    ) {
        let zones = self.zones;
        let told = |note: &Note| zones.zone_of(note.source) == Some(zone) && changed(note);
        if !self.notes.iter().any(told) {
            return;
        }
        let sent = self.ranges[zone.manager.index()];
        let range = self.fit_range(zone, sources, send);
        // A range the receiver did not have moves every note of the zone.
        let moved = sent != Some(range);
        let told = |note: &Note| told(note) || (moved && zones.zone_of(note.source) == Some(zone));
        for note in &self.notes {
            if told(note) {
                // The Manager's channel values go on the Manager Channel, not on its notes'.
                let channel = if note.source == zone.manager {
                    &Source::DEFAULT
                } else {
                    &sources[note.source.index()]
                };
                let expression = note.expression(channel, range);
                let member = &mut self.members[note.member.index()];
                let active = &self.active;
                let form = |voice| active.filter_transmitted(note.member, voice);
                member.tell(note.member, expression, form, send);
            }
        }
        if moved {
            self.resend_manager_values(zone, sources, range, send);
        }
    }

    /// Ends the first note that is `ended` and returns it.
    fn end(&mut self, ended: impl Fn(&Note) -> bool) -> Option<Note> {
        let index = self.notes.iter().position(ended)?;
        let note = self.notes.remove(index);
        self.per_note
            .end(Address::from(note.source), note.key, note.id);
        let member = &mut self.members[note.member.index()];
        member.notes -= 1;
        member.released = self.tick;
        Some(note)
    }

    /// The Member of `zone` that `choice` gives a new note of `key`.
    fn pick(
        &self,
        zone: &PlayedZone,
        key: NoteNumber,
        choice: &mut impl MemberChoice,
    ) -> MidiChannel {
        let mut candidates = [Candidate::NONE; MAX_MEMBERS];
        let mut len = 0;
        for (slot, channel) in candidates.iter_mut().zip(zone.members) {
            let member = &self.members[channel.index()];
            *slot = Candidate {
                channel,
                notes: member.notes,
                plays_key: self
                    .notes
                    .iter()
                    .any(|n| n.member == channel && n.key == key),
                since_note_off: self.tick.wrapping_sub(member.released),
                since_note_on: self.tick.wrapping_sub(member.started),
            };
            len += 1;
        }
        // A zone has a Member at least.
        if len == 0 {
            return zone.manager;
        }
        choice.pick(&candidates[..len]).channel()
    }

    /// Sends what `voice` of `source` becomes, and returns whether MPE carries it.
    fn route(
        &mut self,
        zone: &PlayedZone,
        sources: &[Source; CHANNELS],
        source: MidiChannel,
        voice: ChannelVoice,
        choice: &mut impl MemberChoice,
        send: &mut impl FnMut(MidiChannel, ChannelVoice),
    ) -> bool {
        let manager = source == zone.manager;
        match voice {
            ChannelVoice::NoteOn {
                note: key,
                velocity,
                attribute,
            } => {
                let range = self.fit_range(zone, sources, send);
                self.resend_manager_values(zone, sources, range, send);
                let member = self.start(zone, sources, (source, key), attribute, choice, send);
                let voice = ChannelVoice::NoteOn {
                    note: key,
                    velocity,
                    // The Member's bend carries the pitch.
                    attribute: match attribute {
                        Attribute::Pitch7_9(_) => Attribute::NoAttributeData,
                        other => other,
                    },
                };
                send(member, voice);
            }
            ChannelVoice::NoteOff { note: key, .. } => {
                if let Some(ended) = self.end(|n| n.source_key() == (source, key)) {
                    send(ended.member, voice);
                }
            }
            ChannelVoice::AssignablePerNoteController { controller, .. }
                if controller != THIRD_DIMENSION =>
            {
                return false;
            }
            ChannelVoice::RegisteredPerNoteController { controller, .. }
                if !matches!(
                    controller,
                    MaybeReserved::Value(
                        RegisteredPerNoteController::SoundController5
                            | RegisteredPerNoteController::Pitch7_25
                    )
                ) =>
            {
                return false;
            }
            ChannelVoice::PerNotePitchBend { note: key, .. }
            | ChannelVoice::PolyPressure { note: key, .. }
            | ChannelVoice::AssignablePerNoteController { note: key, .. }
            | ChannelVoice::RegisteredPerNoteController { note: key, .. }
            | ChannelVoice::PerNoteManagement { note: key, .. } => {
                self.apply_per_note(source, voice);
                self.tell(zone, sources, |n| n.source_key() == (source, key), send);
            }
            ChannelVoice::PitchBend(_) | ChannelVoice::ChannelPressure(_) if manager => {
                return self.send_manager_message(zone, sources, voice, send);
            }
            ChannelVoice::ControlChange {
                controller: ControllerNumber::SOUND_CONTROLLER_5,
                ..
            } if manager => return self.send_manager_message(zone, sources, voice, send),
            ChannelVoice::PitchBend(_) | ChannelVoice::ChannelPressure(_) => {
                self.tell(zone, sources, |n| n.source == source, send);
            }
            ChannelVoice::RegisteredController { controller, .. }
                if [
                    Rpn::PITCH_BEND_SENSITIVITY,
                    Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND,
                ]
                .contains(&controller) =>
            {
                self.apply_per_note(source, voice);
                // Its range may have changed, for every note.
                self.tell(zone, sources, |_| true, send);
                if manager && controller == Rpn::PITCH_BEND_SENSITIVITY {
                    if zone.has_one_range() {
                        let range = self.fit_range(zone, sources, send);
                        self.resend_manager_values(zone, sources, range, send);
                    } else {
                        return self.forward(zone, source, voice, send);
                    }
                }
            }
            ChannelVoice::ControlChange { controller, .. } => match controller {
                ControllerNumber::SOUND_CONTROLLER_5 => {
                    self.tell(zone, sources, |n| n.source == source, send);
                }
                ControllerNumber::RESET_ALL_CONTROLLERS => {
                    self.reset_controllers(zone, sources, source, voice, send);
                }
                ControllerNumber::ALL_SOUND_OFF | ControllerNumber::ALL_NOTES_OFF => {
                    if manager {
                        if !self.send_to_zone(zone, voice, send) {
                            return false;
                        }
                        // The receiver ends the notes of the whole zone.
                        let zones = self.zones;
                        while self
                            .end(|n| zones.zone_of(n.source) == Some(zone))
                            .is_some()
                        {}
                    } else {
                        while let Some(note) = self.end(|n| n.source == source) {
                            send(note.member, note_off(note.key));
                        }
                    }
                }
                _ => return self.forward(zone, source, voice, send),
            },
            _ => return self.forward(zone, source, voice, send),
        }
        true
    }

    /// Sends a message of the whole zone on the Manager Channel, or, when the layout does not
    /// let the Manager take it, on every Member Channel that does, and returns whether any
    /// channel was sent it.
    /// Sends a channel value of the Manager source, which is the zone's, on the Manager
    /// Channel, and returns whether the layout let it.
    fn send_manager_message(
        &mut self,
        zone: &PlayedZone,
        sources: &[Source; CHANNELS],
        voice: ChannelVoice,
        send: &mut impl FnMut(MidiChannel, ChannelVoice),
    ) -> bool {
        let source = &sources[zone.manager.index()];
        let voice = match voice {
            ChannelVoice::PitchBend(_) if zone.has_one_range() => {
                // The range covers this source's: every note is told in it first.
                self.tell(zone, sources, |_| true, send);
                let range = self.fit_range(zone, sources, send);
                ChannelVoice::PitchBend(manager_bend(zone, source, range))
            }
            other => other,
        };
        self.send_manager_value(zone, voice, send)
    }

    /// Sends the Manager source's channel values the Manager Channel does not have: those away
    /// from rest after the zone was set anew, or a bend rescaled to a new range.
    fn resend_manager_values(
        &mut self,
        zone: &PlayedZone,
        sources: &[Source; CHANNELS],
        range: BendRange,
        send: &mut impl FnMut(MidiChannel, ChannelVoice),
    ) {
        let source = &sources[zone.manager.index()];
        let brightness = source.brightness.unwrap_or(ControlValue::CENTER);
        let bend = manager_bend(zone, source, range);
        let pressure = source.pressure;
        let sent = self.members[zone.manager.index()];
        if bend != sent.bend.unwrap_or(BendValue::CENTER) {
            self.send_manager_value(zone, ChannelVoice::PitchBend(bend), send);
        }
        if brightness != sent.brightness.unwrap_or(ControlValue::CENTER) {
            self.send_manager_value(zone, timbre_message(brightness), send);
        }
        if pressure != sent.pressure.unwrap_or(ControlValue::MIN) {
            self.send_manager_value(zone, ChannelVoice::ChannelPressure(pressure), send);
        }
    }

    fn send_manager_value(
        &mut self,
        zone: &PlayedZone,
        voice: ChannelVoice,
        send: &mut impl FnMut(MidiChannel, ChannelVoice),
    ) -> bool {
        if !self.forward(zone, zone.manager, voice, send) {
            return false;
        }
        let sent = &mut self.members[zone.manager.index()];
        match voice {
            ChannelVoice::PitchBend(value) => sent.bend = Some(value),
            ChannelVoice::ChannelPressure(value) => sent.pressure = Some(value),
            ChannelVoice::ControlChange { value, .. } => sent.brightness = Some(value),
            _ => {}
        }
        true
    }

    fn send_to_zone(
        &self,
        zone: &PlayedZone,
        voice: ChannelVoice,
        send: &mut impl FnMut(MidiChannel, ChannelVoice),
    ) -> bool {
        if self.forward(zone, zone.manager, voice, send) {
            return true;
        }
        let mut sent = false;
        for member in zone.members {
            if let Some(voice) = self.active.filter_transmitted(member, voice) {
                send(member, voice);
                sent = true;
            }
        }
        sent
    }

    /// Sends a message that is no note's on the Manager Channel, when the Manager is its
    /// source and the layout lets it, and returns whether it did.
    fn forward(
        &self,
        zone: &PlayedZone,
        source: MidiChannel,
        voice: ChannelVoice,
        send: &mut impl FnMut(MidiChannel, ChannelVoice),
    ) -> bool {
        if source != zone.manager {
            return false;
        }
        let Some(voice) = self.active.filter_transmitted(source, voice) else {
            return false;
        };
        send(source, voice);
        true
    }

    /// Starts the note of the Note On `voice` of `at`, with what its Member needs
    /// sent ahead of it, and returns the Member.
    fn start(
        &mut self,
        zone: &PlayedZone,
        sources: &[Source; CHANNELS],
        source_key: (MidiChannel, NoteNumber),
        attribute: Attribute,
        choice: &mut impl MemberChoice,
        send: &mut impl FnMut(MidiChannel, ChannelVoice),
    ) -> MidiChannel {
        self.tick = self.tick.wrapping_add(1);
        let (source, key) = source_key;
        // The same key struck again ends its earlier note, and stays on its
        // Member.
        let again = self.end(|n| n.source_key() == source_key);
        if let Some(note) = again {
            send(note.member, note_off(key));
        }
        let member = again.map_or_else(|| self.pick(zone, key, choice), |note| note.member);
        let id = self.next;
        self.next = self.next.wrapping_add(1);
        for event in self
            .per_note
            .start(Address::from(source), key, attribute, id)
        {
            match *event {
                NoteEvent::Started { id, .. } => self.notes.push(Note {
                    id,
                    source,
                    key,
                    member,
                    told: Told::DEFAULT,
                }),
                event => apply_note_event(&mut self.notes, event),
            }
        }
        let slot = &mut self.members[member.index()];
        let first = slot.notes == 0;
        slot.notes += 1;
        slot.started = self.tick;
        // On a channel that plays a note the values are that note's too.
        if first {
            self.tell(zone, sources, |n| n.source_key() == source_key, send);
        }
        member
    }

    /// Reads a per-note message of `source`.
    fn apply_per_note(&mut self, source: MidiChannel, voice: ChannelVoice) {
        for event in self.per_note.receive(Address::from(source), voice) {
            apply_note_event(&mut self.notes, *event);
        }
    }

    /// Reset All Controllers (RP-015) of `source`, which [`Source`] has read.
    fn reset_controllers(
        &mut self,
        zone: &PlayedZone,
        sources: &[Source; CHANNELS],
        source: MidiChannel,
        voice: ChannelVoice,
        send: &mut impl FnMut(MidiChannel, ChannelVoice),
    ) {
        for event in self.per_note.reset_pressure(Address::from(source)) {
            apply_note_event(&mut self.notes, *event);
        }
        if source == zone.manager {
            send(source, voice);
            // The receiver reset the bend and pressure of the whole zone.
            for member in zone.members.into_iter().chain([zone.manager]) {
                let member = &mut self.members[member.index()];
                for state in ChannelState::RESET_ALL_CONTROLLERS {
                    match state.reset_value() {
                        Some(StateValue::PitchBend(bend)) => {
                            member.bend = Some(BendValue::from(bend));
                        }
                        Some(StateValue::ChannelPressure(pressure)) => {
                            member.pressure = Some(ControlValue::from(pressure));
                        }
                        Some(StateValue::Controller { .. }) | None => {}
                    }
                }
            }
            self.tell(zone, sources, |_| true, send);
        } else {
            self.tell(zone, sources, |n| n.source == source, send);
        }
    }
}

/// What `event` tells the note it names.
/// The Manager Channel's Pitch Bend for the source on it: as it is where the Manager has its
/// own range, else the part of the zone's `range` that gives the same pitch.
fn manager_bend(zone: &PlayedZone, source: &Source, range: BendRange) -> BendValue {
    if !zone.has_one_range() {
        return source.bend;
    }
    let pitch = source.bend_range.range() * Bipolar::round_from(source.bend).get();
    BendValue::round_from(Bipolar::clamped(pitch.get() / f64::from(range.0)))
}

fn apply_note_event(notes: &mut [Note], event: NoteEvent<u32>) {
    let (NoteEvent::Started { id, .. }
    | NoteEvent::Control { id, .. }
    | NoteEvent::Cleared { id, .. }
    | NoteEvent::Released { id, .. }
    | NoteEvent::Dropped { id, .. }) = event;
    let Some(note) = notes.iter_mut().find(|n| n.id == id) else {
        return;
    };
    match event {
        // The sender keeps its own notes and their Note Offs.
        NoteEvent::Started { .. } | NoteEvent::Released { .. } | NoteEvent::Dropped { .. } => {}
        NoteEvent::Control { control, .. } => note.apply_control(control),
        NoteEvent::Cleared { control, .. } => note.clear_control(control),
    }
}

/// The Note Off of `key` at no velocity.
fn note_off(key: NoteNumber) -> ChannelVoice {
    ChannelVoice::note_off(key, Velocity::DEFAULT_RELEASE)
}
