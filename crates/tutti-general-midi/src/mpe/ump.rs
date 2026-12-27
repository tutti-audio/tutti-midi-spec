//! A whole UMP packet at a time: one match of the kinds a receiver reads, for the receiver and
//! for the record of what one was sent.

use tutti_ump::Ump;
use tutti_universal_sysex::Addressed;
use tutti_universal_sysex::universal::{Packet, Reader};

use super::{Checkpoint, Layout, NoteData, Receiver, midi1};

/// What [`Receiver::receive_ump`] took of a packet.
#[derive(Clone, Copy, Debug, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "a Universal message is returned by value, as universal::Reader returns it"
)]
pub enum Taken<Id> {
    /// Nothing: a packet of another Group, a part of a message, or a kind a receiver has no
    /// use for.
    Nothing,
    /// A MIDI 1.0 or 2.0 channel voice message, and the note it started or ended, as
    /// [`Receiver::receive`] returns it.
    ChannelVoice(Option<Id>),
    /// A Universal System Exclusive message for this device.
    Universal {
        /// The message.
        heard: Addressed,
        /// What to send back, if it asked for something, as
        /// [`Receiver::receive_universal`] returns it.
        reply: Option<Addressed>,
    },
    /// A System Reset, which put the receiver and the reader back to their starts.
    SystemReset,
}

impl<Id: Copy + Eq + core::hash::Hash, L: Layout> Receiver<Id, L> {
    /// Reads one packet of the Group of `reader`: a MIDI 1.0 channel voice message through
    /// [`translate`](Self::translate), a MIDI 2.0 one as [`receive`](Self::receive) does, a
    /// Universal message through `reader` as
    /// [`receive_universal`](Self::receive_universal) does, and a System Reset as
    /// [`system_reset`](Self::system_reset) does, which also throws away what `reader` has
    /// half received.
    ///
    /// Keep one reader for each Group you read, apart from the receiver: it says which Group
    /// and which Device ID are yours. `id` and `choose` are as in [`receive`](Self::receive).
    /// Take the events after each call, as after any other.
    ///
    /// Active Sensing needs the time of each packet, which this call is not given: time it
    /// with [`tutti_midi1::active_sensing::Monitor`].
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::mpe::{Receiver, Taken};
    /// use tutti_universal_sysex::universal::Reader;
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::Config;
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice};
    /// # use tutti_ump::{Group, Message, Ump};
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::DeviceId;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(16).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// let mut receiver = <Receiver<u32>>::new(Group::MIN, config);
    /// let mut reader = Reader::new(Group::MIN, DeviceId::DEFAULT);
    /// let key = channel_voice::NoteNumber::new(60).unwrap();
    /// let on = channel_voice::Message::note_on(key, U7::MAX);
    /// let packet: Ump = Message::midi1(MidiChannel::MIN, on).into();
    /// let taken = receiver.receive_ump(&mut reader, packet, 1, |_| None);
    /// assert_eq!(taken, Taken::ChannelVoice(Some(1)));
    /// assert!(receiver.next_event().is_some());
    /// ```
    pub fn receive_ump(
        &mut self,
        reader: &mut Reader,
        ump: Ump,
        id: Id,
        choose: impl FnOnce(midi1::KeysDown<'_, Id, NoteData>) -> Option<Id>,
    ) -> Taken<Id> {
        self.begin();
        match reader.read_packet(ump) {
            None => Taken::Nothing,
            Some(Packet::Midi1(channel, message)) => match self.translate(channel, message) {
                Some(voice) => Taken::ChannelVoice(self.receive(channel, voice, id, choose)),
                None => Taken::ChannelVoice(None),
            },
            Some(Packet::Midi2(channel, message)) => {
                Taken::ChannelVoice(self.receive(channel, message, id, choose))
            }
            Some(Packet::Universal(&heard)) => Taken::Universal {
                heard,
                reply: self.receive_universal(heard),
            },
            Some(Packet::SystemReset) => {
                self.system_reset();
                Taken::SystemReset
            }
        }
    }
}

impl<L: Layout> Checkpoint<L> {
    /// Records one packet the target was sent, of the Group of `reader`: what
    /// [`Receiver::receive_ump`] reads, the target's System Reset included
    /// ([`reset`](Self::reset)). Keep one reader for each target.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::mpe::Checkpoint;
    /// use tutti_universal_sysex::universal::Reader;
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::Config;
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice};
    /// # use tutti_ump::{Group, Message};
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::DeviceId;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(16).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// let mut sent = <Checkpoint>::new(config);
    /// let mut reader = Reader::new(Group::MIN, DeviceId::DEFAULT);
    /// let volume = channel_voice::Message::ControlChange {
    ///     controller: tutti_midi1::control_change::ControllerNumber::CHANNEL_VOLUME,
    ///     value: U7::MIN,
    /// };
    /// sent.record_sent_ump(&mut reader, Message::midi1(MidiChannel::MIN, volume).into());
    /// ```
    pub fn record_sent_ump(&mut self, reader: &mut Reader, ump: Ump) {
        match reader.read_packet(ump) {
            None => {}
            Some(Packet::Midi1(channel, message)) => {
                if let Some(voice) = self.translate(channel, message) {
                    self.record_sent(channel, voice);
                }
            }
            Some(Packet::Midi2(channel, message)) => self.record_sent(channel, message),
            Some(Packet::Universal(heard)) => self.record_sent_universal(heard),
            Some(Packet::SystemReset) => self.reset(),
        }
    }
}
