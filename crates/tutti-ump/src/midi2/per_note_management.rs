//! Working out when to send a Per-Note Management message (M2-104 section 7.4.5,
//! Appendix C.2 and C.3).
//!
//! Per-Note Controllers are shared by every note of one Note Number (Appendix C). A note
//! that is struck while the controllers of an earlier note on that number are still
//! attached would take their values, and the earlier note would answer the new note's
//! controllers. A Per-Note Management message sent first detaches the earlier notes and
//! resets the controllers to their defaults, so the new note starts clean.
//!
//! [`PerNoteManagementSender`] watches the Channel Voice messages you are about to send, in order, and tells
//! you when a Per-Note Management message must go first: before the first Per-Note
//! Controller of a new note, or before its Note On if no controller came first (C.2: "the
//! Sender inserts a Per-Note Management message with Detach bit set before any new Note On
//! message"; C.3, Note Number Rotation, sends it "before sending every Note On message"
//! alike). It keeps a small record for each Group, Channel and Note Number, allocates nothing
//! after it is built and sends nothing itself.

use alloc::boxed::Box;

use tutti_midi_set::Set;
use tutti_midi1::channel_voice::NoteNumber;

use super::{ChannelVoice, PerNoteManagement};
use crate::Address;

/// Sixteen Groups of sixteen Channels.
const ADDRESSES: usize = 256;

/// The keys of one channel, a member per Note Number.
#[derive(Clone, Copy, Debug, Default)]
struct Keys {
    /// A Note On with no Note Off since.
    sounding: Set<NoteNumber>,
    /// Managed since the last strike: the next note's setup has begun.
    managed: Set<NoteNumber>,
}

/// Decides, message by message, when a Per-Note Management message must be sent first: before
/// the setup of each new note, which is its first Per-Note Controller while the key does not
/// sound or, when no setup controller comes first, its Note On.
///
/// A controller sent while a note sounds belongs to that note and needs no management message.
/// A management message you send yourself counts as the one needed. The specification gives
/// the position of the message and its Detach bit; whether the S (reset) flag goes with it is
/// the `management` you choose.
///
/// # Examples
///
/// ```
/// use tutti_ump::channel_voice::NoteVelocity;
/// use tutti_ump::midi1::{MidiChannel, channel_voice::NoteNumber};
/// use tutti_ump::midi2::per_note_management::PerNoteManagementSender;
/// use tutti_ump::midi2::{ChannelVoice, PerNoteManagement};
/// use tutti_ump::{Address, MidiGroup};
///
/// let address = Address { group: MidiGroup::MIN, channel: MidiChannel::MIN };
/// let note = NoteNumber::new(60).unwrap();
/// let mut sender = PerNoteManagementSender::new(PerNoteManagement::Detach);
/// let on = ChannelVoice::note_on(note, NoteVelocity::new(0x8000));
/// // The first Note On of a key needs a management message sent before it ...
/// assert_eq!(sender.before(address, &on), Some(PerNoteManagement::Detach.voice(note)));
/// // ... but pressure on a note that is sounding needs none.
/// let pressure = ChannelVoice::PolyPressure { note, value: tutti_ump::channel_voice::ControlValue::MAX };
/// assert_eq!(sender.before(address, &pressure), None);
/// ```
#[derive(Clone, Debug)]
pub struct PerNoteManagementSender {
    management: PerNoteManagement,
    channels: Box<[Keys; ADDRESSES]>,
}

impl PerNoteManagementSender {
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

    /// Call this with each message before you send it on `address`. Returns the Per-Note
    /// Management message to send first, if one is needed. A message that is not a Per-Note
    /// message needs none.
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
