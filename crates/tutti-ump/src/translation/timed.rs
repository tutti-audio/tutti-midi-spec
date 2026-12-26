//! A [`Translator`] that sends a Data Entry MSB whose LSB does not come.

use core::time::Duration;

use super::Translator;
use crate::{Address, Group, Message, Ump};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::{Instant, MidiChannel, channel_voice};
use tutti_units::Losses;

/// A [`Translator`] with the short timeout M2-104 Appendix D.3.3 suggests.
///
/// Many MIDI 1.0 devices send no Data Entry LSB (CC 38), so a setting's MSB (CC 6) would wait for
/// the next message about another setting. This translator sends it once the timeout has passed
/// with no LSB. It reads no clock: you pass each packet's time to [`push`](Self::push), ask
/// [`deadline`](Self::deadline) when to wake, and call [`on_timeout`](Self::on_timeout) then.
/// It allocates nothing.
///
/// # Examples
///
/// ```
/// use core::time::Duration;
/// use tutti_ump::midi1::{Instant, MidiChannel, U7, channel_voice};
/// use tutti_ump::midi1::control_change::ControllerNumber;
/// use tutti_ump::translation::TimedTranslator;
/// use tutti_ump::{Address, Group, Message, Ump};
///
/// let address = Address { group: Group::MIN, channel: MidiChannel::MIN };
/// let mut translator = TimedTranslator::new(Duration::from_millis(5));
/// let now = Instant::from_micros(1_000);
/// for (controller, value) in [
///     (ControllerNumber::RPN_MSB, 0),
///     (ControllerNumber::RPN_LSB, 0),
///     (ControllerNumber::DATA_ENTRY_MSB, 12),
/// ] {
///     let change = channel_voice::Message::control_change(controller, U7::new(value).unwrap());
///     let packet = Ump::from(Message::Midi1ChannelVoice(address, change));
///     assert_eq!(translator.push(packet, now), None);
/// }
/// let due = translator.deadline().unwrap();
/// assert_eq!(due, Instant::from_micros(6_000));
///
/// let mut out = Vec::new();
/// translator.on_timeout(due, &mut out);
/// assert_eq!(out.len(), 1);
/// assert_eq!(translator.deadline(), None);
/// ```
#[derive(Clone, Debug)]
pub struct TimedTranslator {
    translator: Translator,
    timeout: Duration,
    /// When each channel's waiting MSB is sent; read only where one waits.
    due: [[Instant; 16]; 16],
}

impl TimedTranslator {
    /// Creates a translator that keeps a Data Entry MSB for `timeout` at most.
    ///
    /// See the [type's example](Self#examples).
    #[must_use]
    pub const fn new(timeout: Duration) -> Self {
        Self {
            translator: Translator::new(),
            timeout,
            due: [[Instant::from_micros(0); 16]; 16],
        }
    }

    /// Converts one packet that arrived at `now`, as [`Translator::push`] does.
    ///
    /// A Data Entry MSB that is kept back starts its timeout anew. A packet does not send what
    /// is due: call [`on_timeout`](Self::on_timeout) for that, before pushing a packet that
    /// arrived at or after the [`deadline`](Self::deadline).
    ///
    /// See the [type's example](Self#examples).
    #[must_use = "the translation is the returned packet"]
    pub fn push(&mut self, ump: Ump, now: Instant) -> Option<Ump> {
        let sent = self.translator.push(ump);
        if let Ok(Message::Midi1ChannelVoice(address, voice)) = ump.decode()
            && matches!(
                voice,
                channel_voice::Message::ControlChange {
                    controller: ControllerNumber::DATA_ENTRY_MSB,
                    ..
                }
            )
        {
            self.due[address.group.index()][address.channel.index()] = now
                .checked_add(self.timeout)
                .unwrap_or(Instant::from_micros(u64::MAX));
        }
        sent
    }

    /// Returns the earliest time a kept MSB is due, or `None` while none is kept.
    ///
    /// See the [type's example](Self#examples).
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        self.waiting()
            .map(|address| self.due[address.group.index()][address.channel.index()])
            .min()
    }

    /// Sends every kept MSB whose time has come by `now`, each with an LSB of 0.
    ///
    /// See the [type's example](Self#examples).
    pub fn on_timeout(&mut self, now: Instant, out: &mut impl Extend<Ump>) {
        for group in Group::all() {
            for channel in MidiChannel::all() {
                let address = Address { group, channel };
                if self.due[group.index()][channel.index()] <= now
                    && self.translator.is_msb_waiting(address)
                {
                    out.extend(self.translator.flush_channel(address));
                }
            }
        }
    }

    /// The channels that keep an MSB back.
    fn waiting(&self) -> impl Iterator<Item = Address> + '_ {
        Group::all()
            .flat_map(|group| MidiChannel::all().map(move |channel| Address { group, channel }))
            .filter(|&address| self.translator.is_msb_waiting(address))
    }

    /// Sends what is kept back, due or not, as [`Translator::flush`] does.
    ///
    /// # Examples
    ///
    /// See [`Translator::flush`].
    pub fn flush(&mut self, out: &mut impl Extend<Ump>) {
        self.translator.flush(out);
    }

    /// Forgets the sixteen channels of `group`, as [`Translator::reset_group`] does.
    ///
    /// # Examples
    ///
    /// See [`Translator::reset_group`].
    pub fn reset_group(&mut self, group: Group) {
        self.translator.reset_group(group);
    }

    /// Returns how many kept-back Data Entry messages were discarded
    /// ([`Translator::losses`]).
    ///
    /// # Examples
    ///
    /// See [`Translator::losses`].
    #[must_use]
    pub const fn losses(&self) -> Losses {
        self.translator.losses()
    }

    /// Returns the translator, to read what is selected.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::time::Duration;
    /// # use tutti_ump::midi1::MidiChannel;
    /// # use tutti_ump::translation::TimedTranslator;
    /// # use tutti_ump::{Address, Group};
    /// let translator = TimedTranslator::new(Duration::from_millis(5));
    /// let address = Address { group: Group::MIN, channel: MidiChannel::MIN };
    /// assert_eq!(translator.translator().selected_registered(address), None);
    /// ```
    #[must_use]
    pub const fn translator(&self) -> &Translator {
        &self.translator
    }
}
