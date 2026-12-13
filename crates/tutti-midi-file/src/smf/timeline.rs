use tutti_midi1::U7;
use tutti_ump::sysex7;
use tutti_ump::sysex7::SysEx7Part;
use tutti_ump::{MidiGroup, Ump};
use tutti_units::Beat;

#[cfg(doc)]
use super::Sequence;
use super::{Event, RunPart, SysEx, SysexRun, Then, channel_packet};

/// Events as the packets a clip plays ([`Sequence::timeline`]), and the events
/// that gave none.
#[derive(Clone, Debug, PartialEq, Default)]
#[must_use = "`dropped` lists the events with no packet"]
#[non_exhaustive]
pub struct Timeline {
    /// The packets at their beats, in order.
    pub packets: Vec<(Beat, Ump)>,
    /// The [`SysEx`](Event::SysEx) and [`Escape`](SysEx::Escape)
    /// events that have no packet, at their beats and with why, in order. A divided message that gave none is all
    /// of its parts.
    pub dropped: Vec<(Beat, Event, TimelineDrop)>,
}

/// Why an event of [`Sequence::timeline`] has no packet ([`Timeline::dropped`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TimelineDrop {
    /// An `F7` event with no divided message open: the escape of arbitrary
    /// bytes SMF 1.0 section 3.2 allows, which no SysEx7 packet holds.
    BareEscape,
    /// A part of a divided message that was never ended: a transmittable
    /// event, the next `F0` event or the end of the file came before its `F7`.
    Unfinished,
    /// A part of a message with a byte of 128 or more, which SysEx7 does not
    /// carry.
    NotSevenBit,
}

impl Timeline {
    /// The packets of `events`, by [`Sequence::timeline`]'s rule.
    pub(super) fn new<'a>(events: impl Iterator<Item = (Beat, &'a Event)>) -> Self {
        let mut timeline = Self::default();
        let mut run = SysexRun::new();
        for (beat, event) in events {
            let fed = run.feed(RunPart::from(event), (beat, event));
            timeline.abandon(fed.interrupted);
            match (event, fed.then) {
                (Event::SysEx(SysEx::Complete(_)), _) => timeline.complete(&[(beat, event)]),
                (_, Then::Closed(parts)) => timeline.complete(&parts),
                (_, Then::Bare) => timeline.discard(beat, event, TimelineDrop::BareEscape),
                (Event::Midi { channel, message }, _) => timeline
                    .packets
                    .push((beat, channel_packet(*channel, *message))),
                _ => {}
            }
        }
        timeline.abandon(run.finish());
        timeline
    }

    fn discard(&mut self, beat: Beat, event: &Event, why: TimelineDrop) {
        self.dropped.push((beat, event.clone(), why));
    }

    /// Reports the divided message left unfinished, if one is open.
    fn abandon(&mut self, open: Vec<(Beat, &Event)>) {
        for (beat, event) in open {
            self.dropped
                .push((beat, event.clone(), TimelineDrop::Unfinished));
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
                    Event::SysEx(SysEx::Complete(data) | SysEx::Start(data)) => Some(data.to_vec()),
                    // The last packet of a divided message ends in `F7`, which
                    // no SysEx7 packet holds.
                    Event::SysEx(SysEx::Escape(data)) => {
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
                self.discard(beat, event, TimelineDrop::NotSevenBit);
            }
            return;
        };
        // An empty part still sends a packet: its pause is the message's.
        let last = payloads.len() - 1;
        for (i, (beat, bytes)) in payloads.iter().enumerate() {
            let part = match i {
                0 if last == 0 => SysEx7Part::Only,
                0 => SysEx7Part::First,
                i if i == last => SysEx7Part::Last,
                _ => SysEx7Part::Middle,
            };
            for packet in sysex7::Packets::part(MidiGroup::MIN, bytes, part) {
                self.packets.push((*beat, packet));
            }
        }
    }
}
