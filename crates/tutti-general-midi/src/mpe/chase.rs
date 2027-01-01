//! The messages that bring a target to where an MPE receiver is: the General MIDI 2 walk with
//! what the zones add around it.
//!
//! A zone makes a message on one channel move others, and takes some messages of a Member
//! Channel only in Mono Mode, so the walk is in stages, each of which writes what a record of
//! the target still lacks, in this order:
//!
//! 1. The MPE Configuration Messages of the zones the record was told otherwise: what a channel
//!    is in decides what every later message does.
//! 2. For each zone whose pedals or routings the record has otherwise, its routings put away
//!    and its pedals lifted, so that the walk after it finds no pedal or value behind a route.
//! 3. General MIDI 2's walk over the Manager Channels and the channels in no zone, whose
//!    writes the record gives to the Member Channels as the target does, and so before what is
//!    a Member Channel's own.
//! 4. Mono Mode for a zone whose Member Channels have a program or a Bank Select to be given,
//!    and their programs.
//! 5. General MIDI 2's walk again, over the Member Channels.
//! 6. On the way to the start, the Pitch Bend Sensitivities of the initialized layout, which
//!    are not the ones the walk returns a channel to.
//! 7. For each zone of stage 2, its routings with its pedals ([`routing`]):
//!    last, since a routing changes what a value or a pedal sent after it does.
//! 8. The Mono or Poly Mode of each zone, which the stages above may have changed.
//! 9. General MIDI 2's walk once more, for the tuning programs no channel selects, which the
//!    walks of stages 3 and 5 leave out: no note waits for one, so they are the last of all.

use core::ops::ControlFlow;
use tutti_midi_receiver::{PutBack, PutBacks};

use tutti_midi_receiver as channel_voice;
use tutti_midi_set::Set;
use tutti_midi1::channel_voice as midi1_voice;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::{DataEntry, PitchBendSensitivity, Rpn};
use tutti_midi1::receiver as midi1;
use tutti_midi1::{MidiChannel, U7};
use tutti_mpe::zone::{Configuration, Kind, MemberCount};
use tutti_mpe::{Layout, Zones, mcm};
use tutti_ump::midi2::{Bank, ChannelVoice, ControlValue};
use tutti_ump::stream::Protocol;
use tutti_ump::{Group, Ump};
use tutti_units::Losses;
use tutti_universal_sysex::controller_destination_setting::{self, ControlSource, Ranges};
use tutti_universal_sysex::receiver as universal_receiver;
use tutti_universal_sysex::{Addressed, Universal, universal};

use super::zoning::{Device, KINDS, Zoning, layout_of, member_counts};
use super::{
    CHANNELS, PEDALS, Receiver, ignores_bank_select, is_for_zone_only, is_mode_message, is_pedal,
    routing,
};
use crate::channel::Role;
use crate::receiver::{self as general_midi, Config, Sending, numbers, selected, write_packet};

/// What a target was told, with the zones' rules: a [`Receiver`] without notes, for
/// [`Receiver::chase_paced`].
///
/// Feed it what you send the target and it follows the zones, the fan-out of a Manager
/// Channel's messages and the rest, as the target does.
///
/// # Examples
///
/// ```
/// # use core::num::NonZeroUsize;
/// # use tutti_general_midi::mpe::{Checkpoint, Receiver};
/// # use tutti_general_midi::receiver::Config;
/// # use tutti_midi1::MidiChannel;
/// # use tutti_ump::Group;
/// # use tutti_ump::midi2::{BendValue, ChannelVoice};
/// # use tutti_units::Semitones;
/// # use tutti_universal_sysex::tuning::Capacity;
/// use core::ops::ControlFlow;
/// use tutti_general_midi::mpe::ChaseCursor;
/// # let config = Config::new(NonZeroUsize::new(16).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
/// let mut source = Receiver::<u32>::new(Group::MIN, config);
/// source.receive(MidiChannel::MIN, ChannelVoice::PitchBend(BendValue::MAX), 1, |_| None);
/// let mut told = Checkpoint::new(config);
/// let mut cursor = ChaseCursor::default();
/// let mut packets = 0;
/// let done = source.chase_paced(&mut told, &mut cursor, |_| {
///     packets += 1;
///     ControlFlow::Continue(())
/// })?;
/// assert_eq!((done, packets), (ControlFlow::Continue(()), 1));
/// # Ok::<(), tutti_universal_sysex::receiver::CapacityMismatch>(())
/// ```
#[derive(Clone, Debug)]
pub struct Checkpoint<L = Zones> {
    record: general_midi::Checkpoint,
    /// The layout of a fresh receiver.
    initialized: Option<L>,
    zones: Option<L>,
    monophonic: [bool; CHANNELS],
    /// The most Member Channels each zone of the target had, as far as it was told.
    widest: [u8; 2],
    /// Whether the record was sent a Configuration Message of the Lower and of the Upper Zone,
    /// or was reset: what it knows of the target's zones.
    heard: [bool; 2],
}

impl<L: Layout> Checkpoint<L> {
    /// A record of a fresh receiver built with `config`, in no zone.
    ///
    /// For an instrument that another song may have left anywhere, use
    /// [`for_unknown_instrument`](Self::for_unknown_instrument). `new` there gives no error and no
    /// count: the chase can only leave out what the source was told at a start value.
    #[must_use]
    pub fn new(config: Config) -> Self {
        Self::with(general_midi::Checkpoint::new(config))
    }

    /// Returns the record of an instrument that may stand anywhere, as
    /// [`general_midi::Checkpoint::for_unknown_instrument`] does.
    ///
    /// A zone the source was told of is turned off and set up as the source has it, so a
    /// Configuration Message with no Member Channels turns off what another song set up. A zone
    /// the source never was told of, and all else it never was told, stays as the instrument has
    /// it, except where the chase has to write there for another reason.
    ///
    /// Where the source was told a message that puts values back more often than this record was
    /// sent one, the chase sends it again ahead of the values, as
    /// [`general_midi::Checkpoint::for_unknown_instrument`] says. A System Reset is never sent
    /// itself, as MIDI 1.0 says of it (page 33): "This message should be used sparingly, and
    /// should typically be sent by manual control only. It should not be sent automatically". A
    /// GM message stands for it, and each zone it turned off is turned off. A Configuration
    /// Message goes as a deactivation, the zone at the most Member Channels it has had, and the
    /// zone as it is, which puts back also the channels it has left.
    ///
    /// One thing is not brought over. Where a System Reset, then a tuning program selection, then
    /// a Configuration Message that cleared the selection leave a channel of the source on tuning
    /// program 0 as the instrument has it, the target is left in equal temperament, because the
    /// walk sends neither a System Reset nor a selection the source no longer has.
    ///
    /// A zone's Configuration Message that reaches the instrument while a chase is being sent,
    /// between two calls of one paced walk, can leave the record wrong: it takes the instrument
    /// to have what the walk had yet to send, and no later chase sends it. Call
    /// [`forget_instrument`](Self::forget_instrument) then, and with a new [`ChaseCursor`] the
    /// next chase sends all the source was told.
    ///
    /// A player that takes [`new`](Self::new) in its place gets no error and no count: its chase
    /// can leave out what was told at a start value.
    #[must_use]
    pub fn for_unknown_instrument(config: Config) -> Self {
        Self::with(general_midi::Checkpoint::for_unknown_instrument(config))
    }

    fn with(record: general_midi::Checkpoint) -> Self {
        Self {
            record,
            initialized: None,
            zones: None,
            monophonic: [false; CHANNELS],
            widest: [0; 2],
            heard: [false; 2],
        }
    }

    /// Returns this record of a receiver
    /// [built with `layout`](Receiver::with_initialized_layout).
    #[must_use]
    pub fn with_initialized_layout(mut self, layout: Option<L>) -> Self {
        self.initialized = layout;
        self.zoning().apply(layout);
        self
    }

    /// Makes this record that of a fresh target again, in place: it allocates nothing
    /// ([`general_midi::Checkpoint::reset`]).
    ///
    /// For a target that others have sent to since, which may stand anywhere, call
    /// [`forget_instrument`](Self::forget_instrument) in its place.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::mpe::Checkpoint;
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::Config;
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice};
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(16).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// let mut told = <Checkpoint>::new(config);
    /// told.record_sent(MidiChannel::MIN, ChannelVoice::PitchBend(BendValue::MAX));
    /// told.reset();
    /// ```
    pub fn reset(&mut self) {
        self.record.reset();
        // A System Reset turns the zones off.
        let record = self.record.record_mut();
        record.count_put_back(PutBack::LowerZone);
        record.count_put_back(PutBack::UpperZone);
        self.zones = None;
        self.monophonic = [false; CHANNELS];
        let initialized = self.initialized;
        self.widest = [0; 2];
        self.heard = [true; 2];
        self.zoning().apply(initialized);
        // A target just reset stands where it starts.
    }

    /// Forgets all the target was sent, as something else may have sent to it since: the record
    /// is then that of [`for_unknown_instrument`](Self::for_unknown_instrument), and the next
    /// chase writes all the source was told, its zones and System messages among it. It
    /// allocates nothing.
    ///
    /// The configuration, the layout of
    /// [`with_initialized_layout`](Self::with_initialized_layout) and the losses stay. [`reset`](Self::reset) is for a target that was itself reset:
    /// it keeps how many messages that put values back the target was sent, and this forgets
    /// that. Begin a new [`ChaseCursor`] for the next chase, and a new
    /// [`universal::Reader`] for what you send: a
    /// System Exclusive message open in the old one would go on into the forgotten record.
    ///
    /// What the record held of the target is gone, so a chase to the start has nothing of it to
    /// return. Where only one channel changed, [`forget_channel`](Self::forget_channel) keeps
    /// the rest.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::mpe::Checkpoint;
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::Config;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(16).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// let mut sent = <Checkpoint>::new(config);
    /// // The player left the instrument to others, and now comes back to it.
    /// sent.forget_instrument();
    /// ```
    pub fn forget_instrument(&mut self) {
        self.record.forget_instrument();
        self.zones = None;
        self.monophonic = [false; CHANNELS];
        self.widest = [0; 2];
        self.heard = [false; 2];
        let initialized = self.initialized;
        self.zoning().apply(initialized);
    }

    /// Records a message the target was sent.
    ///
    /// A record of an instrument that may stand anywhere does not know its zones, so it
    /// [forgets](Self::forget_channel) what a message may have changed there:
    ///
    /// - every channel, at the first Configuration Message of each zone, which resets the
    ///   channels it moves, so the next chase writes again all the source was told;
    /// - every other channel, at a Reset All Controllers on channel 1 or 16 while that zone has
    ///   had no Configuration Message, which a zone's Manager Channel passes to its members.
    pub fn record_sent(&mut self, channel: MidiChannel, message: ChannelVoice) {
        let zone = match message {
            ChannelVoice::RegisteredController { controller, value } => {
                mcm::Message::try_from((channel, controller, DataEntry::from(value)))
                    .ok()
                    .map(|configuration| configuration.kind())
            }
            _ => None,
        };
        if let Some(zone) = zone
            && !core::mem::replace(&mut self.heard[usize::from(zone == Kind::Upper)], true)
            && self.settings().has_unknown_start()
        {
            for each in MidiChannel::all() {
                self.forget_channel(each);
            }
        }
        let _ = self.zoning().receive(channel, message, 0, |_| None);
        if let ChannelVoice::ControlChange {
            controller: ControllerNumber::RESET_ALL_CONTROLLERS,
            ..
        } = message
            && let Some(zone) = KINDS
                .into_iter()
                .find(|kind| kind.manager_channel() == channel)
            && !self.heard[usize::from(zone == Kind::Upper)]
            && self.settings().has_unknown_start()
        {
            for each in MidiChannel::all().filter(|&each| each != channel) {
                self.forget_channel(each);
            }
        }
    }

    /// Forgets what the target's `channel` was told, and keeps the zones: for a channel that
    /// changed with no message to show it, as by hand at the instrument, or by a profile turned
    /// on. The next chase writes all the source was told there
    /// ([`general_midi::Checkpoint::forget_channel`]).
    ///
    /// The whole record, and not only `channel`, is from then on one of an unknown start. So it
    /// also forgets as [`record_sent`](Self::record_sent) says a record of an instrument that
    /// may stand anywhere does: after a Reset All Controllers on channel 1 or 16 with that zone
    /// not set up, the next chase sends again what the other channels were told.
    ///
    /// It does not make good a zone message that reached the target while a chase was being
    /// sent, and neither does it send again what put values back:
    /// [`forget_instrument`](Self::forget_instrument) does.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::mpe::Checkpoint;
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::Config;
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(16).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// // The player knows that someone turned a knob on channel 3 of the instrument.
    /// let mut sent = <Checkpoint>::new(config);
    /// sent.forget_channel(MidiChannel::new(2).unwrap());
    /// ```
    pub fn forget_channel(&mut self, channel: MidiChannel) {
        self.record.forget_channel(channel);
    }

    /// Records a Universal message the target was sent.
    pub fn record_sent_universal(&mut self, sent: &Addressed) {
        // A dump request's reply is the target's to make.
        let _ = self.zoning().receive_universal(*sent);
    }

    /// Reads a MIDI 1.0 message the target was sent, as the target does, for
    /// [`record_sent`](Self::record_sent).
    pub fn translate(
        &mut self,
        channel: MidiChannel,
        message: midi1_voice::Message,
    ) -> Option<ChannelVoice> {
        if ignores_bank_select(self.zones.as_ref(), &self.monophonic, channel, message) {
            return None;
        }
        self.record.translate(channel, message)
    }

    /// Returns what the record could not keep.
    #[must_use]
    pub fn losses(&self) -> Losses {
        self.record.losses()
    }

    fn settings(&self) -> &channel_voice::Receiver<u8> {
        channel_voice::ChaseRecord::channel_voice(&self.record)
    }

    fn zoning(&mut self) -> Zoning<'_, &mut general_midi::Checkpoint, L> {
        Zoning {
            device: &mut self.record,
            zones: &mut self.zones,
            monophonic: &mut self.monophonic,
            widest: &mut self.widest,
        }
    }
}

impl Device for &mut general_midi::Checkpoint {
    type Id = u8;

    fn settings(&self) -> &channel_voice::Receiver<u8> {
        channel_voice::ChaseRecord::channel_voice(&**self)
    }

    fn read(
        &mut self,
        channel: MidiChannel,
        message: ChannelVoice,
        _: u8,
        _: impl FnOnce(midi1::KeysDown<'_, u8, channel_voice::NoteData>) -> Option<u8>,
    ) -> Option<u8> {
        general_midi::Checkpoint::record_sent(self, channel, message);
        None
    }

    fn read_universal(&mut self, heard: Addressed) -> (Option<Addressed>, bool) {
        self.record_universal_and_reset(heard)
    }

    fn set_manager(&mut self, channel: MidiChannel, manager: Option<MidiChannel>) {
        self.record_mut().set_manager(channel, manager);
    }

    fn clear_channel(&mut self, channel: MidiChannel) {
        general_midi::Checkpoint::clear_channel(self, channel);
    }

    fn copy_channel(&mut self, from: MidiChannel, to: MidiChannel) {
        self.record_mut().copy_channel(from, to);
    }

    fn return_item(&mut self, channel: MidiChannel, item: channel_voice::ChannelItem) {
        self.record_mut().return_item(channel, item);
    }

    fn set_pitch_bend_sensitivity(&mut self, channel: MidiChannel, range: PitchBendSensitivity) {
        self.record_mut().set_pitch_bend_sensitivity(channel, range);
    }

    fn set_role(&mut self, channel: MidiChannel, role: Role) {
        general_midi::Checkpoint::set_role(self, channel, role);
    }

    fn set_mono(&mut self, channel: MidiChannel, mono: bool) {
        general_midi::Checkpoint::set_mono(self, channel, mono);
    }

    fn reset_controllers(&mut self, channel: MidiChannel) {
        self.record_mut().reset_controllers(channel);
    }

    fn count_put_back(&mut self, kind: PutBack) {
        self.record_mut().count_put_back(kind);
    }

    // A record has no notes.
    fn stop_notes_of(&mut self, _: MidiChannel) {}
}

/// A record of what a target was sent that keeps its zones, for [`Receiver::chase_paced`]:
/// [`Checkpoint`] is one, and a layer over this receiver keeps one in its own.
///
/// What it records goes by its [`record_sent`](channel_voice::ChaseRecord::record_sent) and
/// [`record_sent_universal`](universal_receiver::ChaseRecord::record_sent_universal).
pub trait ChaseRecord<L: Layout = Zones>: general_midi::ChaseRecord {
    /// Returns what the target has of the zones.
    fn mpe(&self) -> &Checkpoint<L>;
}

impl<L: Layout> ChaseRecord<L> for Checkpoint<L> {
    fn mpe(&self) -> &Checkpoint<L> {
        self
    }
}

impl<L: Layout> general_midi::ChaseRecord for Checkpoint<L> {
    fn general_midi(&self) -> &general_midi::Checkpoint {
        &self.record
    }

    fn walk_sent_off(&mut self) {
        general_midi::ChaseRecord::walk_sent_off(&mut self.record);
    }

    fn end_walk(&mut self) {
        general_midi::ChaseRecord::end_walk(&mut self.record);
    }

    fn start_anew(&mut self) {
        // What the target has had stays had.
        let had = *channel_voice::ChaseRecord::channel_voice(self).put_backs();
        let heard = self.heard;
        self.reset();
        self.heard = heard;
        channel_voice::ChaseRecord::record_put_backs(self, had);
    }
}

impl<L: Layout> universal_receiver::ChaseRecord for Checkpoint<L> {
    fn universal_receiver(&self) -> &universal_receiver::Receiver<u8> {
        universal_receiver::ChaseRecord::universal_receiver(&self.record)
    }

    fn record_sent_universal(&mut self, sent: &Addressed) {
        Checkpoint::record_sent_universal(self, sent);
    }
}

impl<L: Layout> channel_voice::ChaseRecord for Checkpoint<L> {
    fn channel_voice(&self) -> &channel_voice::Receiver<u8> {
        self.settings()
    }

    fn record_put_backs(&mut self, put_backs: PutBacks) {
        channel_voice::ChaseRecord::record_put_backs(&mut self.record, put_backs);
    }

    fn set_group(&mut self, group: Group) {
        channel_voice::ChaseRecord::set_group(&mut self.record, group);
    }

    fn translate(
        &mut self,
        channel: MidiChannel,
        message: midi1_voice::Message,
    ) -> Option<ChannelVoice> {
        Checkpoint::translate(self, channel, message)
    }

    fn record_sent(&mut self, channel: MidiChannel, message: ChannelVoice) {
        Checkpoint::record_sent(self, channel, message);
    }

    fn skips(&self, channel: MidiChannel, message: &ChannelVoice, protocol: Protocol) -> bool {
        channel_voice::ChaseRecord::skips(&self.record, channel, message, protocol)
    }
}

/// The record as General MIDI 2's walk sees it: the Member Channels, or every other channel.
struct Pass<'a, R, L> {
    record: &'a mut R,
    members: bool,
    to_start: bool,
    /// Whether the walk is the lift of the pedals, which no other walk writes for a zone.
    lifting: bool,
    layout: core::marker::PhantomData<L>,
}

impl<R: ChaseRecord<L>, L: Layout> channel_voice::ChaseRecord for Pass<'_, R, L> {
    fn channel_voice(&self) -> &channel_voice::Receiver<u8> {
        self.record.channel_voice()
    }

    fn record_put_backs(&mut self, put_backs: PutBacks) {
        self.record.record_put_backs(put_backs);
    }

    fn set_group(&mut self, group: Group) {
        self.record.set_group(group);
    }

    fn translate(
        &mut self,
        channel: MidiChannel,
        message: midi1_voice::Message,
    ) -> Option<ChannelVoice> {
        self.record.translate(channel, message)
    }

    fn record_sent(&mut self, channel: MidiChannel, message: ChannelVoice) {
        self.record.record_sent(channel, message);
    }

    fn skips(&self, channel: MidiChannel, message: &ChannelVoice, protocol: Protocol) -> bool {
        if self.record.skips(channel, message, protocol) {
            return true;
        }
        let zones = self.record.mpe();
        let Some((layout, manager)) = zones
            .zones
            .and_then(|layout| Some((layout, layout.manager_of(channel)?)))
        else {
            return false;
        };
        // A zone's channel ignores these (`general_midi_voice_under_zone`), so one that would
        // put a note's values back puts none back.
        if matches!(
            message,
            ChannelVoice::PerNoteManagement { .. }
                | ChannelVoice::RegisteredPerNoteController { .. }
                | ChannelVoice::AssignablePerNoteController { .. }
                | ChannelVoice::PerNotePitchBend { .. }
        ) {
            return true;
        }
        // The pedals go with the routings, the modes are the zone's, and a Member Channel's
        // program has its own stage.
        let of_another_stage = match *message {
            ChannelVoice::ControlChange { controller, .. } => {
                is_pedal(controller) && !self.lifting || is_mode_message(controller)
            }
            ChannelVoice::ProgramChange { .. } => channel != manager,
            _ => false,
        };
        let monophonic = zones.monophonic[manager.index()];
        // The start's ranges are not the initialized layout's, which have their own stage.
        let of_the_layout = self.to_start
            && matches!(
                message,
                ChannelVoice::RegisteredController {
                    controller: Rpn::PITCH_BEND_SENSITIVITY,
                    ..
                }
            );
        of_another_stage
            || of_the_layout
            || layout
                .filter_received(channel, monophonic, *message)
                .is_none()
    }

    fn skips_channel(&self, channel: MidiChannel) -> bool {
        let member = self
            .record
            .mpe()
            .zones
            .and_then(|layout| layout.manager_of(channel))
            .is_some_and(|manager| manager != channel);
        member != self.members || self.record.skips_channel(channel)
    }
}

impl<R: ChaseRecord<L>, L: Layout> universal_receiver::ChaseRecord for Pass<'_, R, L> {
    fn universal_receiver(&self) -> &universal_receiver::Receiver<u8> {
        self.record.universal_receiver()
    }

    fn record_sent_universal(&mut self, sent: &Addressed) {
        self.record.record_sent_universal(sent);
    }

    // A zone's routings go with its pedals, in their own stage.
    fn skips_routing(&self, channel: MidiChannel) -> bool {
        let zones = self.record.mpe().zones;
        zones.is_some_and(|layout| layout.manager_of(channel).is_some())
            || self.record.skips_routing(channel)
    }
}

impl<R: ChaseRecord<L>, L: Layout> general_midi::ChaseRecord for Pass<'_, R, L> {
    fn general_midi(&self) -> &general_midi::Checkpoint {
        self.record.general_midi()
    }

    // The walk over this one returns the target and begins the record anew, zones and all.
    fn return_due(&self) -> bool {
        false
    }

    fn walk_sent_off(&mut self) {
        self.record.walk_sent_off();
    }

    fn end_walk(&mut self) {
        self.record.end_walk();
    }

    fn start_anew(&mut self) {}
}

/// The stages of the walk, in the order they are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Stage {
    /// Whether the target has to be returned to the start before it is walked to the source.
    Return,
    /// What put values back since the target last had it.
    PutBacks,
    Zones,
    Lifts,
    Managers,
    Programs,
    Members,
    Sensitivities,
    Routings,
    Modes,
    Stored,
    End,
}

/// Where a [paced chase](Receiver::chase_paced) is. It is the caller's, and a new one starts a
/// new walk.
///
/// # Examples
///
/// See the example on [`Checkpoint`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ChaseCursor {
    stage: Stage,
    place: u16,
    protocol: Protocol,
    group: Option<Group>,
    walk: general_midi::ChaseCursor,
    /// The zone's put-back being sent, and the message of it that comes next.
    putting: Option<(PutBack, u8)>,
    /// Whether the walk ends with the tuning programs no channel selects.
    unselected: bool,
    /// Whether the walk is the return to the start that goes before the walk to a source that
    /// was told no System On.
    returning: bool,
}

impl ChaseCursor {
    /// A walk at its start, writing `protocol`.
    #[must_use]
    pub const fn new(protocol: Protocol) -> Self {
        Self {
            stage: Stage::Return,
            place: 0,
            protocol,
            group: None,
            walk: general_midi::ChaseCursor::new(protocol),
            putting: None,
            unselected: true,
            returning: false,
        }
    }

    /// Returns this cursor writing its packets on `group`, for a target that listens on another
    /// Group than this receiver.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::mpe::ChaseCursor;
    /// use tutti_ump::Group;
    ///
    /// let cursor = ChaseCursor::default();
    /// assert_ne!(cursor.with_group(Group::MAX), cursor);
    /// ```
    #[must_use]
    pub const fn with_group(mut self, group: Group) -> Self {
        self.group = Some(group);
        self
    }

    /// Returns this cursor leaving out the tuning programs no channel selects, which the whole
    /// walk writes last.
    ///
    /// Its walk returns [`Continue`](core::ops::ControlFlow::Continue) once the target has all
    /// that notes may sound by: you may play from there on. A second cursor, a whole one, on
    /// the same record then writes those programs, while you play.
    ///
    /// The receiver that second walk chases from must have read everything the target was sent
    /// since the first walk ended, as the record has. A receiver left where it was makes the
    /// second walk write old values over new ones.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::mpe::ChaseCursor;
    ///
    /// let cursor = ChaseCursor::default();
    /// assert_ne!(cursor.without_unselected_tuning(), cursor);
    /// ```
    #[must_use]
    pub const fn without_unselected_tuning(mut self) -> Self {
        self.unselected = false;
        self
    }

    fn go(&mut self, stage: Stage, group: Group) {
        self.stage = stage;
        self.place = 0;
        self.walk = general_midi::ChaseCursor::new(self.protocol).with_group(group);
        // General MIDI 2's walks of the other stages leave them to the last one.
        if stage != Stage::Stored {
            self.walk = self.walk.without_unselected_tuning();
        }
    }
}

impl Default for ChaseCursor {
    /// A MIDI 2.0 walk at its start.
    fn default() -> Self {
        Self::new(Protocol::Midi2)
    }
}

/// The steps that put one kind of routing away: the Manager Channel, then each Channel.
const ROUTE_STEPS: usize = CHANNELS + 1;

/// The steps that ready a zone for the walk.
const LIFT_STEPS: usize = 2 * ROUTE_STEPS + PEDALS.len();

/// The places of one Manager Channel's steps in a stage.
const STEPS: u16 = 0x0800;

/// The message of `layout` that configures its zone of `kind`.
fn configuration<L: Layout>(layout: Option<L>, kind: Kind) -> Option<mcm::Message> {
    let messages = layout?.configuration_messages();
    messages.into_iter().flatten().find(|of| of.kind() == kind)
}

fn channels_of<L: Layout>(layout: L, manager: MidiChannel) -> Set<MidiChannel> {
    MidiChannel::all()
        .filter(|&channel| layout.manager_of(channel) == Some(manager))
        .collect()
}

/// Whether `receiver` was told a bank for the program `channel` has.
fn names_a_bank<Id: Copy + Eq + core::hash::Hash>(
    receiver: &universal_receiver::Receiver<Id>,
    channel: MidiChannel,
) -> bool {
    let program = receiver.channel_voice_receiver().channel(channel).program();
    program.is_some_and(|program| program.bank.is_some())
}

/// The first Member Channel of the zone of `manager`.
fn lowest_member<L: Layout>(layout: L, manager: MidiChannel) -> Option<MidiChannel> {
    channels_of(layout, manager)
        .iter()
        .find(|&channel| channel != manager)
}

/// What gives `channel` the Pitch Bend Sensitivity `wanted`, where `record` has another.
fn sensitivity_message<R: universal_receiver::ChaseRecord>(
    channel: MidiChannel,
    wanted: PitchBendSensitivity,
    record: &R,
) -> Option<ChannelVoice> {
    let has = record
        .universal_receiver()
        .channel_voice_receiver()
        .channel(channel);
    let mut with = *has;
    with.set_registered(Rpn::PITCH_BEND_SENSITIVITY, wanted.to_data_entry())?;
    let mut found = None;
    with.chase(has, |voice| found = Some(voice));
    found
}

fn mode_message(monophonic: bool) -> ChannelVoice {
    let (controller, count) = if monophonic {
        let one = const { U7::new(1).unwrap() };
        (ControllerNumber::MONO_MODE_ON, one)
    } else {
        (ControllerNumber::POLY_MODE_ON, U7::MIN)
    };
    ChannelVoice::control_change(controller, count.into())
}

/// What a chase writes of MPE's own.
struct Kept<L> {
    zones: Option<L>,
    monophonic: [bool; CHANNELS],
}

impl<Id: Copy + Eq + core::hash::Hash, L: Layout> Receiver<Id, L> {
    /// A record of this receiver as it is.
    #[must_use]
    pub fn checkpoint(&self) -> Checkpoint<L> {
        Checkpoint {
            record: self.general_midi.checkpoint(),
            initialized: self.initialized_layout,
            zones: self.layout(),
            monophonic: self.monophonic,
            widest: self.widest,
            heard: [false; 2],
        }
    }

    /// Returns to what `checkpoint` recorded, as
    /// [`general_midi::Receiver::restore`] does, with its zones.
    ///
    /// # Errors
    ///
    /// [`CapacityMismatch`](universal_receiver::CapacityMismatch) if `checkpoint` has other room
    /// than this receiver. Nothing is restored.
    pub fn restore(
        &mut self,
        checkpoint: &Checkpoint<L>,
    ) -> Result<(), universal_receiver::CapacityMismatch> {
        self.general_midi.restore(&checkpoint.record)?;
        self.begin();
        self.drain();
        self.zones = checkpoint.zones;
        self.monophonic = checkpoint.monophonic;
        self.widest = checkpoint.widest;
        self.zones_changed = true;
        // The receiver below keeps its own Manager Channels.
        for channel in MidiChannel::all() {
            let manager = self.manager_of(channel);
            self.general_midi.set_manager(channel, manager);
            self.drain();
        }
        Ok(())
    }

    /// Writes the messages that bring a fresh receiver with the same configuration and
    /// [initialized layout](Self::with_initialized_layout) to where this one is:
    /// [`chase_paced`](Self::chase_paced) against its record, all at once, on MIDI 2.0.
    ///
    /// Feed the new receiver every packet in order: a channel message through
    /// [`receive`](Self::receive), a system packet through a [`universal::Reader`] to
    /// [`receive_universal`](Self::receive_universal). It makes that record, so it allocates: it
    /// is for the control side. There are at most [`chase_messages`](Self::chase_messages).
    pub fn chase(&self, emit: impl FnMut(Ump)) {
        self.chase_fresh(ChaseCursor::default(), emit);
    }

    /// [`chase`](Self::chase), with the packets in `group` instead of the receiver's own: for
    /// a target that reads another Group.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::mpe::Receiver;
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::Config;
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice};
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(16).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// let mut source = <Receiver<u32>>::new(Group::MIN, config);
    /// let bend = ChannelVoice::PitchBend(BendValue::MAX);
    /// source.receive(MidiChannel::MIN, bend, 1, |_| None);
    /// let mut packets = Vec::new();
    /// source.chase_in(Group::MAX, |packet| packets.push(packet));
    /// assert!(!packets.is_empty());
    /// assert!(packets.iter().all(|packet| packet.group() == Some(Group::MAX)));
    /// ```
    pub fn chase_in(&self, group: Group, emit: impl FnMut(Ump)) {
        self.chase_fresh(ChaseCursor::default().with_group(group), emit);
    }

    /// Writes all of a chase of a fresh target from `cursor`.
    fn chase_fresh(&self, cursor: ChaseCursor, emit: impl FnMut(Ump)) {
        let mut record = Checkpoint::new(self.general_midi.config())
            .with_initialized_layout(self.initialized_layout);
        self.write_all(&mut record, cursor, false, emit);
    }

    /// Writes the messages that bring this receiver back to the start of its configuration:
    /// [`chase_to_start_paced`](Self::chase_to_start_paced) against its own
    /// [`checkpoint`](Self::checkpoint), all at once, on MIDI 2.0. It does not change this
    /// receiver.
    ///
    /// It makes that checkpoint, so it allocates: it is for the control side.
    pub fn chase_to_start(&self, emit: impl FnMut(Ump)) {
        let mut record = self.checkpoint();
        self.write_all(&mut record, ChaseCursor::default(), true, emit);
    }

    fn write_all(
        &self,
        record: &mut Checkpoint<L>,
        mut cursor: ChaseCursor,
        to_start: bool,
        mut emit: impl FnMut(Ump),
    ) {
        // The record has this receiver's room, and the visitor breaks nowhere.
        let _ = self.pace(record, &mut cursor, to_start, &mut |packet| {
            emit(packet);
            ControlFlow::Continue(())
        });
    }

    /// Writes what a target lacks of where this receiver is, from what it was told as `record`
    /// has it, a packet at a time: `emit` takes each and breaks to stop, and the next call with
    /// the same `cursor` goes on. It allocates nothing and locks nothing.
    ///
    /// It is General MIDI 2's walk ([`general_midi::Receiver::chase_paced`]), with what that one
    /// says, and around it the zones: their MPE Configuration Messages where the target was told
    /// others, and where a zone's pedals or routings differ, that zone's pedals lifted and set
    /// again with the routings. A zone the target has right is told nothing, so its notes go on.
    /// Before you drop a cursor, [finish its message](Self::finish_message). A return to the
    /// start goes first where General MIDI 2's walk has one.
    ///
    /// # Errors
    ///
    /// [`CapacityMismatch`](universal_receiver::CapacityMismatch) if `record` has other room than
    /// this receiver. Nothing is written.
    pub fn chase_paced<R: ChaseRecord<L>>(
        &self,
        record: &mut R,
        cursor: &mut ChaseCursor,
        mut emit: impl FnMut(Ump) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>, universal_receiver::CapacityMismatch> {
        self.pace(record, cursor, false, &mut emit)
    }

    /// Writes the rest of the message `cursor` is part way through, and nothing more: see
    /// [`universal_receiver::Receiver::finish_message`]. Over MIDI 1.0, a walk stopped in a
    /// Pitch Bend Sensitivity also lets the parameter's selection go here.
    ///
    /// Call it before you drop a cursor, whose walk you will not finish.
    ///
    /// # Errors
    ///
    /// [`CapacityMismatch`](universal_receiver::CapacityMismatch) if `record` has other room than
    /// this receiver. Nothing is written.
    pub fn finish_message<R: ChaseRecord<L>>(
        &self,
        record: &mut R,
        cursor: &mut ChaseCursor,
        mut emit: impl FnMut(Ump) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>, universal_receiver::CapacityMismatch> {
        // The walk under this one is on the Group of this one.
        let group = cursor.group.unwrap_or(self.group);
        cursor.walk = cursor.walk.with_group(group);
        let flow = self
            .general_midi
            .finish_message(record, &mut cursor.walk, &mut emit)?;
        // An odd place of this stage follows a sensitivity: the selection it left.
        if flow.is_break() || cursor.stage != Stage::Sensitivities || cursor.place.is_multiple_of(2)
        {
            return Ok(flow);
        }
        let channel = u8::try_from(cursor.place / 2)
            .ok()
            .and_then(MidiChannel::new);
        cursor.walk.sending = channel.map(|channel| Sending::Deselect { channel, part: 0 });
        cursor.place += 1;
        self.general_midi
            .finish_message(record, &mut cursor.walk, emit)
    }

    /// Writes what brings a target, from what it was told as `record` has it, back to the start
    /// of this receiver's configuration and initialized layout. It is paced as
    /// [`chase_paced`](Self::chase_paced) is.
    ///
    /// # Errors
    ///
    /// [`CapacityMismatch`](universal_receiver::CapacityMismatch) if `record` has other room than
    /// this receiver. Nothing is written.
    pub fn chase_to_start_paced<R: ChaseRecord<L>>(
        &self,
        record: &mut R,
        cursor: &mut ChaseCursor,
        mut emit: impl FnMut(Ump) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>, universal_receiver::CapacityMismatch> {
        self.pace(record, cursor, true, &mut emit)
    }

    /// Lifts each pedal and switch the target of `record` has down
    /// ([`general_midi::Receiver::lift_switches`]), in the protocol of `cursor` and on its
    /// Group. A zone's are written on its Manager Channel: a Member Channel takes none of its
    /// own (M1-100 section 2.3.1).
    ///
    /// # Errors
    ///
    /// [`CapacityMismatch`](universal_receiver::CapacityMismatch) if `record` has other room than
    /// this receiver. Nothing is written.
    pub fn lift_switches<R: ChaseRecord<L>>(
        &self,
        record: &mut R,
        cursor: &ChaseCursor,
        emit: impl FnMut(Ump) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>, universal_receiver::CapacityMismatch> {
        let mut walk = general_midi::ChaseCursor::new(cursor.protocol);
        if let Some(group) = cursor.group {
            walk = walk.with_group(group);
        }
        let mut pass = Pass {
            record,
            members: false,
            to_start: false,
            lifting: true,
            layout: core::marker::PhantomData::<L>,
        };
        self.general_midi.lift_switches(&mut pass, &walk, emit)
    }

    fn kept(&self) -> Kept<L> {
        // Every field is named, so that one a chase is to write does not compile until it is
        // read here, or said here to be none of a chase's.
        let Self {
            // Where the packets go.
            group: _,
            // Chased by its own walk.
            general_midi: _,
            zones,
            // The configuration's.
            initialized_layout: _,
            monophonic,
            // Read by the put-backs.
            widest: _,
            // What was reported.
            out: _,
            given: _,
            zones_changed: _,
            reset_channels: _,
            refused: _,
        } = self;
        Kept {
            zones: *zones,
            monophonic: *monophonic,
        }
    }

    /// Writes what put values back since the record of the target last took it: each zone's
    /// Configuration Message, and between them those of the layers below, in the order they
    /// came.
    fn chase_put_backs_paced<R: ChaseRecord<L>>(
        &self,
        record: &mut R,
        cursor: &mut ChaseCursor,
        emit: &mut dyn FnMut(Ump) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>, universal_receiver::CapacityMismatch> {
        let group = cursor.group.unwrap_or(self.group);
        let channel_voice = self
            .general_midi
            .universal_receiver()
            .channel_voice_receiver();
        let ours = channel_voice.put_backs();
        let source = layout_of(self.zones, channel_voice);
        // A zone gives a member's Reset All Controllers to that member alone as something else,
        // and counts none: what a member has was counted with its manager's, whose message
        // puts the members back too.
        let channels = channel_voice::ChaseRecord::channel_voice(record);
        if channels.has_unknown_start() {
            let mut had = *channels.put_backs();
            for channel in MidiChannel::all() {
                let manager = source.and_then(|layout| layout.manager_of(channel));
                if manager.is_some_and(|manager| manager != channel) {
                    let kind = PutBack::Controllers(channel);
                    had.set_count(kind, ours.count(kind));
                }
            }
            record.record_put_backs(had);
        }
        loop {
            if cursor.walk.sending.is_some() {
                if write_packet(group, record, &mut cursor.walk, emit).is_break() {
                    return Ok(ControlFlow::Break(()));
                }
                continue;
            }
            let (kind, step) = match cursor.putting {
                Some(putting) => putting,
                None => {
                    let channels = channel_voice::ChaseRecord::channel_voice(record);
                    let own = if channels.has_unknown_start() {
                        let is_mine =
                            |kind| matches!(kind, PutBack::LowerZone | PutBack::UpperZone);
                        ours.next_due(channels.put_backs(), u32::MAX, is_mine)
                    } else {
                        None
                    };
                    let bound = own.map_or(u32::MAX, |(_, last)| last);
                    let flow = self.general_midi.chase_put_backs_paced(
                        record,
                        bound,
                        &mut cursor.walk,
                        &mut *emit,
                    )?;
                    if flow.is_break() {
                        return Ok(flow);
                    }
                    let Some((kind, _)) = own else {
                        return Ok(ControlFlow::Continue(()));
                    };
                    (kind, 0)
                }
            };
            let zone = if kind == PutBack::LowerZone {
                Kind::Lower
            } else {
                Kind::Upper
            };
            let index = usize::from(zone == Kind::Upper);
            // Turned off, so that setting it up puts its channels back; set up at its widest,
            // for those it has since left; and set up as it is.
            let wider = self.widest[index] > member_counts(source)[index];
            let messages = [
                Some(mcm::Message::Deactivate(zone)),
                MemberCount::new(self.widest[index])
                    .filter(|_| wider)
                    .map(|count| mcm::Message::Configure(Configuration::new(zone, count))),
                configuration(source, zone),
            ];
            let mut rest = (step..)
                .zip(messages.into_iter().skip(usize::from(step)))
                .filter_map(|(step, message)| Some((step, message?)));
            let Some((_, message)) = rest.next() else {
                cursor.putting = None;
                continue;
            };
            cursor.putting = rest.next().map(|(step, _)| (kind, step));
            if cursor.putting.is_none() {
                cursor.walk.mark = Some((kind, ours.count(kind)));
            }
            let (channel, voice) = message.to_channel_voice();
            cursor.walk.sending = Some(Sending::voice(channel, voice));
        }
    }

    fn pace<R: ChaseRecord<L>>(
        &self,
        record: &mut R,
        cursor: &mut ChaseCursor,
        to_start: bool,
        emit: &mut dyn FnMut(Ump) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>, universal_receiver::CapacityMismatch> {
        self.general_midi
            .universal_receiver()
            .check_record(record)?;
        let group = cursor.group.unwrap_or(self.group);
        record.set_group(group);
        let kept = self.kept();
        let source = layout_of(
            kept.zones,
            self.general_midi
                .universal_receiver()
                .channel_voice_receiver(),
        );
        loop {
            if cursor.walk.sending.is_some() {
                if write_packet(group, record, &mut cursor.walk, emit).is_break() {
                    return Ok(ControlFlow::Break(()));
                }
                continue;
            }
            // A return under way is a walk to the start.
            let to_start = to_start || cursor.returning;
            let target = if to_start {
                self.initialized_layout
            } else {
                source
            };
            match cursor.stage {
                Stage::Return => {
                    // As General MIDI 2's walk returns first: see there.
                    if !to_start && self.general_midi.returns_first(record) {
                        cursor.returning = true;
                        continue;
                    }
                    cursor.go(Stage::PutBacks, group);
                }
                // Ahead of the zones, as what put values back since the target last had it
                // would undo what setting them up gives.
                Stage::PutBacks => {
                    if !to_start
                        && self
                            .chase_put_backs_paced(record, cursor, &mut *emit)?
                            .is_break()
                    {
                        return Ok(ControlFlow::Break(()));
                    }
                    cursor.go(Stage::Zones, group);
                }
                Stage::Zones => {
                    let Some(&kind) = KINDS.get(usize::from(cursor.place % 2)) else {
                        continue;
                    };
                    let wanted = configuration(target, kind);
                    let has = configuration(record.mpe().zones, kind);
                    // Each deactivation before the first configuration.
                    let message = match cursor.place {
                        0 | 1 => (wanted.is_none() && has.is_some())
                            .then_some(mcm::Message::Deactivate(kind)),
                        2 | 3 => wanted.filter(|&wanted| has != Some(wanted)),
                        _ => {
                            let next = if target.is_some() {
                                Stage::Lifts
                            } else {
                                Stage::Managers
                            };
                            cursor.go(next, group);
                            continue;
                        }
                    };
                    cursor.place += 1;
                    cursor.walk.sending = message.map(|message| {
                        let (channel, voice) = message.to_channel_voice();
                        Sending::voice(channel, voice)
                    });
                }
                Stage::Managers | Stage::Members | Stage::Stored => {
                    let stored = cursor.stage == Stage::Stored;
                    // A return leaves no program behind.
                    if stored && !cursor.unselected && !cursor.returning {
                        cursor.go(Stage::End, group);
                        continue;
                    }
                    let members = cursor.stage == Stage::Members;
                    let mut pass = Pass {
                        record: &mut *record,
                        members,
                        to_start,
                        lifting: false,
                        layout: core::marker::PhantomData::<L>,
                    };
                    let walk = &mut cursor.walk;
                    let flow = if to_start {
                        self.general_midi
                            .chase_to_start_paced(&mut pass, walk, &mut *emit)?
                    } else {
                        self.general_midi.chase_paced(&mut pass, walk, &mut *emit)?
                    };
                    if flow.is_break() {
                        return Ok(flow);
                    }
                    if stored {
                        cursor.go(Stage::End, group);
                        continue;
                    }
                    let next = match (members, target.is_some()) {
                        (false, false) => Stage::Stored,
                        (false, true) => Stage::Programs,
                        (true, _) if to_start => Stage::Sensitivities,
                        (true, _) => Stage::Routings,
                    };
                    cursor.go(next, group);
                }
                Stage::Programs => {
                    let (manager, step) = (cursor.place / STEPS, cursor.place % STEPS);
                    let Some(manager) = u8::try_from(manager).ok().and_then(MidiChannel::new)
                    else {
                        cursor.go(Stage::Members, group);
                        continue;
                    };
                    let zone = target.filter(|zones| zones.manager_of(manager) == Some(manager));
                    let Some(zones) = zone.filter(|_| usize::from(step) <= CHANNELS) else {
                        cursor.place = (cursor.place / STEPS + 1) * STEPS;
                        continue;
                    };
                    cursor.place += 1;
                    let members = || {
                        channels_of(zones, manager)
                            .iter()
                            .filter(move |&channel| channel != manager)
                    };
                    let message = match step.checked_sub(1) {
                        // Only a Mono Mode zone takes a Member Channel's program and bank, so
                        // a zone that has one to bring is in that mode before its Member
                        // Channels are walked.
                        None => {
                            let apart =
                                members().any(|channel| self.apart(channel, to_start, record));
                            let wanted = !to_start && kept.monophonic[manager.index()];
                            let poly = !record.mpe().monophonic[manager.index()];
                            lowest_member(zones, manager)
                                .filter(|_| poly && (apart || wanted))
                                .map(|lowest| (lowest, mode_message(true)))
                        }
                        Some(at) => u8::try_from(at)
                            .ok()
                            .and_then(MidiChannel::new)
                            .filter(|&channel| {
                                members().any(|member| member == channel)
                                    && self.apart(channel, to_start, record)
                            })
                            .map(|channel| {
                                let (program, lsb) = self.wanted_program(channel, to_start, record);
                                let msb = self.general_midi.program(channel).bank.msb;
                                // A channel that was told no bank has none to bring to a
                                // target that was sent none: General MIDI's would stay on it.
                                let source = self.general_midi.universal_receiver();
                                let banked = to_start
                                    || names_a_bank(source, channel)
                                    || names_a_bank(record.universal_receiver(), channel);
                                let bank = banked.then_some(Bank { msb, lsb });
                                (channel, ChannelVoice::ProgramChange { program, bank })
                            }),
                    };
                    cursor.walk.sending = message.map(|(on, voice)| Sending::voice(on, voice));
                }
                Stage::Lifts => {
                    let (manager, step) = (cursor.place / STEPS, cursor.place % STEPS);
                    let Some(manager) = u8::try_from(manager).ok().and_then(MidiChannel::new)
                    else {
                        cursor.go(Stage::Managers, group);
                        continue;
                    };
                    let zone = target.filter(|zones| zones.manager_of(manager) == Some(manager));
                    let step = usize::from(step);
                    let Some(zones) = zone.filter(|_| step < LIFT_STEPS) else {
                        cursor.place = (cursor.place / STEPS + 1) * STEPS;
                        continue;
                    };
                    cursor.place += 1;
                    let channels = channels_of(zones, manager);
                    if !self.unlike(channels, to_start, cursor.protocol, record) {
                        continue;
                    }
                    cursor.walk.sending = self.lift(manager, channels, step, to_start, record);
                }
                Stage::Sensitivities => {
                    // Two places a channel: its sensitivity, and what follows it.
                    let (at, step) = (cursor.place / 2, cursor.place % 2);
                    let Some(channel) = u8::try_from(at).ok().and_then(MidiChannel::new) else {
                        cursor.go(Stage::Modes, group);
                        continue;
                    };
                    cursor.place += 1;
                    cursor.walk.sending = if step == 0 {
                        let wanted = target.and_then(|zones| zones.pitch_bend_sensitivity(channel));
                        let message = wanted
                            .and_then(|wanted| sensitivity_message(channel, wanted, record))
                            .map(|voice| Sending::voice(channel, voice));
                        // MIDI 1.0 leaves the parameter selected, and no walk of a channel
                        // follows that would let it go: a return forgets it was selected.
                        if message.is_none() || cursor.protocol != Protocol::Midi1 {
                            cursor.place += 1;
                        }
                        message
                    } else {
                        Some(Sending::Deselect { channel, part: 0 })
                    };
                }
                Stage::Routings => {
                    let (manager, step) = (cursor.place / STEPS, cursor.place % STEPS);
                    let Some(manager) = u8::try_from(manager).ok().and_then(MidiChannel::new)
                    else {
                        cursor.go(Stage::Modes, group);
                        continue;
                    };
                    let next_zone = (cursor.place / STEPS + 1) * STEPS;
                    let zone = target.filter(|zones| zones.manager_of(manager) == Some(manager));
                    let Some(zones) = zone else {
                        cursor.place = next_zone;
                        continue;
                    };
                    // Asked once: the zone's messages are then written to their end.
                    if step == 0
                        && !self.unlike(channels_of(zones, manager), false, cursor.protocol, record)
                    {
                        cursor.place = next_zone;
                        continue;
                    }
                    let (mut count, mut found) = (0, None);
                    let mut nth = |sending| {
                        if count == step {
                            found = Some(sending);
                        }
                        count = count.saturating_add(1);
                    };
                    self.chase_zone_routes(manager, &mut nth);
                    self.chase_third_dimension(channels_of(zones, manager), &mut nth);
                    cursor.place = if found.is_some() {
                        cursor.place + 1
                    } else {
                        next_zone
                    };
                    cursor.walk.sending = found;
                }
                Stage::Modes => {
                    let Some(manager) = u8::try_from(cursor.place).ok().and_then(MidiChannel::new)
                    else {
                        cursor.go(Stage::Stored, group);
                        continue;
                    };
                    cursor.place += 1;
                    let Some(zones) =
                        target.filter(|zones| zones.manager_of(manager) == Some(manager))
                    else {
                        continue;
                    };
                    let wanted = if to_start {
                        zones.is_monophonic(manager)
                    } else {
                        kept.monophonic[manager.index()]
                    };
                    if wanted != record.mpe().monophonic[manager.index()] {
                        cursor.walk.sending = lowest_member(zones, manager)
                            .map(|lowest| Sending::voice(lowest, mode_message(wanted)));
                    }
                }
                Stage::End => {
                    if to_start && record.return_due() {
                        record.start_anew();
                    }
                    if !cursor.returning {
                        return Ok(ControlFlow::Continue(()));
                    }
                    let (unselected, chosen) = (cursor.unselected, cursor.group);
                    *cursor = ChaseCursor::new(cursor.protocol);
                    cursor.unselected = unselected;
                    cursor.group = chosen;
                }
            }
        }
    }

    /// The message of step `step` that readies the zone of `manager` for the walk: first each
    /// routing put away, and each Channel Pressure routing this receiver does not have, the
    /// Manager Channel's first since its message is every Channel's, and then each pedal the
    /// record has down or lifted.
    fn lift<R: ChaseRecord<L>>(
        &self,
        manager: MidiChannel,
        channels: Set<MidiChannel>,
        step: usize,
        to_start: bool,
        record: &R,
    ) -> Option<Sending> {
        let record = record.universal_receiver();
        if let Some(&pedal) = step
            .checked_sub(2 * ROUTE_STEPS)
            .and_then(|at| PEDALS.get(at))
        {
            let state = record.channel_voice_receiver();
            let down = channels
                .iter()
                .any(|of| state.channel(of).controller(pedal) != ControlValue::MIN);
            return down.then(|| {
                let voice = ChannelVoice::control_change(pedal, ControlValue::MIN);
                Sending::voice(manager, voice)
            });
        }
        let channel = match (step % ROUTE_STEPS).checked_sub(1) {
            None => manager,
            Some(at) => u8::try_from(at).ok().and_then(MidiChannel::new)?,
        };
        if !channels.contains(channel) {
            return None;
        }
        let routing = record.controller_destinations(channel);
        let mut away = None;
        if step < ROUTE_STEPS {
            // Routing another controller returns a routed one to its default, so the walk
            // that follows finds no pedal or value behind a route.
            let spare = self.spare(channels);
            if routed(&routing, spare).is_some() {
                self.chase_routing_away(channel, spare, &mut |sending| away = Some(sending));
            }
        } else {
            let wanted = self
                .general_midi
                .universal_receiver()
                .controller_destinations(channel)
                .channel_pressure;
            if routing.channel_pressure != Ranges::default()
                && (to_start || wanted == Ranges::default())
            {
                let source = ControlSource::ChannelPressure;
                self.chase_destinations(channel, source, Ranges::default(), &mut |sending| {
                    away = Some(sending);
                });
            }
        }
        away
    }

    /// The program number and Bank Select LSB the walk brings `channel` to.
    fn wanted_program<R: ChaseRecord<L>>(
        &self,
        channel: MidiChannel,
        to_start: bool,
        record: &R,
    ) -> (U7, U7) {
        if to_start {
            let record = record.universal_receiver().channel_voice_receiver();
            numbers(record.start(channel).program())
        } else {
            selected(self.general_midi.universal_receiver(), channel)
        }
    }

    /// Whether `record` has another program on `channel`, or, for an instrument with an unknown
    /// start, has none it was told where this receiver was told one.
    fn apart<R: ChaseRecord<L>>(&self, channel: MidiChannel, to_start: bool, record: &R) -> bool {
        let has = record.universal_receiver().channel_voice_receiver();
        let untold = !to_start
            && has.has_unknown_start()
            && !has.was_told_program(channel)
            && self
                .general_midi
                .universal_receiver()
                .channel_voice_receiver()
                .was_told_program(channel);
        untold
            || self.wanted_program(channel, to_start, record)
                != selected(record.universal_receiver(), channel)
    }

    /// Whether `record` has a pedal or a routing of one of `channels` otherwise than this
    /// receiver does, or than at the start: what the walk cannot set without the pedals lifted.
    fn unlike<R: ChaseRecord<L>>(
        &self,
        channels: Set<MidiChannel>,
        to_start: bool,
        protocol: Protocol,
        record: &R,
    ) -> bool {
        let universal = self.general_midi.universal_receiver();
        let state = universal.channel_voice_receiver();
        let record = record.universal_receiver();
        let has = record.channel_voice_receiver();
        // A MIDI 1.0 target has a value only to the 7 bits it is sent.
        let as_sent = |value: ControlValue| match protocol {
            Protocol::Midi1 => u32::from(value.to_u7().get()),
            Protocol::Midi2 => value.get(),
        };
        channels.iter().any(|channel| {
            let kept = has.channel(channel);
            let routing = record.controller_destinations(channel);
            let spare = self.spare(channels);
            if to_start {
                return routed(&routing, spare).is_some()
                    || routing.channel_pressure != Ranges::default()
                    || PEDALS
                        .iter()
                        .any(|&pedal| kept.controller(pedal) != ControlValue::MIN);
            }
            let wanted = universal.controller_destinations(channel);
            let route = |routing| {
                routed(routing, spare).map(|of| (of.controller, of.ranges, as_sent(of.position)))
            };
            route(&wanted) != route(&routing)
                || wanted.channel_pressure != routing.channel_pressure
                || state.routed_timbre(channel).map(|of| as_sent(of.position))
                    != has.routed_timbre(channel).map(|of| as_sent(of.position))
                || PEDALS.into_iter().any(|of| {
                    as_sent(universal.acting_controller(channel, of))
                        != as_sent(record.acting_controller(channel, of))
                })
        })
    }

    /// The controller the zone of `channels` routes to put a routing away: one that none of
    /// them routes here.
    fn spare(&self, channels: Set<MidiChannel>) -> ControllerNumber {
        routing::spare(
            channels
                .iter()
                .map(|channel| self.routed_controller(channel)),
        )
    }
}

/// The Control Change routing of `routing`, but for the one that puts a routing away: of
/// `spare`, with no destination.
fn routed(
    routing: &controller_destination_setting::Routing,
    spare: ControllerNumber,
) -> Option<controller_destination_setting::ControlChange> {
    routing.control_change.filter(|routed| {
        routed.controller.get() != spare.get() || routed.ranges != Ranges::default()
    })
}

impl<Id: Copy + Eq + core::hash::Hash, L: Layout> Receiver<Id, L> {
    /// Writes where the third dimension of each of `channels` is, after the routings, which
    /// return a controller routed before to its default, and after the value a routing keeps.
    fn chase_third_dimension(&self, channels: Set<MidiChannel>, emit: &mut impl FnMut(Sending)) {
        let state = self
            .general_midi
            .universal_receiver()
            .channel_voice_receiver();
        let initial = self.general_midi.initial_values();
        let controller = ControllerNumber::SOUND_CONTROLLER_5;
        for channel in channels {
            let value = state.channel(channel).controller(controller);
            // A routed one is given its position, whatever the routing took it from. A value
            // told that is the start's is written too: a routing on the way took what the
            // walk had told.
            let voice = match state.routed_timbre(channel) {
                Some(routed) => Some(routed.position),
                None => (value != initial.controller(controller)
                    || state.channel(channel).last_received(controller).is_some())
                .then_some(value),
            };
            if let Some(value) = voice {
                let voice = ChannelVoice::control_change(controller, value);
                emit(Sending::voice(channel, voice));
            }
        }
    }

    /// Each Member Channel with its Manager Channel.
    pub(super) fn members(&self) -> impl Iterator<Item = (MidiChannel, MidiChannel)> {
        MidiChannel::all().filter_map(|channel| {
            let manager = self.manager_of(channel)?;
            (manager != channel).then_some((channel, manager))
        })
    }

    /// The controller `channel`'s Controller Destination Setting routes.
    pub(super) fn routed_controller(&self, channel: MidiChannel) -> Option<ControllerNumber> {
        let routing = self
            .general_midi
            .universal_receiver()
            .controller_destinations(channel);
        ControllerNumber::new(routing.control_change?.controller.get())
    }

    /// Writes what `channel` has of `controller` to a successor that has it at its default.
    pub(super) fn chase_controller(
        &self,
        channel: MidiChannel,
        controller: ControllerNumber,
        emit: &mut impl FnMut(Sending),
    ) {
        let lower = self
            .general_midi
            .universal_receiver()
            .channel_voice_receiver();
        let state = lower.channel(channel);
        let mut reset = *state;
        reset.reset_controller(controller, &self.general_midi.initial_values());
        state.chase(&reset, |voice| {
            emit(Sending::voice(channel, voice));
        });
    }

    /// Whether `channel` was told `controller`, or has its value or position away from the
    /// start.
    pub(super) fn moved_from_start(
        &self,
        channel: MidiChannel,
        controller: ControllerNumber,
    ) -> bool {
        let lower = self
            .general_midi
            .universal_receiver()
            .channel_voice_receiver();
        let state = lower.channel(channel);
        let initial = self.general_midi.initial_values();
        let routed = self.routed_position(channel);
        if routed.is_some_and(|(number, position)| {
            number == controller && position != initial.controller(number)
        }) {
            return true;
        }
        [Some(controller), controller.lsb()]
            .into_iter()
            .flatten()
            .any(|number| {
                state.last_received(number).is_some()
                    || state.controller(number) != initial.controller(number)
            })
    }

    /// Writes the routings of a zone with its pedals ([`routing`]), then every Channel's
    /// ranges and positions, and again what the routings on the way returned to a default.
    fn chase_zone_routes(&self, manager: MidiChannel, emit: &mut impl FnMut(Sending)) {
        let channels = || {
            let members = self.members().filter(move |&(_, of)| of == manager);
            [manager]
                .into_iter()
                .chain(members.map(|(channel, _)| channel))
        };
        for channel in channels() {
            let clear = self.clears_pressure(channel);
            self.chase_pressure_routing(channel, clear, emit);
        }
        let spare = self.chase_zone_controls(manager, emit);
        // The Manager Channel's ranges came with its routing: after it each would route
        // every Channel again.
        for channel in channels().skip(1) {
            self.chase_control_routing(channel, emit);
        }
        for channel in channels() {
            // What the Manager Channel's write of a number brought every Channel of the zone.
            if let Some((controller, value)) = self.routed_position(channel) {
                let state = self
                    .general_midi
                    .universal_receiver()
                    .channel_voice_receiver()
                    .channel(channel);
                let initial = self.general_midi.initial_values();
                let written = state.last_received(controller).is_some()
                    || value != initial.controller(controller)
                    || self.moved_from_start(manager, controller);
                // The pedals are where the walk left them. A lifted switch of the Manager
                // Channel has its value for its position, and written again would lift it on
                // every Channel.
                let voice = ChannelVoice::control_change(controller, value);
                if written
                    && !is_for_zone_only(voice)
                    && !is_pedal(controller)
                    && (channel != manager
                        || controller != ControllerNumber::PORTAMENTO_ON_OFF
                        || value.to_u7().is_on()
                        || state.controller(controller) != value)
                {
                    emit(Sending::voice(channel, voice));
                }
            }
        }
        let routed = self
            .routed_controller(manager)
            .filter(|&of| !is_pedal(of) && !routing::is_zone_only_controller(of));
        for controller in [Some(spare), routed].into_iter().flatten() {
            // The Manager Channel's write reaches every Channel, so it comes first.
            if routed != Some(controller) {
                self.chase_controller(manager, controller, emit);
            }
            for channel in channels().skip(1) {
                if self.routed_controller(channel) != Some(controller) {
                    self.tell(channel, controller, emit);
                }
            }
        }
    }

    /// The routed controller of `channel` and where it is.
    fn routed_position(&self, channel: MidiChannel) -> Option<(ControllerNumber, ControlValue)> {
        let routing = self
            .general_midi
            .universal_receiver()
            .controller_destinations(channel);
        let routed = routing.control_change?;
        let number = ControllerNumber::new(routed.controller.get())?;
        Some((number, routed.position))
    }

    /// Where `controller` of `channel` is: its routed position, or its value.
    pub(super) fn position(
        &self,
        channel: MidiChannel,
        controller: ControllerNumber,
    ) -> ControlValue {
        match self.routed_position(channel) {
            Some((routed, position)) if routed == controller => position,
            _ => self
                .general_midi
                .universal_receiver()
                .channel_voice_receiver()
                .channel(channel)
                .controller(controller),
        }
    }

    /// Writes a route of `controller` of `channel` with no destinations.
    pub(super) fn chase_routing_away(
        &self,
        channel: MidiChannel,
        controller: ControllerNumber,
        emit: &mut impl FnMut(Sending),
    ) {
        let Some(number) = controller_destination_setting::ControllerNumber::new(controller.get())
        else {
            return;
        };
        let source = ControlSource::ControlChange(number);
        self.chase_destinations(channel, source, Ranges::default(), emit);
    }

    fn chase_pressure_routing(
        &self,
        channel: MidiChannel,
        clear: bool,
        emit: &mut impl FnMut(Sending),
    ) {
        let ranges = self
            .general_midi
            .universal_receiver()
            .controller_destinations(channel)
            .channel_pressure;
        if clear || ranges != Ranges::default() {
            self.chase_destinations(channel, ControlSource::ChannelPressure, ranges, emit);
        }
    }

    pub(super) fn chase_control_routing(
        &self,
        channel: MidiChannel,
        emit: &mut impl FnMut(Sending),
    ) {
        let routing = self
            .general_midi
            .universal_receiver()
            .controller_destinations(channel);
        if let Some(routed) = routing.control_change {
            let source = ControlSource::ControlChange(routed.controller);
            self.chase_destinations(channel, source, routed.ranges, emit);
        }
    }

    fn chase_destinations(
        &self,
        channel: MidiChannel,
        source: ControlSource,
        ranges: Ranges,
        emit: &mut impl FnMut(Sending),
    ) {
        let empty = controller_destination_setting::Message::new(source, channel);
        let message = ranges.destinations().fold(empty, |message, destination| {
            message.with_destination(destination).unwrap_or(message)
        });
        let message = universal::RealTime::ControllerDestinationSetting(message);
        emit(Sending::universal(Universal::RealTime(message)));
    }

    /// Whether a Channel Pressure that `channel` routes nowhere has to be said so, for a
    /// successor that routed it by its Manager Channel's message.
    fn clears_pressure(&self, channel: MidiChannel) -> bool {
        let none = |of| {
            self.general_midi
                .universal_receiver()
                .controller_destinations(of)
                .channel_pressure
                == Ranges::default()
        };
        self.manager_of(channel)
            .is_some_and(|manager| !none(manager) && none(channel))
    }
}
