//! What a stream passed on as it is has left sounding.

use alloc::vec::Vec;

use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::system::{self, RealTime};

use super::controls::{Controls, ControlsToRest};
use crate::{Address, Message, Ump};

/// One Note On that was sent and has had no Note Off.
#[derive(Clone, Copy, Debug)]
struct Sounding {
    address: Address,
    note: NoteNumber,
    off: Ump,
    /// Whether a message that ends the channel's notes came after it.
    silenced: bool,
    /// Whether the output refused its Note Off.
    off_refused: bool,
    /// Whether the output refused a message that would have ended it with the others, and none
    /// has gone out since.
    end_refused: bool,
}

/// Remembers which notes sound after a stream of packets passed on as it is, so that they can
/// be ended when the output goes away, or the part that sends to it does.
///
/// Unlike a [`Sender`](super::Sender) it changes nothing: [`send`](Self::send) offers each
/// packet as it is, a Note Off that matches no Note On too.
///
/// It keeps what the output takes. A Note On starts a note, and a Note Off ends the oldest note of
/// its number, Group and channel. A System Reset that the output takes ends every note of its
/// Group. After All Notes Off, All Sound Off or a mode message a note is still kept, since none of
/// them replaces its Note Off (MIDI 1.0 Detailed Specification, Channel Mode Messages); its place
/// goes to a new note when there is no other.
///
/// A [`release`](Self::release) is for a source that is gone, so it also lifts every pedal and
/// switch left down (CC 64 to 69). A [`Relay`](super::Relay), which speaks for a stream that goes
/// on, lifts only the three that may keep a note sounding.
///
/// A Reset All Controllers that the output takes is read as putting back what RP-015 names, the
/// pedals 64 to 67 among them. It names neither the Legato Footswitch (68) nor Hold 2 (69), so
/// the record keeps both down.
///
/// What the output refuses of a message that would have ended a note or lifted a pedal is
/// [pending](Self::pending) until [`release_pending`](Self::release_pending) or
/// [`release`](Self::release) gets it out.
///
/// A Note On past the capacity is refused and not offered to the output, as nothing could end
/// it. It allocates when made and nowhere else.
///
/// # Examples
///
/// ```
/// use tutti_ump::midi1::{U7, channel_voice};
/// use tutti_ump::sender::Record;
/// use tutti_ump::{Message, Ump};
///
/// let note = channel_voice::NoteNumber::new(60).unwrap();
/// let on = channel_voice::Message::note_on(note, U7::MAX);
/// let mut record = Record::new(16);
/// assert!(record.send(Message::midi1(tutti_ump::midi1::MidiChannel::MIN, on).into(), |_| true));
/// let mut ends = Vec::new();
/// record.for_each_release(|packet: Ump| {
///     ends.push(packet.words()[0]);
///     true
/// });
/// assert_eq!(ends, [0x2080_3C40]);
/// ```
#[derive(Debug)]
pub struct Record {
    /// Oldest first. Never longer than `capacity`.
    notes: Vec<Sounding>,
    capacity: usize,
    controls: Controls,
}

impl Record {
    /// Returns a record of at most `capacity` notes sounding at once.
    ///
    /// # Examples
    ///
    /// See [`Record`](Record#examples).
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            notes: Vec::with_capacity(capacity),
            capacity,
            controls: Controls::new(),
        }
    }

    /// Returns the most notes it keeps.
    ///
    /// # Examples
    ///
    /// ```
    /// assert_eq!(tutti_ump::sender::Record::new(4).capacity(), 4);
    /// ```
    #[must_use]
    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    /// Returns how many Note Ons [`send`](Self::send) takes before it refuses one: the free
    /// places and those of the notes silenced by a message that ends a channel's notes, whose
    /// places go to new notes. Pedals take no place.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::control_change::ControllerNumber;
    /// use tutti_ump::midi1::{MidiChannel, U7, channel_voice};
    /// use tutti_ump::sender::Record;
    /// use tutti_ump::{Message, Ump};
    ///
    /// let note = channel_voice::NoteNumber::new(60).unwrap();
    /// let message = |voice| Ump::from(Message::midi1(MidiChannel::MIN, voice));
    /// let mut record = Record::new(4);
    /// assert!(record.send(message(channel_voice::Message::note_on(note, U7::MAX)), |_| true));
    /// assert_eq!(record.remaining_capacity(), 3);
    ///
    /// // All Notes Off (CC 123) keeps the note, and gives its place to a new one.
    /// let all_notes_off = ControllerNumber::new(123).unwrap();
    /// let off = channel_voice::Message::control_change(all_notes_off, U7::MIN);
    /// assert!(record.send(message(off), |_| true));
    /// assert_eq!(record.release_count(), 1);
    /// assert_eq!(record.remaining_capacity(), 4);
    /// ```
    #[must_use]
    pub fn remaining_capacity(&self) -> usize {
        let silenced = self.notes.iter().filter(|kept| kept.silenced).count();
        self.capacity - self.notes.len() + silenced
    }

    /// Returns the most messages [`for_each_release`](Self::for_each_release) gives.
    ///
    /// # Examples
    ///
    /// ```
    /// assert_eq!(tutti_ump::sender::Record::new(4).max_releases(), 4 + 6 * 256);
    /// ```
    #[must_use]
    pub const fn max_releases(&self) -> usize {
        self.capacity + Controls::max_releases(ControlsToRest::Switches)
    }

    /// Returns how many messages [`for_each_release`](Self::for_each_release) gives now: a Note Off
    /// for each note sounding and a lift for each pedal and switch left down (CC 64 to 69).
    ///
    /// After a [`release`](Self::release) that the output refused some of, those are still in
    /// the record, and are counted.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::{MidiChannel, U7, channel_voice};
    /// use tutti_ump::sender::Record;
    /// use tutti_ump::{Message, Ump};
    ///
    /// let note = channel_voice::NoteNumber::new(60).unwrap();
    /// let on = channel_voice::Message::note_on(note, U7::MAX);
    /// let mut record = Record::new(16);
    /// assert_eq!(record.release_count(), 0);
    /// assert!(record.send(Message::midi1(MidiChannel::MIN, on).into(), |_| true));
    /// assert_eq!(record.release_count(), 1);
    /// ```
    #[must_use]
    pub fn release_count(&self) -> usize {
        self.notes.len() + self.controls.lifts(ControlsToRest::Switches)
    }

    /// Returns how many messages of a release wait to be sent because the output refused them,
    /// or refused a message that would have ended the same: Note Offs, and pedals to lift.
    ///
    /// The messages that count are those that [can release](Message::can_release), so of the
    /// pedals the three that may keep a note sounding: the damper, the sostenuto and Hold 2. A
    /// refused lift of another switch leaves nothing pending. A refused
    /// [`release`](Self::release) does, for all six.
    ///
    /// A refused Note Off, All Notes Off, All Sound Off, mode message, System Reset, pedal
    /// lift or Reset All Controllers leaves what it would have ended pending. A refused Note
    /// On, clock or other message ends nothing and leaves nothing pending, and neither does
    /// one that would end what is not kept. [`release_pending`](Self::release_pending) offers
    /// what is pending, and [`release`](Self::release) offers it with all else that sounds.
    /// System Exclusive is not read, so a refused GM System message leaves nothing pending: the
    /// receiver and the record both keep every note.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::system::{Message as System, RealTime};
    /// use tutti_ump::midi1::{MidiChannel, U7, channel_voice};
    /// use tutti_ump::sender::Record;
    /// use tutti_ump::{Group, Message, Ump};
    ///
    /// let note = channel_voice::NoteNumber::new(60).unwrap();
    /// let on = channel_voice::Message::note_on(note, U7::MAX);
    /// let mut record = Record::new(16);
    /// assert!(record.send(Message::midi1(MidiChannel::MIN, on).into(), |_| true));
    ///
    /// let clock = Ump::from(Message::System(Group::MIN, System::RealTime(RealTime::TimingClock)));
    /// assert!(!record.send(clock, |_| false));
    /// assert_eq!(record.pending(), 0);
    ///
    /// let reset = Ump::from(Message::System(Group::MIN, System::RealTime(RealTime::Reset)));
    /// assert!(!record.send(reset, |_| false));
    /// assert_eq!(record.pending(), 1);
    /// record.release(|_| true);
    /// assert_eq!(record.pending(), 0);
    /// ```
    #[must_use]
    pub fn pending(&self) -> usize {
        let notes = self.notes.iter();
        notes
            .filter(|kept| kept.off_refused || kept.end_refused)
            .count()
            + self.controls.waits()
    }

    /// Offers `packet` to `emit`, which returns whether it took it, and keeps what it starts
    /// or ends. Returns `false` for a packet that did not go out.
    ///
    /// # Examples
    ///
    /// See [`Record`](Record#examples).
    #[must_use = "a packet that did not go out is lost"]
    pub fn send(&mut self, packet: Ump, emit: impl FnOnce(Ump) -> bool) -> bool {
        let Ok(message) = packet.decode() else {
            return emit(packet);
        };
        if let Some((address, note)) = message.ended_note() {
            let taken = emit(packet);
            let ends = |kept: &Sounding| kept.address == address && kept.note == note;
            if taken {
                if let Some(index) = self.notes.iter().position(ends) {
                    self.notes.remove(index);
                }
            } else if let Some(kept) = self
                .notes
                .iter_mut()
                .find(|kept| ends(kept) && !kept.off_refused)
            {
                kept.off_refused = true;
            }
            return taken;
        }
        if let Some((address, note)) = message.started_note() {
            let full = self.notes.len() >= self.capacity;
            let silenced = self.notes.iter().position(|kept| kept.silenced);
            if full && silenced.is_none() {
                return false;
            }
            let taken = emit(packet);
            if taken && let Some(off) = message.to_note_off() {
                if full && let Some(index) = silenced {
                    self.notes.remove(index);
                }
                self.notes.push(Sounding {
                    address,
                    note,
                    off: off.into(),
                    silenced: false,
                    off_refused: false,
                    end_refused: false,
                });
            }
            return taken;
        }
        let taken = emit(packet);
        if taken {
            self.controls.track(packet);
            self.track_message(message);
        } else if message.can_release() {
            self.track_refused(message);
        }
        taken
    }

    /// Ends every note sounding and lifts every pedal and switch left down (CC 64 to 69):
    /// offers `emit` what [`for_each_release`](Self::for_each_release) gives, forgets what it takes
    /// and keeps what it refuses for the next call, so [`release_count`](Self::release_count) is not
    /// 0 after a refusal.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::{MidiChannel, U7, channel_voice};
    /// use tutti_ump::sender::Record;
    /// use tutti_ump::{Message, Ump};
    ///
    /// let note = channel_voice::NoteNumber::new(60).unwrap();
    /// let on = channel_voice::Message::note_on(note, U7::MAX);
    /// let mut record = Record::new(16);
    /// assert!(record.send(Message::midi1(MidiChannel::MIN, on).into(), |_| true));
    /// record.release(|_| false);
    /// assert_eq!(record.release_count(), 1);
    /// record.release(|_| true);
    /// assert_eq!(record.release_count(), 0);
    /// ```
    ///
    /// The soft pedal keeps no note sounding, but nobody else will lift it:
    ///
    /// ```
    /// use tutti_ump::midi1::control_change::ControllerNumber;
    /// use tutti_ump::midi1::{MidiChannel, U7, channel_voice};
    /// use tutti_ump::sender::Record;
    /// use tutti_ump::{Message, Ump};
    ///
    /// let pedal = ControllerNumber::SOFT_PEDAL;
    /// let down = channel_voice::Message::control_change(pedal, U7::MAX);
    /// let mut record = Record::new(16);
    /// assert!(record.send(Message::midi1(MidiChannel::MIN, down).into(), |_| true));
    /// let mut sent = Vec::new();
    /// record.release(|end| {
    ///     sent.push(end.words()[0]);
    ///     true
    /// });
    /// assert_eq!(sent, [0x20B0_4300]);
    /// ```
    ///
    /// # An output that changed protocol
    ///
    /// Each end is in the protocol of the message that started what it ends. An output that
    /// now speaks the other protocol, such as a port that was opened again, takes it
    /// translated (M2-104 Appendix D.2 and D.3). Every message a record gives is one message
    /// in either protocol, so `emit` translates it where it stands, and a message already in
    /// the output's protocol stays as it is:
    ///
    /// ```
    /// use tutti_ump::midi1::{MidiChannel, U7, channel_voice};
    /// use tutti_ump::midi2::{ChannelVoice, Velocity};
    /// use tutti_ump::sender::Record;
    /// use tutti_ump::translation::Translation;
    /// use tutti_ump::{Message, Ump};
    ///
    /// let note = channel_voice::NoteNumber::new(60).unwrap();
    /// let mut ends = Vec::new();
    ///
    /// // Started in the MIDI 2.0 Protocol, ended on a MIDI 1.0 output.
    /// let mut record = Record::new(16);
    /// let on = ChannelVoice::note_on(note, Velocity::MAX);
    /// assert!(record.send(Message::midi2(MidiChannel::MIN, on).into(), |_| true));
    /// record.release(|end| {
    ///     let end = end.decode().ok().and_then(|m| m.to_midi1_messages(Translation::Default).ok()?.next()).map_or(end, Ump::from);
    ///     ends.push(end.words()[0]);
    ///     true
    /// });
    ///
    /// // Started in the MIDI 1.0 Protocol, ended on a MIDI 2.0 output.
    /// let on = channel_voice::Message::note_on(note, U7::MAX);
    /// assert!(record.send(Message::midi1(MidiChannel::MIN, on).into(), |_| true));
    /// record.release(|end| {
    ///     let end = end.decode().ok().and_then(|m| m.to_midi2().ok()).map_or(end, Ump::from);
    ///     ends.push(end.words()[0]);
    ///     true
    /// });
    ///
    /// assert_eq!(ends, [0x2080_3C40, 0x4080_3C00]);
    /// ```
    pub fn release(&mut self, mut emit: impl FnMut(Ump) -> bool) {
        self.notes.retain_mut(|sounding| {
            let taken = emit(sounding.off);
            sounding.off_refused |= !taken;
            !taken
        });
        self.controls
            .restore(|_| true, ControlsToRest::Switches, &mut emit);
    }

    /// Ends what is [pending](Self::pending) and nothing else: offers `emit` the Note Off of
    /// each note whose Note Off was refused, or a message that would have ended it, oldest
    /// first, then what lifts each pedal whose lift was. It forgets what `emit` takes and
    /// keeps what it refuses for the next call. Every other note and pedal sounds on.
    ///
    /// A Note Off names a note number, not one of the notes started on it (MIDI 1.0 Detailed
    /// Specification, Assignment of Note On/Off Commands). So where a key was struck again
    /// after its Note Off was refused, the record ends one note and keeps one, and the receiver
    /// chooses which of the two it ends.
    ///
    /// Call it before the next [`send`](Self::send), once the output has room. A Note Off that
    /// goes out takes the oldest note of its key off the record, so the end of a key struck
    /// again would count for the one that is pending, and the other note would sound on.
    ///
    /// For an output that changed protocol, translate as [`release`](Self::release) shows.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::{MidiChannel, U7, channel_voice};
    /// use tutti_ump::sender::Record;
    /// use tutti_ump::{Message, Ump};
    ///
    /// let on = |key| {
    ///     let note = channel_voice::NoteNumber::new(key).unwrap();
    ///     Ump::from(Message::midi1(MidiChannel::MIN, channel_voice::Message::note_on(note, U7::MAX)))
    /// };
    /// let off = |key| {
    ///     let note = channel_voice::NoteNumber::new(key).unwrap();
    ///     Ump::from(Message::midi1(MidiChannel::MIN, channel_voice::Message::note_off(note, U7::MIN)))
    /// };
    /// let mut record = Record::new(16);
    /// assert!(record.send(on(60), |_| true));
    /// assert!(record.send(on(64), |_| true));
    /// // The output refuses the end of one.
    /// assert!(!record.send(off(60), |_| false));
    ///
    /// let mut ends = Vec::new();
    /// record.release_pending(|end| {
    ///     ends.push(end.words()[0]);
    ///     true
    /// });
    /// assert_eq!(ends, [0x2080_3C40]);
    /// assert_eq!(record.pending(), 0);
    /// // The other note sounds on.
    /// assert_eq!(record.release_count(), 1);
    /// ```
    pub fn release_pending(&mut self, mut emit: impl FnMut(Ump) -> bool) {
        self.notes.retain_mut(|sounding| {
            if !sounding.off_refused && !sounding.end_refused {
                return true;
            }
            let taken = emit(sounding.off);
            sounding.off_refused |= !taken;
            !taken
        });
        self.controls.flush(&mut emit);
    }

    /// Gives `emit` what ends every note sounding, and changes nothing: a Note Off for each,
    /// in the protocol of its Note On, oldest first, then what lifts each pedal and switch left
    /// down (CC 64 to 69). What `emit` does not take is not sent again.
    ///
    /// # Examples
    ///
    /// See [`Record`](Record#examples).
    pub fn for_each_release(&self, mut emit: impl FnMut(Ump) -> bool) {
        for sounding in &self.notes {
            emit(sounding.off);
        }
        self.controls
            .for_each_lift(ControlsToRest::Switches, &mut emit);
    }

    /// What a message that names no note says of the notes sounding.
    fn track_message(&mut self, message: Message) {
        if let Message::System(group, system::Message::RealTime(RealTime::Reset)) = message {
            self.notes.retain(|kept| kept.address.group != group);
        } else if message.ends_notes()
            && let Message::Midi1ChannelVoice(address, _) | Message::Midi2ChannelVoice(address, _) =
                message
        {
            for kept in &mut self.notes {
                if kept.address == address {
                    kept.silenced = true;
                    kept.end_refused = false;
                }
            }
        }
    }

    /// What a message the output refused would have ended, and no earlier one has.
    fn track_refused(&mut self, message: Message) {
        self.controls.refused_lift(&message);
        let reset = match message {
            Message::System(group, system::Message::RealTime(RealTime::Reset)) => Some(group),
            _ => None,
        };
        let channel = match message {
            Message::Midi1ChannelVoice(address, _) | Message::Midi2ChannelVoice(address, _)
                if message.ends_notes() =>
            {
                Some(address)
            }
            _ => None,
        };
        for kept in &mut self.notes {
            let ended = reset == Some(kept.address.group) || channel == Some(kept.address);
            kept.end_refused |= ended && !kept.silenced;
        }
    }
}
