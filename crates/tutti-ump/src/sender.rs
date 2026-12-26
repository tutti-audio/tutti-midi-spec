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
use tutti_midi1::reset_all_controllers as reset;
use tutti_midi1::system::{self, RealTime};
use tutti_midi1::{MidiChannel, U7};

use crate::midi2::{BendValue, ChannelVoice, ControlValue};
use crate::{Address, Group, Message, Ump};

const GROUPS: usize = 16;
const CHANNELS: usize = 16;
/// The controls put back: the controllers of Reset All Controllers, the wheel and the
/// pressure.
const CONTROLS: usize = reset::SET.len() + 2;
const BEND: usize = reset::SET.len();
const PRESSURE: usize = BEND + 1;
const EVERY_CONTROL: u32 = (1 << CONTROLS) - 1;
/// The bits of the pedals in [`reset::SET`]: what keeps a note sounding or changes how the
/// next one sounds.
const PEDALS: u32 = pedals();

const fn pedals() -> u32 {
    let mut bits = 0;
    let mut i = 0;
    while i < reset::SET.len() {
        let number = reset::SET[i].get();
        if number >= 64 && number <= 69 {
            bits |= 1 << i;
        }
        i += 1;
    }
    bits
}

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
/// - Every Note On sent gets one Note Off, when its key ends, when an All Notes Off, All Sound
///   Off or mode message reaches its channel (before that message goes), at a Stop, or at
///   [`release`](Self::release).
/// - At a Stop the pedals, wheel, pressure and the other controllers of Reset All Controllers
///   that are away from rest are put back. The same goes before a Reset All Controllers, for a
///   receiver that does not know it.
/// - A System Reset is passed on and the sender forgets its Group, as the receiver does.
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
    /// For each channel of each Group: a bit per control away from rest, and in the upper half
    /// a bit for one last moved in the MIDI 2.0 Protocol.
    moved: [u32; GROUPS * CHANNELS],
    collisions: u64,
    late: u64,
}

type Emit<'a> = dyn FnMut(Ump) -> bool + 'a;

impl Sender {
    /// Creates a sender with room for `capacity` notes on at once.
    ///
    /// See the [module](self) docs for an example.
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            notes: Vec::with_capacity(capacity),
            capacity,
            moved: [0; GROUPS * CHANNELS],
            collisions: 0,
            late: 0,
        }
    }

    /// Returns how many notes it has room for.
    ///
    /// # Examples
    ///
    /// ```
    /// assert_eq!(tutti_ump::sender::Sender::new(32).capacity(), 32);
    /// ```
    #[must_use]
    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    /// Returns the most messages [`release`](Self::release) gives, so an output buffer can be
    /// sized for it.
    ///
    /// It is one Note Off for each note, and the controls of every channel.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::sender::Sender;
    ///
    /// assert_eq!(Sender::new(8).max_releases(), 8 + 16 * 16 * 11);
    /// ```
    #[must_use]
    pub const fn max_releases(&self) -> usize {
        self.capacity + GROUPS * CHANNELS * CONTROLS
    }

    /// Returns how many Note Offs wait to be sent because the output refused them.
    ///
    /// # Examples
    ///
    /// ```
    /// assert_eq!(tutti_ump::sender::Sender::new(1).pending_offs(), 0);
    /// ```
    #[must_use]
    pub fn pending_offs(&self) -> usize {
        self.notes.iter().filter(|entry| entry.is_due()).count()
    }

    /// Returns how many Note Offs the output refused at first, counted once each.
    ///
    /// # Examples
    ///
    /// ```
    /// assert_eq!(tutti_ump::sender::Sender::new(1).late_note_offs(), 0);
    /// ```
    #[must_use]
    pub const fn late_note_offs(&self) -> u64 {
        self.late
    }

    /// Returns how many Note Ons went to an output note another input note was sounding.
    ///
    /// # Examples
    ///
    /// ```
    /// assert_eq!(tutti_ump::sender::Sender::new(1).collisions(), 0);
    /// ```
    #[must_use]
    pub const fn collisions(&self) -> u64 {
        self.collisions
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

    /// Ends every note and puts every control back, forgetting what the output took.
    ///
    /// What it refuses is kept, for another call. Use it when the output is closed or the
    /// route to it changes.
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
    /// let mut sent = 0;
    /// sender.release(|_| {
    ///     sent += 1;
    ///     true
    /// });
    /// assert_eq!(sent, 1);
    /// ```
    pub fn release(&mut self, mut emit: impl FnMut(Ump) -> bool) {
        self.end_notes(|_| true, &mut emit);
        self.restore(|_| true, EVERY_CONTROL, &mut emit);
    }

    /// Ends every note and lifts the pedals that are down, and leaves the other controls where
    /// they are: for a seek or a loop wrap, where what follows sets those anew.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::control_change::ControllerNumber;
    /// use tutti_midi1::{MidiChannel, U7, channel_voice};
    /// use tutti_ump::{Message, Ump, sender::Sender};
    ///
    /// let mut sender = Sender::new(4);
    /// for controller in [ControllerNumber::DAMPER_PEDAL, ControllerNumber::MODULATION_WHEEL] {
    ///     let moved = channel_voice::Message::control_change(controller, U7::MAX);
    ///     sender.send(Ump::from(Message::midi1(tutti_ump::Address::from(MidiChannel::MIN), moved)), |_| true).unwrap();
    /// }
    /// let mut sent = 0;
    /// sender.release_notes(|_| {
    ///     sent += 1;
    ///     true
    /// });
    /// assert_eq!(sent, 1, "the damper alone");
    /// ```
    pub fn release_notes(&mut self, mut emit: impl FnMut(Ump) -> bool) {
        self.end_notes(|_| true, &mut emit);
        self.restore(|_| true, PEDALS, &mut emit);
    }

    /// Gives `emit` what [`release`](Self::release) would send, and changes nothing.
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
        for (index, &bits) in self.moved.iter().enumerate() {
            for control in 0..CONTROLS {
                if bits & (1 << control) != 0 {
                    emit(rest(index, control, bits));
                }
            }
        }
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
            return pass(packet, forward, emit);
        };
        if message.ended_note().is_none() && !map.keeps(&message) {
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
            Message::System(group, system::Message::RealTime(RealTime::Stop)) => {
                let sent = pass(packet, forward, emit);
                self.end_notes(|from| from.address.group == group, emit);
                self.restore(|to| to.group == group, EVERY_CONTROL, emit);
                sent
            }
            Message::System(group, system::Message::RealTime(RealTime::Reset)) => {
                let sent = pass(packet, forward, emit);
                if sent.is_ok() {
                    self.forget(group);
                }
                sent
            }
            _ => pass(packet, forward, emit),
        }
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
            self.remember(from, None);
            return Err(SendError::Dropped);
        };
        let off = Message::releasing(&message)
            .and_then(|off| off.retargeted(key.address, key.note))
            .map(Ump::from);
        let Some(off) = off else {
            self.remember(from, None);
            return Err(SendError::Dropped);
        };
        // A Note Off the output still owes this key goes first.
        if self.notes.iter().any(|e| e.is_due() && e.sends(key)) || !emit(on) {
            self.remember(from, None);
            return Err(SendError::Refused);
        }
        if self.notes.iter().any(|e| e.sends(key)) {
            self.collisions = self.collisions.saturating_add(1);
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
        let index = self
            .notes
            .iter()
            .position(|e| e.state == State::On && e.from == from)
            .ok_or(SendError::NoNote)?;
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
                    .or_else(|| map.note(address, source))
                    .ok_or(SendError::Dropped)?;
                moved_to(message, packet, from, Key { address: to, note })
            }
            None if to == address => Some(packet),
            None => message.retargeted(to, NoteNumber::MIN).map(Ump::from),
        }
        .ok_or(SendError::Dropped)?;
        match controller(&message) {
            Some(number) if number.ends_notes() => {
                self.end_notes(|from| from.address == address, emit);
            }
            Some(ControllerNumber::RESET_ALL_CONTROLLERS) => {
                self.restore(|at| at == to, EVERY_CONTROL, emit);
            }
            _ => {}
        }
        if !forward {
            return Ok(());
        }
        if !emit(out) {
            return Err(SendError::Refused);
        }
        self.track(to, out);
        Ok(())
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
                result = result.and(send_to(message, packet, from, sent.key, emit));
            }
        }
        if on {
            return if sounded {
                result
            } else {
                Err(SendError::Dropped)
            };
        }
        let key = self
            .latest(from)
            .or_else(|| {
                let address = map.address(from.address)?;
                let note = map.note(from.address, from.note)?;
                Some(Key { address, note })
            })
            .ok_or(SendError::Dropped)?;
        send_to(message, packet, from, key, emit)
    }

    fn end_notes(&mut self, ends: impl Fn(Key) -> bool, emit: &mut Emit<'_>) {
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
        let late = &mut self.late;
        self.notes.retain_mut(|entry| {
            let (true, Some(sent)) = (entry.is_due(), entry.sent) else {
                return true;
            };
            if emit(sent.off) {
                return false;
            }
            if entry.state == State::Due {
                *late = late.saturating_add(1);
                entry.state = State::Late;
            }
            true
        });
    }

    fn restore(&mut self, of: impl Fn(Address) -> bool, controls: u32, emit: &mut Emit<'_>) {
        for (index, bits) in self.moved.iter_mut().enumerate() {
            if *bits == 0 || !of(address_of(index)) {
                continue;
            }
            for control in 0..CONTROLS {
                if *bits & controls & (1 << control) != 0 && emit(rest(index, control, *bits)) {
                    *bits &= !(1 << control);
                }
            }
        }
    }

    fn forget(&mut self, group: Group) {
        self.notes.retain(|e| e.from.address.group != group);
        let start = group.index() * CHANNELS;
        self.moved[start..start + CHANNELS].fill(0);
    }

    /// Notes what `packet`, which the output took, moved.
    fn track(&mut self, to: Address, packet: Ump) {
        let Ok(message) = packet.decode() else {
            return;
        };
        let bits = &mut self.moved[to.group.index() * CHANNELS + to.channel.index()];
        let mut set = |control: usize, away: bool, midi2: bool| {
            *bits &= !((1 << control) | (1 << (control + 16)));
            if away {
                *bits |= (1 << control) | (u32::from(midi2) << (control + 16));
            }
        };
        let which = |number| reset::SET.iter().position(|&c| c == number);
        let rest_of = |number| reset::controller_value(number).unwrap_or(U7::MIN);
        match message {
            Message::Midi1ChannelVoice(_, voice) => match voice {
                channel_voice::Message::ControlChange { controller, value } => {
                    if let Some(control) = which(controller) {
                        set(control, value != rest_of(controller), false);
                    }
                }
                channel_voice::Message::PitchBend(bend) => {
                    set(BEND, bend != reset::PITCH_BEND, false);
                }
                channel_voice::Message::ChannelPressure(value) => {
                    set(PRESSURE, value != reset::CHANNEL_PRESSURE, false);
                }
                _ => {}
            },
            Message::Midi2ChannelVoice(_, voice) => match voice {
                ChannelVoice::ControlChange { controller, value } => {
                    if let Some(control) = which(controller) {
                        set(
                            control,
                            value != ControlValue::from(rest_of(controller)),
                            true,
                        );
                    }
                }
                ChannelVoice::PitchBend(bend) => set(BEND, bend != BendValue::CENTER, true),
                ChannelVoice::ChannelPressure(value) => {
                    set(PRESSURE, value != ControlValue::MIN, true);
                }
                _ => {}
            },
            _ => {}
        }
    }
}

fn pass(packet: Ump, forward: bool, emit: &mut Emit<'_>) -> Result<(), SendError> {
    if !forward || emit(packet) {
        Ok(())
    } else {
        Err(SendError::Refused)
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

fn send_to(
    message: Message,
    packet: Ump,
    from: Key,
    to: Key,
    emit: &mut Emit<'_>,
) -> Result<(), SendError> {
    let packet = moved_to(message, packet, from, to).ok_or(SendError::Dropped)?;
    pass(packet, true, emit)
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

fn address_of(index: usize) -> Address {
    // Both are below 16, since `index` is below the 256 channels.
    Address {
        group: Group::new((index / CHANNELS) as u8).unwrap_or(Group::MIN),
        channel: MidiChannel::new((index % CHANNELS) as u8).unwrap_or(MidiChannel::MIN),
    }
}

/// The message that puts control `control` of channel `index` back to rest.
fn rest(index: usize, control: usize, bits: u32) -> Ump {
    let address = address_of(index);
    let midi2 = bits & (1 << (control + 16)) != 0;
    let message = match reset::SET.get(control) {
        Some(&number) => {
            let value = reset::controller_value(number).unwrap_or(U7::MIN);
            if midi2 {
                Message::midi2(
                    address,
                    ChannelVoice::control_change(number, ControlValue::from(value)),
                )
            } else {
                Message::midi1(
                    address,
                    channel_voice::Message::control_change(number, value),
                )
            }
        }
        None if control == BEND => {
            if midi2 {
                Message::midi2(address, ChannelVoice::PitchBend(BendValue::CENTER))
            } else {
                Message::midi1(
                    address,
                    channel_voice::Message::PitchBend(reset::PITCH_BEND),
                )
            }
        }
        None => {
            if midi2 {
                Message::midi2(address, ChannelVoice::ChannelPressure(ControlValue::MIN))
            } else {
                Message::midi1(
                    address,
                    channel_voice::Message::ChannelPressure(reset::CHANNEL_PRESSURE),
                )
            }
        }
    };
    Ump::from(message)
}

#[cfg(test)]
mod tests;
