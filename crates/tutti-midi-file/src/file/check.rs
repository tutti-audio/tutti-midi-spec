use super::timeline::ends_in_f7;
use super::{Meta, SmfEvent, SmfFormat, SysEx, Tick, Track};
use crate::{TracksError, smf};

/// The rules of one track `track` and where it `end`s: no gap past the
/// delta's 28 bits, only events an SMF holds, and not ending too long after its
/// last event. The events are in order and the end is not before the last of
/// them, as a [`Track`] holds them.
pub(crate) fn check_run(
    track: usize,
    events: &[(Tick, SmfEvent)],
    end: Tick,
) -> Result<(), TracksError> {
    // The events are in order and `end` is not before the last, so a gap is
    // `Some`; a delta is a vlq, at most `VLQ_MAX`.
    let too_wide =
        |from: Tick, to: Tick| to.ticks_since(from).is_some_and(|gap| gap > smf::VLQ_MAX);
    let mut at = Tick(0);
    for (tick, _) in events {
        if too_wide(at, *tick) {
            return Err(TracksError::Gap { track, at: *tick });
        }
        at = *tick;
    }
    if too_wide(at, end) {
        return Err(TracksError::EndTooFar { track, end });
    }
    Ok(())
}

/// The rules a writer holds an SMF's tracks to that no type makes unwritable
/// (SMF 1.0 sections 2.2 and 3), that a reader keeps a file without: a divided
/// System Exclusive message ends in an `F7` packet with no channel message or
/// other `F0` event between its packets; the Set Tempo and Time Signature of a
/// format 1 file are in its first track.
pub(crate) fn check_smf(format: SmfFormat, tracks: &[Track]) -> Result<(), TracksError> {
    for (track, body) in tracks.iter().enumerate() {
        // The tick of the first packet of a divided message not yet ended by an `F7`.
        let mut open: Option<Tick> = None;
        for &(at, ref event) in body.events() {
            match event {
                SmfEvent::SysEx(_) | SmfEvent::Channel { .. } if open.is_some() => {
                    return Err(TracksError::SysExInterrupted { track, at });
                }
                SmfEvent::SysEx(SysEx::Start(_)) => open = Some(at),
                SmfEvent::Escape(data) if open.is_some() && ends_in_f7(data) => open = None,
                SmfEvent::Meta(Meta::Tempo { .. } | Meta::TimeSignature { .. })
                    if format == SmfFormat::Parallel && track > 0 =>
                {
                    return Err(TracksError::TempoMapNotInFirstTrack { track, at });
                }
                _ => {}
            }
        }
        if let Some(at) = open {
            return Err(TracksError::SysExNotEnded { track, at });
        }
    }
    Ok(())
}
