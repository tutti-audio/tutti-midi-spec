//! Key-Based Instrument Control (CA-023): the controller values of single keys.

use tutti_midi_receiver::{Program, ValuePool};
use tutti_midi_set::Set;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::midi2::ControlValue;
use tutti_units::{Losses, Unit};

use super::Receiver;
use crate::key_based_instrument_control::{self as key_based, Control, ControllerNumber};

const KEYS: usize = 128;

/// How many values of single keys a [`Receiver`] has room for, over all channels and keys.
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::receiver::KeyValueCapacity;
///
/// assert_eq!(KeyValueCapacity::DEFAULT.get(), 512);
/// assert_eq!(KeyValueCapacity::new(0), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(min = 1, max = 65_535))]
pub struct KeyValueCapacity(u16);

impl KeyValueCapacity {
    /// Room for 512 values, as four drums' controls on each of 16 channels and twice over.
    pub const DEFAULT: Self = Self::new(512).unwrap();
}

/// The pool of the values: one list for each (channel, key).
pub(super) fn pool(capacity: KeyValueCapacity) -> ValuePool {
    ValuePool::new(16 * KEYS, capacity.get())
}

fn owner(channel: MidiChannel, key: NoteNumber) -> usize {
    channel.index() * KEYS + usize::from(key.get())
}

/// A value as the pool keeps it, which is the message's own 7 bits.
fn read(id: u16, value: ControlValue) -> Option<Control> {
    let controller = u8::try_from(id).ok().and_then(ControllerNumber::new)?;
    Some(Control {
        controller,
        value: value.to_u7(),
    })
}

impl<Id: Copy + Eq + core::hash::Hash> Receiver<Id> {
    /// Returns what a Key-Based Instrument Control message last gave `controller` of `key` on
    /// `channel`: `None` while it has the instrument's own, and on a channel
    /// [not keyed](Self::set_keyed_channels).
    ///
    /// # Examples
    ///
    /// Give one drum its own pan:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::{MidiChannel, U7, receiver as midi1};
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_ump::Group;
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// use tutti_midi1::channel_voice::NoteNumber;
    /// use tutti_universal_sysex::key_based_instrument_control::{
    ///     Control, ControllerNumber, Message,
    /// };
    /// use tutti_universal_sysex::universal::RealTime;
    /// use tutti_universal_sysex::{Addressed, Recipient, Universal};
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// # let channel = MidiChannel::new(9).unwrap();
    ///
    /// let key = NoteNumber::new(36).unwrap();
    /// let pan = Control { controller: ControllerNumber::PAN, value: U7::MIN };
    /// let message = Message::new(channel, key).with_control(pan).unwrap();
    /// receiver.receive_universal(Addressed {
    ///     device_id: Recipient::AllCall,
    ///     message: Universal::RealTime(RealTime::KeyBasedInstrumentControl(message)),
    /// });
    /// assert_eq!(receiver.key_value(channel, key, ControllerNumber::PAN), Some(U7::MIN));
    /// assert_eq!(receiver.key_values(channel, key).collect::<Vec<_>>(), [pan]);
    /// assert!(receiver.take_changes().keys.contains(channel));
    /// ```
    #[must_use]
    pub fn key_value(
        &self,
        channel: MidiChannel,
        key: NoteNumber,
        controller: ControllerNumber,
    ) -> Option<U7> {
        if !self.keyed.contains(channel) {
            return None;
        }
        let value = self
            .keys
            .get(owner(channel, key), u16::from(controller.get()))?;
        Some(value.to_u7())
    }

    /// Returns every value given to `key` on `channel`, in the order of the controller numbers.
    ///
    /// See the example on [`key_value`](Self::key_value).
    pub fn key_values(
        &self,
        channel: MidiChannel,
        key: NoteNumber,
    ) -> impl Iterator<Item = Control> + '_ {
        self.keyed
            .contains(channel)
            .then(|| self.keys.iter(owner(channel, key)))
            .into_iter()
            .flatten()
            .filter_map(|(id, value)| read(id, value))
    }

    /// Sets which channels take a Key-Based Instrument Control message: all of them at first.
    ///
    /// General MIDI 2 has its rhythm channels take it alone (section 4.8). What a channel was
    /// given stays and returns with it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::{MidiChannel, receiver as midi1};
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_ump::Group;
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// use tutti_midi_set::Set;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    ///
    /// let drums = Set::from([MidiChannel::new(9).unwrap()]);
    /// receiver.set_keyed_channels(drums);
    /// assert_eq!(receiver.keyed_channels(), drums);
    /// ```
    pub fn set_keyed_channels(&mut self, channels: Set<MidiChannel>) {
        self.begin();
        for channel in MidiChannel::all() {
            if self.keyed.contains(channel) != channels.contains(channel) {
                self.changes.keys.insert(channel);
            }
        }
        self.keyed = channels;
    }

    /// Returns the channels [`set_keyed_channels`](Self::set_keyed_channels) set.
    ///
    /// See the example on [`set_keyed_channels`](Self::set_keyed_channels).
    #[must_use]
    pub fn keyed_channels(&self) -> Set<MidiChannel> {
        self.keyed
    }

    pub(super) fn apply_key_based(&mut self, message: &key_based::Message) {
        if !self.keyed.contains(message.channel) {
            return;
        }
        self.told.unsure_keys[message.channel.index()].remove(message.key);
        let owner = owner(message.channel, message.key);
        for control in message.controls() {
            let id = u16::from(control.controller.get());
            if self.keys.insert(owner, id, control.value.into()) {
                self.changes.keys.insert(message.channel);
            } else {
                self.refused_key_values += Losses::refused(1);
            }
        }
    }

    /// Forgets every Key-Based Instrument Control value of `channel`, as a Program Change does:
    /// for a channel whose instrument changes another way.
    pub fn clear_key_values(&mut self, channel: MidiChannel) {
        if self.has_key_values(channel) {
            self.changes.keys.insert(channel);
        }
        self.clear_keys(channel);
    }

    /// Returns whether any key of `channel` has a value of its own, keyed or not: without
    /// reading each key's [`key_values`](Self::key_values).
    #[must_use]
    pub fn has_key_values(&self, channel: MidiChannel) -> bool {
        (channel.index() * KEYS..(channel.index() + 1) * KEYS)
            .any(|owner| self.keys.iter(owner).next().is_some())
    }

    pub(super) fn clear_keys(&mut self, channel: MidiChannel) {
        for owner in channel.index() * KEYS..(channel.index() + 1) * KEYS {
            self.keys.clear(owner);
        }
    }

    pub(super) fn copy_keys(&mut self, from: MidiChannel, to: MidiChannel) {
        for key in 0..KEYS {
            let refused = self
                .keys
                .copy_owner(from.index() * KEYS + key, to.index() * KEYS + key);
            self.refused_key_values += Losses::lost(refused);
        }
    }

    pub(super) fn program(&self, channel: MidiChannel) -> Option<Program> {
        self.channel_voice.channel(channel).program()
    }

    /// Returns the keys of `channel` to the instrument's own where its sound set is another than
    /// `before` (CA-023). Says whether that took a value away.
    pub(super) fn follow_program(&mut self, channel: MidiChannel, before: Option<Program>) -> bool {
        if self.program(channel) == before {
            return false;
        }
        let had = self.has_key_values(channel);
        self.clear_keys(channel);
        had
    }
}
