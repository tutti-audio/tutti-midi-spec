//! [`Ump`]: one Universal MIDI Packet, as the words it travels in.

use bytemuck::{NoUninit, Zeroable};

use crate::reserved::Reserved;
use crate::{Address, Group};
use tutti_midi1::MidiChannel;

/// The kind of a packet, given by the top four bits of its first word (M2-104
/// Table 4).
///
/// A value Table 4 reserves is [`Reserved`](Self::Reserved), kept as read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MessageType {
    /// `0x0`: Utility messages (section 7.2).
    Utility,
    /// `0x1`: System Common and System Real Time messages (section 7.6).
    System,
    /// `0x2`: MIDI 1.0 Channel Voice messages (section 7.3).
    Midi1ChannelVoice,
    /// `0x3`: System Exclusive 7 messages (section 7.7).
    SysEx7,
    /// `0x4`: MIDI 2.0 Channel Voice messages (section 7.4).
    Midi2ChannelVoice,
    /// `0x5`: 128-bit data messages: System Exclusive 8 and Mixed Data Set (M2-104
    /// sections 7.8 and 7.9).
    Data,
    /// `0xD`: Flex Data messages (section 7.5).
    FlexData,
    /// `0xF`: UMP Stream messages (section 7.1).
    Stream,
    /// A nibble Table 4 reserves, as read.
    Reserved(Reserved),
}

impl MessageType {
    /// The message type of the nibble `nibble`, `0x0` to `0xF`.
    const fn from_nibble(nibble: u8) -> Self {
        match nibble {
            0x0 => Self::Utility,
            0x1 => Self::System,
            0x2 => Self::Midi1ChannelVoice,
            0x3 => Self::SysEx7,
            0x4 => Self::Midi2ChannelVoice,
            0x5 => Self::Data,
            0xD => Self::FlexData,
            0xF => Self::Stream,
            reserved => Self::Reserved(Reserved::from_wire(reserved)),
        }
    }

    /// The nibble, `0x0` to `0xF`.
    #[must_use]
    pub const fn get(self) -> u8 {
        match self {
            Self::Utility => 0x0,
            Self::System => 0x1,
            Self::Midi1ChannelVoice => 0x2,
            Self::SysEx7 => 0x3,
            Self::Midi2ChannelVoice => 0x4,
            Self::Data => 0x5,
            Self::FlexData => 0xD,
            Self::Stream => 0xF,
            Self::Reserved(reserved) => reserved.get(),
        }
    }
}

/// One Universal MIDI Packet, stored as four 32-bit words.
///
/// M2-104 section 2.1 (UMP Basic Packet and Message Format) and Table 4 (Message Type Allocation).
///
/// A packet uses one to four of them, set by its message type (the top four bits
/// of the first word; see [`words`](Self::words)). The rest are always zero, so two
/// packets with the same contents compare equal. A `Ump` does not check the message:
/// use [`decode`](Self::decode) for that.
///
/// `Ump` implements `bytemuck::NoUninit`, so a slice of packets can be viewed as bytes
/// (for example to send over a socket). It does not implement `Pod`, because arbitrary
/// bytes could set words the type requires to be zero; build one with
/// [`from_words`](Self::from_words) or [`masked`](Self::masked) instead.
///
/// [`Debug`](core::fmt::Debug) writes the words its message type uses, in hex,
/// as [`Display`](core::fmt::Display) does: `Ump(40903C00 80000000)`. With the
/// `serde` feature it is its four words, read back through `TryFrom<[u32; 4]>`.
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, NoUninit, Zeroable)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "[u32; 4]", into = "[u32; 4]"))]
pub struct Ump([u32; 4]);

/// Why words are not a [`Ump`].
///
/// M2-104 sections 2.1.1 and 2.1.4 (a UMP is one to four words, by its Message Type).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum WordsError {
    /// There are no words.
    #[error("no words")]
    Empty,
    /// The words end inside the packet their message type declares.
    #[error("the message type needs {needed} words and {have} are given")]
    Truncated {
        /// The words the message type takes.
        needed: usize,
        /// The words given.
        have: usize,
    },
    /// A word past the message type's size is not zero.
    #[error("a word past the message type's size is not zero")]
    PaddingNotZero,
}

impl Ump {
    /// Returns the part of the packet that carries data: one to four words,
    /// according to the message type (M2-104 Table 4):
    ///
    /// - types `0x0` to `0x2`, `0x6` and `0x7`: 32 bits (one word);
    /// - types `0x3`, `0x4` and `0x8` to `0xA`: 64 bits;
    /// - types `0xB` and `0xC`: 96 bits;
    /// - types `0x5` and `0xD` to `0xF`: 128 bits.
    ///
    /// A reserved type has its size too, so its words travel.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::{Group, Ump};
    ///
    /// let p = Ump::masked([0x4090_3C00, 0x8000_0000, 0, 0]);
    /// assert_eq!(p.words().len(), 2);
    /// assert_eq!(p.group(), Some(Group::MIN));
    /// assert!(!p.is_note_off());
    /// ```
    #[inline]
    #[must_use]
    pub const fn words(&self) -> &[u32] {
        self.0.split_at(Self::size_of_type(self.0[0] >> 28)).0
    }

    /// The packet at the front of `words`: as many words as its message type
    /// takes ([`words`](Self::words)), the rest zero. Words past the packet are
    /// not read.
    ///
    /// # Errors
    ///
    /// [`WordsError::Empty`] when `words` is empty, [`WordsError::Truncated`] when it ends
    /// inside the packet.
    ///
    /// ```
    /// use tutti_ump::Ump;
    /// use tutti_ump::ump::WordsError;
    ///
    /// assert_eq!(
    ///     Ump::from_words(&[0x4090_3C00, 0x8000_0000, 7]),
    ///     Ok(Ump::masked([0x4090_3C00, 0x8000_0000, 0, 0]))
    /// );
    /// assert_eq!(
    ///     Ump::from_words(&[0x4090_3C00]),
    ///     Err(WordsError::Truncated { needed: 2, have: 1 })
    /// );
    /// ```
    pub fn from_words(words: &[u32]) -> Result<Self, WordsError> {
        let first = *words.first().ok_or(WordsError::Empty)?;
        let needed = Self::masked([first, 0, 0, 0]).words().len();
        let packet = words.get(..needed).ok_or(WordsError::Truncated {
            needed,
            have: words.len(),
        })?;
        let mut out = [0u32; 4];
        out[..needed].copy_from_slice(packet);
        Ok(Self(out))
    }

    /// Creates a packet from four words, setting to zero any word past the size of the
    /// packet's message type. Use [`Ump::from_words`] to refuse input that is too short,
    /// or `TryFrom<[u32; 4]>` to refuse a non-zero word past the size.
    ///
    /// ```
    /// use tutti_ump::Ump;
    ///
    /// // A Note On is two words; the third is not part of it.
    /// assert_eq!(Ump::masked([0x4090_3C00, 0x8000_0000, 5, 5]).words().len(), 2);
    /// assert_eq!(Ump::masked([0x4090_3C00, 0x8000_0000, 5, 5]), Ump::masked([0x4090_3C00, 0x8000_0000, 0, 0]));
    /// ```
    #[inline]
    #[must_use]
    pub const fn masked(words: [u32; 4]) -> Self {
        let mut out = [0u32; 4];
        let n = Self::size_of_type(words[0] >> 28);
        let mut i = 0;
        while i < n {
            out[i] = words[i];
            i += 1;
        }
        Self(out)
    }

    /// The four words, zero past the message type's size.
    #[inline]
    #[must_use]
    pub(crate) const fn raw(self) -> [u32; 4] {
        self.0
    }

    /// The words the message type `nibble` takes.
    const fn size_of_type(nibble: u32) -> usize {
        match nibble {
            0x0..=0x2 | 0x6 | 0x7 => 1,
            0x3 | 0x4 | 0x8..=0xA => 2,
            0xB | 0xC => 3,
            _ => 4,
        }
    }

    /// Returns the message type: the top four bits of the first word (M2-104 Table 4).
    #[inline]
    #[must_use]
    pub const fn message_type(self) -> MessageType {
        MessageType::from_nibble((self.0[0] >> 28) as u8)
    }

    /// The status nibble: bits 23 to 20 of the first word, which the types
    /// with a status of that width (channel voice, Data 128, Flex Data, Stream)
    /// keep there.
    #[inline]
    #[must_use]
    pub(crate) const fn status_nibble(self) -> u8 {
        ((self.0[0] >> 20) & 0xF) as u8
    }

    /// Returns `true` if this is a System Real Time message (type `0x1`, status
    /// `0xF8..=0xFF`; M2-104 section 7.6): a message that may sit between the packets
    /// of another message.
    #[inline]
    #[must_use]
    pub const fn is_system_real_time(self) -> bool {
        matches!(self.message_type(), MessageType::System) && (self.0[0] >> 16) & 0xFF >= 0xF8
    }

    /// Returns the Group of a message type that has one: System (`0x1`), MIDI 1.0
    /// and 2.0 channel voice (`0x2`, `0x4`), Data 64 and 128 (`0x3`, `0x5`)
    /// and Flex Data (`0xD`). Returns `None` for Utility (`0x0`) and UMP Stream
    /// (`0xF`), which have no Group, and for a reserved type.
    #[inline]
    #[must_use]
    pub const fn group(self) -> Option<Group> {
        match self.message_type() {
            MessageType::System
            | MessageType::Midi1ChannelVoice
            | MessageType::SysEx7
            | MessageType::Midi2ChannelVoice
            | MessageType::Data
            | MessageType::FlexData => Some(Group::masked((self.0[0] >> 24) as u8)),
            MessageType::Utility | MessageType::Stream | MessageType::Reserved(_) => None,
        }
    }

    /// Returns the Group and Channel of a channel voice message (MIDI 1.0, `0x2`, or
    /// MIDI 2.0, `0x4`), or `None` for any other type.
    #[inline]
    #[must_use]
    pub const fn address(self) -> Option<Address> {
        match self.message_type() {
            MessageType::Midi1ChannelVoice | MessageType::Midi2ChannelVoice => Some(Address {
                group: Group::masked((self.0[0] >> 24) as u8),
                channel: MidiChannel::masked((self.0[0] >> 16) as u8),
            }),
            _ => None,
        }
    }

    /// Returns the Channel of a channel voice message, or `None` for any other type
    /// (see [`address`](Self::address)).
    #[inline]
    #[must_use]
    pub const fn channel(self) -> Option<MidiChannel> {
        match self.address() {
            Some(a) => Some(a.channel),
            None => None,
        }
    }

    /// Returns `true` if this is a note-off: a MIDI 1.0 channel voice (type `0x2`) Note
    /// Off, a MIDI 1.0 Note On with velocity 0 (the same thing, spelled differently),
    /// or a MIDI 2.0 channel voice (type `0x4`) Note Off.
    ///
    /// A MIDI 2.0 Note On with velocity 0 is a Note On (M2-104 section 7.4.2).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Ump;
    ///
    /// assert!(Ump::masked([0x2080_3C40, 0, 0, 0]).is_note_off()); // MIDI 1.0 Note Off
    /// assert!(Ump::masked([0x2090_3C00, 0, 0, 0]).is_note_off()); // MIDI 1.0 Note On, velocity 0
    /// assert!(Ump::masked([0x4080_3C00, 0x8000_0000, 0, 0]).is_note_off()); // MIDI 2.0 Note Off
    /// assert!(!Ump::masked([0x4090_3C00, 0, 0, 0]).is_note_off()); // MIDI 2.0 Note On, velocity 0
    /// ```
    #[inline]
    #[must_use]
    pub const fn is_note_off(self) -> bool {
        let w = self.0[0];
        let status = (w >> 20) & 0xf;
        match w >> 28 {
            0x2 => status == 0x8 || (status == 0x9 && w & 0x7f == 0),
            0x4 => status == 0x8,
            _ => false,
        }
    }
}

impl From<Ump> for [u32; 4] {
    /// The four words, zero past the message type's size.
    fn from(ump: Ump) -> Self {
        ump.0
    }
}

impl TryFrom<[u32; 4]> for Ump {
    type Error = WordsError;

    /// Creates the packet of four words whose words past the message type's size are zero.
    ///
    /// # Errors
    ///
    /// Returns [`WordsError::PaddingNotZero`] if a word past the message type's size
    /// is not zero.
    fn try_from(words: [u32; 4]) -> Result<Self, WordsError> {
        let ump = Self::masked(words);
        if ump.0 == words {
            Ok(ump)
        } else {
            Err(WordsError::PaddingNotZero)
        }
    }
}

/// Returns an iterator over the packets in a buffer of concatenated words.
///
/// A native-UMP transport (CoreMIDI's event packets, a MIDI 2.0 USB transfer)
/// delivers several messages concatenated in one buffer, with no separators:
/// each one's length is implied by its message type (M2-104 section 2.1.3,
/// Table 4), the one table [`Ump::words`] reads. A reserved type has its size
/// too, so it is still returned and the packets after it are not lost. The packets carry
/// no timing; a caller pairs each with one from its own transport.
///
/// A sequence too short for its declared type is a truncated packet: it ends the
/// iteration with nothing yielded for it, and [`remainder`](Packets::remainder)
/// holds its words, so a transport that delivers a packet across two buffers
/// keeps them for the next.
///
/// ```
/// use tutti_ump::packets;
///
/// // A System Timing Clock (one word), then the first word of a two-word Note On.
/// let words = [0x10F8_0000, 0x4093_3C00];
/// let mut packets = packets(&words);
/// assert_eq!(packets.next().map(|packet| packet.words().len()), Some(1));
/// assert_eq!(packets.next(), None);
/// assert_eq!(packets.remainder(), [0x4093_3C00]);
/// ```
#[must_use]
pub fn packets(words: &[u32]) -> Packets<'_> {
    Packets { rest: words }
}

/// The packets of a word stream, from [`packets`].
///
/// M2-104 section 2.1.4 and Table 4 (the size of a UMP by Message Type).
#[derive(Clone, Debug)]
pub struct Packets<'a> {
    rest: &'a [u32],
}

impl<'a> Packets<'a> {
    /// The words not yet cut into a packet: all of them before the iteration,
    /// none once it has consumed a stream that ends on a packet's last word, and
    /// the words of the truncated packet when it ended inside one.
    #[must_use]
    pub const fn remainder(&self) -> &'a [u32] {
        self.rest
    }
}

impl Iterator for Packets<'_> {
    type Item = Ump;

    fn next(&mut self) -> Option<Ump> {
        let ump = Ump::from_words(self.rest).ok()?;
        self.rest = &self.rest[ump.words().len()..];
        Some(ump)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        // A packet is one to four words.
        (self.rest.len().div_ceil(4), Some(self.rest.len()))
    }
}

impl core::iter::FusedIterator for Packets<'_> {}

/// The meaningful words, in hexadecimal and separated by a space, as the
/// specification writes a packet: `40903C00 80000000`.
impl core::fmt::Display for Ump {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        core::fmt::UpperHex::fmt(self, f)
    }
}

/// `Ump(` and the words as [`UpperHex`](core::fmt::UpperHex) writes them, `)`.
impl core::fmt::Debug for Ump {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Ump(")?;
        core::fmt::UpperHex::fmt(self, f)?;
        f.write_str(")")
    }
}

/// [`Display`](core::fmt::Display) in lower case; the `#` flag puts `0x` on
/// each word.
impl core::fmt::LowerHex for Ump {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        for (i, word) in self.words().iter().enumerate() {
            if i > 0 {
                f.write_str(" ")?;
            }
            if f.alternate() {
                write!(f, "{word:#010x}")?;
            } else {
                write!(f, "{word:08x}")?;
            }
        }
        Ok(())
    }
}

/// [`Display`](core::fmt::Display) itself; the `#` flag puts `0x` on each
/// word.
impl core::fmt::UpperHex for Ump {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        for (i, word) in self.words().iter().enumerate() {
            if i > 0 {
                f.write_str(" ")?;
            }
            if f.alternate() {
                write!(f, "{word:#010X}")?;
            } else {
                write!(f, "{word:08X}")?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Message;
    use crate::utility::Utility;

    /// UMP Stream is message type `0xF` and nothing else (M2-104 Table 4).
    #[test]
    fn only_type_f_is_a_stream_message() {
        for t in 0..=0xFu32 {
            assert_eq!(
                Ump::masked([t << 28, 0, 0, 0]).message_type() == MessageType::Stream,
                t == 0xF,
                "type {t:#x}"
            );
        }
    }

    /// Only the JR Clock (status 1) and JR Timestamp (status 2) of type 0 are
    /// JR (M2-104 section 7.2.2): not a NOOP, a Ticks Per Quarter Note or a Delta
    /// Clockstamp, nor the same status under another type.
    #[test]
    fn only_the_jr_utility_messages_are_jr() {
        for status in 0..=0xFu32 {
            let is_jr = |words| {
                matches!(
                    Ump::masked(words).decode(),
                    Ok(Message::Utility(Utility::Jr(_)))
                )
            };
            assert_eq!(
                is_jr([status << 20, 0, 0, 0]),
                status == 1 || status == 2,
                "status {status:#x}"
            );
            assert!(!is_jr([(1 << 28) | (status << 20), 0, 0, 0]));
        }
    }

    /// System Real Time is type 1 with a status byte of `0xF8` to `0xFF`
    /// (M2-104 section 7.6): `0xF7` (End of Exclusive) is a System Common status, and
    /// the same byte under another type is not Real Time.
    #[test]
    fn system_real_time_is_type_1_status_f8_and_above() {
        let system = |status: u32| Ump::masked([0x1000_0000 | (status << 16), 0, 0, 0]);
        assert!(!system(0xF7).is_system_real_time());
        assert!(system(0xF8).is_system_real_time());
        assert!(system(0xFF).is_system_real_time());
        assert!(!system(0xF1).is_system_real_time());
        assert!(!Ump::masked([0x2000_0000 | (0xF8 << 16), 0, 0, 0]).is_system_real_time());
    }

    /// The header readers against packets written out from M2-104's
    /// layouts: Group in bits 27-24, Channel in 19-16 of a channel voice
    /// message.
    #[test]
    fn the_header_readers_follow_the_message_type() {
        // MIDI 2.0 Note On, group 5, channel 9; MIDI 1.0 CC, group 2,
        // channel 14.
        let m2 = Ump::masked([0x4599_3C00, 0x8000_0000, 0, 0]);
        let m1 = Ump::masked([0x22BE_0740, 0, 0, 0]);
        assert_eq!(m2.message_type(), MessageType::Midi2ChannelVoice);
        assert_eq!(
            m2.address(),
            Some(Address {
                group: Group::new(5).unwrap(),
                channel: MidiChannel::new(9).unwrap(),
            })
        );
        assert_eq!(m1.channel(), Some(MidiChannel::new(14).unwrap()));
        assert_eq!(m1.group(), Some(Group::new(2).unwrap()));
        // A System message has a Group and no Channel.
        let clock = Ump::masked([0x13F8_0000, 0, 0, 0]);
        assert_eq!(clock.group(), Some(Group::new(3).unwrap()));
        assert_eq!(clock.address(), None);
        // Utility and UMP Stream are groupless; a reserved type has neither.
        for groupless in [
            Ump::masked([0x0000_0000, 0, 0, 0]),
            Ump::masked([0xF000_0000, 0, 0, 0]),
        ] {
            assert_eq!(groupless.group(), None);
            assert_eq!(groupless.channel(), None);
        }
        assert_eq!(Ump::masked([0xE300_0000, 0, 0, 0]).group(), None);
        // Every type that has a Group reads it from bits 27-24.
        for mt in [0x1u32, 0x2, 0x3, 0x4, 0x5, 0xD] {
            let u = Ump::masked([(mt << 28) | (0xA << 24), 0, 0, 0]);
            assert_eq!(u.group(), Some(Group::new(10).unwrap()), "type {mt:#x}");
        }
    }

    #[test]
    fn the_word_count_follows_the_message_type() {
        let want = [1, 1, 1, 2, 2, 4, 1, 1, 2, 2, 2, 3, 3, 4, 4, 4];
        for (mt, n) in want.into_iter().enumerate() {
            let u = Ump::masked([((mt as u32) << 28) | 0x0123_4567, 1, 2, 3]);
            assert_eq!(u.words().len(), n, "message type {mt:#x}");
            assert_eq!(u.words(), &u.raw()[..n]);
        }
    }

    #[test]
    fn note_offs_are_recognised() {
        let midi1_note = |status: u32, velocity: u32| {
            Ump::masked([0x2000_0000 | (status << 16) | (60 << 8) | velocity, 0, 0, 0])
        };
        assert!(midi1_note(0x80, 64).is_note_off());
        assert!(midi1_note(0x90, 0).is_note_off());
        assert!(!midi1_note(0x90, 64).is_note_off());
        assert!(!midi1_note(0xa0, 0).is_note_off());
        assert!(Ump::masked([0x4080_3c00, 0x8000_0000, 0, 0]).is_note_off());
        assert!(!Ump::masked([0x4090_3c00, 0, 0, 0]).is_note_off());
        assert!(!Ump::masked([0x4090_3c00, 0x8000_0000, 0, 0]).is_note_off());
        assert!(!Ump::masked([0x1080_0000, 0, 0, 0]).is_note_off());
        assert!(!Ump::masked([0; 4]).is_note_off());
    }

    #[test]
    fn it_is_four_words_and_copies_out() {
        assert_eq!(core::mem::size_of::<Ump>(), 16);
        let u = Ump::masked([0xF000_0000, 2, 3, 4]);
        assert_eq!(bytemuck::bytes_of(&u).len(), 16);
        assert_eq!(<[u32; 4]>::from(u), [0xF000_0000, 2, 3, 4]);
    }

    /// Unused words are zero, whichever constructor made the packet.
    #[test]
    fn words_past_the_type_size_are_zero() {
        let loose = [0x2090_3C40, 1, 2, 3];
        assert_eq!(Ump::masked(loose).raw(), [0x2090_3C40, 0, 0, 0]);
        assert_eq!(Ump::try_from(loose), Err(WordsError::PaddingNotZero));
        assert_eq!(
            Ump::from_words(&loose).unwrap().raw(),
            [0x2090_3C40, 0, 0, 0]
        );
        assert_eq!(
            Ump::try_from([0x2090_3C40, 0, 0, 0]),
            Ok(Ump::masked(loose))
        );
        assert_eq!(Ump::from_words(&[]), Err(WordsError::Empty));
    }
}
