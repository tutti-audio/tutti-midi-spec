//! The Show Control grammar: the bytes after the Real Time header `7F <device_ID>` as a
//! [`Message`], built from `winnow` combinators.
//!
//! ```text
//! show_control := 02 command_format command [cc cc]              -- at most 121 bytes after 02 cf command;
//!                                                                -- cc cc, the checksum, for 20..26
//! cue          := number [ 00 list [ 00 path ] ] 00*             -- digits and `.`, as ASCII
//! opt_cue      := cue | 00*                                      -- none sent
//! field        := digits 00* | 00*                               -- a list or a path, optionally
//! time         := hr mn sc fr ff|st                              -- five bytes
//! seq          := nn nn                                          -- sequence number, LSB first
//! command      := 01 opt_cue | 02 opt_cue | 03 opt_cue           -- GO, STOP, RESUME
//!               | 04 time opt_cue | 05 cue                        -- TIMED_GO, LOAD
//!               | 06 u14 u14 [time] | 07 u7                       -- SET, FIRE
//!               | 08 | 09 | 0A | 0B opt_cue                       -- ALL_OFF, RESTORE, RESET, GO_OFF
//!               | 10 opt_cue | 11..17 field | 18 time field       -- clock commands
//!               | 19 field | 1A field                             -- MTC_CHASE_ON, MTC_CHASE_OFF
//!               | 1B..1E field                                    -- open and close list and path
//!               | 20 seq u7{4} cue | 21 seq time opt_cue        -- STANDBY, STANDING_BY
//!               | 22 seq u7{4} cue | 23 seq opt_cue             -- GO_2PC, COMPLETE
//!               | 24 seq cue | 25 status nn | 26 status nn      -- CANCEL, CANCELLED, ABORT
//! ```
//!
//! A receiver accepts more than one delimiter, also directly before `F7` (section 3.1), so
//! trailing `00` bytes read as none. A number is required when a list is sent and a list
//! when a path is: a cue that sends a list or a path without them does not match.

use winnow::Parser;
use winnow::combinator::{fail, opt, preceded, repeat};
use winnow::token::{any, literal, take_while};

use tutti_midi1::U7;

use super::{
    Checksum, Command, CommandFormat, Cue, CueField, MAX_PAYLOAD, Message,
    StandardTimeSpecification, StatusCode,
};

use crate::grammar::{Parsed, committed, recognised, unrecognised};
use crate::read::{ReadResult, u7, u14};

/// The data bytes a command holds after `02 <command_format> <command>`, with the header
/// `7F <device_ID>` and the three bytes before them inside the payload's 126.
const MAX_DATA: usize = MAX_PAYLOAD - 5;

/// The bytes of one cue field: ASCII digits and decimal points, or none.
fn cue_bytes<'i>(input: &mut &'i [u8]) -> ReadResult<&'i [u8]> {
    take_while(0.., |byte: u8| byte.is_ascii_digit() || byte == b'.').parse_next(input)
}

/// Any number of delimiters, which a receiver accepts after a field.
fn delimiters(input: &mut &[u8]) -> ReadResult<()> {
    repeat(0.., literal(0x00_u8)).parse_next(input)
}

/// `<Q_number> 00 <Q_list> 00 <Q_path>`, each optional after the number; none sent is `None`.
fn optional_cue(input: &mut &[u8]) -> ReadResult<Option<Cue>> {
    let field_after_delimiter = || opt(preceded(literal(0x00_u8), cue_bytes));
    let (number, list, path) =
        (cue_bytes, field_after_delimiter(), field_after_delimiter()).parse_next(input)?;
    delimiters.parse_next(input)?;
    let (list, path) = (list.unwrap_or_default(), path.unwrap_or_default());
    if number.is_empty() && list.is_empty() && path.is_empty() {
        return Ok(None);
    }
    match Cue::from_wire(number, list, path) {
        Ok(cue) => Ok(Some(cue)),
        Err(_) => fail.parse_next(input),
    }
}

fn cue(input: &mut &[u8]) -> ReadResult<Cue> {
    optional_cue.verify_map(|cue| cue).parse_next(input)
}

/// A list or a path alone, none sent being `None`.
fn optional_field(input: &mut &[u8]) -> ReadResult<Option<CueField>> {
    let bytes = cue_bytes.parse_next(input)?;
    delimiters.parse_next(input)?;
    if bytes.is_empty() {
        return Ok(None);
    }
    match CueField::from_bytes(bytes) {
        Ok(field) => Ok(Some(field)),
        Err(_) => fail.parse_next(input),
    }
}

fn field(input: &mut &[u8]) -> ReadResult<CueField> {
    optional_field.verify_map(|field| field).parse_next(input)
}

fn time(input: &mut &[u8]) -> ReadResult<StandardTimeSpecification> {
    (u7, u7, u7, u7, u7)
        .verify_map(|(hr, mn, sc, fr, last)| {
            StandardTimeSpecification::from_wire([hr, mn, sc, fr, last])
        })
        .parse_next(input)
}

/// `cc cc`: the checksum, the low byte first.
fn checksum(input: &mut &[u8]) -> ReadResult<Checksum> {
    (u7, u7)
        .map(|(first, second)| Checksum::from_bytes(first, second))
        .parse_next(input)
}

/// `d1 d2 d3 d4`.
fn cue_data(input: &mut &[u8]) -> ReadResult<[U7; 4]> {
    (u7, u7, u7, u7)
        .map(|(a, b, c, d)| [a, b, c, d])
        .parse_next(input)
}

/// `s1 s2`.
fn status(input: &mut &[u8]) -> ReadResult<StatusCode> {
    (u7, u7)
        .map(|(s1, s2)| StatusCode::from_bytes(s1, s2))
        .parse_next(input)
}

/// The command of `code` and its data, to the end of the message.
fn command(input: &mut &[u8], code: u8) -> ReadResult<Option<Command>> {
    Ok(Some(match code {
        0x01 => Command::Go(optional_cue.parse_next(input)?),
        0x02 => Command::Stop(optional_cue.parse_next(input)?),
        0x03 => Command::Resume(optional_cue.parse_next(input)?),
        0x04 => {
            let time = time.parse_next(input)?;
            Command::TimedGo {
                time,
                cue: optional_cue.parse_next(input)?,
            }
        }
        0x05 => Command::Load(cue.parse_next(input)?),
        0x06 => {
            let (control, value) = (u14, u14).parse_next(input)?;
            let time = if input.is_empty() {
                None
            } else {
                Some(time.parse_next(input)?)
            };
            Command::Set {
                control,
                value,
                time,
            }
        }
        0x07 => Command::Fire(u7.parse_next(input)?),
        0x08 => Command::AllOff,
        0x09 => Command::Restore,
        0x0A => Command::Reset,
        0x0B => Command::GoOff(optional_cue.parse_next(input)?),
        0x10 => Command::GoJamClock(optional_cue.parse_next(input)?),
        0x11 => Command::StandbyPlus(optional_field.parse_next(input)?),
        0x12 => Command::StandbyMinus(optional_field.parse_next(input)?),
        0x13 => Command::SequencePlus(optional_field.parse_next(input)?),
        0x14 => Command::SequenceMinus(optional_field.parse_next(input)?),
        0x15 => Command::StartClock(optional_field.parse_next(input)?),
        0x16 => Command::StopClock(optional_field.parse_next(input)?),
        0x17 => Command::ZeroClock(optional_field.parse_next(input)?),
        0x18 => {
            let time = time.parse_next(input)?;
            Command::SetClock {
                time,
                list: optional_field.parse_next(input)?,
            }
        }
        0x19 => Command::MtcChaseOn(optional_field.parse_next(input)?),
        0x1A => Command::MtcChaseOff(optional_field.parse_next(input)?),
        0x1B => Command::OpenCueList(field.parse_next(input)?),
        0x1C => Command::CloseCueList(field.parse_next(input)?),
        0x1D => Command::OpenCuePath(field.parse_next(input)?),
        0x1E => Command::CloseCuePath(field.parse_next(input)?),
        0x20 => {
            let (sequence, data) = (u14, cue_data).parse_next(input)?;
            Command::Standby {
                sequence,
                data,
                cue: cue.parse_next(input)?,
            }
        }
        0x21 => {
            let (sequence, max_time) = (u14, time).parse_next(input)?;
            Command::StandingBy {
                sequence,
                max_time,
                cue: optional_cue.parse_next(input)?,
            }
        }
        0x22 => {
            let (sequence, data) = (u14, cue_data).parse_next(input)?;
            Command::Go2pc {
                sequence,
                data,
                cue: cue.parse_next(input)?,
            }
        }
        0x23 => {
            let sequence = u14.parse_next(input)?;
            Command::Complete {
                sequence,
                cue: optional_cue.parse_next(input)?,
            }
        }
        0x24 => {
            let sequence = u14.parse_next(input)?;
            Command::Cancel {
                sequence,
                cue: cue.parse_next(input)?,
            }
        }
        0x25 => {
            let (status, sequence) = (status, u14).parse_next(input)?;
            Command::Cancelled { status, sequence }
        }
        0x26 => {
            let (status, sequence) = (status, u14).parse_next(input)?;
            Command::Abort { status, sequence }
        }
        _ => return Ok(None),
    }))
}

/// Whether a command code carries a checksum: the two-phase commit messages.
const fn has_checksum(code: u8) -> bool {
    matches!(code, 0x20..=0x26)
}

/// `02 <command_format> <command> <data>`, to the end of the message, and the checksum a
/// two-phase commit message carried, for the caller to verify.
pub(crate) fn parse(input: &mut &[u8]) -> ReadResult<Parsed<Message>> {
    literal(0x02_u8).parse_next(input)?;
    let format = committed(any.parse_next(input))?;
    let Some(format) = CommandFormat::new(format) else {
        return unrecognised();
    };
    let code = committed(any.parse_next(input))?;
    if input.len() > MAX_DATA {
        return committed(fail.parse_next(input));
    }
    let found = if has_checksum(code) {
        Some(committed(checksum.parse_next(input))?)
    } else {
        None
    };
    // The data fits 121 bytes, so the message does too.
    let command = recognised(command(input, code))?;
    let message = Message { format, command };
    Ok(match found {
        Some(found) => Parsed::checked(message, crate::universal::Checksum::TwoPhase(found)),
        None => Parsed::unchecked(message),
    })
}
