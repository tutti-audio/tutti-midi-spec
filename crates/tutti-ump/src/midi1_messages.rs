//! A message as the MIDI 1.0 messages it stands for.

use tutti_midi1::data_format::Bytes;

use crate::translation::{Translation, Untranslatable};
use crate::{Group, Message, byte_stream, midi2, soundfont_nrpn};

/// The MIDI 1.0 messages one message stands for, in the order to send them: at most
/// [`MAX`](Self::MAX).
///
/// Each is a [`Message`] of the MIDI 1.0 Protocol or a System message, on the Group of the
/// original, so it goes out as a packet with `Ump::from`. It holds them inline and allocates
/// nothing. See [`Message::to_midi1_messages`].
#[derive(Clone, Debug)]
pub struct Midi1Messages {
    messages: [Option<Message>; Midi1Messages::MAX],
    next: usize,
    len: usize,
}

impl Midi1Messages {
    /// The most messages one message stands for: the five of a SoundFont generator.
    ///
    /// Size an output buffer with it. Without
    /// [`to_midi1_soundfont`](Message::to_midi1_soundfont) the most is four (M2-104 D.2.3).
    pub const MAX: usize = 5;

    fn new() -> Self {
        Self {
            messages: [None; Self::MAX],
            next: 0,
            len: 0,
        }
    }

    fn push(&mut self, group: Group, bytes: &Bytes) {
        // Every list here is at most `MAX` long, and the translation writes whole messages.
        if let (Some(slot), Some(message)) = (
            self.messages.get_mut(self.len),
            byte_stream::parse_exact(group, bytes.as_slice()),
        ) {
            *slot = Some(message);
            self.len += 1;
        }
    }
}

impl Iterator for Midi1Messages {
    type Item = Message;

    fn next(&mut self) -> Option<Message> {
        let message = self.messages.get(self.next).copied().flatten()?;
        self.next += 1;
        Some(message)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let left = self.len - self.next;
        (left, Some(left))
    }
}

impl ExactSizeIterator for Midi1Messages {}

impl Message {
    /// Returns the MIDI 1.0 messages this message stands for (M2-104 Appendix D.2).
    ///
    /// It is [`to_midi1`](Self::to_midi1) for an output that takes packets rather than bytes,
    /// with the same rules and errors.
    ///
    /// # Errors
    ///
    /// Returns [`Untranslatable`] for a message with no MIDI 1.0 form.
    ///
    /// # Examples
    ///
    /// A program from a bank is three packets:
    ///
    /// ```
    /// use tutti_ump::midi1::{MidiChannel, U7};
    /// use tutti_ump::midi2::{Bank, ChannelVoice};
    /// use tutti_ump::translation::Translation;
    /// use tutti_ump::{Message, Ump};
    ///
    /// let bank = Bank { msb: U7::new(3).unwrap(), lsb: U7::new(4).unwrap() };
    /// let program = ChannelVoice::ProgramChange { program: U7::new(9).unwrap(), bank: Some(bank) };
    /// let sent: Vec<u32> = Message::midi2(MidiChannel::MIN, program)
    ///     .to_midi1_messages(Translation::Default)
    ///     .unwrap()
    ///     .map(|message| Ump::from(message).words()[0])
    ///     .collect();
    /// assert_eq!(sent, [0x20B0_0003, 0x20B0_2004, 0x20C0_0900]);
    /// ```
    pub fn to_midi1_messages(self, extremes: Translation) -> Result<Midi1Messages, Untranslatable> {
        let mut messages = Midi1Messages::new();
        let group = self.group().unwrap_or(Group::MIN);
        for bytes in self.to_midi1(extremes)? {
            messages.push(group, &bytes);
        }
        Ok(messages)
    }

    /// Returns the MIDI 1.0 messages for a SoundFont synthesizer.
    ///
    /// An Assignable Controller of bank 120 below index 100 is a SoundFont generator. SoundFont
    /// 2.04 section 9.6 reads it as five Control Changes: the bank, the index twice, then Data
    /// Entry LSB before MSB. Every other message is as
    /// [`to_midi1_messages`](Self::to_midi1_messages) gives it.
    ///
    /// # Errors
    ///
    /// Returns [`Untranslatable`] for a message with no MIDI 1.0 form.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::midi1::{MidiChannel, U7, parameter_number::Nrpn};
    /// use tutti_ump::midi2::{ChannelVoice, ControlValue};
    /// use tutti_ump::translation::Translation;
    /// use tutti_ump::Message;
    ///
    /// let generator = ChannelVoice::AssignableController {
    ///     controller: Nrpn::new(U7::new(120).unwrap(), U7::new(8).unwrap()),
    ///     value: ControlValue::CENTER,
    /// };
    /// let sent = Message::midi2(MidiChannel::MIN, generator)
    ///     .to_midi1_soundfont(Translation::Default)
    ///     .unwrap();
    /// assert_eq!(sent.len(), 5);
    /// ```
    pub fn to_midi1_soundfont(
        self,
        extremes: Translation,
    ) -> Result<Midi1Messages, Untranslatable> {
        if let Message::Midi2ChannelVoice(
            address,
            midi2::ChannelVoice::AssignableController { controller, value },
        ) = self
            && controller.bank() == soundfont_nrpn::BANK
            && let Some(changes) = soundfont_nrpn::control_changes(controller.index(), value)
        {
            let mut messages = Midi1Messages::new();
            for (number, value) in changes {
                let change = tutti_midi1::channel_voice::Message::control_change(number, value);
                messages.push(address.group, &change.to_bytes(address.channel));
            }
            return Ok(messages);
        }
        self.to_midi1_messages(extremes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::midi2::{ChannelVoice, ControlValue, Velocity};
    use crate::{Address, Ump};
    use tutti_midi1::channel_voice::{self, NoteNumber};
    use tutti_midi1::parameter_number::Nrpn;
    use tutti_midi1::{MidiChannel, U7};

    fn words(messages: Midi1Messages) -> Vec<u32> {
        messages
            .map(|message| Ump::from(message).words()[0])
            .collect()
    }

    fn address() -> Address {
        Address {
            group: Group::new(2).unwrap(),
            channel: MidiChannel::new(1).unwrap(),
        }
    }

    fn generator(index: u8) -> Message {
        Message::midi2(
            address(),
            ChannelVoice::AssignableController {
                controller: Nrpn::new(U7::new(120).unwrap(), U7::new(index).unwrap()),
                value: ControlValue::new(0x8000_0000),
            },
        )
    }

    /// M2-104 D.2.3: CC 99, 98, 6, 38 on the Group and channel of the original; a Note On with
    /// more than 7 bits of velocity is the CC 88 prefix and the note (D.2.1).
    #[test]
    fn the_messages_are_those_of_appendix_d_on_the_same_group() {
        let plain = generator(8)
            .to_midi1_messages(Translation::Default)
            .unwrap();
        assert_eq!(plain.len(), 4);
        assert_eq!(
            words(plain),
            [0x22B1_6378, 0x22B1_6208, 0x22B1_0640, 0x22B1_2600]
        );
        let note = NoteNumber::new(60).unwrap();
        let loud = Message::midi2(
            address(),
            ChannelVoice::note_on(note, Velocity::new(0x8004)),
        );
        assert_eq!(
            words(loud.to_midi1_messages(Translation::Default).unwrap()),
            [0x22B1_5801, 0x2291_3C40]
        );
    }

    /// SoundFont 2.04 section 9.6: NRPN MSB 120, the LSB twice, Data Entry LSB, then MSB; only
    /// below index 100, the generators one NRPN LSB chooses.
    #[test]
    fn a_soundfont_generator_is_five_messages() {
        let sent = generator(8)
            .to_midi1_soundfont(Translation::Default)
            .unwrap();
        assert_eq!(sent.len(), Midi1Messages::MAX);
        assert_eq!(
            words(sent),
            [
                0x22B1_6378,
                0x22B1_6208,
                0x22B1_6208,
                0x22B1_2600,
                0x22B1_0640
            ]
        );
        let past = generator(100)
            .to_midi1_soundfont(Translation::Default)
            .unwrap();
        assert_eq!(past.len(), 4);
    }

    /// M2-104 Appendix D.2: a per-note message has no MIDI 1.0 form; a MIDI 1.0 message stays.
    #[test]
    fn what_has_no_form_is_refused_and_midi1_passes() {
        let note = NoteNumber::new(60).unwrap();
        let bend = Message::midi2(
            address(),
            ChannelVoice::PerNotePitchBend {
                note,
                value: crate::midi2::BendValue::new(0),
            },
        );
        assert_eq!(
            bend.to_midi1_messages(Translation::Default).err(),
            Some(Untranslatable::PerNote)
        );
        let off = Message::midi1(address(), channel_voice::Message::note_off(note, U7::MIN));
        assert_eq!(
            off.to_midi1_messages(Translation::Default)
                .unwrap()
                .collect::<Vec<_>>(),
            [off]
        );
    }
}
