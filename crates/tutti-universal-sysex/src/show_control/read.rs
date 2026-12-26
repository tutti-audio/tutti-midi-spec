//! The Show Control grammar: the bytes after the Real Time header `7F <device_ID>` as a
//! [`Message`].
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

use super::{
    Checksum, Command, CommandFormat, Cue, CueField, MAX_PAYLOAD, Message, SequenceNumber,
    StandardTimeSpecification, StatusCode,
};

use crate::grammar::Parsed;
use crate::read::{ReadResult, byte, u7, u7s, u14};
use crate::universal::MalformedError;

/// The data bytes a command holds after `02 <command_format> <command>`, with the header
/// `7F <device_ID>` and the three bytes before them inside the payload's 126.
const MAX_DATA: usize = MAX_PAYLOAD - 5;

/// The bytes of one cue field: ASCII digits and decimal points, or none.
fn cue_bytes<'a>(input: &mut &'a [u8]) -> &'a [u8] {
    let len = input
        .iter()
        .take_while(|&&byte| byte.is_ascii_digit() || byte == b'.')
        .count();
    let (bytes, rest) = input.split_at(len);
    *input = rest;
    bytes
}

/// A delimiter and the field after it, when one is there.
fn delimited_field<'a>(input: &mut &'a [u8]) -> Option<&'a [u8]> {
    *input = input.strip_prefix(&[0x00])?;
    Some(cue_bytes(input))
}

/// Any number of delimiters, which a receiver accepts after a field.
fn delimiters(input: &mut &[u8]) {
    while let Some(rest) = input.strip_prefix(&[0x00]) {
        *input = rest;
    }
}

/// `<Q_number> 00 <Q_list> 00 <Q_path>`, each optional after the number; none sent is `None`.
fn optional_cue(input: &mut &[u8]) -> ReadResult<Option<Cue>> {
    let number = cue_bytes(input);
    let list = delimited_field(input).unwrap_or_default();
    let path = delimited_field(input).unwrap_or_default();
    delimiters(input);
    if number.is_empty() && list.is_empty() && path.is_empty() {
        return Ok(None);
    }
    Cue::from_wire(number, list, path)
        .map(Some)
        .map_err(|_| MalformedError::Field)
}

fn cue(input: &mut &[u8]) -> ReadResult<Cue> {
    optional_cue(input)?.ok_or(MalformedError::Field)
}

/// A list or a path alone, none sent being `None`.
fn optional_field(input: &mut &[u8]) -> ReadResult<Option<CueField>> {
    let bytes = cue_bytes(input);
    delimiters(input);
    if bytes.is_empty() {
        return Ok(None);
    }
    CueField::from_bytes(bytes)
        .map(Some)
        .map_err(|_| MalformedError::Field)
}

fn required_field(input: &mut &[u8]) -> ReadResult<CueField> {
    optional_field(input)?.ok_or(MalformedError::Field)
}

fn time(input: &mut &[u8]) -> ReadResult<StandardTimeSpecification> {
    StandardTimeSpecification::from_wire(u7s(input)?).ok_or(MalformedError::Field)
}

/// `nn nn`: the sequence number, `None` for the reserved 0.
fn sequence(input: &mut &[u8]) -> ReadResult<Option<SequenceNumber>> {
    Ok(SequenceNumber::new(u14(input)?.get()))
}

/// `cc cc`: the checksum, the low byte first.
fn checksum(input: &mut &[u8]) -> ReadResult<Checksum> {
    let [first, second] = u7s(input)?;
    Ok(Checksum::from_bytes(first, second))
}

/// `s1 s2`.
fn status(input: &mut &[u8]) -> ReadResult<StatusCode> {
    let [s1, s2] = u7s(input)?;
    Ok(StatusCode::from_bytes(s1, s2))
}

/// The command of `code` and its data, to the end of the message.
fn command(input: &mut &[u8], code: u8) -> ReadResult<Option<Command>> {
    Ok(Some(match code {
        0x01 => Command::Go(optional_cue(input)?),
        0x02 => Command::Stop(optional_cue(input)?),
        0x03 => Command::Resume(optional_cue(input)?),
        0x04 => Command::TimedGo {
            time: time(input)?,
            cue: optional_cue(input)?,
        },
        0x05 => Command::Load(cue(input)?),
        0x06 => Command::Set {
            control: u14(input)?,
            value: u14(input)?,
            time: if input.is_empty() {
                None
            } else {
                Some(time(input)?)
            },
        },
        0x07 => Command::Fire(u7(input)?),
        0x08 => Command::AllOff,
        0x09 => Command::Restore,
        0x0A => Command::Reset,
        0x0B => Command::GoOff(optional_cue(input)?),
        0x10 => Command::GoJamClock(optional_cue(input)?),
        0x11 => Command::StandbyPlus(optional_field(input)?),
        0x12 => Command::StandbyMinus(optional_field(input)?),
        0x13 => Command::SequencePlus(optional_field(input)?),
        0x14 => Command::SequenceMinus(optional_field(input)?),
        0x15 => Command::StartClock(optional_field(input)?),
        0x16 => Command::StopClock(optional_field(input)?),
        0x17 => Command::ZeroClock(optional_field(input)?),
        0x18 => Command::SetClock {
            time: time(input)?,
            list: optional_field(input)?,
        },
        0x19 => Command::MtcChaseOn(optional_field(input)?),
        0x1A => Command::MtcChaseOff(optional_field(input)?),
        0x1B => Command::OpenCueList(required_field(input)?),
        0x1C => Command::CloseCueList(required_field(input)?),
        0x1D => Command::OpenCuePath(required_field(input)?),
        0x1E => Command::CloseCuePath(required_field(input)?),
        0x20..=0x24 => {
            let Some(sequence) = sequence(input)? else {
                return Ok(None);
            };
            match code {
                0x20 => Command::Standby {
                    sequence,
                    data: u7s(input)?,
                    cue: cue(input)?,
                },
                0x21 => Command::StandingBy {
                    sequence,
                    max_time: time(input)?,
                    cue: optional_cue(input)?,
                },
                0x22 => Command::Go2pc {
                    sequence,
                    data: u7s(input)?,
                    cue: cue(input)?,
                },
                0x23 => Command::Complete {
                    sequence,
                    cue: optional_cue(input)?,
                },
                _ => Command::Cancel {
                    sequence,
                    cue: cue(input)?,
                },
            }
        }
        0x25 | 0x26 => {
            let status = status(input)?;
            let Some(sequence) = sequence(input)? else {
                return Ok(None);
            };
            if code == 0x25 {
                Command::Cancelled { status, sequence }
            } else {
                Command::Abort { status, sequence }
            }
        }
        _ => return Ok(None),
    }))
}

/// Whether a command code carries a checksum: the two-phase commit messages.
const fn has_checksum(code: u8) -> bool {
    matches!(code, 0x20..=0x26)
}

/// After `02`: `<command_format> <command> <data>`, to the end of the message, and the checksum a
/// two-phase commit message carried, for the caller to verify.
pub(crate) fn parse(input: &mut &[u8]) -> ReadResult<Option<Parsed<Message>>> {
    let Some(format) = CommandFormat::new(byte(input)?) else {
        return Ok(None);
    };
    let code = byte(input)?;
    if input.len() > MAX_DATA {
        return Err(MalformedError::Field);
    }
    let found = if has_checksum(code) {
        Some(checksum(input)?)
    } else {
        None
    };
    // The data fits 121 bytes, so the message does too.
    let Some(command) = command(input, code)? else {
        return Ok(None);
    };
    let message = Message { format, command };
    Ok(Some(match found {
        Some(found) => Parsed::checked(message, crate::universal::Checksum::TwoPhase(found)),
        None => Parsed::unchecked(message),
    }))
}
