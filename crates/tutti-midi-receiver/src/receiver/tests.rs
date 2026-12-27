//! The lookup of a note by its id against the walk over every note, on random messages.

use core::num::NonZeroUsize;

use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::Group;
use tutti_ump::midi2::{ChannelVoice, ControlValue, PerNoteManagement, Velocity};

use super::{Config, Receiver};
use crate::ChannelSettings;
use crate::per_note::tests::walked;

/// SplitMix64 from a fixed seed.
struct SplitMix64(u64);

impl SplitMix64 {
    fn below(&mut self, bound: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut bits = self.0;
        bits = (bits ^ (bits >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        bits = (bits ^ (bits >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (bits ^ (bits >> 31)) % bound
    }
}

/// Ids, few enough that each is used again many times.
const IDS: u32 = 24;

/// After each of many random calls, every id is found where the walk finds it, and nowhere
/// when the walk finds nothing. The stream strikes a key more often than its notes are kept,
/// moves a Mono Channel's sound between keys, keeps released notes past their Note Off, and
/// gives an ended note's id to a later one.
#[test]
fn a_note_is_found_by_its_id_where_the_walk_finds_it() {
    let notes = tutti_midi1::receiver::Config::new(NonZeroUsize::new(64).unwrap());
    let config = Config::new(notes, ChannelSettings::DEFAULT);
    let (mut found, mut again, mut released, mut moved, mut dropped) = (0, 0, 0, 0, 0);
    for seed in 0..4 {
        let mut random = SplitMix64(seed);
        let mut receiver = Receiver::<u32>::new(Group::MIN, config);
        let mut used = [false; IDS as usize];
        for _ in 0..800 {
            let channel = MidiChannel::new(random.below(2) as u8).unwrap();
            let key = NoteNumber::from(U7::new(60 + random.below(3) as u8).unwrap());
            let id = random.below(u64::from(IDS)) as u32;
            let free = (0..IDS).find(|&id| {
                walked(&receiver.output.per_note, id).is_none()
                    && receiver.notes.sounding_notes().all(|note| note.0 != id)
                    // A key a Mono Channel holds under another has its id in use.
                    && MidiChannel::all()
                        .all(|on| receiver.notes.keys_down(on).all(|down| down.id != id))
            });
            let message = |random: &mut SplitMix64| {
                let switch = [ControlValue::MIN, ControlValue::MAX][random.below(2) as usize];
                let numbers = [
                    ControllerNumber::DAMPER_PEDAL,
                    ControllerNumber::ALL_NOTES_OFF,
                    ControllerNumber::ALL_SOUND_OFF,
                    ControllerNumber::MONO_MODE_ON,
                    ControllerNumber::POLY_MODE_ON,
                    ControllerNumber::RESET_ALL_CONTROLLERS,
                ];
                let number = numbers[random.below(numbers.len() as u64) as usize];
                ChannelVoice::control_change(number, switch)
            };
            match random.below(100) {
                0..40 => {
                    if let Some(id) = free {
                        again += u32::from(used[id as usize]);
                        used[id as usize] = true;
                        let on = ChannelVoice::note_on(key, Velocity::CENTER);
                        receiver.receive(channel, on, id, |_| None);
                    }
                }
                40..60 => {
                    let off = ChannelVoice::note_off(key, Velocity::CENTER);
                    let mut chose = false;
                    receiver.receive(channel, off, IDS, |mut keys| {
                        let to = keys.next_back().map(|down| down.id);
                        chose = to.is_some();
                        to
                    });
                    moved += u32::from(chose);
                }
                60..70 => {
                    receiver.receive(channel, message(&mut random), IDS, |_| None);
                }
                70..73 => {
                    let detach = PerNoteManagement::Detach.voice(key);
                    receiver.receive(channel, detach, IDS, |_| None);
                }
                73..78 => receiver.release(id),
                78..81 => receiver.stop(id),
                81..84 => receiver.stop_fading(id),
                84..96 => receiver.end(id),
                96..98 => receiver.reset_channel(channel),
                98 => {
                    receiver.turn_voices_off();
                }
                _ => receiver.reset(),
            }
            while receiver.next_event().is_some() {}
            for id in 0..IDS {
                let walk = walked(&receiver.output.per_note, id);
                let place = receiver
                    .locate(id)
                    .map(|(address, number)| (address.channel, number));
                assert_eq!(place, walk, "seed {seed}, note {id}");
                let sounding = receiver.notes.sounding_notes().find(|note| note.0 == id);
                if let (Some((_, on, number)), Some(walk)) = (sounding, walk) {
                    assert_eq!(walk, (on, number), "seed {seed}, note {id}");
                }
                found += u32::from(walk.is_some());
                released += u32::from(walk.is_some() && sounding.is_none());
                dropped += u32::from(walk.is_none() && sounding.is_some());
            }
        }
    }
    // The stream does reach what it is for.
    assert!(
        found > 0 && again > 50 && released > 0,
        "{found} {again} {released}"
    );
    assert!(moved > 0 && dropped > 0, "{moved} {dropped}");
}
