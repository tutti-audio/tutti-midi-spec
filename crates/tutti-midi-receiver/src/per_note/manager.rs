//! What a channel with a Manager Channel adds to its notes (M1-100).
//!
//! The receiver gives the state each channel's [`Reading`] after every call that may have moved
//! it; the state combines a note's own channel with the Manager Channel, and keeps for a note
//! what its own channel had at its Note Off.

use tutti_midi1::MidiChannel;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_ump::Address;
use tutti_ump::midi2::{ControlValue, RegisteredPerNoteController};
use tutti_units::{Normalized, RoundFrom, Semitones};

use super::{
    CHANNELS, Entry, KEYS, NoteControl, NoteEvent, PRESSURE_ID, PerNoteState, per_note_bend,
    pitch_control,
};

/// The three values of one channel that a note takes from its channel and its Manager Channel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Part {
    /// The Pitch Bend over its sensitivity.
    pub(crate) bend: Semitones,
    /// The Channel Pressure.
    pub(crate) pressure: ControlValue,
    /// Control Change 74.
    pub(crate) timbre: ControlValue,
    /// Where a routed Control Change 74 is.
    pub(crate) position: ControlValue,
}

impl Part {
    /// What adds nothing.
    const REST: Self = Self {
        bend: Semitones::new(0.0),
        pressure: ControlValue::MIN,
        timbre: ControlValue::CENTER,
        position: ControlValue::CENTER,
    };
}

/// One channel as its notes and, for a Manager Channel, its Member Channels' notes read it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Reading {
    pub(crate) part: Part,
    /// The Pitch Control of the channel's routing of Channel Pressure, at full pressure.
    pub(crate) pressure_at_full: Semitones,
    /// The Pitch Control of its routing of Control Change 74, at full position.
    pub(crate) timbre_at_full: Semitones,
}

impl Reading {
    pub(crate) const REST: Self = Self {
        part: Part::REST,
        pressure_at_full: Semitones::new(0.0),
        timbre_at_full: Semitones::new(0.0),
    };
}

/// What a note of a channel with a Manager Channel has of the two.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Combined {
    /// Everything of the two channels that bends the note.
    pub(crate) pitch: Semitones,
    pub(crate) pressure: ControlValue,
    pub(crate) timbre: ControlValue,
    pub(crate) position: ControlValue,
}

/// The Manager Channel of each channel of the first Group, and what each channel reads.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Managers {
    of: [Option<MidiChannel>; CHANNELS],
    readings: [Reading; CHANNELS],
}

impl Managers {
    pub(crate) const NONE: Self = Self {
        of: [None; CHANNELS],
        readings: [Reading::REST; CHANNELS],
    };

    pub(crate) fn of(&self, channel: usize) -> Option<MidiChannel> {
        self.of.get(channel).copied().flatten()
    }

    pub(crate) fn set(&mut self, channel: usize, manager: Option<MidiChannel>) {
        if let Some(of) = self.of.get_mut(channel) {
            *of = manager;
        }
    }

    pub(crate) fn any(&self) -> bool {
        self.of.iter().any(Option::is_some)
    }

    /// Whether `channel` has a Manager Channel other than itself.
    fn is_member(&self, channel: usize) -> bool {
        self.of(channel)
            .is_some_and(|manager| manager.index() != channel)
    }

    /// What a note of `channel` has, given what its own channel had at its Note Off.
    ///
    /// The bends add (M1-100 Appendix C.1). M1-100 leaves the other two to the maker: the
    /// pressure is the larger of the two (Appendix D, Max), and Control Change 74 of the
    /// Manager Channel is an offset from the centre (Appendix D, Add).
    pub(crate) fn combined(&self, channel: usize, kept: Option<Part>) -> Option<Combined> {
        let manager = self.of(channel)?.index();
        let own = if manager == channel {
            Part::REST
        } else {
            kept.unwrap_or(self.readings.get(channel)?.part)
        };
        let managed = self.readings.get(manager)?.part;
        let routing = self.readings.get(channel)?;
        let pressure = own.pressure.max(managed.pressure);
        let position = offset_from_center(own.position, managed.position);
        let pitch = own.bend
            + managed.bend
            + routing.pressure_at_full * Normalized::round_from(pressure).get()
            + routing.timbre_at_full * Normalized::round_from(position).get();
        Some(Combined {
            pitch,
            pressure,
            timbre: offset_from_center(own.timbre, managed.timbre),
            position,
        })
    }
}

/// `value` moved as far as `offset` is from the centre.
fn offset_from_center(value: ControlValue, offset: ControlValue) -> ControlValue {
    let offset = i64::from(offset.get()) - i64::from(ControlValue::CENTER.get());
    // A word is less than 2^31 either side of the centre.
    value.saturating_add_signed(i32::try_from(offset).unwrap_or(i32::MAX))
}

impl<Id: Copy + Eq> PerNoteState<Id> {
    /// What the channel of slot `at` and its Manager Channel give `entry`.
    pub(super) fn combined(&self, at: usize, entry: &Entry<Id>) -> Option<Combined> {
        // The Manager Channels are those of the first Group, the only one a receiver has.
        self.managers.combined(at / KEYS, entry.kept)
    }

    /// Takes what each channel reads now, and tells each note what that moves. A note that has
    /// had its Note Off keeps what its own channel had, where that is a Member Channel
    /// (M1-100 sections 2.2.6 to 2.2.8), and goes on following its Manager Channel.
    pub(crate) fn follow_channels(
        &mut self,
        readings: [Reading; CHANNELS],
        mut tell: impl FnMut(NoteEvent<Id>),
    ) {
        let before = self.managers;
        if before.readings == readings {
            return;
        }
        for channel in (0..CHANNELS).filter(|&channel| before.is_member(channel)) {
            let part = before.readings[channel].part;
            if part == readings[channel].part {
                continue;
            }
            let slots = self.live.get_mut(channel * KEYS..(channel + 1) * KEYS);
            for live in slots.into_iter().flatten() {
                for entry in live.notes.iter_mut().flatten() {
                    if entry.released && entry.kept.is_none() {
                        entry.kept = Some(part);
                    }
                }
            }
        }
        self.managers.readings = readings;
        for channel in 0..CHANNELS {
            let Some(manager) = before.of(channel).map(MidiChannel::index) else {
                continue;
            };
            if before.readings[channel] != readings[channel]
                || before.readings[manager] != readings[manager]
            {
                self.tell_channel(channel, &before, &mut tell);
            }
        }
    }

    /// Gives `channel` of the first Group its Manager Channel, itself for a Manager Channel,
    /// with what each channel reads now, and tells the channel's notes what that moves.
    pub(crate) fn set_manager(
        &mut self,
        channel: MidiChannel,
        manager: Option<MidiChannel>,
        readings: [Reading; CHANNELS],
        mut tell: impl FnMut(NoteEvent<Id>),
    ) {
        let before = self.managers;
        if before.of(channel.index()) == manager {
            return;
        }
        self.managers.set(channel.index(), manager);
        self.managers.readings = readings;
        self.tell_channel(channel.index(), &before, &mut tell);
    }

    /// Tells the notes of `channel` what differs from what they had under `before`.
    fn tell_channel(
        &self,
        channel: usize,
        before: &Managers,
        tell: &mut impl FnMut(NoteEvent<Id>),
    ) {
        for at in channel * KEYS..(channel + 1) * KEYS {
            let Some(live) = self.live.get(at) else {
                continue;
            };
            for entry in live.notes.iter().flatten() {
                let was = before.combined(channel, entry.kept);
                let now = self.managers.combined(channel, entry.kept);
                let (id, note) = (entry.id, Self::key(at));
                let mut say = |control| tell(NoteEvent::Control { id, note, control });
                let pitch = |combined: Option<Combined>| {
                    combined.map_or(Semitones::new(0.0), |combined| combined.pitch)
                };
                if pitch(was) != pitch(now) {
                    let bend = per_note_bend(entry.bend) + pitch(now);
                    say(pitch_control(
                        note,
                        entry.own_pitch,
                        entry.tuning,
                        Some(bend),
                    ));
                }
                let pressed = self.values.get(at, PRESSURE_ID);
                let pressed = pressed.unwrap_or(ControlValue::MIN);
                let pressure = |combined: Option<Combined>| {
                    combined.map_or(pressed, |combined| pressed.max(combined.pressure))
                };
                if pressure(was) != pressure(now) {
                    say(NoteControl::Pressure(pressure(now)));
                }
                let timbre = |combined: Option<Combined>| combined.map(|combined| combined.timbre);
                if timbre(was) != timbre(now)
                    && let Some(value) = timbre(now)
                {
                    let knob = RegisteredPerNoteController::SoundController5;
                    say(NoteControl::Registered(knob, value));
                }
            }
        }
    }

    pub(crate) fn managers(&self) -> &Managers {
        &self.managers
    }

    /// What note `id` has of its channel and its Manager Channel, or `None` where the channel
    /// has no Manager Channel.
    pub(crate) fn note_combined(
        &self,
        address: Address,
        note: NoteNumber,
        id: Id,
    ) -> Option<Combined> {
        let entry = self.live_note(address, note, id)?;
        self.combined(self.slot(address, note)?, entry)
    }
}
