use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;

use tutti_midi1::system;
use tutti_tempo::{TempoMap, TempoPoint, Transition};
use tutti_ump::utility::TicksPerQuarterNote;
use tutti_units::Bpm;

use super::{Kind, Tick};
use crate::smf::track::{Event, Track};
use crate::smf::{meta, read};

/// Gives each timeline the Set Tempo and Time Signature SMF 1.0 section 2.2 asks
/// every file to specify, at tick 0 of the timeline's first track after the
/// meta events that open it, unless a track of the timeline has one there
/// already. A timeline is all the tracks of a format 0 or 1 file, which share
/// one, and each track of any other format (a format above 2 is read as format
/// 2, each track its own pattern, as section 2.1 lets a reader do). What it
/// adds is what a reader assumes without them (120 beats a minute in 4/4, the
/// Time Signature example's 24 clocks a click and 8 32nd notes to the
/// quarter), so the file plays as it did. In an SMPTE division they are as
/// inert as any other tempo. Returns what it added.
pub(crate) fn specify_tempo_and_meter(kind: Kind, tracks: &mut [Track]) -> Vec<read::Change> {
    let timelines: Vec<core::ops::Range<usize>> = if kind.shares_timeline() {
        core::iter::once(0..tracks.len()).collect()
    } else {
        (0..tracks.len()).map(|i| i..i + 1).collect()
    };
    let mut added = Vec::new();
    for timeline in timelines {
        let first = timeline.start;
        let has = |wanted: fn(&meta::Event) -> bool| {
            tracks[timeline.clone()].iter().any(|track| {
                track.events().iter().any(|(tick, event)| {
                    *tick == Tick::new(0) && matches!(event, Event::Meta(meta) if wanted(meta))
                })
            })
        };
        let tempo = !has(|m| matches!(m, meta::Event::SetTempo(crate::smf::meta::SetTempo { .. })));
        let meter = !has(|m| {
            matches!(
                m,
                meta::Event::TimeSignature(crate::smf::meta::TimeSignature { .. })
            )
        });
        // After the meta events that open the track, so a Sequence Number
        // or a track-opening text stays first.
        let track = &mut tracks[first];
        let lead = track
            .events()
            .iter()
            .take_while(|(tick, e)| *tick == Tick::new(0) && matches!(e, Event::Meta(_)))
            .count();
        let missing = [
            tempo.then(default_tempo),
            meter.then(default_time_signature),
        ];
        for (offset, meta) in missing.into_iter().flatten().enumerate() {
            track
                .ordered
                .insert_at(lead + offset, Tick::new(0), meta.into());
        }
        if tempo {
            added.push(read::Change::DefaultTempo { track: first });
        }
        if meter {
            added.push(read::Change::DefaultTimeSignature { track: first });
        }
    }
    added
}

/// The tempo SMF 1.0 section 2.2 assumes when a file gives none.
pub(crate) const DEFAULT_TEMPO: Bpm = Bpm::new(120.0).unwrap();

/// The Set Tempo for [`DEFAULT_TEMPO`]: 500 000 us per quarter.
pub(crate) fn default_tempo() -> meta::Event {
    meta::Event::tempo(DEFAULT_TEMPO).expect("120 BPM is 500 000 us, inside the 24-bit field")
}

/// The time signature SMF 1.0 section 2.2 assumes when a file gives none, 4/4,
/// with the clocks and 32nd notes of section 3.3's example (`FF 58 04 04 02 18 08`).
pub(crate) fn default_time_signature() -> meta::Event {
    meta::Event::TimeSignature(crate::smf::meta::TimeSignature {
        numerator: 4,
        denominator_power: 2,
        midi_clocks_per_metronome_click: system::Message::TIMING_CLOCKS_PER_QUARTER_NOTE,
        thirty_second_notes_per_midi_quarter_note: 8,
        extra: Box::default(),
    })
}

/// The tempo map of one timeline: `tracks`' Set Tempo events as steps.
pub(crate) fn tempo_map(
    ticks_per_quarter: TicksPerQuarterNote,
    tracks: &[Track],
) -> Result<Arc<TempoMap>, tutti_tempo::TempoError> {
    let changes = tracks
        .iter()
        .flat_map(Track::events)
        .filter_map(|(tick, event)| match event {
            Event::Meta(meta::Event::SetTempo(crate::smf::meta::SetTempo {
                microseconds_per_quarter_note,
                ..
            })) => microseconds_per_quarter_note.bpm().map(|bpm| (*tick, bpm)),
            _ => None,
        })
        .collect();
    tempo_map_of(ticks_per_quarter, changes)
}

/// The tempo map of `changes`, the Set Tempo events of a timeline in the order
/// they stand. A timeline with no valid Set Tempo at its start plays at the
/// default until the first.
pub(crate) fn tempo_map_of(
    ticks_per_quarter: TicksPerQuarterNote,
    mut changes: Vec<(Tick, Bpm)>,
) -> Result<Arc<TempoMap>, tutti_tempo::TempoError> {
    // Stable: two tracks setting a tempo on one tick keep track order, and the
    // later one governs.
    changes.sort_by_key(|&(tick, _)| tick);
    let mut points: Vec<(Tick, Bpm)> = Vec::with_capacity(changes.len() + 1);
    if changes
        .first()
        .is_none_or(|&(tick, _)| tick != Tick::new(0))
    {
        points.push((Tick::new(0), DEFAULT_TEMPO));
    }
    for change in changes {
        match points.last_mut() {
            Some(last) if last.0 == change.0 => *last = change,
            _ => points.push(change),
        }
    }
    Ok(Arc::new(TempoMap::new(points.into_iter().map(
        |(tick, tempo)| TempoPoint {
            beat: tick.to_beats(ticks_per_quarter),
            tempo,
            transition: Transition::Step,
        },
    ))?))
}

#[cfg(test)]
mod tests;
