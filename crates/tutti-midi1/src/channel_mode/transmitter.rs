//! Which channel a transmitter sends each voice message on, by its mode (MIDI 1.0 p. 6 and
//! 22).

use core::num::NonZeroU8;

use crate::MidiChannel;
use crate::channel_voice::{Message, NoteNumber};

use super::Mode;

/// The most channels there are.
const CHANNELS: u8 = 16;

/// A note found no voice: in Mode 4, every channel of the transmitter plays one already, or a
/// note off names one that is on none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("no voice for this note")]
pub struct NoVoice;

/// A transmitter set to a mode: it puts each voice message on the channel the mode gives it.
///
/// In Modes 1 to 3 everything goes on the Basic Channel. In Mode 4 (Omni Off, Mono) each note
/// has a channel of its own, from the Basic Channel up, no more of them than the transmitter
/// has voices and none past 16.
///
/// # Examples
///
/// A four voice instrument on channel 3 in Mode 4 plays on channels 3 to 6:
///
/// ```
/// use core::num::NonZeroU8;
/// use tutti_midi1::{MidiChannel, U7};
/// use tutti_midi1::channel_mode::{Mode, Transmitter};
/// use tutti_midi1::channel_voice::{Message, NoteNumber};
///
/// let basic = MidiChannel::new(2).unwrap();
/// let mut transmitter = Transmitter::new(basic, Mode::OmniOffMono, NonZeroU8::new(4).unwrap());
/// let mut channels = Vec::new();
/// for key in [60, 64] {
///     let on = Message::note_on(NoteNumber::new(key).unwrap(), U7::MAX);
///     transmitter.send(on, |channel, _| channels.push(channel.get())).unwrap();
/// }
/// assert_eq!(channels, [2, 3]);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Transmitter {
    basic: MidiChannel,
    mode: Mode,
    voices: NonZeroU8,
    /// The note each channel from the Basic Channel plays, in Mode 4.
    notes: [Option<NoteNumber>; CHANNELS as usize],
}

impl Transmitter {
    /// Creates a transmitter on Basic Channel `basic` with `voices` voices.
    ///
    /// See [`Transmitter`](Transmitter#examples).
    #[must_use]
    pub const fn new(basic: MidiChannel, mode: Mode, voices: NonZeroU8) -> Self {
        Self {
            basic,
            mode,
            voices,
            notes: [None; CHANNELS as usize],
        }
    }

    /// Returns how many channels it sends voice messages on: 1, or in Mode 4 the voices that
    /// fit from the Basic Channel to 16.
    ///
    /// # Examples
    ///
    /// ```
    /// use core::num::NonZeroU8;
    /// use tutti_midi1::MidiChannel;
    /// use tutti_midi1::channel_mode::{Mode, Transmitter};
    ///
    /// let high = MidiChannel::new(14).unwrap();
    /// let transmitter = Transmitter::new(high, Mode::OmniOffMono, NonZeroU8::new(8).unwrap());
    /// assert_eq!(transmitter.channels(), 2);
    /// ```
    #[must_use]
    pub const fn channels(&self) -> u8 {
        if !matches!(self.mode, Mode::OmniOffMono) {
            return 1;
        }
        let left = CHANNELS - self.basic.get();
        if self.voices.get() < left {
            self.voices.get()
        } else {
            left
        }
    }

    /// Gives `emit` each channel `message` goes on, with it.
    ///
    /// In Mode 4 a Note On takes a free channel, its Note Off and Polyphonic Key Pressure go
    /// to the channel it has, and every other message goes to all the channels.
    ///
    /// # Errors
    ///
    /// Returns [`NoVoice`] for a note with no channel; nothing is sent then. See
    /// [`Transmitter`] for an example.
    pub fn send(
        &mut self,
        message: Message,
        mut emit: impl FnMut(MidiChannel, Message),
    ) -> Result<(), NoVoice> {
        let count = usize::from(self.channels());
        if !matches!(self.mode, Mode::OmniOffMono) {
            emit(self.basic, message);
            return Ok(());
        }
        let slot = if let Some(note) = message.started_note() {
            let free = self.notes[..count].iter().position(Option::is_none);
            let at = free.ok_or(NoVoice)?;
            self.notes[at] = Some(note);
            at
        } else if let Some(note) = message.ended_note() {
            let at = self.find_voice(note, count)?;
            self.notes[at] = None;
            at
        } else if let Message::PolyphonicKeyPressure { note, .. } = message {
            self.find_voice(note, count)?
        } else {
            for at in 0..count {
                emit(self.channel(at), message);
            }
            return Ok(());
        };
        emit(self.channel(slot), message);
        Ok(())
    }

    fn find_voice(&self, note: NoteNumber, count: usize) -> Result<usize, NoVoice> {
        self.notes[..count]
            .iter()
            .position(|&n| n == Some(note))
            .ok_or(NoVoice)
    }

    fn channel(&self, offset: usize) -> MidiChannel {
        // `at` is below `channels`, which ends at channel 16.
        MidiChannel::new(self.basic.get() + offset as u8).unwrap_or(self.basic)
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;
    use crate::U7;
    use crate::control_change::ControllerNumber;

    fn note(number: u8) -> NoteNumber {
        NoteNumber::new(number).unwrap()
    }

    fn note_on(number: u8) -> Message {
        Message::note_on(note(number), U7::MAX)
    }

    fn channels(transmitter: &mut Transmitter, message: Message) -> Result<Vec<u8>, NoVoice> {
        let mut out = Vec::new();
        transmitter.send(message, |channel, _| out.push(channel.get()))?;
        Ok(out)
    }

    fn new_transmitter(basic: u8, mode: Mode, voices: u8) -> Transmitter {
        Transmitter::new(
            MidiChannel::new(basic).unwrap(),
            mode,
            NonZeroU8::new(voices).unwrap(),
        )
    }

    /// MIDI 1.0 p. 6: in Modes 1 to 3 every voice message is on channel N.
    ///
    /// Spec: m1/p.7#4
    #[test]
    fn modes_one_to_three_send_on_the_basic_channel() {
        for mode in [Mode::OmniOnPoly, Mode::OmniOnMono, Mode::OmniOffPoly] {
            let mut transmitter = new_transmitter(4, mode, 8);
            for message in [
                note_on(60),
                note_on(62),
                Message::control_change(ControllerNumber::DAMPER_PEDAL, U7::MIN),
            ] {
                assert_eq!(
                    channels(&mut transmitter, message),
                    Ok(alloc::vec![4]),
                    "{mode:?}"
                );
            }
        }
    }

    /// MIDI 1.0 p. 22: in Mode 4 each voice has its own channel from N up, as many as the
    /// transmitter has voices and none past 16; further notes are ignored.
    ///
    /// Spec: m1/tx/mode4-channels, m1/tx/mode4-voice-limit, m1/tx/mode4-no-channel-above-16
    #[test]
    fn mode_four_gives_each_voice_a_channel_up_to_16() {
        let mut transmitter = new_transmitter(2, Mode::OmniOffMono, 4);
        for (key, channel) in [(60, 2), (61, 3), (62, 4), (63, 5)] {
            assert_eq!(
                channels(&mut transmitter, note_on(key)),
                Ok(alloc::vec![channel])
            );
        }
        assert_eq!(channels(&mut transmitter, note_on(64)), Err(NoVoice));
        // A note off frees its channel; a controller reaches every voice.
        let off = Message::note_off(note(61), U7::new(64).unwrap());
        assert_eq!(channels(&mut transmitter, off), Ok(alloc::vec![3]));
        assert_eq!(channels(&mut transmitter, note_on(64)), Ok(alloc::vec![3]));
        let damper = Message::control_change(ControllerNumber::DAMPER_PEDAL, U7::MAX);
        assert_eq!(
            channels(&mut transmitter, damper),
            Ok(alloc::vec![2, 3, 4, 5])
        );

        let mut high = new_transmitter(14, Mode::OmniOffMono, 16);
        assert_eq!(channels(&mut high, note_on(1)), Ok(alloc::vec![14]));
        assert_eq!(channels(&mut high, note_on(2)), Ok(alloc::vec![15]));
        assert_eq!(channels(&mut high, note_on(3)), Err(NoVoice));
    }
}
