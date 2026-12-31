//! The messages that bring a General MIDI device to where this one is: the universal
//! receiver's walk, with General MIDI's messages around it.

use core::ops::ControlFlow;
use tutti_midi_receiver::{PutBack, PutBacks};

use tutti_midi_receiver as channel_voice;
use tutti_midi1::channel_voice::{self as midi1_voice, NoteNumber};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::data_types::U28;
use tutti_midi1::parameter_number::Rpn;
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::midi2::{Bank, ChannelVoice, ControlValue};
use tutti_ump::stream::Protocol;
use tutti_ump::translation::Translation;
use tutti_ump::{Address, Group, Message, Ump, sysex7};
use tutti_units::Semitones;
use tutti_universal_sysex::device_control;
use tutti_universal_sysex::device_control::global_parameter_control::{
    self, Parameter, ParameterIdWidth, SlotPath, ValueWidth,
};
use tutti_universal_sysex::gm;
use tutti_universal_sysex::receiver as universal_receiver;
use tutti_universal_sysex::{Addressed, Recipient, Universal, universal};

use super::{Checkpoint, Config, OffTold, Receiver, Said, State, bank_msb, numbers, selected};
use crate::channel::Role;
use crate::system_message::Status;
use crate::{INITIAL_VALUES, chorus, reverb, slot_path};

impl channel_voice::ChaseRecord for Checkpoint {
    fn channel_voice(&self) -> &channel_voice::Receiver<u8> {
        channel_voice::ChaseRecord::channel_voice(&self.universal)
    }

    fn set_group(&mut self, group: Group) {
        channel_voice::ChaseRecord::set_group(&mut self.universal, group);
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

    fn record_put_backs(&mut self, put_backs: PutBacks) {
        channel_voice::ChaseRecord::record_put_backs(&mut self.universal, put_backs);
    }

    // What a drum channel ignores is not sent to it, and neither is a Program Change whose bank
    // would change a channel's role back.
    fn skips(&self, channel: MidiChannel, message: &ChannelVoice, protocol: Protocol) -> bool {
        // A Rhythm Channel of Level 1 or Lite takes no Program Change.
        let ignored_program = matches!(*message, ChannelVoice::ProgramChange { .. }
            if self.state.is_level_1(&self.config)
                && self.state.role(channel) == Role::Rhythm);
        let against_role = matches!(*message, ChannelVoice::ProgramChange { bank: Some(bank), .. }
            if self.state.in_general_midi(&self.config)
                && !self.state.is_level_1(&self.config)
                && self.config.switchable_channels().contains(channel)
                && Role::from_bank_msb(bank.msb)
                    .is_some_and(|role| role != self.state.role(channel)));
        against_role
            || ignored_program
            || self.state.ignores(&self.config, channel, message)
            || channel_voice::ChaseRecord::skips(&self.universal, channel, message, protocol)
    }
}

impl universal_receiver::ChaseRecord for Checkpoint {
    fn universal_receiver(&self) -> &universal_receiver::Receiver<u8> {
        universal_receiver::ChaseRecord::universal_receiver(&self.universal)
    }

    fn record_sent_universal(&mut self, sent: &Addressed) {
        Checkpoint::record_sent_universal(self, sent);
    }
}

/// A record of what a target was sent that keeps General MIDI 2's part of it, for
/// [`Receiver::chase_paced`]: [`Checkpoint`] is one, and a layer over this receiver keeps one
/// in its own.
///
/// A channel it [skips](channel_voice::ChaseRecord::skips_channel) is written nothing that
/// goes to that channel alone as a channel message.
///
/// What it records goes by its [`record_sent`](channel_voice::ChaseRecord::record_sent) and
/// [`record_sent_universal`](universal_receiver::ChaseRecord::record_sent_universal).
pub trait ChaseRecord: universal_receiver::ChaseRecord {
    /// Returns what the target has of General MIDI 2.
    fn general_midi(&self) -> &Checkpoint;

    /// Whether the target of an exclusively General MIDI record has to go back to the start
    /// before it is where a source that was told no System On is: it was told a System On, or
    /// a System Off that it may have taken, and has not been returned since.
    fn return_due(&self) -> bool {
        let record = self.general_midi();
        record.state.status != Status::Initialized || record.off_told != OffTold::No
    }

    /// Makes the record that of a fresh target, in place, once a walk has returned the target
    /// to the start: [`Checkpoint::reset`].
    fn start_anew(&mut self);

    /// Takes that the System Off just recorded was the walk's own.
    fn walk_sent_off(&mut self);

    /// Ends a walk that brought the target to its source. A System Off the walk itself sent has
    /// its values after it, so the target has to be returned to the start for none of it. One
    /// that was passed on to the target between two calls of the walk stays.
    fn end_walk(&mut self);
}

impl ChaseRecord for Checkpoint {
    fn general_midi(&self) -> &Checkpoint {
        self
    }

    fn walk_sent_off(&mut self) {
        self.off_told = OffTold::ByWalk;
    }

    fn end_walk(&mut self) {
        if self.off_told == OffTold::ByWalk {
            self.off_told = OffTold::No;
        }
    }

    fn start_anew(&mut self) {
        // What the target has had stays had.
        let had = *channel_voice::ChaseRecord::channel_voice(self).put_backs();
        self.reset();
        channel_voice::ChaseRecord::record_put_backs(self, had);
    }
}

/// The stages of the walk, in the order they are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Stage {
    /// A GM System message resets the device, so it comes first.
    System,
    /// What put values back since the target last had it.
    PutBacks,
    /// A role before the programs and key values the universal walk writes.
    Roles,
    /// The universal receiver's walk.
    Universal,
    /// The role of a channel that was a Melody Channel for the walk, so it took what a drum
    /// channel ignores. The walk then goes on, for the key values the change of role took.
    Drums,
    Effects,
    /// Equal temperament, which a System message leaves and a stored program ends.
    Tempering,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[expect(
    clippy::large_enum_variant,
    reason = "the message is inline: a cursor allocates nothing"
)]
pub(crate) enum Sending {
    /// A Universal message and the index of its next packet.
    Universal { message: Addressed, index: u8 },
    Voice {
        channel: MidiChannel,
        voice: ChannelVoice,
        part: u8,
    },
    /// The two halves of the MIDI 1.0 Registered Parameter Number that selects nothing, which
    /// MIDI 2.0 has no message for.
    #[cfg(feature = "mpe")]
    Deselect { channel: MidiChannel, part: u8 },
}

impl Sending {
    pub(crate) fn universal(message: Universal) -> Self {
        let message = Addressed {
            device_id: Recipient::AllCall,
            message,
        };
        Self::Universal { message, index: 0 }
    }

    fn system(mode: gm::Mode) -> Self {
        let mode = universal::NonRealTime::GeneralMidi(mode);
        Self::universal(Universal::NonRealTime(mode))
    }

    pub(crate) fn voice(channel: MidiChannel, voice: ChannelVoice) -> Self {
        Self::Voice {
            channel,
            voice,
            part: 0,
        }
    }

    /// The next packet, and whether it is the last.
    pub(crate) fn packet(self, protocol: Protocol, group: Group) -> Option<(Ump, bool)> {
        match self {
            Sending::Universal { message, index } => {
                let payload = message.payload();
                let payload = sysex7::Payload::from(payload.as_slice());
                let mut packets = sysex7::Packets::from_payload(group, payload);
                let count = packets.len();
                let index = usize::from(index);
                Some((packets.nth(index)?, index + 1 == count))
            }
            Sending::Voice {
                channel,
                voice,
                part,
            } => {
                let address = Address { group, channel };
                let message = Message::Midi2ChannelVoice(address, voice);
                if protocol == Protocol::Midi2 {
                    return (part == 0).then(|| (message.into(), true));
                }
                let mut packets = message.to_midi1_soundfont(Translation::Default).ok()?;
                let count = packets.len();
                let part = usize::from(part);
                Some((packets.nth(part)?.into(), part + 1 == count))
            }
            #[cfg(feature = "mpe")]
            Sending::Deselect { channel, part } => {
                if protocol == Protocol::Midi2 {
                    return None;
                }
                let halves = [ControllerNumber::RPN_MSB, ControllerNumber::RPN_LSB];
                let message = midi1_voice::Message::ControlChange {
                    controller: *halves.get(usize::from(part))?,
                    value: const { U7::new(127).unwrap() },
                };
                let address = Address { group, channel };
                let packet = Message::Midi1ChannelVoice(address, message).into();
                Some((packet, usize::from(part) + 1 == halves.len()))
            }
        }
    }
}

/// Where a [paced chase](Receiver::chase_paced) is. It is the caller's, and a new one starts a
/// new walk.
///
/// # Examples
///
/// See the example on [`Receiver::chase_paced`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ChaseCursor {
    stage: Stage,
    place: u8,
    protocol: Protocol,
    group: Option<Group>,
    universal: universal_receiver::ChaseCursor,
    /// The message under way, the one field a layer around this walk writes.
    pub(crate) sending: Option<Sending>,
    /// What the record holds once the message out is all of it.
    pub(crate) mark: Option<(PutBack, u32)>,
    /// Whether a System message was written again, for equal temperament.
    again: bool,
    /// Whether the universal walk was gone through again, at the end.
    rewalked: bool,
    /// Whether that walk has the tuning programs no channel selects.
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
            stage: Stage::System,
            place: 0,
            protocol,
            group: None,
            universal: universal_receiver::ChaseCursor::new(protocol).without_unselected_tuning(),
            sending: None,
            mark: None,
            again: false,
            rewalked: false,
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
    /// use tutti_general_midi::receiver::ChaseCursor;
    /// use tutti_ump::Group;
    ///
    /// let cursor = ChaseCursor::default();
    /// assert_ne!(cursor.with_group(Group::MAX), cursor);
    /// ```
    #[must_use]
    pub const fn with_group(mut self, group: Group) -> Self {
        self.group = Some(group);
        self.universal = self.universal.with_group(group);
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
    /// use tutti_general_midi::receiver::ChaseCursor;
    ///
    /// let cursor = ChaseCursor::default();
    /// assert_ne!(cursor.without_unselected_tuning(), cursor);
    /// ```
    #[must_use]
    pub const fn without_unselected_tuning(mut self) -> Self {
        self.unselected = false;
        self
    }

    fn go(&mut self, stage: Stage) {
        self.stage = stage;
        self.place = 0;
    }
}

impl Default for ChaseCursor {
    /// A MIDI 2.0 walk at its start.
    fn default() -> Self {
        Self::new(Protocol::Midi2)
    }
}

/// Writes the next packet of the message of this walk's own that `cursor` is part way through,
/// if it has one, and has the record read it.
pub(crate) fn write_packet<R: ChaseRecord>(
    group: Group,
    record: &mut R,
    cursor: &mut ChaseCursor,
    emit: &mut dyn FnMut(Ump) -> ControlFlow<()>,
) -> ControlFlow<()> {
    let Some(sending) = cursor.sending else {
        return ControlFlow::Continue(());
    };
    let Some((packet, last)) = sending.packet(cursor.protocol, group) else {
        cursor.sending = None;
        return ControlFlow::Continue(());
    };
    // What a walk sends is counted by its mark, once all of it is out. The record would
    // count it as it reads it, and a MIDI 1.0 message once for each packet that ends one.
    let had = *channel_voice::ChaseRecord::channel_voice(record).put_backs();
    cursor.sending = keep_sent(record, sending, packet, last);
    channel_voice::ChaseRecord::record_put_backs(record, had);
    if cursor.sending.is_none()
        && let Some((kind, count)) = cursor.mark.take()
    {
        take_put_back(record, kind, count);
    }
    emit(packet)
}

/// Has `record` hold `count` of `kind`.
pub(crate) fn take_put_back<R: ChaseRecord>(record: &mut R, kind: PutBack, count: u32) {
    let mut had = *channel_voice::ChaseRecord::channel_voice(record).put_backs();
    had.set_count(kind, count);
    channel_voice::ChaseRecord::record_put_backs(record, had);
}

/// Has the record read `packet`, and the whole message with its last. Returns what is left
/// to write of it.
fn keep_sent<R: ChaseRecord>(
    record: &mut R,
    sending: Sending,
    packet: Ump,
    last: bool,
) -> Option<Sending> {
    match sending {
        Sending::Universal { message, index } => {
            if last {
                let off_before = record.general_midi().off_told != OffTold::No;
                record.record_sent_universal(&message);
                if !off_before && record.general_midi().off_told != OffTold::No {
                    record.walk_sent_off();
                }
            }
            (!last).then_some(Sending::Universal {
                message,
                index: index.saturating_add(1),
            })
        }
        Sending::Voice {
            channel,
            voice,
            part,
        } => {
            // The record of a MIDI 1.0 target reads each packet as the target does.
            if let Ok(Message::Midi1ChannelVoice(_, sent)) = packet.decode()
                && let Some(read) = record.translate(channel, sent)
            {
                record.record_sent(channel, read);
            }
            if last {
                record.record_sent(channel, voice);
            }
            (!last).then_some(Sending::Voice {
                channel,
                voice,
                part: part.saturating_add(1),
            })
        }
        #[cfg(feature = "mpe")]
        Sending::Deselect { channel, part } => {
            if let Ok(Message::Midi1ChannelVoice(_, sent)) = packet.decode()
                && let Some(read) = record.translate(channel, sent)
            {
                record.record_sent(channel, read);
            }
            (!last).then_some(Sending::Deselect {
                channel,
                part: part.saturating_add(1),
            })
        }
    }
}

/// A Global Parameter Control of one-byte parameters and values, if there are any.
fn effects<const N: usize>(
    slot_path: SlotPath,
    parameters: [Option<(u32, U7)>; N],
) -> Option<Universal> {
    const ONE_BYTE: (ParameterIdWidth, ValueWidth) = (
        ParameterIdWidth::new(1).unwrap(),
        ValueWidth::new(1).unwrap(),
    );
    let mut message = None;
    for (id, value) in parameters.into_iter().flatten() {
        let so_far = message.unwrap_or_else(|| {
            global_parameter_control::Message::new(slot_path, ONE_BYTE.0, ONE_BYTE.1)
        });
        let parameter = U28::new(id).map(|id| Parameter {
            id,
            value: U28::masked(value.get().into()),
        });
        // Every id and value fits one byte, and five fit a message.
        let longer = parameter.map(|parameter| so_far.with_parameter(parameter));
        message = Some(match longer {
            Some(Ok(longer)) => longer,
            _ => so_far,
        });
    }
    let message = device_control::Message::GlobalParameterControl(message?);
    let message = universal::RealTime::DeviceControl(message);
    Some(Universal::RealTime(message))
}

/// What gives a target with `has` the reverb `wants`. A type returns the other parameters to
/// that type's own.
fn reverb_message(
    wants: reverb::Parameters,
    has: reverb::Parameters,
    untold: Said,
) -> Option<Universal> {
    let new_type = wants.reverb_type != has.reverb_type || untold.reverb_type;
    let from = if new_type {
        reverb::Parameters::new(wants.reverb_type)
    } else {
        has
    };
    let parameters = [
        new_type.then_some((reverb::TYPE, wants.reverb_type.number())),
        (wants.time != from.time || !new_type && untold.reverb_time)
            .then_some((reverb::TIME, wants.time)),
    ];
    effects(slot_path::reverb(), parameters)
}

/// What gives a target with `has` the chorus `wants`, as [`reverb_message`] does.
fn chorus_message(
    wants: chorus::Parameters,
    has: chorus::Parameters,
    untold: Said,
) -> Option<Universal> {
    let new_type = wants.chorus_type != has.chorus_type || untold.chorus_type;
    let from = if new_type {
        chorus::Parameters::new(wants.chorus_type)
    } else {
        has
    };
    let differs = |parameter, wants: U7, has, untold| {
        (wants != has || !new_type && untold).then_some((parameter, wants))
    };
    let parameters = [
        new_type.then_some((chorus::TYPE, wants.chorus_type.number())),
        differs(
            chorus::MOD_RATE,
            wants.mod_rate,
            from.mod_rate,
            untold.mod_rate,
        ),
        differs(
            chorus::MOD_DEPTH,
            wants.mod_depth,
            from.mod_depth,
            untold.mod_depth,
        ),
        differs(
            chorus::FEEDBACK,
            wants.feedback,
            from.feedback,
            untold.feedback,
        ),
        differs(
            chorus::SEND_TO_REVERB,
            wants.send_to_reverb,
            from.send_to_reverb,
            untold.send_to_reverb,
        ),
    ];
    effects(slot_path::chorus(), parameters)
}

impl Config {
    /// Returns the most packets [`Receiver::chase`] writes for a receiver built with this.
    #[must_use]
    pub const fn chase_messages(&self) -> usize {
        // A return to the start and a walk, where an exclusively General MIDI target may have
        // taken a System Off.
        2 * self.walk_messages()
    }

    /// The most packets of one walk.
    pub(crate) const fn walk_messages(&self) -> usize {
        let universal = self
            .universal_config(INITIAL_VALUES, false)
            .chase_messages();
        // A System message, a Program Change of three packets for each role, the effects and a
        // selection of four for each channel, all of it twice where equal temperament takes a
        // second System message. A channel that becomes a drum channel after the universal walk
        // takes another Program Change, and the walk then runs on for its keys.
        2 * (2 * universal + 1 + 6 * super::CHANNELS + 7 + 4 * super::CHANNELS)
    }
}

/// What a chase writes of General MIDI's own.
struct Kept {
    status: Status,
    reverb: reverb::Parameters,
    chorus: chorus::Parameters,
    said: Said,
}

impl Said {
    /// What was said here and never to the target of `record`, where that may stand anywhere.
    fn untold<R: ChaseRecord>(self, record: &R) -> Said {
        let universal = universal_receiver::ChaseRecord::universal_receiver(record);
        if !universal.channel_voice_receiver().has_unknown_start() {
            return Said::default();
        }
        // Every field is named, so that a new one does not compile until it is placed here.
        let Said {
            reverb_type,
            reverb_time,
            chorus_type,
            mod_rate,
            mod_depth,
            feedback,
            send_to_reverb,
        } = record.general_midi().state.said;
        Said {
            reverb_type: self.reverb_type && !reverb_type,
            reverb_time: self.reverb_time && !reverb_time,
            chorus_type: self.chorus_type && !chorus_type,
            mod_rate: self.mod_rate && !mod_rate,
            mod_depth: self.mod_depth && !mod_depth,
            feedback: self.feedback && !feedback,
            send_to_reverb: self.send_to_reverb && !send_to_reverb,
        }
    }
}

impl<Id: Copy + Eq + core::hash::Hash> Receiver<Id> {
    /// Writes the messages that bring a fresh receiver with the same configuration to where this
    /// one is: [`chase_paced`](Self::chase_paced) against [`Checkpoint::new`], all at once, on
    /// MIDI 2.0.
    ///
    /// Feed the new receiver every packet in order: a channel message through
    /// [`receive`](Self::receive), a system packet through a
    /// [`universal::Reader`] to
    /// [`receive_universal`](Self::receive_universal). It makes that record, so it allocates: it
    /// is for the control side. There are at most [`Config::chase_messages`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice};
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(16).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// let mut source = Receiver::<u32>::new(Group::MIN, config);
    /// source.receive(MidiChannel::MIN, ChannelVoice::PitchBend(BendValue::MAX), 1, |_| None);
    /// let mut packets = 0;
    /// source.chase(|_| packets += 1);
    /// assert_eq!(packets, 1);
    /// ```
    pub fn chase(&self, emit: impl FnMut(Ump)) {
        let mut record = Checkpoint::new(self.config);
        self.write_all(&mut record, false, emit);
    }

    /// Writes the messages that bring this receiver back to the start of its configuration:
    /// [`chase_to_start_paced`](Self::chase_to_start_paced) against its own
    /// [`checkpoint`](Self::checkpoint), all at once, on MIDI 2.0. It does not change this
    /// receiver.
    ///
    /// It makes that checkpoint, so it allocates: it is for the control side.
    pub fn chase_to_start(&self, emit: impl FnMut(Ump)) {
        let mut record = self.checkpoint();
        self.write_all(&mut record, true, emit);
    }

    fn write_all(&self, record: &mut Checkpoint, to_start: bool, mut emit: impl FnMut(Ump)) {
        let mut cursor = ChaseCursor::default();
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
    /// It is the universal receiver's walk
    /// ([`universal_receiver::Receiver::chase_paced`]), with what that one says, and around it
    /// General MIDI's own: first a GM System message and each channel's role, then after it the
    /// reverb, the chorus and the equal temperament a System message leaves. Before you drop a
    /// cursor, [finish its message](Self::finish_message).
    ///
    /// Where this receiver is exclusively General MIDI and was told no System On, and the target
    /// was told one, the walk writes System Off, returns the target to the start and only then
    /// brings it here: a target that takes the Off and one that ignores it end alike.
    ///
    /// General MIDI gives an instrument 100 ms after a System On before it need take the next
    /// message (General MIDI 1; General MIDI 2 section 4.9.1). The walk does not wait. To pace
    /// it, stop after the System On with [`Break`](core::ops::ControlFlow::Break), and go on
    /// with the same record and cursor once that time has passed.
    ///
    /// # Errors
    ///
    /// [`CapacityMismatch`](universal_receiver::CapacityMismatch) if `record` has other room than
    /// this receiver. Nothing is written.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{BendValue, ChannelVoice};
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// use core::ops::ControlFlow;
    /// use tutti_general_midi::receiver::{ChaseCursor, Checkpoint};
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
    pub fn chase_paced<R: ChaseRecord>(
        &self,
        record: &mut R,
        cursor: &mut ChaseCursor,
        mut emit: impl FnMut(Ump) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>, universal_receiver::CapacityMismatch> {
        self.pace(record, cursor, false, &mut emit)
    }

    /// Writes what put values back since the record of the target last took it, of the kinds
    /// that came before `before`: the GM or System message, and those of the
    /// [universal receiver](universal_receiver::Receiver::chase_put_backs_paced), in the order
    /// they came. [`chase_paced`](Self::chase_paced) writes them ahead of the values. A layer
    /// above with kinds of its own calls it ahead of each of them.
    ///
    /// A System Reset is never written: it is for a person to send (MIDI 1.0 p. 33), so the
    /// message that returns the device to the same place goes for it. A GM System message
    /// silences all that sounds, and an instrument may take 100 ms to carry out a System On.
    ///
    /// # Errors
    ///
    /// Returns [`CapacityMismatch`](universal_receiver::CapacityMismatch) where
    /// [`chase_paced`](Self::chase_paced) does.
    ///
    /// # Examples
    ///
    /// ```
    /// use core::ops::ControlFlow;
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{ChaseCursor, Checkpoint, Config, Receiver};
    /// # use tutti_ump::Group;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::{Addressed, Recipient, Universal, gm, universal};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(16).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// let mut source = Receiver::<u32>::new(Group::MIN, config);
    /// let on = universal::NonRealTime::GeneralMidi(gm::Mode::SystemOn);
    /// source.receive_universal(Addressed {
    ///     device_id: Recipient::AllCall,
    ///     message: Universal::NonRealTime(on),
    /// });
    /// let mut told = Checkpoint::for_unknown_instrument(config);
    /// let mut packets = 0;
    /// let mut cursor = ChaseCursor::default();
    /// let flow = source.chase_put_backs_paced(&mut told, u32::MAX, &mut cursor, |_| {
    ///     packets += 1;
    ///     ControlFlow::Continue(())
    /// })?;
    /// assert_eq!((flow, packets), (ControlFlow::Continue(()), 1));
    /// # Ok::<(), tutti_universal_sysex::receiver::CapacityMismatch>(())
    /// ```
    pub fn chase_put_backs_paced<R: ChaseRecord>(
        &self,
        record: &mut R,
        before: u32,
        cursor: &mut ChaseCursor,
        mut emit: impl FnMut(Ump) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>, universal_receiver::CapacityMismatch> {
        self.universal.check_record(record)?;
        let group = cursor
            .group
            .unwrap_or_else(|| self.universal.channel_voice_receiver().group());
        channel_voice::ChaseRecord::set_group(record, group);
        let ours = self.universal.channel_voice_receiver().put_backs();
        loop {
            if cursor.sending.is_some() {
                // A message of the walk is the walk's to finish.
                if cursor.mark.is_none() {
                    return Ok(ControlFlow::Continue(()));
                }
                if write_packet(group, record, cursor, &mut emit).is_break() {
                    return Ok(ControlFlow::Break(()));
                }
                continue;
            }
            let channels = universal_receiver::ChaseRecord::universal_receiver(record)
                .channel_voice_receiver();
            let own = if channels.has_unknown_start() {
                let is_mine = |kind| kind == PutBack::System;
                ours.next_due(channels.put_backs(), before, is_mine)
            } else {
                None
            };
            let bound = own.map_or(before, |(_, last)| last);
            let inner = &mut cursor.universal;
            let flow = self
                .universal
                .chase_put_backs_paced(record, bound, inner, &mut emit)?;
            if flow.is_break() {
                return Ok(flow);
            }
            let Some((kind, _)) = own else {
                return Ok(ControlFlow::Continue(()));
            };
            let count = ours.count(kind);
            let message = self
                .state
                .status
                .message()
                .or(self.config.system_reset())
                .or(self
                    .config
                    .modes
                    .general_midi()
                    .map(|_| gm::Mode::SystemOff));
            match message {
                Some(mode) => {
                    cursor.mark = Some((kind, count));
                    cursor.sending = Some(Sending::system(mode));
                }
                // A device without General MIDI is told none.
                None => take_put_back(record, kind, count),
            }
        }
    }

    /// Writes the rest of the message `cursor` is part way through, and nothing more: see
    /// [`universal_receiver::Receiver::finish_message`].
    ///
    /// Call it before you drop a cursor, whose walk you will not finish.
    ///
    /// # Errors
    ///
    /// [`CapacityMismatch`](universal_receiver::CapacityMismatch) if `record` has other room than
    /// this receiver. Nothing is written.
    pub fn finish_message<R: ChaseRecord>(
        &self,
        record: &mut R,
        cursor: &mut ChaseCursor,
        mut emit: impl FnMut(Ump) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>, universal_receiver::CapacityMismatch> {
        self.universal.check_record(record)?;
        let group = cursor
            .group
            .unwrap_or_else(|| self.universal.channel_voice_receiver().group());
        channel_voice::ChaseRecord::set_group(record, group);
        while cursor.sending.is_some() {
            if write_packet(group, record, cursor, &mut emit).is_break() {
                return Ok(ControlFlow::Break(()));
            }
        }
        // The universal walk keeps its own.
        self.universal
            .finish_message(record, &mut cursor.universal, emit)
    }

    /// Writes what brings a target, from what it was told as `record` has it, back to the start
    /// of this receiver's configuration. It is paced as [`chase_paced`](Self::chase_paced) is.
    ///
    /// # Errors
    ///
    /// [`CapacityMismatch`](universal_receiver::CapacityMismatch) if `record` has other room than
    /// this receiver. Nothing is written.
    pub fn chase_to_start_paced<R: ChaseRecord>(
        &self,
        record: &mut R,
        cursor: &mut ChaseCursor,
        mut emit: impl FnMut(Ump) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>, universal_receiver::CapacityMismatch> {
        self.pace(record, cursor, true, &mut emit)
    }

    /// Lifts each pedal and switch the target of `record` has down
    /// ([`universal_receiver::Receiver::lift_switches`]).
    ///
    /// # Errors
    ///
    /// [`CapacityMismatch`](universal_receiver::CapacityMismatch) if `record` has other room than
    /// this receiver. Nothing is written.
    pub fn lift_switches<R: ChaseRecord>(
        &self,
        record: &mut R,
        cursor: &ChaseCursor,
        emit: impl FnMut(Ump) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>, universal_receiver::CapacityMismatch> {
        self.universal
            .lift_switches(record, &cursor.universal, emit)
    }

    /// Whether a walk to this receiver returns the target of `record` to the start first: an
    /// exclusively General MIDI device that was told no System On, and a target that was, or
    /// that may have taken a System Off. A System Off leaves such a target's values as they are
    /// or returns them, as it takes it; returned first, they are the start's either way.
    pub(crate) fn returns_first<R: ChaseRecord>(&self, record: &R) -> bool {
        self.config.modes.is_exclusive()
            && self.state.status == Status::Initialized
            && record.return_due()
    }

    /// The System message for a target whose status is not the one wanted: this receiver's, or
    /// on the way to the start a fresh one's.
    fn system_message<R: ChaseRecord>(&self, to_start: bool, record: &R) -> Option<Sending> {
        let wanted = if to_start {
            Status::Initialized
        } else {
            self.kept().status
        };
        if wanted == record.general_midi().state.status {
            return None;
        }
        wanted
            .message()
            .or(self
                .config
                .modes
                .general_midi()
                .map(|_| gm::Mode::SystemOff))
            .map(Sending::system)
    }

    fn kept(&self) -> Kept {
        // Every field is named, so that one a chase is to write does not compile until it is
        // read here, or said here to be none of a chase's.
        let Self {
            config: _,
            // Chased by its own walk.
            universal: _,
            state,
            // Sounding notes and what was reported.
            grouped: _,
            out: _,
            given: _,
            changes: _,
            all_changed: _,
            refused_events: _,
        } = self;
        let State {
            status,
            // Each channel's role, which the Roles and Drums stages bring.
            rhythm: _,
            reverb,
            chorus,
            said,
        } = *state;
        Kept {
            status,
            reverb,
            chorus,
            said,
        }
    }

    fn wanted_role(&self, channel: MidiChannel, to_start: bool) -> Role {
        if !to_start {
            return self.state.role(channel);
        }
        let start = self.config.mode_of(Status::Initialized);
        if start.rhythm_channels.contains(channel) {
            Role::Rhythm
        } else {
            Role::Melody
        }
    }

    /// Whether a drum channel would not take something the target has yet to get on `channel`.
    fn lacks_what_drums_drop<R: ChaseRecord>(
        &self,
        channel: MidiChannel,
        to_start: bool,
        record: &R,
    ) -> bool {
        let universal = universal_receiver::ChaseRecord::universal_receiver(record);
        let record = universal.channel_voice_receiver();
        let has = record.channel(channel);
        let start = self.config.mode_of(Status::Initialized);
        let source = self.universal.channel_voice_receiver();
        let (wants, mono) = if to_start {
            let mono = start.mono && !start.rhythm_channels.contains(channel);
            (&start.initial_values, mono)
        } else {
            let mono = source.channel_notes().is_mono(channel);
            (source.channel(channel), mono)
        };
        // Values, not what was told: a drum channel does nothing with a value it starts with.
        let differs = |number: u8| {
            let controller = ControllerNumber::new(number);
            controller.is_some_and(|of| wants.controller(of) != has.controller(of))
        };
        // A drum channel takes a switch turned off, and drops one turned on.
        let pressed = |number: u8| {
            let controller = ControllerNumber::new(number);
            differs(number) && controller.is_some_and(|of| wants.controller(of).to_u7().is_on())
        };
        mono != record.channel_notes().is_mono(channel)
            || pressed(68)
            || self.config.recommended_ignores()
                && ([64, 65, 66, 67].into_iter().any(pressed)
                    || [1, 33].into_iter().chain(71..=78).any(differs)
                    || wants.pressure() != has.pressure()
                    || wants.pitch_bend() != has.pitch_bend()
                    || wants.pitch_bend_sensitivity() != has.pitch_bend_sensitivity()
                    || wants.channel_tuning() != has.channel_tuning()
                    || wants.modulation_depth_range() != has.modulation_depth_range())
    }

    /// The Program Change that gives a channel of the target the role `role`, with the program
    /// the walk cannot bring it: the walk's own says nothing where it goes against the role.
    fn role_message<R: ChaseRecord>(
        &self,
        channel: MidiChannel,
        role: Role,
        to_start: bool,
        record: &R,
    ) -> Option<ChannelVoice> {
        let universal = universal_receiver::ChaseRecord::universal_receiver(record);
        let source = (!to_start).then_some(&self.universal);
        // A return to the start goes to what the target started with.
        let wanted = source.map_or_else(
            || {
                let start = universal.channel_voice_receiver().start(channel).program();
                numbers(start)
            },
            |source| selected(source, channel),
        );
        let against_role = source
            .and_then(|source| source.channel_voice_receiver().channel(channel).program())
            .and_then(|program| program.bank)
            .is_some_and(|bank| Role::from_bank_msb(bank.msb).is_some_and(|of| of != role));
        // In a mode of its own a bank gives no role and nothing is added.
        let program = against_role
            && record
                .general_midi()
                .state
                .in_general_midi(&record.general_midi().config)
            && selected(universal, channel) != wanted;
        let switched = self.config.switchable_channels().contains(channel)
            && record.general_midi().state.role(channel) != role;
        (switched || program).then(|| ChannelVoice::ProgramChange {
            program: wanted.0,
            bank: Some(Bank {
                msb: bank_msb(role),
                lsb: wanted.1,
            }),
        })
    }

    /// The Program Change to another Drum Set that returns a drum channel's keys to their
    /// presets (section 4.8), where the target has a value that no message takes back. The walk
    /// then writes the channel's own.
    fn presets_message<R: ChaseRecord>(
        &self,
        channel: MidiChannel,
        to_start: bool,
        record: &R,
    ) -> Option<ChannelVoice> {
        let universal = universal_receiver::ChaseRecord::universal_receiver(record);
        // Level 1 and Lite have one Drum Set, so no Program Change returns a key to its presets.
        let told_of = record.general_midi();
        if told_of.state.is_level_1(&told_of.config)
            || told_of.state.role(channel) != Role::Rhythm
            || !universal.has_key_values(channel)
        {
            return None;
        }
        let source = (!to_start).then_some(&self.universal);
        // Pan, Reverb and Chorus Send and the low parts have no value that says "as preset".
        let absolute = |number: u8| matches!(number, 10 | 91 | 93 | 0x21..=0x3F);
        let stays = (0..128).filter_map(NoteNumber::new).any(|key| {
            universal.key_values(channel, key).any(|has| {
                absolute(has.controller.get())
                    && source.is_none_or(|source| {
                        !source
                            .key_values(channel, key)
                            .any(|wants| wants.controller == has.controller)
                    })
            })
        });
        let has = selected(universal, channel).0;
        let other = if has.get() == 8 { 16 } else { 8 };
        stays.then(|| ChannelVoice::ProgramChange {
            program: U7::masked(other),
            bank: Some(Bank {
                msb: bank_msb(Role::Rhythm),
                lsb: U7::MIN,
            }),
        })
    }

    /// Whether program 0 of bank 0 is stored as something other than equal temperament.
    fn retunes(&self) -> bool {
        let store = self.universal.tuning();
        (0..128)
            .filter_map(NoteNumber::new)
            .any(|key| store.program_offset(U7::MIN, U7::MIN, key) != Semitones::new(0.0))
    }

    fn pace<R: ChaseRecord>(
        &self,
        record: &mut R,
        cursor: &mut ChaseCursor,
        to_start: bool,
        emit: &mut dyn FnMut(Ump) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>, universal_receiver::CapacityMismatch> {
        self.universal.check_record(record)?;
        let group = cursor
            .group
            .unwrap_or_else(|| self.universal.channel_voice_receiver().group());
        channel_voice::ChaseRecord::set_group(record, group);
        loop {
            if cursor.sending.is_some() {
                if write_packet(group, record, cursor, emit).is_break() {
                    return Ok(ControlFlow::Break(()));
                }
                continue;
            }
            // A return under way is a walk to the start.
            let (to_start, place) = (to_start || cursor.returning, cursor.place);
            let status = if to_start {
                Status::Initialized
            } else {
                self.state.status
            };
            match cursor.stage {
                Stage::System => {
                    // A System Off leaves an exclusively General MIDI target's values as they
                    // are, or returns them, as the target takes it: return them first, and
                    // they are the start's either way.
                    if !to_start && self.returns_first(record) {
                        cursor.returning = true;
                        continue;
                    }
                    cursor.go(Stage::PutBacks);
                }
                // Apart from the stage above: what is sent here can change its answer, which
                // was given once, before the walk.
                Stage::PutBacks => {
                    if !to_start
                        && self
                            .chase_put_backs_paced(record, u32::MAX, cursor, &mut *emit)?
                            .is_break()
                    {
                        return Ok(ControlFlow::Break(()));
                    }
                    cursor.go(Stage::Roles);
                    cursor.sending = self.system_message(to_start, record);
                }
                Stage::Roles => match MidiChannel::new(place) {
                    Some(channel) => {
                        cursor.place += 1;
                        if record.skips_channel(channel) {
                            continue;
                        }
                        let mut role = self.wanted_role(channel, to_start);
                        if role == Role::Rhythm
                            && self.config.switchable_channels().contains(channel)
                            && self.lacks_what_drums_drop(channel, to_start, record)
                        {
                            role = Role::Melody;
                        }
                        let message = self
                            .role_message(channel, role, to_start, record)
                            .or_else(|| self.presets_message(channel, to_start, record));
                        cursor.sending = message.map(|voice| Sending::voice(channel, voice));
                    }
                    None => cursor.go(Stage::Universal),
                },
                Stage::Universal => {
                    let universal = &mut cursor.universal;
                    let flow = if to_start {
                        self.universal
                            .chase_to_start_paced(record, universal, &mut *emit)?
                    } else {
                        self.universal.chase_paced(record, universal, &mut *emit)?
                    };
                    if flow.is_break() {
                        return Ok(flow);
                    }
                    cursor.go(Stage::Drums);
                }
                Stage::Drums => match MidiChannel::new(place) {
                    Some(channel) => {
                        cursor.place += 1;
                        if record.skips_channel(channel) {
                            continue;
                        }
                        let role = self.wanted_role(channel, to_start);
                        let message = self.role_message(channel, role, to_start, record);
                        cursor.sending = message.map(|voice| Sending::voice(channel, voice));
                    }
                    None => cursor.go(Stage::Effects),
                },
                Stage::Effects => {
                    let kept = self.kept();
                    let (reverb, chorus) = if to_start {
                        Default::default()
                    } else {
                        (kept.reverb, kept.chorus)
                    };
                    let untold = if to_start {
                        Said::default()
                    } else {
                        kept.said.untold(record)
                    };
                    let message = match place {
                        0 => reverb_message(reverb, record.general_midi().state.reverb, untold),
                        1 => chorus_message(chorus, record.general_midi().state.chorus, untold),
                        _ => {
                            cursor.go(Stage::Tempering);
                            continue;
                        }
                    };
                    cursor.place += 1;
                    cursor.sending = message.map(Sending::universal);
                }
                Stage::Tempering => {
                    let equal = self.universal.equal_tempered();
                    let has = universal_receiver::ChaseRecord::universal_receiver(record)
                        .equal_tempered();
                    // The store is read only where the two differ, since that reads every key.
                    if to_start || equal == has || !self.retunes() {
                        cursor.go(Stage::End);
                        continue;
                    }
                    let lacks = MidiChannel::all()
                        .any(|channel| equal.contains(channel) && !has.contains(channel));
                    let reset = status.message().or(self.config.system_reset());
                    if let Some(mode) = reset.filter(|_| lacks && !cursor.again) {
                        // A System message gives it, and what the walk wrote before is written
                        // again.
                        cursor.again = true;
                        cursor.universal = universal_receiver::ChaseCursor::new(cursor.protocol)
                            .without_unselected_tuning()
                            .with_group(group);
                        cursor.go(Stage::Roles);
                        cursor.sending = Some(Sending::system(mode));
                        continue;
                    }
                    let Some(channel) = MidiChannel::new(place) else {
                        cursor.go(Stage::End);
                        continue;
                    };
                    cursor.place += 1;
                    if record.skips_channel(channel) {
                        continue;
                    }
                    let state = self.universal.channel_voice_receiver().channel(channel);
                    let selects_first =
                        state.tuning_program() == U7::MIN && state.tuning_bank() == U7::MIN;
                    if selects_first && !equal.contains(channel) && has.contains(channel) {
                        let select = ChannelVoice::RegisteredController {
                            controller: Rpn::TUNING_PROGRAM_SELECT,
                            value: ControlValue::MIN,
                        };
                        cursor.sending = Some(Sending::voice(channel, select));
                    }
                }
                // The walk again, whole: for the tuning programs no channel selects, which go
                // last, for the key values a change of role took and to close the parameter a
                // tuning selection left open. It writes only what still differs.
                Stage::End if !cursor.rewalked => {
                    cursor.rewalked = true;
                    let whole =
                        universal_receiver::ChaseCursor::new(cursor.protocol).with_group(group);
                    // A return leaves no program behind.
                    cursor.universal = if cursor.unselected || cursor.returning {
                        whole
                    } else {
                        whole.without_unselected_tuning()
                    };
                    cursor.go(Stage::Universal);
                }
                Stage::End => {
                    if to_start && record.return_due() {
                        record.start_anew();
                    }
                    if !cursor.returning {
                        if !to_start {
                            let mut had =
                                *channel_voice::ChaseRecord::channel_voice(record).put_backs();
                            had.set_counts(self.universal.channel_voice_receiver().put_backs());
                            channel_voice::ChaseRecord::record_put_backs(record, had);
                            record.end_walk();
                        }
                        return Ok(ControlFlow::Continue(()));
                    }
                    let unselected = cursor.unselected;
                    *cursor = ChaseCursor::new(cursor.protocol);
                    cursor.unselected = unselected;
                    // The record reads by the Group written on.
                    *cursor = cursor.with_group(group);
                }
            }
        }
    }
}
