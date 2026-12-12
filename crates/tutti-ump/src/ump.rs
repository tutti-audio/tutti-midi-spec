//! [`Ump`]: one Universal MIDI Packet, as the words it travels in.

use bytemuck::{Pod, Zeroable};

use crate::{Address, MidiChannel, MidiGroup, Reserved};

/// A UMP message type, the top nibble of a packet's first word (M2-104 Table
/// 4).
///
/// A nibble Table 4 reserves is [`Reserved`](Self::Reserved), as read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MessageType {
    /// `0x0`: Utility messages (§7.2).
    Utility,
    /// `0x1`: System Common and System Real Time messages (§7.6).
    System,
    /// `0x2`: MIDI 1.0 Channel Voice messages (§7.3).
    Midi1ChannelVoice,
    /// `0x3`: System Exclusive 7 messages (§7.7).
    Sysex7,
    /// `0x4`: MIDI 2.0 Channel Voice messages (§7.4).
    Midi2ChannelVoice,
    /// `0x5`: System Exclusive 8 and Mixed Data Set messages (§7.8, §7.9).
    Data128,
    /// `0xD`: Flex Data messages (§7.5).
    FlexData,
    /// `0xF`: UMP Stream messages (§7.1).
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
            0x3 => Self::Sysex7,
            0x4 => Self::Midi2ChannelVoice,
            0x5 => Self::Data128,
            0xD => Self::FlexData,
            0xF => Self::Stream,
            reserved => Self::Reserved(Reserved::wire(reserved)),
        }
    }

    /// The nibble, `0x0` to `0xF`.
    #[must_use]
    pub const fn get(self) -> u8 {
        match self {
            Self::Utility => 0x0,
            Self::System => 0x1,
            Self::Midi1ChannelVoice => 0x2,
            Self::Sysex7 => 0x3,
            Self::Midi2ChannelVoice => 0x4,
            Self::Data128 => 0x5,
            Self::FlexData => 0xD,
            Self::Stream => 0xF,
            Self::Reserved(reserved) => reserved.get(),
        }
    }
}

/// One Universal MIDI Packet: four 32-bit words, of which the message type in
/// the top nibble of the first word says how many are meaningful
/// ([`words`](Self::words)). Unused words are zero.
///
/// The type is storage. It names no message and checks no field. Its readers
/// (the header fields and [`is_note_off`](Self::is_note_off)) are the
/// packet-level bit reads that consumers without a decoded `Message` need;
/// each agrees with [`decode`](Self::decode) and `From<Message> for Ump` on
/// every packet.
///
/// `Pod`, so a block of packets crosses a process boundary as one copy.
///
/// [`Debug`](core::fmt::Debug) writes the words its message type uses, in hex,
/// as [`Display`](core::fmt::Display) does: `Ump(40903C00 80000000)`. With the
/// `serde` feature it is its four words.
#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Pod, Zeroable)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct Ump(pub [u32; 4]);

impl Ump {
    /// The meaningful words, 1 to 4 of them, by the message type (M2-104 Table
    /// 4): types `0x0` to `0x2`, `0x6` and `0x7` are 32 bits, `0x3`, `0x4`,
    /// `0x8` to `0xA` 64 bits, `0xB` and `0xC` 96 bits, and `0x5`, `0xD` to
    /// `0xF` 128 bits. A reserved type has its size too, so its words travel.
    #[inline]
    #[must_use]
    pub const fn words(&self) -> &[u32] {
        let n = match self.0[0] >> 28 {
            0x0..=0x2 | 0x6 | 0x7 => 1,
            0x3 | 0x4 | 0x8..=0xA => 2,
            0xB | 0xC => 3,
            _ => 4,
        };
        self.0.split_at(n).0
    }

    /// The packet at the front of `words`: as many words as its message type
    /// takes ([`words`](Self::words)), the rest zero. Words past the packet are
    /// not read. `None` when `words` is empty or ends inside the packet.
    ///
    /// ```
    /// use tutti_ump::Ump;
    ///
    /// assert_eq!(Ump::from_words(&[0x4090_3C00, 0x8000_0000, 7]), Some(Ump([0x4090_3C00, 0x8000_0000, 0, 0])));
    /// assert_eq!(Ump::from_words(&[0x4090_3C00]), None);
    /// ```
    #[must_use]
    pub fn from_words(words: &[u32]) -> Option<Self> {
        let first = *words.first()?;
        let n = Ump([first, 0, 0, 0]).words().len();
        let packet = words.get(..n)?;
        let mut out = [0u32; 4];
        out[..n].copy_from_slice(packet);
        Some(Ump(out))
    }

    /// The message type: the top nibble of the first word (M2-104 Table 4).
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

    /// Whether this is a UMP Stream message (type `0xF`, M2-104 §7.1): the
    /// Endpoint's own conversation with its peer, not music.
    #[inline]
    #[must_use]
    pub const fn is_stream(self) -> bool {
        matches!(self.message_type(), MessageType::Stream)
    }

    /// Whether this is a JR Clock or a JR Timestamp (type `0x0`, status `0x1` or
    /// `0x2`, M2-104 §7.2.2): a sender's notion of time, not music.
    #[inline]
    #[must_use]
    pub const fn is_jr(self) -> bool {
        matches!(self.message_type(), MessageType::Utility)
            && matches!((self.0[0] >> 20) & 0xF, 1 | 2)
    }

    /// Whether this is a System Real Time message (type `0x1`, status
    /// `0xF8..=0xFF`, M2-104 §7.6): a message that may sit between the packets
    /// of another message.
    #[inline]
    #[must_use]
    pub const fn is_system_real_time(self) -> bool {
        matches!(self.message_type(), MessageType::System) && (self.0[0] >> 16) & 0xFF >= 0xF8
    }

    /// The Group of a message type that has one: System (`0x1`), MIDI 1.0
    /// and 2.0 channel voice (`0x2`, `0x4`), Data 64 and 128 (`0x3`, `0x5`)
    /// and Flex Data (`0xD`). `None` for Utility (`0x0`) and UMP Stream
    /// (`0xF`), which are groupless, and for a reserved type.
    #[inline]
    #[must_use]
    pub const fn group(self) -> Option<MidiGroup> {
        match self.message_type() {
            MessageType::System
            | MessageType::Midi1ChannelVoice
            | MessageType::Sysex7
            | MessageType::Midi2ChannelVoice
            | MessageType::Data128
            | MessageType::FlexData => Some(MidiGroup::masked((self.0[0] >> 24) as u8)),
            MessageType::Utility | MessageType::Stream | MessageType::Reserved(_) => None,
        }
    }

    /// The Group and Channel of a channel voice message (MIDI 1.0, `0x2`, or
    /// MIDI 2.0, `0x4`); `None` for any other type.
    #[inline]
    #[must_use]
    pub const fn address(self) -> Option<Address> {
        match self.message_type() {
            MessageType::Midi1ChannelVoice | MessageType::Midi2ChannelVoice => Some(Address {
                group: MidiGroup::masked((self.0[0] >> 24) as u8),
                channel: MidiChannel::masked((self.0[0] >> 16) as u8),
            }),
            _ => None,
        }
    }

    /// The Channel of a channel voice message ([`address`](Self::address)'s).
    #[inline]
    #[must_use]
    pub const fn channel(self) -> Option<MidiChannel> {
        match self.address() {
            Some(a) => Some(a.channel),
            None => None,
        }
    }

    /// Whether this is a note-off: a MIDI 1.0 channel-voice (type `0x2`) Note
    /// Off, a MIDI 1.0 Note On at velocity 0 (its spelling of the same thing),
    /// or a MIDI 2.0 channel-voice (type `0x4`) Note Off.
    ///
    /// A MIDI 2.0 Note On at velocity 0 is a note-on (M2-104 §7.4.2).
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

/// Splits a packed word stream into its packets.
///
/// A native-UMP transport (CoreMIDI's event packets, a MIDI 2.0 USB transfer)
/// delivers several messages concatenated in one buffer, with no separators:
/// each one's length is implied by its message type (M2-104 section 2.1.3,
/// Table 4), the one table [`Ump::words`] reads. A reserved type has its size
/// too, so it is skipped without losing the packets after it. The packets carry
/// no timing; a caller pairs each with one from its own transport.
///
/// A run too short for its declared type is a truncated packet: it ends the
/// iteration with nothing yielded for it, and [`remainder`](SplitStream::remainder)
/// holds its words, so a transport that delivers a packet across two buffers
/// keeps them for the next.
///
/// ```
/// use tutti_ump::split_stream;
///
/// // A System Timing Clock (one word), then the first word of a two-word Note On.
/// let words = [0x10F8_0000, 0x4093_3C00];
/// let mut packets = split_stream(&words);
/// assert_eq!(packets.next().map(|packet| packet.words().len()), Some(1));
/// assert_eq!(packets.next(), None);
/// assert_eq!(packets.remainder(), [0x4093_3C00]);
/// ```
#[must_use]
pub fn split_stream(words: &[u32]) -> SplitStream<'_> {
    SplitStream { rest: words }
}

/// The packets of a word stream, from [`split_stream`].
#[derive(Clone, Debug)]
pub struct SplitStream<'a> {
    rest: &'a [u32],
}

impl<'a> SplitStream<'a> {
    /// The words not yet cut into a packet: all of them before the iteration,
    /// none once it has consumed a stream that ends on a packet's last word, and
    /// the words of the truncated packet when it ended inside one.
    #[must_use]
    pub const fn remainder(&self) -> &'a [u32] {
        self.rest
    }
}

impl Iterator for SplitStream<'_> {
    type Item = Ump;

    fn next(&mut self) -> Option<Ump> {
        let ump = Ump::from_words(self.rest)?;
        self.rest = &self.rest[ump.words().len()..];
        Some(ump)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        // A packet is one to four words.
        (self.rest.len().div_ceil(4), Some(self.rest.len()))
    }
}

impl core::iter::FusedIterator for SplitStream<'_> {}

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

    /// UMP Stream is message type `0xF` and nothing else (M2-104 Table 4).
    #[test]
    fn only_type_f_is_a_stream_message() {
        for t in 0..=0xFu32 {
            assert_eq!(Ump([t << 28, 0, 0, 0]).is_stream(), t == 0xF, "type {t:#x}");
        }
    }

    /// Only the JR Clock (status 1) and JR Timestamp (status 2) of type 0 are
    /// JR (M2-104 §7.2.2): not a NOOP, a Ticks Per Quarter Note or a Delta
    /// Clockstamp, nor the same status under another type.
    #[test]
    fn only_the_jr_utility_messages_are_jr() {
        for status in 0..=0xFu32 {
            assert_eq!(
                Ump([status << 20, 0, 0, 0]).is_jr(),
                status == 1 || status == 2,
                "status {status:#x}"
            );
            assert!(!Ump([(1 << 28) | (status << 20), 0, 0, 0]).is_jr());
        }
    }

    /// System Real Time is type 1 with a status byte of `0xF8` to `0xFF`
    /// (M2-104 §7.6): `0xF7` (End of Exclusive) is a System Common status, and
    /// the same byte under another type is not Real Time.
    #[test]
    fn system_real_time_is_type_1_status_f8_and_above() {
        let system = |status: u32| Ump([0x1000_0000 | (status << 16), 0, 0, 0]);
        assert!(!system(0xF7).is_system_real_time());
        assert!(system(0xF8).is_system_real_time());
        assert!(system(0xFF).is_system_real_time());
        assert!(!system(0xF1).is_system_real_time());
        assert!(!Ump([0x2000_0000 | (0xF8 << 16), 0, 0, 0]).is_system_real_time());
    }

    /// The header readers against packets written out from M2-104's
    /// layouts: Group in bits 27-24, Channel in 19-16 of a channel voice
    /// message.
    #[test]
    fn the_header_readers_follow_the_message_type() {
        // MIDI 2.0 Note On, group 5, channel 9; MIDI 1.0 CC, group 2,
        // channel 14.
        let m2 = Ump([0x4599_3C00, 0x8000_0000, 0, 0]);
        let m1 = Ump([0x22BE_0740, 0, 0, 0]);
        assert_eq!(m2.message_type(), MessageType::Midi2ChannelVoice);
        assert_eq!(
            m2.address(),
            Some(Address {
                group: MidiGroup::new(5).unwrap(),
                channel: MidiChannel::new(9).unwrap(),
            })
        );
        assert_eq!(m1.channel(), Some(MidiChannel::new(14).unwrap()));
        assert_eq!(m1.group(), Some(MidiGroup::new(2).unwrap()));
        // A System message has a Group and no Channel.
        let clock = Ump([0x13F8_0000, 0, 0, 0]);
        assert_eq!(clock.group(), Some(MidiGroup::new(3).unwrap()));
        assert_eq!(clock.address(), None);
        // Utility and UMP Stream are groupless; a reserved type has neither.
        for groupless in [Ump([0x0000_0000, 0, 0, 0]), Ump([0xF000_0000, 0, 0, 0])] {
            assert_eq!(groupless.group(), None);
            assert_eq!(groupless.channel(), None);
        }
        assert_eq!(Ump([0xE300_0000, 0, 0, 0]).group(), None);
        // Every type that has a Group reads it from bits 27-24.
        for mt in [0x1u32, 0x2, 0x3, 0x4, 0x5, 0xD] {
            let u = Ump([(mt << 28) | (0xA << 24), 0, 0, 0]);
            assert_eq!(u.group(), Some(MidiGroup::new(10).unwrap()), "type {mt:#x}");
        }
    }

    #[test]
    fn the_word_count_follows_the_message_type() {
        let want = [1, 1, 1, 2, 2, 4, 1, 1, 2, 2, 2, 3, 3, 4, 4, 4];
        for (mt, n) in want.into_iter().enumerate() {
            let u = Ump([((mt as u32) << 28) | 0x0123_4567, 1, 2, 3]);
            assert_eq!(u.words().len(), n, "message type {mt:#x}");
            assert_eq!(u.words(), &u.0[..n]);
        }
    }

    #[test]
    fn note_offs_are_recognised() {
        let m1 =
            |status: u32, vel: u32| Ump([0x2000_0000 | (status << 16) | (60 << 8) | vel, 0, 0, 0]);
        assert!(m1(0x80, 64).is_note_off());
        assert!(m1(0x90, 0).is_note_off());
        assert!(!m1(0x90, 64).is_note_off());
        assert!(!m1(0xa0, 0).is_note_off());
        assert!(Ump([0x4080_3c00, 0x8000_0000, 0, 0]).is_note_off());
        assert!(!Ump([0x4090_3c00, 0, 0, 0]).is_note_off());
        assert!(!Ump([0x4090_3c00, 0x8000_0000, 0, 0]).is_note_off());
        assert!(!Ump([0x1080_0000, 0, 0, 0]).is_note_off());
        assert!(!Ump([0; 4]).is_note_off());
    }

    #[test]
    fn it_is_four_words_and_castable() {
        assert_eq!(core::mem::size_of::<Ump>(), 16);
        let u = Ump([1, 2, 3, 4]);
        assert_eq!(bytemuck::bytes_of(&u).len(), 16);
        assert_eq!(bytemuck::cast::<Ump, [u32; 4]>(u), [1, 2, 3, 4]);
    }
}
