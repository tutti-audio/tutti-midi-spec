//! The Per-Note Management a Sender owes before a key is struck again (M2-104 §7.4.5,
//! Appendix C.2 and C.3).
//!
//! Per-Note Controllers are shared by every note of one Note Number (Appendix C). A note
//! that is struck while the controllers of an earlier note on that number are still
//! attached would take their values, and the earlier note would answer the new note's
//! controllers. A Per-Note Management message sent first detaches the earlier notes and
//! resets the controllers to their defaults, so the new note starts clean.
//!
//! C.2: "the Sender inserts a Per-Note Management message with Detach bit set before any new
//! Note On message", ahead of the Per-Note Controllers that set the note up (Figure 91). C.3
//! (Note Number Rotation) sends it "before sending every Note On message" alike. A [`Sender`]
//! reads the Channel Voice messages a Sender is about to send, in order, and says when one is
//! owed. It holds what it has seen per Group, Channel and Note Number, allocates nothing after
//! construction, reads no clock and sends nothing.

use alloc::boxed::Box;

use tutti_midi1::channel_voice::NoteNumber;

use super::{ChannelVoice, PerNoteManagement};
use crate::Address;

/// Sixteen Groups of sixteen Channels.
const ADDRESSES: usize = 256;

/// A set of the 128 Note Numbers.
#[derive(Clone, Copy, Debug, Default)]
struct Notes(u128);

impl Notes {
    fn contains(self, note: NoteNumber) -> bool {
        self.0 >> note.get() & 1 == 1
    }

    fn insert(&mut self, note: NoteNumber) -> bool {
        let new = !self.contains(note);
        self.0 |= 1 << note.get();
        new
    }

    fn remove(&mut self, note: NoteNumber) {
        self.0 &= !(1 << note.get());
    }
}

/// The keys of one channel, a member per Note Number.
#[derive(Clone, Copy, Debug, Default)]
struct Keys {
    /// A Note On with no Note Off since.
    sounding: Notes,
    /// Managed since the last strike: the next note's setup has begun.
    managed: Notes,
}

/// Decides, message by message, when a Per-Note Management message is owed: before the
/// setup of each new note, which is its first Per-Note Controller while the key does not
/// sound or, when no setup controller comes first, its Note On.
///
/// A controller sent while a note sounds belongs to it and owes nothing. A management
/// message the Sender sends itself counts as the management owed. The spec gives the
/// position of the message and its Detach bit; which of the S (reset) flag goes with it is
/// the caller's `management`.
#[derive(Clone, Debug)]
pub struct Sender {
    management: PerNoteManagement,
    channels: Box<[Keys; ADDRESSES]>,
}

impl Sender {
    /// A Sender that inserts `management`, which should detach (C.2: "with Detach bit set").
    #[must_use]
    pub fn new(management: PerNoteManagement) -> Self {
        Self {
            management,
            channels: Box::new([Keys::default(); ADDRESSES]),
        }
    }

    /// The management it inserts.
    #[must_use]
    pub const fn management(&self) -> PerNoteManagement {
        self.management
    }

    /// Forgets every key.
    pub fn clear(&mut self) {
        self.channels.fill(Keys::default());
    }

    /// Takes the next message the Sender is about to send on `address`, and returns the
    /// Per-Note Management message to send before it, if one is owed. A message that is not
    /// a Per-Note message owes none.
    pub fn before(&mut self, address: Address, message: &ChannelVoice) -> Option<ChannelVoice> {
        let keys = &mut self.channels[address.group.index() * 16 + address.channel.index()];
        let management = self.management;
        match *message {
            ChannelVoice::NoteOn { note, .. } => {
                let owed = !keys.managed.contains(note);
                keys.sounding.insert(note);
                keys.managed.remove(note);
                owed.then(|| management.voice(note))
            }
            ChannelVoice::NoteOff { note, .. } => {
                keys.sounding.remove(note);
                None
            }
            ChannelVoice::PerNoteManagement { note, .. } => {
                keys.managed.insert(note);
                None
            }
            ChannelVoice::RegisteredPerNote { note, .. }
            | ChannelVoice::AssignablePerNote { note, .. }
            | ChannelVoice::PolyPressure { note, .. }
            | ChannelVoice::PerNotePitchBend { note, .. } => {
                if keys.sounding.contains(note) {
                    return None;
                }
                let owed = keys.managed.insert(note);
                owed.then(|| management.voice(note))
            }
            _ => None,
        }
    }
}
