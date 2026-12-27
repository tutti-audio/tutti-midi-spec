//! A random stream over two zones: after each call every note has what its two channels give it,
//! and what it keeps of them, as the test works it out from each channel's public values.

use tutti_midi_receiver::{PerNote, RoutedTimbre};
use tutti_ump::midi2::{PerNoteManagement, RegisteredPerNoteController};
use tutti_units::{Normalized, RoundFrom};

use tutti_midi_receiver::{ChannelItem, DataController};

use core::num::NonZeroUsize;

use super::*;

const TIMBRE: PerNote = PerNote::Registered(RegisteredPerNoteController::SoundController5);

/// The Channels of the stream: a Manager Channel and its three Member Channels at each end, and
/// one that starts in neither zone.
const CHANNELS: [u8; 9] = [0, 1, 2, 3, 15, 14, 13, 12, 5];

/// What a note takes from one channel.
#[derive(Clone, Copy)]
struct Values {
    bend: f64,
    pressure: ControlValue,
    timbre: ControlValue,
    /// Where it is routed, on a channel that routes it.
    position: Option<ControlValue>,
}

const NEUTRAL: Values = Values {
    bend: 0.0,
    pressure: ControlValue::MIN,
    timbre: ControlValue::CENTER,
    position: None,
};

fn values(receiver: &Receiver<u32>, on: MidiChannel) -> Values {
    let settings = receiver.channel(on);
    Values {
        bend: settings.pitch_bend_sensitivity().get() * settings.pitch_bend().get(),
        pressure: ControlValue::round_from(settings.pressure()),
        // Routed, it controls the channel's value no more, which is at its start.
        timbre: match receiver.routed_timbre(on) {
            Some(_) => ControlValue::CENTER,
            None => settings.controller(ControllerNumber::SOUND_CONTROLLER_5),
        },
        position: receiver.routed_timbre(on).map(|routed| routed.position),
    }
}

/// `value` moved as far as `offset` is from the centre.
fn offset(value: ControlValue, by: ControlValue) -> ControlValue {
    let sum = i64::from(value.get()) + i64::from(by.get()) - i64::from(ControlValue::CENTER.get());
    ControlValue::new(u32::try_from(sum.clamp(0, i64::from(u32::MAX))).unwrap())
}

/// A note as the test noted it and as the events told it.
struct Note {
    id: u32,
    on: MidiChannel,
    key: NoteNumber,
    /// What its Member Channel had at its Note Off.
    kept: Option<Values>,
    /// Its own Poly Pressure and Per-Note Controller 74, as a Detach found them.
    detached: Option<(ControlValue, Option<ControlValue>)>,
    told_own: f64,
    told_pressure: ControlValue,
    told_timbre: ControlValue,
}

impl Note {
    fn own(&self, receiver: &Receiver<u32>) -> (ControlValue, Option<ControlValue>) {
        self.detached.unwrap_or_else(|| {
            let pressure = receiver.per_note(self.on, self.key, PerNote::Pressure);
            let timbre = receiver.per_note(self.on, self.key, TIMBRE);
            (pressure.unwrap_or(ControlValue::MIN), timbre)
        })
    }

    /// Its pitch, its pressure and, with a Manager Channel, its Control Change 74.
    fn expected(&self, receiver: &Receiver<u32>) -> (f64, ControlValue, Option<ControlValue>) {
        let on = self.on;
        let channel = values(receiver, on);
        let routed = receiver.routed_timbre(on);
        let pressure_at_full = receiver.channel_pressure_pitch_control(on).get();
        let timbre_at_full = routed.map_or(0.0, |routed| routed.pitch_at_full.get());
        let of = |value: ControlValue| Normalized::round_from(value).get();
        let (poly, per_note_timbre) = self.own(receiver);
        // What a controller routed to pitch adds, and the note's own Poly Pressure by its.
        let key = f64::from(self.key.get())
            + receiver.pitch_control(on).get()
            + receiver.poly_key_pressure_pitch_control(on).get() * of(poly);
        let Some(manager) = receiver.manager(on) else {
            let pitch = key
                + channel.bend
                + pressure_at_full * of(channel.pressure)
                + timbre_at_full * of(channel.position.unwrap_or(ControlValue::CENTER));
            return (pitch, poly, None);
        };
        let member = if manager == on {
            NEUTRAL
        } else {
            self.kept.unwrap_or(channel)
        };
        let managed = values(receiver, manager);
        let pressure = member.pressure.max(managed.pressure);
        // The Manager Channel's value, routed or not, moves a Member Channel's routed position
        // where it routes, and its value where not.
        let (timbre, position) = if manager == on {
            (managed.timbre, managed.position)
        } else {
            let by = managed.position.unwrap_or(managed.timbre);
            match member.position {
                Some(position) => (member.timbre, Some(offset(position, by))),
                None => (offset(member.timbre, by), None),
            }
        };
        let position = position.unwrap_or(ControlValue::CENTER);
        let pitch = key
            + member.bend
            + managed.bend
            + pressure_at_full * of(pressure)
            + timbre_at_full * of(position);
        let timbre = per_note_timbre.map_or(timbre, |own| offset(timbre, own));
        (pitch, pressure.max(poly), Some(timbre))
    }
}

fn timbre_of(receiver: &Receiver<u32>, id: u32) -> Option<ControlValue> {
    let knob = RegisteredPerNoteController::SoundController5;
    receiver.note_values(id).find_map(|control| match control {
        NoteControl::Registered(of, value) if of == knob => Some(value),
        _ => None,
    })
}

struct Stream {
    receiver: Receiver<u32>,
    notes: Vec<Note>,
    /// What each channel's notes were last told of their channel.
    channels: [f64; 16],
}

impl Stream {
    /// Takes the events of one call.
    fn hear(&mut self, step: usize) {
        let events = self.receiver.events();
        assert!(events.len() <= POLY.max_events(), "step {step}");
        for event in events {
            match event {
                Event::Note(
                    midi1::Event::Start(note)
                    | midi1::Event::Retarget { to: note, .. }
                    | midi1::Event::Retrigger { to: note, .. },
                ) => {
                    let pitch = note.data.pitch;
                    self.channels[note.channel.index()] =
                        (pitch.channel_tuning + pitch.channel_bend).get();
                    let timbre = timbre_of(&self.receiver, note.id);
                    self.notes.retain(|kept| kept.id != note.id);
                    self.notes.push(Note {
                        id: note.id,
                        on: note.channel,
                        key: note.key,
                        kept: None,
                        detached: None,
                        told_own: (pitch.key + pitch.per_note_bend).get(),
                        told_pressure: note.data.pressure,
                        told_timbre: timbre.unwrap_or(ControlValue::CENTER),
                    });
                }
                Event::PerNote(
                    NoteEvent::Control { id, control, .. } | NoteEvent::Cleared { id, control, .. },
                ) => {
                    let Some(note) = self.notes.iter_mut().find(|note| note.id == id) else {
                        continue;
                    };
                    match control {
                        NoteControl::Pitch { key, per_note_bend } => {
                            note.told_own = (key + per_note_bend).get();
                        }
                        NoteControl::Pressure(value) => note.told_pressure = value,
                        NoteControl::Registered(
                            RegisteredPerNoteController::SoundController5,
                            value,
                        ) => note.told_timbre = value,
                        _ => {}
                    }
                }
                Event::ChannelPitch {
                    channel,
                    channel_tuning,
                    channel_bend,
                } => self.channels[channel.index()] = (channel_tuning + channel_bend).get(),
                _ => {}
            }
        }
        let receiver = &self.receiver;
        self.notes
            .retain(|note| receiver.note_pitch(note.id).is_some());
    }

    /// Notes what a released note of a Member Channel keeps, before the next call moves it.
    fn note_the_released(&mut self) {
        let receiver = &self.receiver;
        for note in &mut self.notes {
            let member = receiver.manager(note.on).is_some_and(|of| of != note.on);
            if !member {
                note.kept = None;
                continue;
            }
            let notes = receiver.channel_notes();
            let down = notes.keys_down(note.on).any(|key| key.id == note.id);
            if !down && note.kept.is_none() {
                note.kept = Some(values(receiver, note.on));
            }
        }
    }

    fn check(&self, step: usize, message: &str) {
        for note in &self.notes {
            let (pitch, pressure, timbre) = note.expected(&self.receiver);
            let at = format!("step {step}, {message}, note {} on {:?}", note.id, note.on);
            let has = self.receiver.pitch(note.id).unwrap().get();
            assert!((has - pitch).abs() < 1e-6, "{at}: {has}, not {pitch}");
            let told = note.told_own + self.channels[note.on.index()];
            assert!(
                (told - pitch).abs() < 1e-6,
                "{at}: told {told}, not {pitch}"
            );
            assert_eq!(note.told_pressure, pressure, "{at}: pressure");
            if self.receiver.manager(note.on).is_some() {
                let has = self.receiver.note_pressure(note.id);
                assert_eq!(has, Some(pressure), "{at}: read");
            }
            if let Some(timbre) = timbre {
                assert_eq!(timbre_of(&self.receiver, note.id), Some(timbre), "{at}");
                assert_eq!(note.told_timbre, timbre, "{at}: told timbre");
            }
        }
    }
}

#[test]
fn after_any_call_each_note_has_what_its_channels_give_it() {
    for seed in 0..30 {
        stream(seed, 1_500);
    }
}

fn stream(seed: u64, steps: usize) {
    let mut random = SplitMix64(seed);
    let mut stream = Stream {
        receiver: Receiver::new(Group::MIN, POLY),
        notes: Vec::new(),
        channels: [0.0; 16],
    };
    for on in CHANNELS {
        let manager = match on {
            0..=3 => Some(channel(0)),
            12..=15 => Some(channel(15)),
            _ => None,
        };
        stream.receiver.set_manager(channel(on), manager);
    }
    let mut saved = stream.receiver.checkpoint();
    for step in 0..steps {
        stream.note_the_released();
        let on = channel(CHANNELS[random.below(CHANNELS.len() as u64) as usize]);
        let number = key(60 + random.below(3) as u8);
        let word = ControlValue::new((random.below(5) as u32) << 30);
        let id = step as u32;
        let some = stream.notes.len() as u64;
        let any = (some != 0).then(|| stream.notes[random.below(some) as usize].id);
        let kind = random.below(100);
        let message = match kind {
            0..=15 => Some(note_on(number.get())),
            16..=24 => Some(note_off(number.get())),
            25..=33 => Some(bend(word.get())),
            34..=40 => Some(ChannelVoice::ChannelPressure(word)),
            41..=47 => Some(ChannelVoice::control_change(
                ControllerNumber::SOUND_CONTROLLER_5,
                word,
            )),
            48..=51 => Some(ChannelVoice::PolyPressure {
                note: number,
                value: word,
            }),
            52..=55 => Some(ChannelVoice::RegisteredPerNoteController {
                note: number,
                controller: RegisteredPerNoteController::SoundController5.into(),
                value: word,
            }),
            56..=58 => Some(registered(0, (random.below(49) as u32) << 25)),
            59 | 60 => Some(control_change(64, 127 * random.below(2) as u8)),
            61 | 62 => Some(control_change(121, 0)),
            63 => Some(control_change(123, 0)),
            64 => Some(control_change(120, 0)),
            65 => Some(PerNoteManagement::Detach.voice(number)),
            66 => Some(PerNoteManagement::Reset.voice(number)),
            _ => None,
        };
        let name = format!("{kind} on {on:?}");
        if kind == 65 {
            // What the notes of the number have of their own stays theirs.
            let receiver = &stream.receiver;
            for note in &mut stream.notes {
                if note.on == on && note.key == number && note.detached.is_none() {
                    note.detached = Some(note.own(receiver));
                }
            }
        }
        let receiver = &mut stream.receiver;
        if let Some(message) = message {
            receiver.receive(on, message, id, |_| None);
        } else {
            let other = channel(CHANNELS[random.below(CHANNELS.len() as u64) as usize]);
            let at_full = Semitones::new(random.below(5) as f64 - 2.0);
            match kind {
                67..=69 => receiver.reset_controllers(on),
                70..=72 => receiver.reset_channel(on),
                73 => receiver.clear_channel(on),
                74..=76 => receiver.copy_channel(on, other, |_, _| Semitones::new(0.0)),
                77 | 78 => {
                    let start = ChannelSettings::DEFAULT.with_pitch_bend_sensitivity(at_full);
                    receiver.set_start(on, &start);
                }
                79 => saved = receiver.checkpoint(),
                80 => receiver.restore(&saved).unwrap(),
                81 => receiver.reset(),
                82..=84 => receiver.set_channel_pressure_pitch_control(on, at_full),
                85..=87 => {
                    let routed = (random.below(3) != 0).then_some(RoutedTimbre {
                        pitch_at_full: at_full,
                        position: word,
                    });
                    receiver.set_routed_timbre(on, routed);
                }
                88 | 89 => {
                    let managers = [None, Some(channel(0)), Some(channel(15))];
                    receiver.set_manager(on, managers[random.below(3) as usize]);
                }
                90..=92 => {
                    let item = DataController::new(ControllerNumber::SOUND_CONTROLLER_5);
                    let item = ChannelItem::Controller(item.unwrap());
                    receiver.return_item(on, item, |_, _| Semitones::new(0.0));
                }
                93 => receiver.set_pitch_control(on, at_full),
                94 => receiver.set_poly_key_pressure_pitch_control(on, at_full),
                95 => any.into_iter().for_each(|id| receiver.release(id)),
                96 => any.into_iter().for_each(|id| receiver.stop(id)),
                _ => any.into_iter().for_each(|id| receiver.end(id)),
            }
        }
        // A restore, a reset and an end tell nothing of a note they leave.
        if matches!(kind, 80 | 81 | 96..) {
            stream.receiver.events().clear();
            let receiver = &stream.receiver;
            stream
                .notes
                .retain(|note| receiver.note_pitch(note.id).is_some());
        } else {
            stream.hear(step);
        }
        stream.check(step, &name);
    }
}

/// With every note of fifteen Member Channels sounding, no call tells more than
/// [`Config::max_events`] has room for, and no note more than its pitch, its pressure twice (a
/// reset's own and the Manager Channel's) and its third dimension.
#[test]
fn a_call_with_every_note_sounding_stays_within_max_events() {
    const NOTES: usize = 15 * 128;
    let notes = midi1::Config::new(NonZeroUsize::new(NOTES).unwrap());
    let config = Config::new(notes, INITIAL);
    let mut receiver = Receiver::new(Group::MIN, config);
    let manager = channel(0);
    for on in MidiChannel::all() {
        receiver.set_manager(on, Some(manager));
    }
    let word = ControlValue::new(3 << 30);
    for (id, (on, number)) in (1..16)
        .flat_map(|on| (0..128).map(move |number| (channel(on), key(number))))
        .enumerate()
    {
        receiver.receive(on, note_on(number.get()), id as u32, |_| None);
        let pressure = ChannelVoice::PolyPressure {
            note: number,
            value: word,
        };
        receiver.receive(on, pressure, 0, |_| None);
        receiver.receive(on, ChannelVoice::ChannelPressure(word), 0, |_| None);
    }
    let timbre = ChannelVoice::control_change(ControllerNumber::SOUND_CONTROLLER_5, word);
    for on in [manager, channel(1)] {
        receiver.receive(on, bend(word.get()), 0, |_| None);
        receiver.receive(on, ChannelVoice::ChannelPressure(word), 0, |_| None);
        receiver.receive(on, timbre, 0, |_| None);
    }
    let saved = receiver.checkpoint();
    let calls: [(&str, &dyn Fn(&mut Receiver<u32>)); 6] = [
        ("reset the Manager", &|r| r.reset_controllers(channel(0))),
        ("reset a Member", &|r| r.reset_controllers(channel(1))),
        ("clear the Manager", &|r| r.clear_channel(channel(0))),
        ("clear a Member", &|r| r.clear_channel(channel(1))),
        ("restore", &|r| r.restore(&r.checkpoint()).unwrap()),
        ("Reset All Controllers", &|r| {
            r.receive(channel(1), control_change(121, 0), 0, |_| None);
        }),
    ];
    for (name, call) in calls {
        receiver.restore(&saved).unwrap();
        for on in (1..16).map(channel) {
            for number in 0..128 {
                let id = (on.index() - 1) as u32 * 128 + u32::from(number);
                receiver.receive(on, note_on(number), id, |_| None);
            }
        }
        receiver.events().clear();
        call(&mut receiver);
        let events = receiver.events();
        assert!(events.len() <= config.max_events(), "{name}");
        if name == "reset the Manager" {
            assert!(events.len() >= NOTES, "{name}: {}", events.len());
        }
        let mut told = vec![0; NOTES];
        for event in events {
            if let Event::PerNote(NoteEvent::Control { id, .. } | NoteEvent::Cleared { id, .. }) =
                event
            {
                told[id as usize] += 1;
            }
        }
        assert!(told.iter().all(|&times| times <= 4), "{name}");
    }
}
