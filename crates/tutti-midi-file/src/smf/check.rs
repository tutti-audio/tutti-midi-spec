use super::{DividedSysex, SysexRole};
use super::{Kind, Tick};
use crate::smf;
use crate::smf::meta;
use crate::smf::read::BuildError;
use crate::smf::track::{Event, Track};

/// The rules of one track `track` and where it `end`s: no gap past the
/// delta's 28 bits, only events an SMF holds, and not ending too long after its
/// last event. The events are in order and the end is not before the last of
/// them, as a [`Track`] holds them.
pub(crate) fn check_track(
    track: usize,
    events: &[(Tick, Event)],
    end: Tick,
) -> Result<(), BuildError> {
    // The events are in order and `end` is not before the last, so a gap is
    // `Some`; a delta is a vlq, at most `VLQ_MAX`.
    let too_wide = |from: Tick, to: Tick| {
        to.checked_ticks_since(from)
            .is_some_and(|gap| gap > smf::VLQ_MAX)
    };
    let mut at = Tick::new(0);
    for (tick, _) in events {
        if too_wide(at, *tick) {
            return Err(BuildError::DeltaTimeTooLarge { track, tick: *tick });
        }
        at = *tick;
    }
    if too_wide(at, end) {
        return Err(BuildError::EndOfTrackDeltaTimeTooLarge { track, end });
    }
    Ok(())
}

/// The rules a writer holds an SMF's tracks to that no type makes unwritable
/// (SMF 1.0 sections 2.2 and 3), that a reader keeps a file without: a divided
/// System Exclusive message ends in an `F7` packet with no channel message or
/// other `F0` event between its packets; the Set Tempo and Time Signature of a
/// format 1 file are in its first track.
pub(crate) fn check_smf(kind: Kind, tracks: &[Track]) -> Result<(), BuildError> {
    for (track, body) in tracks.iter().enumerate() {
        let mut divided = DividedSysex::new();
        for &(at, ref event) in body.events() {
            let fed = divided.feed(SysexRole::from(event), at);
            if !fed.interrupted.is_empty() {
                return Err(BuildError::SysExInterrupted { track, tick: at });
            }
            if kind == Kind::Format1
                && track > 0
                && matches!(
                    event,
                    Event::Meta(
                        meta::Event::SetTempo(crate::smf::meta::SetTempo { .. })
                            | meta::Event::TimeSignature(crate::smf::meta::TimeSignature { .. })
                    )
                )
            {
                return Err(BuildError::TempoMapNotInFirstTrack { track, tick: at });
            }
        }
        if let Some(&at) = divided.finish().first() {
            return Err(BuildError::SysExNotEnded { track, tick: at });
        }
    }
    Ok(())
}
