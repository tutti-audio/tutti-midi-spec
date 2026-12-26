//! Working out when to send a Per-Note Management message (M2-104 section 7.4.5, Appendix C.2
//! and C.3).

use alloc::boxed::Box;

use tutti_midi_set::Set;
use tutti_midi1::channel_voice::NoteNumber;

use super::{ChannelVoice, PerNoteManagement};
use crate::Address;

/// Sixteen Groups of sixteen Channels.
const ADDRESSES: usize = 256;

/// The keys of one channel, by Note Number.
#[derive(Clone, Copy, Debug)]
struct Keys {
    /// The Note Ons with no Note Off yet: the key sounds while there is one. It stops at 255.
    sounding: [u8; 128],
    /// Managed since the last strike: the next note's setup has begun.
    managed: Set<NoteNumber>,
}

impl Keys {
    const SILENT: Self = Self {
        sounding: [0; 128],
        managed: Set::EMPTY,
    };
}

/// Tells a sender when a Per-Note Management message must go before a new note.
///
/// Knobs that act on one note are shared by all notes of the same number (Appendix C). So if you
/// strike a key again while an earlier note of it still rings, the two would share knobs. A
/// Per-Note Management message sent first *detaches* the earlier note.
///
/// Pass every message you are about to send to
/// [`management_before`](Self::management_before), in order. It returns the message to send
/// first, if one is needed. The tracker sends nothing itself.
///
/// The message is needed before a new note's first per-note knob movement. If there is none, it is
/// needed before the Note On. Appendix C.2 says to insert it "with Detach bit set before any new
/// Note On message". Appendix C.3 (Note Number Rotation) sends it before every Note On too.
///
/// # Examples
///
/// The first press of a key needs one, and pressing harder on a sounding note does not:
///
/// ```
/// use tutti_ump::midi1::{MidiChannel, channel_voice::NoteNumber};
/// use tutti_ump::midi2::{ChannelVoice, ControlValue, PerNoteManagement, Tracker, Velocity};
/// use tutti_ump::{Address, Group};
///
/// let address = Address { group: Group::MIN, channel: MidiChannel::MIN };
/// let note = NoteNumber::new(60).unwrap();
/// let mut sender = Tracker::new();
///
/// let on = ChannelVoice::note_on(note, Velocity::new(0x8000));
/// let first = sender.management_before(address, &on);
/// assert_eq!(first, Some(PerNoteManagement::Detach.voice(note)));
///
/// let pressure = ChannelVoice::PolyPressure { note, value: ControlValue::MAX };
/// assert_eq!(sender.management_before(address, &pressure), None);
/// ```
///
/// # Memory
///
/// It keeps a small record for each Group, Channel and note number. It allocates when built and
/// never after.
#[derive(Clone, Debug)]
pub struct Tracker {
    management: PerNoteManagement,
    channels: Box<[Keys; ADDRESSES]>,
}

impl Default for Tracker {
    fn default() -> Self {
        Self::new()
    }
}

impl Tracker {
    /// Creates a tracker that asks for [`PerNoteManagement::Detach`].
    ///
    /// The specification wants the Detach flag set (C.2), so every message asked for has it.
    /// [`with_reset`](Self::with_reset) adds Reset.
    ///
    /// # Examples
    ///
    /// See the example on [`Tracker`].
    #[must_use]
    pub fn new() -> Self {
        Self {
            management: PerNoteManagement::Detach,
            channels: Box::new([Keys::SILENT; ADDRESSES]),
        }
    }

    /// Asks for [`DetachAndReset`](PerNoteManagement::DetachAndReset): the new note's knobs start
    /// from their defaults too.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi2::{PerNoteManagement, Tracker};
    ///
    /// let sender = Tracker::new().with_reset();
    /// assert_eq!(sender.management(), PerNoteManagement::DetachAndReset);
    /// ```
    #[must_use]
    pub const fn with_reset(mut self) -> Self {
        self.management = PerNoteManagement::DetachAndReset;
        self
    }

    /// Returns the management it asks for.
    #[must_use]
    pub const fn management(&self) -> PerNoteManagement {
        self.management
    }

    /// Forgets every key, so that the next note of each counts as new.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::{MidiChannel, channel_voice::NoteNumber};
    /// use tutti_ump::midi2::{ChannelVoice, PerNoteManagement, Tracker, Velocity};
    /// use tutti_ump::Address;
    ///
    /// let address = Address::from(MidiChannel::MIN);
    /// let note = NoteNumber::new(60).unwrap();
    /// let on = ChannelVoice::note_on(note, Velocity::MAX);
    /// let mut sender = Tracker::new();
    ///
    /// // A management message you pass through counts as the one needed.
    /// let own = PerNoteManagement::Detach.voice(note);
    /// assert_eq!(sender.management_before(address, &own), None);
    /// assert_eq!(sender.management_before(address, &on), None);
    ///
    /// sender.clear();
    /// assert!(sender.management_before(address, &on).is_some());
    /// ```
    pub fn clear(&mut self) {
        self.channels.fill(Keys::SILENT);
    }

    /// Returns the Per-Note Management message to send before `message`, if one is needed.
    ///
    /// Call it with each message just before you send it on `address`. A knob moved while the note
    /// sounds belongs to that note and needs nothing. A management message you pass through counts
    /// as the one needed. Messages that are not about one note need none.
    ///
    /// # Examples
    ///
    /// See the example on [`Tracker`] and [`clear`](Self::clear).
    pub fn management_before(
        &mut self,
        address: Address,
        message: &ChannelVoice,
    ) -> Option<ChannelVoice> {
        let keys = &mut self.channels[address.group.index() * 16 + address.channel.index()];
        let management = self.management;
        match *message {
            ChannelVoice::NoteOn { note, .. } => {
                let due = !keys.managed.contains(note);
                let count = &mut keys.sounding[usize::from(note.get())];
                *count = count.saturating_add(1);
                keys.managed.remove(note);
                due.then(|| management.voice(note))
            }
            ChannelVoice::NoteOff { note, .. } => {
                let count = &mut keys.sounding[usize::from(note.get())];
                *count = count.saturating_sub(1);
                None
            }
            ChannelVoice::PerNoteManagement { note, .. } => {
                keys.managed.insert(note);
                None
            }
            ChannelVoice::RegisteredPerNoteController { note, .. }
            | ChannelVoice::AssignablePerNoteController { note, .. }
            | ChannelVoice::PolyPressure { note, .. }
            | ChannelVoice::PerNotePitchBend { note, .. } => {
                if keys.sounding[usize::from(note.get())] > 0 {
                    return None;
                }
                let due = keys.managed.insert(note);
                due.then(|| management.voice(note))
            }
            _ => None,
        }
    }
}
