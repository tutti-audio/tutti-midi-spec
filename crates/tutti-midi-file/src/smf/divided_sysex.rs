//! A divided System Exclusive message being open (SMF 1.0 section 3.2), once.
//!
//! A divided message is an `F0` event and the `F7` events after it, the last
//! ending in `F7`, with no channel message or other `F0` event between. The
//! writer's check, the reader's repair and the clip timeline each walk a track's
//! events by that rule, each with its own record of a part ([`DividedSysex`]'s `P`).

use crate::smf::ESCAPE_STATUS;
use crate::smf::sysex;
use crate::smf::track::Event;
use alloc::vec;
use alloc::vec::Vec;

/// What an event is to a divided message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SysexRole {
    /// An `F0` event that is a whole message.
    Whole,
    /// An `F0` event that is the first packet of a divided message.
    Start,
    /// An `F7` event: a packet of a divided message when one is open; it `ends`
    /// the message when its bytes end in `F7`.
    Escape { ends: bool },
    /// An `F0` event with an 8-bit byte, which a reader keeps as an `F7` event
    /// of its own and which is no packet of a message.
    Raw,
    /// A channel message.
    Channel,
    /// A meta event, which touches no message.
    Meta,
}

/// The part `event` is.
impl From<&Event> for SysexRole {
    fn from(event: &Event) -> Self {
        match event {
            Event::SysEx(sysex::Event::Complete(_)) => Self::Whole,
            Event::SysEx(sysex::Event::FirstPacket(_)) => Self::Start,
            Event::SysEx(sysex::Event::Escape(data)) => Self::Escape {
                ends: data.last() == Some(&ESCAPE_STATUS),
            },
            Event::Midi { .. } => Self::Channel,
            Event::Meta(_) => Self::Meta,
        }
    }
}

/// What a [`DividedSysex`] did with an event, beyond the parts it cut short.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Then<P> {
    /// The event is no part of a message: a channel message, a meta event, an
    /// `F0` event of its own (a whole or a raw one).
    Outside,
    /// The event is a packet of the open divided message, which goes on.
    Continues,
    /// The event ended the divided message: its parts, the event's last.
    Closed(Vec<P>),
    /// An `F7` event with no divided message open: the escape of arbitrary
    /// bytes.
    Bare,
}

/// An event fed to a [`DividedSysex`]: the parts of an open message it interrupted,
/// and what became of the event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Fed<P> {
    /// The open message's parts, when this event is a channel message or an
    /// `F0` event: that message is never ended. Empty when none was open.
    pub(crate) interrupted: Vec<P>,
    pub(crate) then: Then<P>,
}

/// The divided message open on a track so far, as its parts `P`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DividedSysex<P> {
    parts: Vec<P>,
}

impl<P> DividedSysex<P> {
    pub(crate) const fn new() -> Self {
        Self { parts: Vec::new() }
    }

    /// Takes the next event of the track, `part` being its record.
    pub(crate) fn feed(&mut self, kind: SysexRole, part: P) -> Fed<P> {
        match kind {
            SysexRole::Meta => Fed {
                interrupted: Vec::new(),
                then: Then::Outside,
            },
            SysexRole::Whole | SysexRole::Raw | SysexRole::Channel => Fed {
                interrupted: core::mem::take(&mut self.parts),
                then: Then::Outside,
            },
            SysexRole::Start => {
                let interrupted = core::mem::replace(&mut self.parts, vec![part]);
                Fed {
                    interrupted,
                    then: Then::Continues,
                }
            }
            SysexRole::Escape { .. } if self.parts.is_empty() => Fed {
                interrupted: Vec::new(),
                then: Then::Bare,
            },
            SysexRole::Escape { ends } => {
                self.parts.push(part);
                let then = if ends {
                    Then::Closed(core::mem::take(&mut self.parts))
                } else {
                    Then::Continues
                };
                Fed {
                    interrupted: Vec::new(),
                    then,
                }
            }
        }
    }

    /// The parts of the message the track ended inside of, none when it ended
    /// outside one.
    pub(crate) fn finish(self) -> Vec<P> {
        self.parts
    }
}

#[cfg(test)]
mod tests;
