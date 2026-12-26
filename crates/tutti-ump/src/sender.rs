//! What was sent to an output, so that every note sent is ended and every control moved is
//! put back.
//!
//! A program that stops, changes its routing or passes notes on must not leave the instrument
//! at the other end sounding a note or holding a pedal down. Give [`Sender`] each message
//! instead of the output, and it keeps to MIDI 1.0's rules for a transmitter.
//!
//! # Examples
//!
//! A stop ends the note and lifts the pedal:
//!
//! ```
//! use tutti_ump::midi1::{MidiChannel, U7, channel_voice, control_change::ControllerNumber};
//! use tutti_ump::midi1::system::{Message as System, RealTime};
//! use tutti_ump::sender::Sender;
//! use tutti_ump::{Group, Message, Ump};
//!
//! let note = channel_voice::NoteNumber::new(60).unwrap();
//! let pedal = channel_voice::Message::control_change(
//!     ControllerNumber::DAMPER_PEDAL,
//!     U7::new(127).unwrap(),
//! );
//! let mut sender = Sender::new(16);
//! let mut wire = Vec::new();
//! for voice in [channel_voice::Message::note_on(note, U7::new(90).unwrap()), pedal] {
//!     let message = Message::midi1(MidiChannel::MIN, voice);
//!     sender.send(Ump::from(message), |ump| { wire.push(ump.words()[0]); true }).unwrap();
//! }
//! wire.clear();
//! let stop = Ump::from(Message::System(Group::MIN, System::RealTime(RealTime::Stop)));
//! sender.send(stop, |ump| { wire.push(ump.words()[0]); true }).unwrap();
//! // Stop, the Note Off, then the pedal up.
//! assert_eq!(wire, [0x10FC_0000, 0x2080_3C40, 0x20B0_4000]);
//! ```

use alloc::vec::Vec;

use tutti_midi1::channel_voice::{self, NoteNumber};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::system::{self, RealTime};

use crate::midi2::ChannelVoice;
use crate::{Address, Message, Ump};
use tutti_units::Losses;

mod controls;
mod counts;
mod record;

use controls::Moved;
pub use counts::Counts;
use counts::count;
pub use record::Record;

/// Where each channel and note goes, for a [`Sender`] that moves notes.
///
/// The sender asks when a note starts and keeps the answer, so a map that changes does not
/// move the end of a note that sounds. Every method has a default that changes nothing, so
/// `()` sends everything where it is.
///
/// # Examples
///
/// Everything an octave up:
///
/// ```
/// use tutti_ump::midi1::channel_voice::NoteNumber;
/// use tutti_ump::sender::NoteMap;
/// use tutti_ump::Address;
///
/// struct Octave;
///
/// impl NoteMap for Octave {
///     fn note(&self, _: Address, note: NoteNumber) -> Option<NoteNumber> {
///         NoteNumber::new(note.get() + 12)
///     }
/// }
/// ```
pub trait NoteMap {
    /// Returns where a channel message of `from` goes, or `None` to drop it.
    fn address(&self, from: Address) -> Option<Address> {
        Some(from)
    }

    /// Returns the key that `note` of `from` becomes, or `None` to drop the note and what is
    /// said about it.
    fn note(&self, from: Address, note: NoteNumber) -> Option<NoteNumber> {
        let _ = from;
        Some(note)
    }

    /// Returns `false` to drop a message. It is not asked about a Note Off, which follows its
    /// Note On.
    fn keeps(&self, message: &Message) -> bool {
        let _ = message;
        true
    }
}

impl NoteMap for () {}

/// A message was not sent as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum SendError {
    /// As many notes are on as the sender has room for. The Note On was not sent.
    #[error("the sender has no room for another note")]
    Full,
    /// A Note Off for a note that is not on. MIDI 1.0 asks for one Note Off for each Note On,
    /// so it was not sent.
    #[error("no note is on for this Note Off")]
    NoNote,
    /// The [`NoteMap`] gave the message nowhere to go.
    #[error("the note map drops this message")]
    Dropped,
    /// The output took no message. A refused Note Off is kept and sent again; anything else is
    /// lost.
    #[error("the output refused the message")]
    Refused,
}

/// A key on a channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Key {
    address: Address,
    note: NoteNumber,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// The note of the input is on.
    On,
    /// It ended, while another input note sounds the same output note.
    Waiting,
    /// The Note Off is to be sent.
    Due,
    /// It was refused once, and is to be sent again.
    Late,
}

#[derive(Clone, Copy, Debug)]
struct Sounding {
    key: Key,
    off: Ump,
}

/// One Note On of the input.
#[derive(Clone, Copy, Debug)]
struct Entry {
    from: Key,
    /// What was sent for it, or `None` for one dropped or refused, whose Note Off is too.
    sent: Option<Sounding>,
    state: State,
}

impl Entry {
    fn is_due(&self) -> bool {
        matches!(self.state, State::Due | State::Late)
    }

    fn sends(&self, key: Key) -> bool {
        self.sent.is_some_and(|sent| sent.key == key)
    }
}

/// Sends messages to an output and remembers what it must undo.
///
/// Every Note On sent gets one Note Off: when its key ends, when an All Notes Off, All Sound
/// Off or mode message reaches its channel, at a System Reset, or at
/// [`release`](Self::release). Where it sits says what else it does.
///
/// - [`new`](Self::new) is for the source of the messages, a sequencer or a keyboard. It ends
///   the notes before it sends the All Notes Off, ends them at a Stop, and puts the pedals,
///   wheel, pressure and the other controllers of Reset All Controllers back to rest at a
///   Stop and before a Reset All Controllers.
/// - [`relay`](Self::relay) is for a part between a source and an output, such as a
///   transposer. It adds only what its own notes need: it passes each message on and then
///   ends what the message ends, and leaves Stop and the controls to the source. When it goes
///   away it lifts the pedals that keep a note sounding.
///
/// It allocates when made and nowhere else.
///
/// # Examples
///
/// See the [module](self) docs.
#[derive(Clone, Debug)]
pub struct Sender {
    notes: Vec<Entry>,
    capacity: usize,
    moved: Moved,
    relay: bool,
    counts: Counts,
}

type Emit<'a> = dyn FnMut(Ump) -> bool + 'a;

impl Sender {
    /// Returns the sender of a source, with room for `capacity` notes.
    ///
    /// # Examples
    ///
    /// ```
    /// let sender = tutti_ump::sender::Sender::new(16);
    /// assert_eq!(sender.capacity(), 16);
    /// ```
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self::made(capacity, false)
    }

    /// Returns the sender of a part between a source and an output, with room for `capacity`
    /// notes. See [`Sender`] for what it leaves to the source.
    ///
    /// # Examples
    ///
    /// A Stop passes through and ends nothing:
    ///
    /// ```
    /// use tutti_ump::midi1::{U7, channel_voice, system};
    /// use tutti_ump::sender::Sender;
    /// use tutti_ump::{Group, Message, Ump};
    ///
    /// let note = channel_voice::NoteNumber::new(60).unwrap();
    /// let on = channel_voice::Message::note_on(note, U7::MAX);
    /// let stop = system::Message::RealTime(system::RealTime::Stop);
    /// let mut relay = Sender::relay(4);
    /// let mut sent = 0;
    /// let mut out = |_| {
    ///     sent += 1;
    ///     true
    /// };
    /// relay.send(Message::midi1(tutti_ump::midi1::MidiChannel::MIN, on).into(), &mut out).unwrap();
    /// relay.send(Message::System(Group::MIN, stop).into(), &mut out).unwrap();
    /// assert_eq!(sent, 2);
    /// ```
    #[must_use]
    pub fn relay(capacity: usize) -> Self {
        Self::made(capacity, true)
    }

    fn made(capacity: usize, relay: bool) -> Self {
        Self {
            notes: Vec::with_capacity(capacity),
            capacity,
            moved: Moved::new(),
            relay,
            counts: Counts::default(),
        }
    }

    /// Returns how many notes it keeps.
    ///
    /// # Examples
    ///
    /// ```
    /// assert_eq!(tutti_ump::sender::Sender::relay(8).capacity(), 8);
    /// ```
    #[must_use]
    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    /// Returns the most messages [`release`](Self::release) gives.
    ///
    /// # Examples
    ///
    /// ```
    /// // A relay lifts at most three pedals on each of 256 channels.
    /// assert_eq!(tutti_ump::sender::Sender::relay(4).max_releases(), 4 + 3 * 256);
    /// ```
    #[must_use]
    pub const fn max_releases(&self) -> usize {
        self.capacity + Moved::most(self.relay)
    }

    /// Returns how many Note Offs wait to be sent because the output refused them.
    ///
    /// # Examples
    ///
    /// See [`flush`](Self::flush).
    #[must_use]
    pub fn pending_offs(&self) -> usize {
        self.notes.iter().filter(|entry| entry.is_due()).count()
    }

    /// Returns what was refused, dropped or sent late so far.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::{MidiChannel, channel_voice::{Message as Voice, NoteNumber}};
    /// use tutti_ump::sender::Sender;
    /// use tutti_ump::{Message, Ump};
    ///
    /// let note = NoteNumber::new(60).unwrap();
    /// let off = Voice::note_off_without_velocity(note);
    /// let mut sender = Sender::new(4);
    /// let _ = sender.send(Ump::from(Message::midi1(MidiChannel::MIN, off)), |_| true);
    /// assert_eq!(sender.counts().unmatched_note_offs, 1);
    /// ```
    #[must_use]
    pub const fn counts(&self) -> Counts {
        self.counts
    }

    /// Sends `packet` to `emit`, which returns whether it took what it was given.
    ///
    /// What the message ends or moves is sent before or after it, as [`Sender`] says.
    ///
    /// # Errors
    ///
    /// Returns [`SendError`] if the message was not sent as given.
    ///
    /// # Examples
    ///
    /// A second Note Off for one Note On is refused:
    ///
    /// ```
    /// use tutti_ump::midi1::{MidiChannel, channel_voice::NoteNumber};
    /// use tutti_ump::midi2::Velocity;
    /// use tutti_ump::sender::{SendError, Sender};
    /// use tutti_ump::midi2::ChannelVoice;
    /// use tutti_ump::{Message, Ump};
    ///
    /// let note = NoteNumber::new(60).unwrap();
    /// let mut sender = Sender::new(4);
    /// let off = Ump::from(Message::midi2(MidiChannel::MIN, ChannelVoice::note_off(note, Velocity::MIN)));
    /// sender.send(Ump::from(Message::midi2(MidiChannel::MIN, ChannelVoice::note_on(note, Velocity::MAX))), |_| true).unwrap();
    /// assert_eq!(sender.send(off, |_| true), Ok(()));
    /// assert_eq!(sender.send(off, |_| true), Err(SendError::NoNote));
    /// ```
    pub fn send(
        &mut self,
        packet: Ump,
        mut emit: impl FnMut(Ump) -> bool,
    ) -> Result<(), SendError> {
        self.handle(packet, &(), true, &mut emit)
    }

    /// Sends `packet` to the channel and key `map` gives it.
    ///
    /// A note keeps the key it started on until it ends, and its per-note messages follow it.
    ///
    /// # Errors
    ///
    /// Returns [`SendError`] if the message was not sent as mapped.
    ///
    /// # Examples
    ///
    /// The Note Off goes where the Note On went, although the map has changed:
    ///
    /// ```
    /// use tutti_ump::midi1::{MidiChannel, channel_voice::NoteNumber};
    /// use tutti_ump::midi2::Velocity;
    /// use tutti_ump::sender::{NoteMap, Sender};
    /// use tutti_ump::midi2::ChannelVoice;
    /// use tutti_ump::{Address, Message, Ump};
    ///
    /// struct Shift(u8);
    ///
    /// impl NoteMap for Shift {
    ///     fn note(&self, _: Address, note: NoteNumber) -> Option<NoteNumber> {
    ///         NoteNumber::new(note.get() + self.0)
    ///     }
    /// }
    ///
    /// let note = NoteNumber::new(60).unwrap();
    /// let mut sender = Sender::new(4);
    /// let mut wire = Vec::new();
    /// let mut out = |ump: Ump| { wire.push(ump.words()[0]); true };
    /// let on = Ump::from(Message::midi2(MidiChannel::MIN, ChannelVoice::note_on(note, Velocity::MAX)));
    /// let off = Ump::from(Message::midi2(MidiChannel::MIN, ChannelVoice::note_off(note, Velocity::MIN)));
    /// sender.send_mapped(on, &Shift(12), &mut out).unwrap();
    /// sender.send_mapped(off, &Shift(0), &mut out).unwrap();
    /// assert_eq!(wire, [0x4090_4800, 0x4080_4800]);
    /// ```
    pub fn send_mapped<M: NoteMap + ?Sized>(
        &mut self,
        packet: Ump,
        map: &M,
        mut emit: impl FnMut(Ump) -> bool,
    ) -> Result<(), SendError> {
        self.handle(packet, map, true, &mut emit)
    }

    /// Ends and puts back what `packet` would, without sending `packet` itself.
    ///
    /// Use it when another part of the program sends the message, and this sender's notes must
    /// end with it: an All Notes Off, a Reset All Controllers or a Stop.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::{MidiChannel, U7, channel_voice, control_change::ControllerNumber};
    /// use tutti_ump::sender::Sender;
    /// use tutti_ump::{Message, Ump};
    ///
    /// let note = channel_voice::NoteNumber::new(60).unwrap();
    /// let on = channel_voice::Message::note_on(note, U7::MAX);
    /// let all_off = channel_voice::Message::control_change(ControllerNumber::ALL_NOTES_OFF, U7::MIN);
    /// let mut sender = Sender::new(4);
    /// sender.send(Message::midi1(MidiChannel::MIN, on).into(), |_| true).unwrap();
    /// let mut wire = Vec::new();
    /// sender.end_for(Message::midi1(MidiChannel::MIN, all_off).into(), |ump| {
    ///     wire.push(ump.words()[0]);
    ///     true
    /// });
    /// assert_eq!(wire, [0x2080_3C40]);
    /// ```
    pub fn end_for(&mut self, packet: Ump, mut emit: impl FnMut(Ump) -> bool) {
        // Nothing but its effects: a refused Note Off waits.
        let _ = self.handle(packet, &(), false, &mut emit);
    }

    /// Sends the Note Offs that wait.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::{MidiChannel, channel_voice::NoteNumber};
    /// use tutti_ump::midi2::Velocity;
    /// use tutti_ump::sender::Sender;
    /// use tutti_ump::midi2::ChannelVoice;
    /// use tutti_ump::{Message, Ump};
    ///
    /// let note = NoteNumber::new(60).unwrap();
    /// let mut sender = Sender::new(4);
    /// sender.send(Ump::from(Message::midi2(MidiChannel::MIN, ChannelVoice::note_on(note, Velocity::MAX))), |_| true).unwrap();
    /// // The output is full.
    /// let off = Ump::from(Message::midi2(MidiChannel::MIN, ChannelVoice::note_off(note, Velocity::MIN)));
    /// sender.send(off, |_| false).unwrap();
    /// assert_eq!(sender.pending_offs(), 1);
    /// sender.flush(|_| true);
    /// assert_eq!(sender.pending_offs(), 0);
    /// ```
    pub fn flush(&mut self, mut emit: impl FnMut(Ump) -> bool) {
        self.send_offs(&mut emit);
    }

    /// Ends every note, with its Note Off, and leaves every control where it is: before a
    /// bypass, say. A Note Off the output refuses is kept, as ever.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut sender = tutti_ump::sender::Sender::new(4);
    /// sender.end_notes(|_| unreachable!("no note is on"));
    /// ```
    pub fn end_notes(&mut self, mut emit: impl FnMut(Ump) -> bool) {
        self.end_where(|_| true, &mut emit);
    }

    /// Ends every note, then puts back the controls: all of them for a source, the pedals that
    /// keep a note sounding for a relay. Use it when the output is closed or the route to it
    /// changes. What it refuses is kept, for another call.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::{MidiChannel, channel_voice::NoteNumber};
    /// use tutti_ump::midi2::{ChannelVoice, Velocity};
    /// use tutti_ump::sender::Sender;
    /// use tutti_ump::{Message, Ump};
    ///
    /// let note = NoteNumber::new(60).unwrap();
    /// let on = ChannelVoice::note_on(note, Velocity::MAX);
    /// let mut sender = Sender::new(4);
    /// sender.send(Ump::from(Message::midi2(MidiChannel::MIN, on)), |_| true).unwrap();
    /// let mut sent = 0;
    /// sender.release(|_| {
    ///     sent += 1;
    ///     true
    /// });
    /// assert_eq!(sent, 1);
    /// ```
    pub fn release(&mut self, mut emit: impl FnMut(Ump) -> bool) {
        self.end_where(|_| true, &mut emit);
        self.moved.restore(|_| true, self.relay, &mut emit);
    }

    /// Gives `emit` what [`release`](Self::release) would send, and changes nothing: for a
    /// last call that cannot be refused and tried again.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut sent = 0;
    /// tutti_ump::sender::Sender::new(4).releases(|_| {
    ///     sent += 1;
    ///     true
    /// });
    /// assert_eq!(sent, 0);
    /// ```
    pub fn releases(&self, mut emit: impl FnMut(Ump) -> bool) {
        for sent in self.notes.iter().filter_map(|entry| entry.sent) {
            emit(sent.off);
        }
        self.moved.lifts(self.relay, &mut emit);
    }

    /// Reads a packet that went to the output without going through the sender, so that what
    /// it moved is put back with the rest.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::{U7, channel_voice, control_change::ControllerNumber};
    /// use tutti_ump::sender::Sender;
    /// use tutti_ump::{Message, Ump};
    ///
    /// let damper = channel_voice::Message::control_change(ControllerNumber::DAMPER_PEDAL, U7::MAX);
    /// let mut relay = Sender::relay(4);
    /// relay.passed(Message::midi1(tutti_ump::midi1::MidiChannel::MIN, damper).into());
    /// let mut lifts = 0;
    /// relay.releases(|_| {
    ///     lifts += 1;
    ///     true
    /// });
    /// assert_eq!(lifts, 1);
    /// ```
    pub fn passed(&mut self, packet: Ump) {
        self.moved.track(packet);
    }

    fn handle<M: NoteMap + ?Sized>(
        &mut self,
        packet: Ump,
        map: &M,
        forward: bool,
        emit: &mut Emit<'_>,
    ) -> Result<(), SendError> {
        self.send_offs(emit);
        let Ok(message) = packet.decode() else {
            return self.pass(packet, forward, emit);
        };
        let grouped = !matches!(message, Message::Utility(_) | Message::Stream(_));
        if grouped && message.ended_note().is_none() && !map.keeps(&message) {
            if let Some((address, note)) = message.started_note() {
                self.remember(Key { address, note }, None);
            }
            return Err(SendError::Dropped);
        }
        match message {
            Message::Midi1ChannelVoice(address, _) | Message::Midi2ChannelVoice(address, _) => {
                if let Some((_, note)) = message.started_note() {
                    let from = Key { address, note };
                    if !forward {
                        return Ok(());
                    }
                    return self.note_on(from, message, packet, map, emit);
                }
                if let Some((_, note)) = message.ended_note() {
                    let from = Key { address, note };
                    return self.note_off(from, message, packet, forward, emit);
                }
                self.channel_message(address, message, packet, map, forward, emit)
            }
            Message::System(group, system::Message::RealTime(RealTime::Stop)) if !self.relay => {
                let sent = self.pass(packet, forward, emit);
                self.end_where(|from| from.address.group == group, emit);
                self.moved.restore(|to| to.group == group, false, emit);
                sent
            }
            // The receiver ends its own notes; each Note On still gets its Note Off.
            Message::System(group, system::Message::RealTime(RealTime::Reset)) => {
                let sent = self.pass(packet, forward, emit);
                self.end_where(|from| from.address.group == group, emit);
                if sent.is_ok() {
                    self.moved.forget(group);
                }
                sent
            }
            _ => self.pass(packet, forward, emit),
        }
    }

    /// Sends a packet as it is, unless another path has.
    fn pass(&mut self, packet: Ump, forward: bool, emit: &mut Emit<'_>) -> Result<(), SendError> {
        if !forward {
            return Ok(());
        }
        if !emit(packet) {
            self.counts.refused_messages += Losses::refused(1);
            return Err(SendError::Refused);
        }
        self.moved.track(packet);
        Ok(())
    }

    fn note_on<M: NoteMap + ?Sized>(
        &mut self,
        from: Key,
        message: Message,
        packet: Ump,
        map: &M,
        emit: &mut Emit<'_>,
    ) -> Result<(), SendError> {
        if self.notes.len() >= self.capacity {
            self.counts.refused_notes += Losses::refused(1);
            return Err(SendError::Full);
        }
        let mapped = map
            .address(from.address)
            .zip(map.note(from.address, from.note))
            .and_then(|(address, note)| {
                let key = Key { address, note };
                Some((key, moved_to(message, packet, from, key)?))
            });
        let Some((key, on)) = mapped else {
            count(&mut self.counts.dropped_notes);
            self.remember(from, None);
            return Err(SendError::Dropped);
        };
        let off = Message::releasing(&message)
            .and_then(|off| off.retargeted(key.address, key.note))
            .map(Ump::from);
        let Some(off) = off else {
            count(&mut self.counts.dropped_notes);
            self.remember(from, None);
            return Err(SendError::Dropped);
        };
        // A Note Off the output refused for this key goes first.
        if self.notes.iter().any(|e| e.is_due() && e.sends(key)) || !emit(on) {
            self.counts.refused_notes += Losses::refused(1);
            self.remember(from, None);
            return Err(SendError::Refused);
        }
        if self.notes.iter().any(|e| e.sends(key)) {
            count(&mut self.counts.collisions);
        }
        self.remember(from, Some(Sounding { key, off }));
        Ok(())
    }

    fn remember(&mut self, from: Key, sent: Option<Sounding>) {
        if self.notes.len() < self.capacity {
            self.notes.push(Entry {
                from,
                sent,
                state: State::On,
            });
        }
    }

    fn note_off(
        &mut self,
        from: Key,
        message: Message,
        packet: Ump,
        forward: bool,
        emit: &mut Emit<'_>,
    ) -> Result<(), SendError> {
        let on = |e: &Entry| e.state == State::On && e.from == from;
        let Some(index) = self.notes.iter().position(on) else {
            count(&mut self.counts.unmatched_note_offs);
            return Err(SendError::NoNote);
        };
        let entry = &mut self.notes[index];
        match &mut entry.sent {
            None => {
                self.notes.remove(index);
            }
            Some(sent) => {
                // The Note Off given carries its own release velocity.
                if forward && let Some(off) = moved_to(message, packet, from, sent.key) {
                    sent.off = off;
                }
                entry.state = State::Waiting;
                self.due_unsounded();
            }
        }
        self.send_offs(emit);
        Ok(())
    }

    /// A channel message that starts and ends no note.
    fn channel_message<M: NoteMap + ?Sized>(
        &mut self,
        address: Address,
        message: Message,
        packet: Ump,
        map: &M,
        forward: bool,
        emit: &mut Emit<'_>,
    ) -> Result<(), SendError> {
        let glide = controller(&message) == Some(ControllerNumber::PORTAMENTO_CONTROL);
        if let Some(note) = message.named_note().filter(|_| !glide) {
            if !forward {
                return Ok(());
            }
            return self.per_note(Key { address, note }, message, packet, map, emit);
        }
        let to = map.address(address).ok_or(SendError::Dropped)?;
        let out = match message.named_note() {
            // The note a glide starts from is where that note was sent.
            Some(source) => {
                let from = Key {
                    address,
                    note: source,
                };
                let note = self
                    .latest(from)
                    .map(|key| key.note)
                    .or_else(|| map.note(address, source));
                note.and_then(|note| moved_to(message, packet, from, Key { address: to, note }))
            }
            None if to == address => Some(packet),
            None => message.retargeted(to, NoteNumber::MIN).map(Ump::from),
        };
        let Some(out) = out else {
            count(&mut self.counts.dropped_messages);
            return Err(SendError::Dropped);
        };
        let ends = message.ends_notes();
        if self.relay {
            // The message goes first, then what it ends.
            let sent = self.pass(out, forward, emit);
            if ends {
                self.end_where(|from| from.address == address, emit);
            }
            return sent;
        }
        if ends {
            self.end_where(|from| from.address == address, emit);
        }
        if controller(&message) == Some(ControllerNumber::RESET_ALL_CONTROLLERS) {
            self.moved.restore(|at| at == to, false, emit);
        }
        self.pass(out, forward, emit)
    }

    /// The output key of the latest note of `from`.
    fn latest(&self, from: Key) -> Option<Key> {
        self.notes
            .iter()
            .rev()
            .filter(|e| e.from == from)
            .find_map(|e| e.sent)
            .map(|sent| sent.key)
    }

    /// A message about one note goes to every output note that note sounds, else to where the
    /// map sends the key now.
    fn per_note<M: NoteMap + ?Sized>(
        &mut self,
        from: Key,
        message: Message,
        packet: Ump,
        map: &M,
        emit: &mut Emit<'_>,
    ) -> Result<(), SendError> {
        let mut on = false;
        let mut sounded = false;
        let mut result = Ok(());
        for index in 0..self.notes.len() {
            let entry = self.notes[index];
            if entry.state != State::On || entry.from != from {
                continue;
            }
            on = true;
            let Some(sent) = entry.sent else {
                continue;
            };
            sounded = true;
            let done = self.notes[..index]
                .iter()
                .any(|e| e.state == State::On && e.from == from && e.sends(sent.key));
            if !done {
                result = result.and(self.send_to(message, packet, from, sent.key, emit));
            }
        }
        if on {
            if sounded {
                return result;
            }
            count(&mut self.counts.dropped_messages);
            return Err(SendError::Dropped);
        }
        let key = self.latest(from).or_else(|| {
            let address = map.address(from.address)?;
            let note = map.note(from.address, from.note)?;
            Some(Key { address, note })
        });
        let Some(key) = key else {
            count(&mut self.counts.dropped_messages);
            return Err(SendError::Dropped);
        };
        self.send_to(message, packet, from, key, emit)
    }

    fn send_to(
        &mut self,
        message: Message,
        packet: Ump,
        from: Key,
        to: Key,
        emit: &mut Emit<'_>,
    ) -> Result<(), SendError> {
        let Some(packet) = moved_to(message, packet, from, to) else {
            count(&mut self.counts.dropped_messages);
            return Err(SendError::Dropped);
        };
        self.pass(packet, true, emit)
    }

    fn end_where(&mut self, ends: impl Fn(Key) -> bool, emit: &mut Emit<'_>) {
        self.notes.retain(|e| !(e.sent.is_none() && ends(e.from)));
        for entry in &mut self.notes {
            if entry.state == State::On && ends(entry.from) {
                entry.state = State::Waiting;
            }
        }
        self.due_unsounded();
        self.send_offs(emit);
    }

    /// Makes due the Note Offs of the ended notes whose output note no note still on sounds.
    fn due_unsounded(&mut self) {
        for index in 0..self.notes.len() {
            let entry = self.notes[index];
            let (State::Waiting, Some(sent)) = (entry.state, entry.sent) else {
                continue;
            };
            let on = self
                .notes
                .iter()
                .any(|e| e.state == State::On && e.sends(sent.key));
            if !on {
                self.notes[index].state = State::Due;
            }
        }
    }

    fn send_offs(&mut self, emit: &mut Emit<'_>) {
        let late = &mut self.counts.late_note_offs;
        self.notes.retain_mut(|entry| {
            let (true, Some(sent)) = (entry.is_due(), entry.sent) else {
                return true;
            };
            if emit(sent.off) {
                return false;
            }
            if entry.state == State::Due {
                *late += Losses::late(1);
                entry.state = State::Late;
            }
            true
        });
    }
}

/// `message`, which names `from`'s note, as it goes to `to`: the packet given where that is
/// the same place.
fn moved_to(message: Message, packet: Ump, from: Key, to: Key) -> Option<Ump> {
    if from == to {
        Some(packet)
    } else {
        message.retargeted(to.address, to.note).map(Ump::from)
    }
}

fn controller(message: &Message) -> Option<ControllerNumber> {
    match *message {
        Message::Midi1ChannelVoice(_, channel_voice::Message::ControlChange { controller, .. })
        | Message::Midi2ChannelVoice(_, ChannelVoice::ControlChange { controller, .. }) => {
            Some(controller)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests;
