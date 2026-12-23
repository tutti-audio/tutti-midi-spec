//! The events of a sequence as UMP packets with their positions in beats: a
//! [`Timeline`] and the [`Dropped`] reasons for the events that have no packet.

use alloc::vec::Vec;
use tutti_midi1::U7;
use tutti_ump::Form;
use tutti_ump::sysex7;
use tutti_ump::{Group, Ump};
use tutti_units::Beat;

#[cfg(doc)]
use super::Sequence;
use super::{DividedSysex, SysexRole, Then, channel_packet};
use crate::smf::sysex;
use crate::smf::track::Event;

/// A sequence's events as UMP packets with their positions in beats, ready to
/// play, plus the events that could not be converted. Returned by
/// [`Sequence::timeline`].
///
/// SMF 1.0 section 3.3 (Set Tempo, Time Signature) and section 2.1 (division).
#[derive(Clone, Debug, PartialEq, Default)]
#[must_use = "`dropped` lists the events with no packet"]
#[non_exhaustive]
pub struct Timeline {
    /// The UMP packets in time order, each with its beat.
    pub packets: Vec<(Beat, Ump)>,
    /// The [`SysEx`](Event::SysEx) and [`Escape`](super::sysex::Event::Escape) events that
    /// have no UMP packet, each with its beat and the reason, in order. If one
    /// split message cannot be converted, every part of it is listed.
    pub dropped: Vec<(Beat, Event, Dropped)>,
}

/// The reason a System Exclusive event is not in [`Timeline::packets`]; see
/// [`Timeline::dropped`].
///
/// SMF 1.0 section 3.2 (System Exclusive events).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Dropped {
    /// An `F7` event that does not continue a split message. It holds
    /// arbitrary bytes (SMF 1.0 section 3.2), which a UMP System Exclusive
    /// packet cannot carry.
    BareEscape,
    /// A part of a split message that never received its closing `F7`: another
    /// MIDI event, another `F0` or the end of the file came first.
    Unfinished,
    /// A part of a message with a byte of 128 or more, which a 7-bit System
    /// Exclusive packet cannot hold.
    NotSevenBit,
}

impl Timeline {
    /// The packets of `events`, by [`Sequence::timeline`]'s rule.
    pub(super) fn new<'a>(events: impl Iterator<Item = (Beat, &'a Event)>) -> Self {
        let mut timeline = Self::default();
        let mut divided = DividedSysex::new();
        for (beat, event) in events {
            let fed = divided.feed(SysexRole::from(event), (beat, event));
            timeline.abandon(fed.interrupted);
            match (event, fed.then) {
                (Event::SysEx(sysex::Event::Complete(_)), _) => timeline.complete(&[(beat, event)]),
                (_, Then::Closed(parts)) => timeline.complete(&parts),
                (_, Then::Bare) => timeline.discard(beat, event, Dropped::BareEscape),
                (Event::Midi { channel, message }, _) => timeline
                    .packets
                    .push((beat, channel_packet(*channel, *message))),
                _ => {}
            }
        }
        timeline.abandon(divided.finish());
        timeline
    }

    fn discard(&mut self, beat: Beat, event: &Event, why: Dropped) {
        self.dropped.push((beat, event.clone(), why));
    }

    /// Reports the divided message left unfinished, if one is open.
    fn abandon(&mut self, open: Vec<(Beat, &Event)>) {
        for (beat, event) in open {
            self.dropped
                .push((beat, event.clone(), Dropped::Unfinished));
        }
    }

    /// The packets of one message, whole in one event or divided into the
    /// `parts` (the last ending in `F7`): each part's bytes in packets of up to
    /// six at the part's beat, the first of the message a Start, the last an
    /// End, any between Continues, and a message of one packet a Complete.
    fn complete(&mut self, parts: &[(Beat, &Event)]) {
        // The data of each part, `F7` of the last cut, as 7-bit bytes: a
        // message with any other byte has no packets.
        let payloads: Option<Vec<(Beat, Vec<U7>)>> = parts
            .iter()
            .enumerate()
            .map(|(i, &(beat, event))| {
                let bytes: Option<Vec<U7>> = match event {
                    Event::SysEx(
                        sysex::Event::Complete(data) | sysex::Event::FirstPacket(data),
                    ) => Some(data.to_vec()),
                    // The last packet of a divided message ends in `F7`, which
                    // no SysEx7 packet holds.
                    Event::SysEx(sysex::Event::Escape(data)) => {
                        let data = if i + 1 == parts.len() {
                            &data[..data.len() - 1]
                        } else {
                            &data[..]
                        };
                        data.iter().map(|&b| U7::new(b)).collect()
                    }
                    _ => Some(Vec::new()),
                };
                bytes.map(|bytes| (beat, bytes))
            })
            .collect();
        let Some(payloads) = payloads else {
            for &(beat, event) in parts {
                self.discard(beat, event, Dropped::NotSevenBit);
            }
            return;
        };
        // An empty part still sends a packet: its pause is the message's.
        let last = payloads.len() - 1;
        for (i, (beat, bytes)) in payloads.iter().enumerate() {
            let part = match i {
                0 if last == 0 => Form::Complete,
                0 => Form::Start,
                i if i == last => Form::End,
                _ => Form::Continue,
            };
            for packet in sysex7::Packets::from_part(Group::MIN, bytes, part) {
                self.packets.push((*beat, packet));
            }
        }
    }
}
