use tutti_ump::sysex::{Sysex7Packets, Sysex7Part};
use tutti_ump::{MidiGroup, U7, Ump};
use tutti_units::Beat;

#[cfg(doc)]
use super::MetricalView;
use super::{SmfEvent, SysEx, channel_packet};

/// Events as the packets a clip plays ([`MetricalView::timeline`]), and the events
/// that gave none.
#[derive(Clone, Debug, PartialEq, Default)]
#[must_use = "`dropped` lists the events with no packet"]
#[non_exhaustive]
pub struct SmfTimeline {
    /// The packets at their beats, in order.
    pub packets: Vec<(Beat, Ump)>,
    /// The [`SysEx`](SmfEvent::SysEx) and [`Escape`](SmfEvent::Escape)
    /// events that have no packet, at their beats and with why, in order. A divided message that gave none is all
    /// of its parts.
    pub dropped: Vec<(Beat, SmfEvent, TimelineDrop)>,
}

/// Why an event of [`MetricalView::timeline`] has no packet ([`SmfTimeline::dropped`]).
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

/// The bytes of a System Exclusive message run, `F7` terminated.
pub(crate) fn ends_in_f7(data: &[u8]) -> bool {
    data.last() == Some(&0xF7)
}

impl SmfTimeline {
    /// The packets of `events`, by [`MetricalView::timeline`]'s rule.
    pub(super) fn of<'a>(events: impl Iterator<Item = (Beat, &'a SmfEvent)>) -> Self {
        let mut timeline = Self::default();
        // The parts of the divided message being read: its `F0` event, then
        // the `F7` events after it.
        let mut open: Vec<(Beat, &SmfEvent)> = Vec::new();
        for (beat, event) in events {
            match event {
                SmfEvent::SysEx(sysex) => {
                    timeline.abandon(&mut open);
                    match sysex {
                        SysEx::Complete(_) => timeline.complete(&[(beat, event)]),
                        SysEx::Start(_) => open.push((beat, event)),
                    }
                }
                SmfEvent::Escape(_) if open.is_empty() => {
                    timeline.discard(beat, event, TimelineDrop::BareEscape);
                }
                SmfEvent::Escape(data) => {
                    open.push((beat, event));
                    if ends_in_f7(data) {
                        timeline.complete(&open);
                        open.clear();
                    }
                }
                SmfEvent::Channel { channel, message } => {
                    timeline.abandon(&mut open);
                    timeline
                        .packets
                        .push((beat, channel_packet(*channel, *message)));
                }
                SmfEvent::Meta(_) => {}
            }
        }
        timeline.abandon(&mut open);
        timeline
    }

    fn discard(&mut self, beat: Beat, event: &SmfEvent, why: TimelineDrop) {
        self.dropped.push((beat, event.clone(), why));
    }

    /// Reports the divided message left unfinished, if one is open.
    fn abandon(&mut self, open: &mut Vec<(Beat, &SmfEvent)>) {
        for (beat, event) in open.drain(..) {
            self.dropped
                .push((beat, event.clone(), TimelineDrop::Unfinished));
        }
    }

    /// The packets of one message, whole in one event or divided into the
    /// `parts` (the last ending in `F7`): each part's bytes in packets of up to
    /// six at the part's beat, the first of the message a Start, the last an
    /// End, any between Continues, and a message of one packet a Complete.
    fn complete(&mut self, parts: &[(Beat, &SmfEvent)]) {
        // The data of each part, `F7` of the last cut, as 7-bit bytes: a
        // message with any other byte has no packets.
        let payloads: Option<Vec<(Beat, Vec<U7>)>> = parts
            .iter()
            .enumerate()
            .map(|(i, &(beat, event))| {
                let bytes: Option<Vec<U7>> = match event {
                    SmfEvent::SysEx(sysex) => Some(sysex.data().to_vec()),
                    // The last packet of a divided message ends in `F7`, which
                    // no SysEx7 packet holds.
                    SmfEvent::Escape(data) => {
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
                0 if last == 0 => Sysex7Part::Only,
                0 => Sysex7Part::First,
                i if i == last => Sysex7Part::Last,
                _ => Sysex7Part::Middle,
            };
            for packet in Sysex7Packets::part(MidiGroup::MIN, bytes, part) {
                self.packets.push((*beat, packet));
            }
        }
    }
}
