//! The MTC Cueing grammar: the bytes after the Universal header `<class> <device ID>` as an
//! [`SetUp`] or an [`Message`].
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
use tutti_midi1::data_types::U4;

use super::{AdditionalInformation, Event, Message, SetUp, SetUpTime, SetUpType, Special};
use crate::grammar::Parsed;
use crate::mtc::{Rate, TimeCode};
use crate::read::{ReadResult, field, u7, u7s, u14};
use crate::universal::MalformedError;

/// `hr mn sc fr ff|st`, and `None` for a time that is no time code.
fn time(input: &mut &[u8]) -> ReadResult<(Rate, Option<SetUpTime>)> {
    let [hr, mn, sc, fr] = u7s(input)?;
    let fraction = u7(input)?.get();
    let (rate, _) = Rate::from_hours_byte(hr);
    let time = TimeCode::from_hours_byte(hr, mn, sc, fr)
        .zip(machine_control::Subframes::new(fraction))
        .map(|(time_code, fractional_frames)| SetUpTime {
            time_code,
            fractional_frames,
        });
    Ok((rate, time))
}

/// The rest of the message as nibbles.
fn info(input: &mut &[u8]) -> ReadResult<AdditionalInformation> {
    let mut info = AdditionalInformation::empty();
    while !input.is_empty() {
        info.push(field(input, U4::new)?)
            .map_err(|_| MalformedError::Field)?;
    }
    Ok(info)
}

/// The event of type `st` (an event type both forms have), its number and information; `None`
/// when `st` is no such type.
fn event(input: &mut &[u8], st: u8) -> ReadResult<Option<Event>> {
    let number = u14(input)?;
    Ok(Some(match st {
        0x01 => Event::PunchIn(number),
        0x02 => Event::PunchOut(number),
        0x05 => Event::EventStart(number),
        0x06 => Event::EventStop(number),
        0x07 => Event::EventStartWithAdditionalInformation(number, info(input)?),
        0x08 => Event::EventStopWithAdditionalInformation(number, info(input)?),
        0x0B => Event::CuePoint(number),
        0x0C => Event::CuePointWithAdditionalInformation(number, info(input)?),
        0x0E => Event::EventName(number, info(input)?),
        _ => return Ok(None),
    }))
}

/// `sl sm` of a Special event: `sl` the code and `sm` zero; `None` for a reserved code or an `sm`
/// that is not zero.
fn special(input: &mut &[u8]) -> ReadResult<Option<Special>> {
    let [code, zero] = u7s(input)?;
    Ok(Special::new(code.get()).filter(|_| zero.get() == 0))
}

/// After `04` (the Non-Real Time set-up): `st time number info?`.
pub(crate) fn parse_set_up(input: &mut &[u8]) -> ReadResult<Option<Parsed<SetUp>>> {
    let st = u7(input)?.get();
    let (rate, time) = time(input)?;
    let action = match st {
        0x00 => match special(input)? {
            Some(special) => SetUpType::Special(special),
            None => return Ok(None),
        },
        0x03 => SetUpType::DeletePunchIn(u14(input)?),
        0x04 => SetUpType::DeletePunchOut(u14(input)?),
        0x09 => SetUpType::DeleteEventStart(u14(input)?),
        0x0A => SetUpType::DeleteEventStop(u14(input)?),
        0x0D => SetUpType::DeleteCuePoint(u14(input)?),
        _ => match event(input, st)? {
            Some(event) => SetUpType::Event(event),
            None => return Ok(None),
        },
    };
    let time = match (time, &action) {
        (Some(time), _) => time,
        // These four ignore the event time field, so any bytes there are read as midnight.
        (
            None,
            SetUpType::Special(
                Special::EnableEventList
                | Special::DisableEventList
                | Special::ClearEventList
                | Special::SystemStop,
            ),
        ) => SetUpTime {
            time_code: TimeCode::from_frame_count(0, rate),
            fractional_frames: machine_control::Subframes::new(0).ok_or(MalformedError::Field)?,
        },
        (None, _) => return Err(MalformedError::Field),
    };
    Ok(Some(Parsed::unchecked(SetUp { time, action })))
}

/// After `05` (the Real Time cueing): `st number info?`. A Special is System Stop only.
pub(crate) fn parse_cueing(input: &mut &[u8]) -> ReadResult<Option<Parsed<Message>>> {
    let st = u7(input)?.get();
    Ok(match st {
        0x00 => match special(input)? {
            Some(Special::SystemStop) => Some(Message::SystemStop),
            _ => None,
        },
        _ => event(input, st)?.map(Message::Event),
    }
    .map(Parsed::unchecked))
}
