//! The Per-Note Management a Sender owes before a key is struck again (M2-104 §7.4.5,
//! Appendix C.2 and C.3).
//!
//! Per-Note Controllers are shared by every note of one Note Number (Appendix C). A note
//! that is struck while the controllers of an earlier note on that number are still
//! attached would take their values, and the earlier note would answer the new note's
//! controllers. A Per-Note Management message sent first detaches the earlier notes and
//! resets the controllers to their defaults, so the new note starts clean.
//!
//! A [`Sender`] reads the Channel Voice messages a Sender is about to send, in order, and
//! says when one is owed under its [`Scheme`]. It holds what it has seen per Group, Channel
//! and Note Number, allocates nothing after construction, reads no clock and sends nothing.

use alloc::boxed::Box;

use tutti_midi1::channel_voice::NoteNumber;

use super::{ChannelVoice, PerNoteManagement};
use crate::Address;

/// Sixteen Groups of sixteen Channels.
const ADDRESSES: usize = 256;

/// The Appendix C way a Sender keeps the notes of one Note Number apart, and the Per-Note
/// Management message it inserts. The spec fixes the position of the message, not its
/// flags: C.2 says "with Detach bit set" and C.3 names no flag, so the caller names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Scheme {
    /// C.2, "Using a MIDI 2.0 Per-Note Management Message Before Note On to Reallocate
    /// Per-Note Expression", read as: only where a key's controllers are still attached.
    /// A key is attached once it is struck, and stays so until a management message
    /// detaches it. Management is owed when a new note begins on an attached key whose
    /// controllers were touched since its strike: at a Note On, or at the first Per-Note
    /// Controller after the Note Off, which sets up the next note. A key nothing was sent
    /// to owes none. (C.2 itself says "before any new Note On"; leaving it out where
    /// there is nothing to detach is this variant's reading.)
    Reallocation(PerNoteManagement),
    /// C.3, "Note Number Rotation": "the Sender sends Per-Note Management message before
    /// sending every Note On message", the first included, whatever was sent to the key.
    /// Management is owed at the start of each note's setup: its first Per-Note Controller
    /// while the key does not sound, or its Note On when no setup controller came first.
    Rotation(PerNoteManagement),
}

impl Scheme {
    /// The management the scheme sends.
    #[must_use]
    pub const fn management(self) -> PerNoteManagement {
        match self {
            Self::Reallocation(management) | Self::Rotation(management) => management,
        }
    }
}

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
    /// Struck, and not yet detached: a note on the number may still answer the controllers.
    struck: Notes,
    /// A Note On with no Note Off since.
    sounding: Notes,
    /// A Per-Note Controller was sent since the strike.
    touched: Notes,
    /// Managed since the last strike: the next note's setup has begun.
    managed: Notes,
}

impl Keys {
    /// The controllers of the number are detached: nothing is attached.
    fn detach(&mut self, note: NoteNumber) {
        self.struck.remove(note);
        self.touched.remove(note);
    }
}

/// Decides, message by message, when a Per-Note Management message is owed, by its
/// [`Scheme`].
///
/// A controller sent while a note sounds belongs to it and owes nothing. A management
/// message the Sender sends itself counts as the management owed.
#[derive(Clone, Debug)]
pub struct Sender {
    scheme: Scheme,
    channels: Box<[Keys; ADDRESSES]>,
}

impl Sender {
    /// A Sender that follows `scheme`.
    #[must_use]
    pub fn new(scheme: Scheme) -> Self {
        Self {
            scheme,
            channels: Box::new([Keys::default(); ADDRESSES]),
        }
    }

    /// The scheme it follows.
    #[must_use]
    pub const fn scheme(&self) -> Scheme {
        self.scheme
    }

    /// Forgets every key: nothing is attached.
    pub fn clear(&mut self) {
        self.channels.fill(Keys::default());
    }

    /// Takes the next message the Sender is about to send on `address`, and returns the
    /// Per-Note Management message to send before it, if one is owed. A message that is not
    /// a Per-Note message owes none.
    pub fn before(&mut self, address: Address, message: &ChannelVoice) -> Option<ChannelVoice> {
        let keys = &mut self.channels[address.group.index() * 16 + address.channel.index()];
        let management = self.scheme.management();
        let rotation = matches!(self.scheme, Scheme::Rotation(_));
        match *message {
            ChannelVoice::NoteOn { note, .. } => {
                let owed = if rotation {
                    !keys.managed.contains(note)
                } else {
                    keys.struck.contains(note) && keys.touched.contains(note)
                };
                keys.detach(note);
                keys.struck.insert(note);
                keys.sounding.insert(note);
                keys.managed.remove(note);
                owed.then(|| management.voice(note))
            }
            ChannelVoice::NoteOff { note, .. } => {
                keys.sounding.remove(note);
                None
            }
            ChannelVoice::PerNoteManagement { note, .. } => {
                keys.detach(note);
                keys.managed.insert(note);
                None
            }
            ChannelVoice::RegisteredPerNote { note, .. }
            | ChannelVoice::AssignablePerNote { note, .. }
            | ChannelVoice::PolyPressure { note, .. }
            | ChannelVoice::PerNotePitchBend { note, .. } => {
                if keys.sounding.contains(note) {
                    keys.touched.insert(note);
                    return None;
                }
                if rotation {
                    let owed = keys.managed.insert(note);
                    return owed.then(|| management.voice(note));
                }
                if !keys.struck.contains(note) {
                    return None;
                }
                let owed = keys.touched.contains(note);
                keys.detach(note);
                owed.then(|| management.voice(note))
            }
            _ => None,
        }
    }
}
