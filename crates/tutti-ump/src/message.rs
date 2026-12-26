//! One value for each message of M2-104.

use crate::flex;
use crate::midi2;
use crate::mixed_data_set;
use crate::stream::Stream;
use crate::utility::Utility;
use crate::{Address, Group, MessageType, Ump};
use crate::{sysex7, sysex8};
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::control_change::ChannelEffect;
use tutti_midi1::system;

/// What a packet says: a note pressed, a knob turned, a tempo, a piece of text.
///
/// [`Ump::decode`] makes one from a packet, and `Ump::from` makes the packet again. A message is
/// `Copy` and borrows nothing. Every message fits in one packet of at most 16 bytes, so long
/// text and System Exclusive data arrive as several messages, which an
/// [assembler](crate::assembler) joins.
///
/// MIDI 1.0 and MIDI 2.0 notes are different variants, because they are different packets.
/// [`Message::channel_voice`] gives either in the MIDI 2.0 form. Utility and UMP Stream messages
/// have no [`Group`].
///
/// # Examples
///
/// ```
/// use tutti_ump::midi1::{MidiChannel, U7};
/// use tutti_ump::midi1::channel_voice::{self, NoteNumber};
/// use tutti_ump::{Message, Ump};
///
/// // A MIDI 1.0 key press: note 60, velocity 100.
/// let note = NoteNumber::new(60).unwrap();
/// let pressed = Message::midi1(
///     MidiChannel::MIN,
///     channel_voice::Message::note_on(note, U7::new(100).unwrap()),
/// );
/// match pressed {
///     Message::Midi1ChannelVoice(address, _) => assert_eq!(address.channel.get(), 0),
///     _ => unreachable!(),
/// }
/// assert_eq!(Ump::from(pressed).words(), [0x2090_3C64]);
/// ```
///
/// # No wildcard arm needed
///
/// The enum is exhaustive, as are [`crate::midi1::channel_voice::Message`] and
/// [`crate::midi2::ChannelVoice`]. The packet format has a fixed set of message types, and a
/// packet this crate does not know is [`Unknown`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Message {
    /// A timing message about the stream itself (message type `0x0`).
    Utility(Utility),
    /// A clock, start, stop or similar message for the whole Group (message type `0x1`).
    System(Group, system::Message),
    /// A MIDI 1.0 note or controller message (message type `0x2`).
    Midi1ChannelVoice(Address, tutti_midi1::channel_voice::Message),
    /// One packet of System Exclusive data in 7-bit bytes (message type `0x3`).
    SysEx7(Group, sysex7::Packet),
    /// A MIDI 2.0 note or controller message (message type `0x4`).
    Midi2ChannelVoice(Address, midi2::ChannelVoice),
    /// One packet of System Exclusive data in 8-bit bytes (message type `0x5`, section 7.8).
    SysEx8(Group, sysex8::Packet),
    /// One packet of a large block of data (message type `0x5`, section 7.9).
    MixedDataSet(Group, mixed_data_set::Packet),
    /// Tempo, key, lyrics and the like (message type `0xD`).
    FlexData(Group, flex::Data),
    /// A message about the connection itself, such as a device's name (message type `0xF`).
    Stream(Stream),
}

/// A packet that [`Ump::decode`] cannot read as a message, with its words kept.
///
/// Pass it on unchanged rather than drop it, so that a message from a later revision of the
/// specification still arrives. It is an [`Error`](core::error::Error) so that `?` works, but
/// your program has not failed. [`Ump::decode`] lists when you get one.
///
/// A reserved value in a field with a fixed set of values is not `Unknown`: that decodes.
///
/// # Examples
///
/// ```
/// use tutti_ump::Ump;
///
/// // Message type 0xE is reserved.
/// let packet = Ump::masked([0xE000_0000, 0, 0, 0]);
/// let unknown = packet.decode().unwrap_err();
/// assert_eq!(unknown.ump(), packet);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("no defined message in the packet {}", .0)]
pub struct Unknown(pub(crate) Ump);

impl Unknown {
    /// Returns the packet, to forward unchanged.
    ///
    /// See the example on [`Unknown`].
    #[must_use]
    pub const fn ump(self) -> Ump {
        self.0
    }
}

// ---- Constructors ----------------------------------------------------------

impl Message {
    /// Returns where a note starts and which note, or `None` if this is not a Note On.
    ///
    /// A MIDI 1.0 Note On with velocity 0 means "key released", so it returns `None`. A MIDI 2.0
    /// Note On with velocity 0 is still a Note On. The two protocols' own methods are
    /// [`midi1::channel_voice::Message::started_note`](tutti_midi1::channel_voice::Message::started_note)
    /// and [`midi2::ChannelVoice::started_note`].
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::channel_voice::{self, NoteNumber};
    /// use tutti_ump::midi1::{MidiChannel, U7};
    /// use tutti_ump::Message;
    ///
    /// let note = NoteNumber::new(60).unwrap();
    /// let midi1 = |velocity| {
    ///     let voice = channel_voice::Message::note_on(note, U7::new(velocity).unwrap());
    ///     Message::midi1(MidiChannel::MIN, voice)
    /// };
    /// let pressed = midi1(100);
    /// let released = midi1(0);
    ///
    /// assert_eq!(pressed.started_note().map(|(_, n)| n), Some(note));
    /// assert_eq!(released.started_note(), None);
    /// assert_eq!(released.ended_note().map(|(_, n)| n), Some(note));
    /// ```
    #[must_use]
    pub const fn started_note(&self) -> Option<(Address, NoteNumber)> {
        match *self {
            Self::Midi1ChannelVoice(address, voice) => match voice.started_note() {
                Some(note) => Some((address, note)),
                None => None,
            },
            Self::Midi2ChannelVoice(address, voice) => match voice.started_note() {
                Some(note) => Some((address, note)),
                None => None,
            },
            _ => None,
        }
    }

    /// Returns where a note ends and which note, or `None` if this is not a Note Off.
    ///
    /// A MIDI 1.0 Note On with velocity 0 counts as a Note Off, and a MIDI 2.0 one does not.
    /// [`Ump::is_note_off`] answers the same question for a packet. For an example, see
    /// [`started_note`](Self::started_note).
    #[must_use]
    pub const fn ended_note(&self) -> Option<(Address, NoteNumber)> {
        match *self {
            Self::Midi1ChannelVoice(address, voice) => match voice.ended_note() {
                Some(note) => Some((address, note)),
                None => None,
            },
            Self::Midi2ChannelVoice(address, voice) => match voice.ended_note() {
                Some(note) => Some((address, note)),
                None => None,
            },
            _ => None,
        }
    }

    /// Returns what this message changes on its channel, such as a controller or the pitch bend.
    ///
    /// Returns `None` for a message that changes no channel state, or is not a note or controller
    /// message. See [`tutti_midi1::channel_voice::Message::effect`] and
    /// [`midi2::ChannelVoice::effect`].
    ///
    /// # Examples
    ///
    /// A key press changes no setting of its channel:
    ///
    /// ```
    /// use tutti_ump::midi1::MidiChannel;
    /// use tutti_ump::midi1::channel_voice::NoteNumber;
    /// use tutti_ump::midi2::{ChannelVoice, Velocity};
    /// use tutti_ump::Message;
    ///
    /// let note_on = ChannelVoice::note_on(NoteNumber::new(60).unwrap(), Velocity::new(0x8000));
    /// assert_eq!(Message::midi2(MidiChannel::MIN, note_on).effect(), None);
    /// ```
    #[must_use]
    pub fn effect(&self) -> Option<ChannelEffect> {
        match *self {
            Self::Midi1ChannelVoice(_, voice) => voice.effect(),
            Self::Midi2ChannelVoice(_, voice) => voice.effect(),
            _ => None,
        }
    }

    /// Returns the message type: the kind of the packet `Ump::from` makes (M2-104 Table 4).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::channel_voice::{self, NoteNumber};
    /// use tutti_ump::midi1::{MidiChannel, U7};
    /// use tutti_ump::{Message, MessageType};
    ///
    /// let note = Message::midi1(
    ///     MidiChannel::MIN,
    ///     channel_voice::Message::note_on(NoteNumber::new(60).unwrap(), U7::new(100).unwrap()),
    /// );
    /// assert_eq!(note.message_type(), MessageType::Midi1ChannelVoice);
    /// ```
    #[must_use]
    pub const fn message_type(&self) -> MessageType {
        match self {
            Self::Utility(_) => MessageType::Utility,
            Self::System(..) => MessageType::System,
            Self::Midi1ChannelVoice(..) => MessageType::Midi1ChannelVoice,
            Self::SysEx7(..) => MessageType::SysEx7,
            Self::Midi2ChannelVoice(..) => MessageType::Midi2ChannelVoice,
            Self::SysEx8(..) | Self::MixedDataSet(..) => MessageType::Data,
            Self::FlexData(..) => MessageType::FlexData,
            Self::Stream(_) => MessageType::Stream,
        }
    }

    /// Creates a MIDI 1.0 note or controller message (message type `0x2`) at `address`.
    ///
    /// A bare [`MidiChannel`](crate::midi1::MidiChannel) means that channel of the first Group.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::channel_voice::{self, NoteNumber};
    /// use tutti_ump::midi1::{MidiChannel, U7};
    /// use tutti_ump::{Message, Ump};
    ///
    /// let note = NoteNumber::new(60).unwrap();
    /// let voice = channel_voice::Message::note_on(note, U7::new(100).unwrap());
    /// let message = Message::midi1(MidiChannel::MIN, voice);
    /// assert_eq!(Ump::from(message).words()[0] >> 28, 2);
    /// ```
    #[inline]
    #[must_use]
    pub fn midi1(address: impl Into<Address>, voice: tutti_midi1::channel_voice::Message) -> Self {
        Self::Midi1ChannelVoice(address.into(), voice)
    }

    /// Creates a MIDI 2.0 note or controller message (message type `0x4`) at `address`.
    ///
    /// A bare [`MidiChannel`](crate::midi1::MidiChannel) means that channel of the first Group.
    /// MIDI 2.0 values are wider than MIDI 1.0 ones. Convert a 7-bit value with the scaling of
    /// M2-115, not with a shift.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::MidiChannel;
    /// use tutti_ump::midi2::{BendValue, ChannelVoice};
    /// use tutti_ump::{Address, Group, Message, Ump};
    ///
    /// // The pitch wheel at rest, on channel 4 of the third Group.
    /// let address = Address { group: Group::new(2).unwrap(), channel: MidiChannel::new(3).unwrap() };
    /// let bend = Message::midi2(address, ChannelVoice::PitchBend(BendValue::CENTER));
    /// assert_eq!(Ump::from(bend).address(), Some(address));
    /// ```
    #[inline]
    #[must_use]
    pub fn midi2(address: impl Into<Address>, voice: midi2::ChannelVoice) -> Self {
        Self::Midi2ChannelVoice(address.into(), voice)
    }
}
