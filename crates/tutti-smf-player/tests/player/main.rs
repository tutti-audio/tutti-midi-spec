//! The player against files built here, on instants the tests make up.

use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
use tutti_midi_file::smf::meta;
use tutti_midi_file::smf::sysex;
use tutti_midi_file::smf::track::{Event, Track};
use tutti_midi_file::{Smf, Tick};
use tutti_midi1::channel_voice::{Message as Voice, NoteNumber};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_smf_player::{Config, Player};
use tutti_ump::{Form, Group, Instant, Message, Ump, sysex7};
use tutti_units::{Beat, Bpm};
use tutti_universal_sysex::scalable_polyphony::MipValue;

mod masking;
mod timing;
mod values;

#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

/// 480 ticks a quarter note: at 120 beats a minute a beat is 500 ms.
const BEAT: u64 = 480;
const GM_ON: [u8; 4] = [0x7E, 0x7F, 0x09, 0x01];

fn channel(number: u8) -> MidiChannel {
    MidiChannel::new(number).unwrap()
}

fn seven(value: u8) -> U7 {
    U7::new(value).unwrap()
}

fn cc(number: u8, value: u8) -> Voice {
    Voice::control_change(ControllerNumber::new(number).unwrap(), seven(value))
}

fn on(key: u8) -> Voice {
    Voice::note_on(NoteNumber::new(key).unwrap(), seven(100))
}

fn off(key: u8) -> Voice {
    Voice::note_off(NoteNumber::new(key).unwrap(), seven(64))
}

fn program(number: u8) -> Voice {
    Voice::ProgramChange(seven(number))
}

fn bend(value: u16) -> Voice {
    Voice::PitchBend(U14::new(value).unwrap())
}

/// The packet the player sends for `voice` on `on`.
fn packet(on: u8, voice: Voice) -> Ump {
    Message::midi1(channel(on), voice).into()
}

/// The packets of a System Exclusive message.
fn exclusive(bytes: &[u8]) -> Vec<Ump> {
    let bytes: Vec<U7> = bytes.iter().map(|&byte| seven(byte)).collect();
    sysex7::Packets::from_part(Group::MIN, &bytes, Form::Complete).collect()
}

/// System On, which is one packet.
fn system_on() -> Ump {
    exclusive(&GM_ON)[0]
}

fn midi(on: u8, voice: Voice) -> Event {
    Event::Midi {
        channel: channel(on),
        message: voice,
    }
}

fn sys(bytes: &[u8]) -> Event {
    Event::SysEx(sysex::Event::complete(bytes).unwrap())
}

fn tempo(beats_a_minute: f64) -> Event {
    Event::Meta(meta::Event::tempo(Bpm::new(beats_a_minute).unwrap()).unwrap())
}

/// A format 0 file of `events`, in the order given, whose End of Track is at `end`.
fn file(events: impl IntoIterator<Item = (u64, Event)>, end: u64) -> Smf {
    let track = events
        .into_iter()
        .fold(Track::new(), |track, (tick, event)| {
            track.push(Tick::new(tick), event).unwrap()
        })
        .end_of_track_at_least(Tick::new(end));
    let format = Format::Format0(FirstTrack::new(track));
    Smf::new(Division::per_quarter_note(480), format).unwrap()
}

fn player(file: &Smf, config: Config) -> Player {
    Player::new(file.sequences().next().unwrap(), config)
}

fn micros(micros: u64) -> Instant {
    Instant::from_micros(micros)
}

/// Calls `player` at each deadline up to `until`, and returns what was sent with when.
fn play_until(player: &mut Player, until: u64) -> Vec<(u64, Ump)> {
    let mut sent = Vec::new();
    // Every call passes a deadline, so a loop this long is a player that does not move on.
    for _ in 0..10_000 {
        let Some(due) = player.deadline().filter(|due| due.as_micros() <= until) else {
            return sent;
        };
        let mut out = Vec::new();
        player.on_timeout(due, &mut out);
        sent.extend(out.into_iter().map(|packet| (due.as_micros(), packet)));
    }
    panic!("the deadline stays at {:?}", player.deadline());
}

/// Starts at instant 0 and plays to the end.
fn play(player: &mut Player) -> Vec<(u64, Ump)> {
    player.start(micros(0));
    play_until(player, u64::MAX)
}

fn packets(sent: &[(u64, Ump)]) -> Vec<Ump> {
    sent.iter().map(|&(_, packet)| packet).collect()
}
