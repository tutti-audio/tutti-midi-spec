//! Merging two MIDI 1.0 streams into one output.
//!
//! A [`Merger`] takes the messages of two inputs and gives them back one at a time, in the
//! order the output should send them:
//!
//! - System Real Time messages go first, in the order they came in, so that clocks keep time.
//!   They may go inside the other input's System Exclusive message.
//! - Everything else goes in the order it came in, but a System Exclusive message is not
//!   broken by the other input.
//! - An All Notes Off does not end the other input's notes: see [`AllNotesOff`].
//! - A System Reset is not sent on, since a System Reset is never echoed (MIDI 1.0 Detailed
//!   Specification p. 33). In its place go Note Offs for the notes its input had on, but for
//!   those the other input has on too.
//!
//! Nothing else is lost: a full merger gives the message back.
//!
//! # Examples
//!
//! A clock goes ahead of a note that came in first:
//!
//! ```
//! use tutti_midi1::merge::{Input, Merger};
//! use tutti_midi1::system::{self, RealTime};
//! use tutti_midi1::channel_voice::{self, NoteNumber};
//! use tutti_midi1::{Message, MidiChannel, U7};
//!
//! let note = channel_voice::Message::note_on(NoteNumber::new(60).unwrap(), U7::MAX);
//! let note = Message::ChannelVoice(MidiChannel::MIN, note);
//! let clock = Message::System(system::Message::RealTime(RealTime::TimingClock));
//!
//! let mut merger = Merger::<16>::new();
//! merger.push(Input::First, note).unwrap();
//! merger.push(Input::Second, clock).unwrap();
//! assert_eq!(merger.pop(), Some(clock));
//! assert_eq!(merger.pop(), Some(note));
//! ```

use crate::channel_voice::{self, NoteNumber};
use crate::system;
use crate::{Message, MidiChannel, sysex};

/// One of a [`Merger`]'s two inputs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Input {
    /// The first input.
    First,
    /// The second input.
    Second,
}

impl Input {
    const fn index(self) -> usize {
        match self {
            Self::First => 0,
            Self::Second => 1,
        }
    }
}

/// What a [`Merger`] does with All Notes Off and the mode messages above it, controllers 123
/// to 127, which all end notes (MIDI 1.0 Detailed Specification p. A-4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum AllNotesOff {
    /// Pass them on.
    Pass,
    /// Leave one out when the other input has a note on in its channel, which it would end.
    #[default]
    Withhold,
    /// Leave them all out.
    Filter,
}

/// The merger had no room for this message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("the merger is full")]
pub struct Full(
    /// The message, to push again after a [`pop`](Merger::pop).
    pub Message,
);

/// A queue of at most `N`, each with its place in the order of arrival.
#[derive(Clone, Copy, Debug)]
struct Queue<const N: usize> {
    items: [Option<(u64, Message)>; N],
    first: usize,
    len: usize,
}

impl<const N: usize> Queue<N> {
    const EMPTY: Self = Self {
        items: [None; N],
        first: 0,
        len: 0,
    };

    fn push(&mut self, order: u64, message: Message) -> Result<(), Full> {
        if self.len == N {
            return Err(Full(message));
        }
        self.items[(self.first + self.len) % N] = Some((order, message));
        self.len += 1;
        Ok(())
    }

    fn front(&self) -> Option<(u64, Message)> {
        self.items.get(self.first).copied().flatten()
    }

    fn pop(&mut self) -> Option<Message> {
        let (_, message) = self.items.get_mut(self.first)?.take()?;
        self.first = (self.first + 1) % N;
        self.len -= 1;
        Some(message)
    }
}

/// Merges two streams into one, with room for `N` messages of each input and `N` Real Time
/// messages.
///
/// Push what comes in, then pop until it gives `None`. It allocates nothing.
///
/// While one input is inside a System Exclusive message, only its messages and Real Time come
/// out. If that input goes away, push [`End`](sysex::Byte::End) for it so that the other is
/// heard again.
///
/// # Examples
///
/// See the [module](self) docs.
#[derive(Clone, Debug)]
pub struct Merger<const N: usize> {
    policy: AllNotesOff,
    real_time: Queue<N>,
    inputs: [Queue<N>; 2],
    /// The notes each input has on, a bit each for each channel.
    notes: [[u128; 16]; 2],
    /// The input whose System Exclusive message is part way out.
    open: Option<usize>,
    /// The notes of each input that a System Reset of it has still to end, a bit a note.
    ending: [[u128; 16]; 2],
    /// For each input, the order of arrival of its last System Reset.
    reset_order: [u64; 2],
    order: u64,
    filtered: u64,
}

impl<const N: usize> Default for Merger<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> Merger<N> {
    /// Creates an empty merger that withholds conflicting All Notes Off.
    ///
    /// See the [module](self) docs for an example.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            policy: AllNotesOff::Withhold,
            real_time: Queue::EMPTY,
            inputs: [Queue::EMPTY; 2],
            notes: [[0; 16]; 2],
            open: None,
            ending: [[0; 16]; 2],
            reset_order: [0; 2],
            order: 0,
            filtered: 0,
        }
    }

    /// Sets what happens to All Notes Off.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::merge::{AllNotesOff, Merger};
    ///
    /// let mut merger = Merger::<8>::new();
    /// merger.set_all_notes_off(AllNotesOff::Filter);
    /// ```
    pub fn set_all_notes_off(&mut self, policy: AllNotesOff) {
        self.policy = policy;
    }

    /// Returns how many All Notes Off messages were left out.
    ///
    /// # Examples
    ///
    /// ```
    /// assert_eq!(tutti_midi1::merge::Merger::<8>::new().filtered(), 0);
    /// ```
    #[must_use]
    pub const fn filtered(&self) -> u64 {
        self.filtered
    }

    /// Takes a message that came in on `input`.
    ///
    /// # Errors
    ///
    /// Returns [`Full`] with the message when there is no room for it.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::Message;
    /// use tutti_midi1::merge::{Full, Input, Merger};
    /// use tutti_midi1::system;
    ///
    /// let tune = Message::System(system::Message::Common(system::Common::TuneRequest));
    /// let mut merger = Merger::<1>::new();
    /// assert_eq!(merger.push(Input::First, tune), Ok(()));
    /// assert_eq!(merger.push(Input::First, tune), Err(Full(tune)));
    /// ```
    pub fn push(&mut self, input: Input, message: Message) -> Result<(), Full> {
        let input = input.index();
        if message == Message::System(system::Message::RealTime(system::RealTime::Reset)) {
            self.reset(input);
            return Ok(());
        }
        if let Message::ChannelVoice(channel, voice) = message
            && ends_all_notes(voice)
        {
            let conflicts = match self.policy {
                AllNotesOff::Pass => false,
                AllNotesOff::Withhold => self.notes[1 - input][channel.index()] != 0,
                AllNotesOff::Filter => true,
            };
            if conflicts {
                self.filtered = self.filtered.saturating_add(1);
                return Ok(());
            }
        }
        let queue = match message {
            Message::System(system::Message::RealTime(_)) => &mut self.real_time,
            _ => &mut self.inputs[input],
        };
        queue.push(self.order, message)?;
        self.order += 1;
        self.track_notes(input, message);
        Ok(())
    }

    /// Returns the next message to send, or `None` when there is none, or only ones that wait
    /// for a System Exclusive message to end.
    ///
    /// # Examples
    ///
    /// See the [module](self) docs.
    pub fn pop(&mut self) -> Option<Message> {
        if let Some(message) = self.real_time.pop() {
            return Some(message);
        }
        if let Some(message) = self.pop_ended() {
            return Some(message);
        }
        let input = match self.open {
            Some(input) => input,
            None => match (self.inputs[0].front(), self.inputs[1].front()) {
                (Some(first), Some(second)) => usize::from(second.0 < first.0),
                (None, _) => 1,
                (_, None) => 0,
            },
        };
        let message = self.inputs[input].pop()?;
        // Any status but Real Time ends a System Exclusive message.
        self.open = matches!(
            message,
            Message::SysEx(sysex::Byte::Start | sysex::Byte::Data(_))
        )
        .then_some(input);
        Some(message)
    }

    /// Takes a System Reset from `input`, which room is never short for.
    fn reset(&mut self, input: usize) {
        for channel in 0..16 {
            self.ending[input][channel] |=
                self.notes[input][channel] & !self.notes[1 - input][channel];
            self.notes[input][channel] = 0;
        }
        self.reset_order[input] = self.order;
        self.order += 1;
    }

    /// Returns the next Note Off a System Reset left, once what its input sent before the
    /// reset has gone and no other input's System Exclusive message is open.
    fn pop_ended(&mut self) -> Option<Message> {
        for input in 0..2 {
            let waits = self.inputs[input]
                .front()
                .is_some_and(|(order, _)| order < self.reset_order[input]);
            if waits || self.open.is_some_and(|open| open != input) {
                continue;
            }
            for (channel, notes) in (0..).zip(&mut self.ending[input]) {
                if *notes == 0 {
                    continue;
                }
                let number = notes.trailing_zeros() as u8;
                *notes &= *notes - 1;
                let channel = MidiChannel::new(channel)?;
                let note = NoteNumber::new(number)?;
                self.open = None;
                return Some(Message::ChannelVoice(
                    channel,
                    channel_voice::Message::note_off_without_velocity(note),
                ));
            }
        }
        None
    }

    fn track_notes(&mut self, input: usize, message: Message) {
        if let Message::ChannelVoice(channel, voice) = message {
            let on = &mut self.notes[input][channel.index()];
            if let Some(note) = voice.started_note() {
                *on |= 1 << note.get();
            } else if let Some(note) = voice.ended_note() {
                *on &= !(1 << note.get());
            } else if ends_all_notes(voice) || is_all_sound_off(voice) {
                *on = 0;
            }
        }
    }
}

fn controller(voice: channel_voice::Message) -> Option<u8> {
    match voice {
        channel_voice::Message::ControlChange { controller, .. } => Some(controller.get()),
        _ => None,
    }
}

fn ends_all_notes(voice: channel_voice::Message) -> bool {
    matches!(controller(voice), Some(123..=127))
}

fn is_all_sound_off(voice: channel_voice::Message) -> bool {
    controller(voice) == Some(120)
}

#[cfg(test)]
mod tests;
