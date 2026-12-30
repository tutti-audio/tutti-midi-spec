//! What a channel with a Manager Channel adds to its notes (M1-100).
//!
//! The receiver gives the state each channel's [`ChannelReading`] after every call that may
//! have moved it; the state combines a note's own channel with the Manager Channel and the
//! note's own values, and keeps for a note what its own channel had at its Note Off.

use alloc::vec;
use alloc::vec::Vec;
use core::num::NonZeroU16;

use tutti_midi_set::Set;
use tutti_midi1::MidiChannel;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_ump::Address;
use tutti_ump::midi2::{ControlValue, RegisteredPerNoteController};
use tutti_units::{Losses, Normalized, RoundFrom, Semitones};

use super::{
    CHANNELS, Entry, Hold, KEYS, NoteControl, NoteEvent, PRESSURE_ID, PerNote, PerNoteState,
    per_note_bend, pitch_control,
};

/// The Registered Per-Note Controller of a note's Control Change 74.
const TIMBRE: RegisteredPerNoteController = RegisteredPerNoteController::SoundController5;

/// The four values of one channel that a note takes from its channel and its Manager Channel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ChannelValues {
    /// The Pitch Bend over its sensitivity.
    pub(crate) bend: Semitones,
    /// The Channel Pressure.
    pub(crate) pressure: ControlValue,
    /// Control Change 74.
    pub(crate) timbre: ControlValue,
    /// Where a routed Control Change 74 is, on a channel that routes it.
    pub(crate) position: Option<ControlValue>,
}

impl ChannelValues {
    /// What adds nothing.
    const NEUTRAL: Self = Self {
        bend: Semitones::new(0.0),
        pressure: ControlValue::MIN,
        timbre: ControlValue::CENTER,
        position: None,
    };
}

/// One channel as its notes and, for a Manager Channel, its Member Channels' notes read it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ChannelReading {
    pub(crate) values: ChannelValues,
    /// The Pitch Control of the channel's routing of Channel Pressure, at full pressure.
    pub(crate) pressure_at_full: Semitones,
    /// The Pitch Control of its routing of Control Change 74, at full position.
    pub(crate) timbre_at_full: Semitones,
}

impl ChannelReading {
    pub(crate) const NEUTRAL: Self = Self {
        values: ChannelValues::NEUTRAL,
        pressure_at_full: Semitones::new(0.0),
        timbre_at_full: Semitones::new(0.0),
    };
}

/// What a note of a channel with a Manager Channel has of the two channels and itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Combined {
    /// Everything of the two channels that bends the note.
    pub(crate) pitch: Semitones,
    pub(crate) pressure: ControlValue,
    pub(crate) timbre: ControlValue,
    pub(crate) position: ControlValue,
}

impl Combined {
    /// This with what a note was told of its own: its Poly Pressure, the larger again, and its
    /// Registered Per-Note Controller 74, an offset again.
    fn with_own(self, own: OwnValues) -> Self {
        Self {
            pressure: self.pressure.max(own.pressure),
            timbre: own.timbre.map_or(self.timbre, |timbre| {
                offset_from_center(self.timbre, timbre)
            }),
            ..self
        }
    }
}

/// What a note was told of its own of what its channels give it too.
#[derive(Clone, Copy, Debug)]
pub(super) struct OwnValues {
    /// Its Poly Pressure, at the minimum when it was told none.
    pressure: ControlValue,
    /// Its Registered Per-Note Controller 74.
    timbre: Option<ControlValue>,
}

/// The values a released or detached note keeps.
#[derive(Clone, Copy, Debug)]
pub(super) struct KeptValues {
    /// What its Member Channel had at its Note Off, once that channel has moved on.
    channel: Option<ChannelValues>,
    /// What it had of its own at its Detach.
    pub(super) own: OwnValues,
}

impl KeptValues {
    const NEUTRAL: Self = Self {
        channel: None,
        own: OwnValues {
            pressure: ControlValue::MIN,
            timbre: None,
        },
    };
}

/// The index of a note's [`KeptValues`], counted from one: two bytes, so that every entry of
/// the state stays as small as it can. A receiver with room for more than 32767 notes keeps the
/// values of 65534.
pub(super) type PlaceIndex = NonZeroU16;

/// In place of an index: the note found no place when it was to keep what its Member Channel
/// had, which was counted, and it goes on following.
pub(super) const NO_PLACE: PlaceIndex = NonZeroU16::MAX;

#[derive(Clone, Copy, Debug)]
struct Place {
    values: KeptValues,
    /// The free place after this one, while this one is free.
    next_free: Option<PlaceIndex>,
}

/// The places for [`KeptValues`], as many as were asked for at the start, the free ones in a
/// list so that one is found or given back in constant time.
#[derive(Clone, Debug)]
pub(super) struct KeptPlaces {
    places: Vec<Place>,
    first_free: Option<PlaceIndex>,
}

impl KeptPlaces {
    pub(super) const NONE: Self = Self {
        places: Vec::new(),
        first_free: None,
    };

    pub(super) fn new(room: usize) -> Self {
        let place = Place {
            values: KeptValues::NEUTRAL,
            next_free: None,
        };
        let mut new = Self {
            places: vec![place; room.min(usize::from(NO_PLACE.get()) - 1)],
            first_free: None,
        };
        new.free_all();
        new
    }

    pub(super) fn free_all(&mut self) {
        let mut next = None;
        for (index, place) in self.places.iter_mut().enumerate().rev() {
            place.next_free = next;
            next = u16::try_from(index + 1).ok().and_then(PlaceIndex::new);
        }
        self.first_free = next;
    }

    fn place_mut(&mut self, at: PlaceIndex) -> Option<&mut Place> {
        self.places.get_mut(usize::from(at.get()) - 1)
    }

    /// The values at `at`, a free place found for them where there are none yet; `None` when
    /// every place is taken.
    pub(super) fn find_or_take(&mut self, at: &mut Option<PlaceIndex>) -> Option<&mut KeptValues> {
        if at.is_none() {
            let free = self.first_free?;
            let place = self.place_mut(free)?;
            place.values = KeptValues::NEUTRAL;
            let next = place.next_free;
            self.first_free = next;
            *at = Some(free);
        }
        Some(&mut self.place_mut((*at)?)?.values)
    }

    #[inline]
    pub(super) fn free(&mut self, at: Option<PlaceIndex>) {
        let Some(at) = at else {
            return;
        };
        let first = self.first_free;
        if let Some(place) = self.place_mut(at) {
            place.next_free = first;
            self.first_free = Some(at);
        }
    }

    fn get(&self, at: Option<PlaceIndex>) -> Option<&KeptValues> {
        let place = self.places.get(usize::from(at?.get()) - 1)?;
        Some(&place.values)
    }
}

/// What `entry` keeps of its Member Channel.
pub(super) fn kept<Id>(places: &KeptPlaces, entry: &Entry<Id>) -> Option<ChannelValues> {
    places.get(entry.kept_at)?.channel
}

/// The Manager Channel of each channel of the first Group, and what each channel reads.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Managers {
    managers: [Option<MidiChannel>; CHANNELS],
    /// The channels that have one, so that a receiver without any pays one test.
    managed: Set<MidiChannel>,
    readings: [ChannelReading; CHANNELS],
}

impl Managers {
    pub(crate) const NONE: Self = Self {
        managers: [None; CHANNELS],
        managed: Set::EMPTY,
        readings: [ChannelReading::NEUTRAL; CHANNELS],
    };

    /// The Manager Channel of the channel at `channel`.
    #[inline]
    pub(crate) fn manager(&self, channel: usize) -> Option<MidiChannel> {
        self.managers.get(channel).copied().flatten()
    }

    #[inline]
    pub(crate) fn any(&self) -> bool {
        !self.managed.is_empty()
    }

    pub(crate) fn readings(&self) -> [ChannelReading; CHANNELS] {
        self.readings
    }

    /// Whether `channel` has a Manager Channel other than itself.
    fn is_member(&self, channel: usize) -> bool {
        self.manager(channel)
            .is_some_and(|manager| manager.index() != channel)
    }

    /// What the two channels give a note of `channel`, given what its own channel had at its
    /// Note Off.
    ///
    /// The bends add (M1-100 Appendix C.1). M1-100 leaves the other two to the maker: the
    /// pressure is the larger of the two (Appendix D, Max), and Control Change 74 of the
    /// Manager Channel is an offset from the centre (Appendix D, Add). Where it is, at its
    /// routing's position if the Manager Channel routes it and at its value if not, offsets
    /// what the note's own channel makes of Control Change 74: the position of its routing, or
    /// the note's value where it has none (section 2.2.8).
    #[inline]
    pub(super) fn combined(&self, channel: usize, kept: Option<ChannelValues>) -> Option<Combined> {
        if !self.any() {
            return None;
        }
        let manager = self.manager(channel)?.index();
        let routing = self.readings.get(channel)?;
        let own = if manager == channel {
            ChannelValues::NEUTRAL
        } else {
            kept.unwrap_or(routing.values)
        };
        let managed = self.readings.get(manager)?.values;
        let pressure = own.pressure.max(managed.pressure);
        // The Manager Channel's own note has each as its channel has it. A routed Control
        // Change 74 does its routing alone (General MIDI 2 section 4.6.2), so a note of a
        // channel that routes it takes the offset by its position, not its value.
        let (timbre, position) = if manager == channel {
            (managed.timbre, managed.position)
        } else {
            let offset = managed.position.unwrap_or(managed.timbre);
            match own.position {
                Some(position) => (own.timbre, Some(offset_from_center(position, offset))),
                None => (offset_from_center(own.timbre, offset), None),
            }
        };
        let position = position.unwrap_or(ControlValue::CENTER);
        let pitch = own.bend
            + managed.bend
            + routing.pressure_at_full * Normalized::round_from(pressure).get()
            + routing.timbre_at_full * Normalized::round_from(position).get();
        Some(Combined {
            pitch,
            pressure,
            timbre,
            position,
        })
    }

    /// What the two channels add to the pitch of such a note: nothing without a Manager Channel.
    #[inline]
    pub(super) fn pitch(&self, channel: usize, kept: Option<ChannelValues>) -> Semitones {
        self.combined(channel, kept)
            .map_or(Semitones::new(0.0), |combined| combined.pitch)
    }
}

/// `value` moved as far as `offset` is from the centre.
fn offset_from_center(value: ControlValue, offset: ControlValue) -> ControlValue {
    let offset = i64::from(offset.get()) - i64::from(ControlValue::CENTER.get());
    // A word is less than 2^31 either side of the centre.
    value.saturating_add_signed(i32::try_from(offset).unwrap_or(i32::MAX))
}

impl<Id: Copy + Eq + core::hash::Hash> PerNoteState<Id> {
    /// What the Note Number of slot `at` was told of what its channels give too.
    pub(super) fn stored_own(&self, at: usize) -> OwnValues {
        let pressure = self.values.get(at, PRESSURE_ID);
        OwnValues {
            pressure: pressure.unwrap_or(ControlValue::MIN),
            timbre: self.values.get(at, PerNote::Registered(TIMBRE).id()),
        }
    }

    /// What `entry` of slot `at` has of its own: its number's, or what it had at a Detach.
    fn own(&self, at: usize, entry: &Entry<Id>) -> OwnValues {
        let detached = entry.detached.then(|| self.places.get(entry.kept_at));
        detached
            .flatten()
            .map_or_else(|| self.stored_own(at), |values| values.own)
    }

    pub(super) fn own_pressure(&self, at: usize, entry: &Entry<Id>) -> ControlValue {
        self.own(at, entry).pressure
    }

    /// The Channel Pressure of the two channels of `entry` of slot `at`, without its own.
    pub(super) fn managed_pressure(&self, at: usize, entry: &Entry<Id>) -> Option<ControlValue> {
        let combined = self.managers.combined(at / KEYS, kept(&self.places, entry));
        combined.map(|combined| combined.pressure)
    }

    /// What `entry` of slot `at` has, where its channel has a Manager Channel.
    pub(super) fn combined(&self, at: usize, entry: &Entry<Id>) -> Option<Combined> {
        // The Manager Channels are those of the first Group, the only one a receiver has.
        let combined = self
            .managers
            .combined(at / KEYS, kept(&self.places, entry))?;
        Some(combined.with_own(self.own(at, entry)))
    }

    /// This with room for what `notes` released or detached notes keep.
    pub(crate) fn with_kept_room(mut self, notes: usize) -> Self {
        self.places = KeptPlaces::new(notes);
        self
    }

    /// Takes what each channel reads now, and tells each note what that moves. A note that has
    /// had its Note Off keeps what its own channel had, where that is a Member Channel
    /// (M1-100 sections 2.2.6 to 2.2.8), and goes on following its Manager Channel.
    pub(crate) fn follow_channels(
        &mut self,
        readings: [ChannelReading; CHANNELS],
        mut tell: impl FnMut(NoteEvent<Id>),
    ) {
        let before = self.managers;
        if before.readings == readings {
            return;
        }
        for channel in (0..CHANNELS).filter(|&channel| before.is_member(channel)) {
            let values = before.readings[channel].values;
            if values != readings[channel].values {
                self.keep_released(channel, values);
            }
        }
        self.managers.readings = readings;
        for channel in 0..CHANNELS {
            let Some(manager) = before.manager(channel).map(MidiChannel::index) else {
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
        readings: [ChannelReading; CHANNELS],
        mut tell: impl FnMut(NoteEvent<Id>),
    ) {
        let index = channel.index();
        let before = self.managers;
        if before.manager(index) == manager {
            return;
        }
        if let Some(of) = self.managers.managers.get_mut(index) {
            *of = manager;
            if manager.is_some() {
                self.managers.managed.insert(channel);
            } else {
                self.managers.managed.remove(channel);
            }
        }
        self.managers.readings = readings;
        self.tell_channel(index, &before, &mut tell);
        // What a note keeps is a Member Channel's.
        if !self.managers.is_member(index) {
            self.for_each_entry_mut(index, |entry, places| {
                if entry.kept_at == Some(NO_PLACE) {
                    entry.kept_at = None;
                } else if let Some(at) = entry.kept_at
                    && let Some(place) = places.place_mut(at)
                {
                    place.values.channel = None;
                }
            });
        }
    }

    /// The slots of `channel` of the first Group that have a note.
    fn sounding_slots(&self, channel: usize) -> impl Iterator<Item = usize> + use<Id> {
        let mut keys = self.sounding.get(channel).copied().unwrap_or(0);
        core::iter::from_fn(move || {
            let key = (keys != 0).then(|| keys.trailing_zeros() as usize)?;
            keys &= keys - 1;
            Some(channel * KEYS + key)
        })
    }

    /// Calls `each` with every note of `channel` and the places for what it keeps.
    fn for_each_entry_mut(
        &mut self,
        channel: usize,
        mut each: impl FnMut(&mut Entry<Id>, &mut KeptPlaces),
    ) {
        for at in self.sounding_slots(channel) {
            if let Some(live) = self.live.get_mut(at) {
                for entry in live.notes.iter_mut().flatten() {
                    each(entry, &mut self.places);
                }
            }
        }
    }

    /// Has each note of `channel` that had its Note Off keep `values`, if it keeps none yet.
    fn keep_released(&mut self, channel: usize, values: ChannelValues) {
        let mut without = 0;
        self.for_each_entry_mut(channel, |entry, places| {
            if entry.hold != Hold::Down && entry.kept_at != Some(NO_PLACE) {
                match places.find_or_take(&mut entry.kept_at) {
                    Some(kept) => {
                        kept.channel.get_or_insert(values);
                    }
                    None => {
                        entry.kept_at = Some(NO_PLACE);
                        without += 1;
                    }
                }
            }
        });
        self.losses += Losses::refused(without);
    }

    /// Tells the notes of `channel` what differs from what they had under `before`.
    fn tell_channel(
        &self,
        channel: usize,
        before: &Managers,
        tell: &mut impl FnMut(NoteEvent<Id>),
    ) {
        for at in self.sounding_slots(channel) {
            let Some(live) = self.live.get(at) else {
                continue;
            };
            for entry in live.notes.iter().flatten() {
                let own = self.own(at, entry);
                let was = before.combined(channel, kept(&self.places, entry));
                let was = was.map(|combined| combined.with_own(own));
                let now = self.combined(at, entry);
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
                let pressure = |combined: Option<Combined>| {
                    combined.map_or(own.pressure, |combined| combined.pressure)
                };
                if pressure(was) != pressure(now) {
                    say(NoteControl::Pressure(pressure(now)));
                }
                let timbre = |combined: Option<Combined>| {
                    let alone = own.timbre.unwrap_or(ControlValue::CENTER);
                    combined.map_or(alone, |combined| combined.timbre)
                };
                if timbre(was) != timbre(now) {
                    say(NoteControl::Registered(TIMBRE, timbre(now)));
                }
            }
        }
    }

    pub(crate) fn managers(&self) -> &Managers {
        &self.managers
    }

    /// What note `id` has, or `None` where its channel has no Manager Channel.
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
