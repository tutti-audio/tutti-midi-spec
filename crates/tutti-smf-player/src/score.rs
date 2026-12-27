use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::time::Duration;

use tutti_midi_file::Tick;
use tutti_midi_file::smf::timeline::Dropped;
use tutti_midi_file::smf::track::Event;
use tutti_midi_file::smf::{Sequence, Time};
use tutti_midi_file::tutti_tempo::TempoMap;
use tutti_ump::{Address, Form, Group, Message, Ump, sysex7};
use tutti_units::{Beat, Bpm, Seconds};
use tutti_universal_sysex::universal::NonRealTime;
use tutti_universal_sysex::{Addressed, Recipient, Universal, gm};

/// A packet of the file and where it is.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Timed {
    pub(crate) beat: Beat,
    /// Seconds from the start of the file.
    pub(crate) at: f64,
    pub(crate) ump: Ump,
}

/// A file as the player sends it: its packets on one Group, in time order.
#[derive(Debug)]
pub(crate) struct Score {
    pub(crate) events: Box<[Timed]>,
    pub(crate) not_sent: Box<[(Beat, Event, Dropped)]>,
    tempo: Arc<TempoMap>,
    /// The End of Track.
    pub(crate) end: Beat,
}

impl Score {
    pub(crate) fn new(sequence: Sequence<'_>, group: Group) -> Self {
        let tempo = match sequence.time() {
            Time::Metrical(metrical) => metrical.tempo_map().clone(),
            // Frames have no tempo; SMF's own default gives them a beat.
            _ => Arc::new(TempoMap::constant(const { Bpm::new(120.0).unwrap() })),
        };
        let timeline = sequence.timeline(&tempo);
        let events = timeline
            .packets
            .iter()
            .filter_map(|&(beat, ump)| {
                Some(Timed {
                    beat,
                    at: tempo.seconds_at(beat).get(),
                    ump: in_group(ump, group)?,
                })
            })
            .collect::<Vec<_>>()
            .into_boxed_slice();
        let end_at = sequence.time().seconds_at(sequence.end_of_track());
        let end = tempo.beat_at_seconds(end_at);
        Self {
            events,
            not_sent: timeline.dropped.into_boxed_slice(),
            tempo,
            end,
        }
    }

    /// Where `tick` of a metrical file is.
    pub(crate) fn beat_of(sequence: Sequence<'_>, tick: Tick) -> Beat {
        match sequence.time() {
            Time::Metrical(metrical) => metrical.beat_at(tick),
            _ => Beat::new(0.0),
        }
    }

    pub(crate) fn seconds(&self, beat: Beat) -> f64 {
        let seconds: Seconds = self.tempo.seconds_at(beat);
        seconds.get()
    }

    /// The index of the first packet at `beat` or later.
    pub(crate) fn first_at(&self, beat: Beat) -> usize {
        self.events.partition_point(|event| event.beat < beat)
    }
}

fn in_group(ump: Ump, group: Group) -> Option<Ump> {
    match ump.decode().ok()? {
        Message::Midi1ChannelVoice(address, voice) => {
            Some(Message::midi1(Address { group, ..address }, voice).into())
        }
        Message::SysEx7(_, packet) => Some(Message::SysEx7(group, packet).into()),
        _ => None,
    }
}

/// General MIDI 1 System On to every device, which is one packet.
pub(crate) fn system_on(group: Group) -> Option<Ump> {
    let message = Addressed {
        device_id: Recipient::AllCall,
        message: Universal::NonRealTime(NonRealTime::GeneralMidi(gm::Mode::SystemOn)),
    };
    let payload = message.payload();
    sysex7::Packets::from_part(group, payload.as_ref(), Form::Complete).next()
}

/// `seconds` to the nearest microsecond, none for a negative or undefined one.
pub(crate) fn duration(seconds: f64) -> Duration {
    // A float cast saturates.
    Duration::from_micros((seconds * 1e6 + 0.5) as u64)
}
