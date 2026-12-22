//! The MTC Cueing grammar: the bytes after the Universal header `<class> <device ID>` as an
//! [`SetUp`] or an [`Message`], built from `winnow` combinators.
//!
//! ```text
//! set_up  := 04 st time number info?                     -- Non-Real Time
//! cueing  := 05 st number info?                          -- Real Time
//! time    := hr mn sc fr ff
//! number  := sl sm                                       -- 14 bits, LSB first
//! info    := nibble*                                     -- 0000nnnn, at most 128; types 07 08 0C 0E
//! st      := 00 (special: sl 00) | 01 02 05 06 07 08 0B 0C 0E | 03 04 09 0A 0D (set-up only)
//! ```

use crate::machine_control;
use winnow::Parser;
use winnow::combinator::fail;
use winnow::token::any;

use tutti_midi1::U7;
use tutti_midi1::data_types::U4;

use super::{AdditionalInformation, Event, Message, SetUp, SetUpTime, SetUpType, Special};
use crate::grammar::{Parsed, family};
use crate::mtc::TimeCode;
use crate::read::{ReadResult, u7, u14};

fn time(input: &mut &[u8]) -> ReadResult<SetUpTime> {
    (
        u7,
        u7,
        u7,
        u7,
        any.verify_map(machine_control::Subframes::new),
    )
        .verify_map(|(hr, mn, sc, fr, fractional_frames)| {
            Some(SetUpTime {
                time_code: TimeCode::from_hours_byte(hr, mn, sc, fr)?,
                fractional_frames,
            })
        })
        .parse_next(input)
}

/// The rest of the message as nibbles.
fn info(input: &mut &[u8]) -> ReadResult<AdditionalInformation> {
    let mut info = AdditionalInformation::empty();
    while !input.is_empty() {
        let nibble = any.verify_map(U4::new).parse_next(input)?;
        if info.push(nibble).is_err() {
            return fail.parse_next(input);
        }
    }
    Ok(info)
}

/// The event of type `st` (an event type both forms have), its number and information; `None`
/// when `st` is no such type.
fn event(input: &mut &[u8], st: u8) -> ReadResult<Option<Event>> {
    let number = u14.parse_next(input)?;
    Ok(Some(match st {
        0x01 => Event::PunchIn(number),
        0x02 => Event::PunchOut(number),
        0x05 => Event::EventStart(number),
        0x06 => Event::EventStop(number),
        0x07 => Event::EventStartWithAdditionalInformation(number, info.parse_next(input)?),
        0x08 => Event::EventStopWithAdditionalInformation(number, info.parse_next(input)?),
        0x0B => Event::CuePoint(number),
        0x0C => Event::CuePointWithAdditionalInformation(number, info.parse_next(input)?),
        0x0E => Event::EventName(number, info.parse_next(input)?),
        _ => return Ok(None),
    }))
}

/// `sl sm` of a Special event: `sl` the code and `sm` zero; `None` for a reserved code or an `sm`
/// that is not zero.
fn special(input: &mut &[u8]) -> ReadResult<Option<Special>> {
    let (code, zero): (U7, U7) = (u7, u7).parse_next(input)?;
    Ok(Special::new(code.get()).filter(|_| zero.get() == 0))
}

/// `04`, and its `st time number info?` (the Non-Real Time set-up).
pub(crate) fn parse_set_up(input: &mut &[u8]) -> ReadResult<Parsed<SetUp>> {
    family(0x04, |input, st| {
        let time = time.parse_next(input)?;
        let action = match st {
            0x00 => match special.parse_next(input)? {
                Some(special) => SetUpType::Special(special),
                None => return Ok(None),
            },
            0x03 => SetUpType::DeletePunchIn(u14.parse_next(input)?),
            0x04 => SetUpType::DeletePunchOut(u14.parse_next(input)?),
            0x09 => SetUpType::DeleteEventStart(u14.parse_next(input)?),
            0x0A => SetUpType::DeleteEventStop(u14.parse_next(input)?),
            0x0D => SetUpType::DeleteCuePoint(u14.parse_next(input)?),
            _ => match event(input, st)? {
                Some(event) => SetUpType::Event(event),
                None => return Ok(None),
            },
        };
        Ok(Some(Parsed::unchecked(SetUp { time, action })))
    })
    .parse_next(input)
}

/// `05`, and its `st number info?` (the Real Time cueing): a Special is System Stop only.
pub(crate) fn parse_cueing(input: &mut &[u8]) -> ReadResult<Parsed<Message>> {
    family(0x05, |input, st| {
        Ok(match st {
            0x00 => match special.parse_next(input)? {
                Some(Special::SystemStop) => Some(Message::SystemStop),
                _ => None,
            },
            _ => event(input, st)?.map(Message::Event),
        }
        .map(Parsed::unchecked))
    })
    .parse_next(input)
}
