//! The Notation Information grammar: the bytes after the Real Time header `7F <device ID>` as a
//! [`Message`].
//!
//! ```text
//! notation := 03 ( 01 u14                                     -- Bar Number
//!                | 02 signature | 42 signature )               -- Time Signature, immediate, delayed
//! signature := ln nn dd cc bb ( nn dd ){(ln - 4) / 2}          -- ln counts the bytes after it
//! ```
//!
//! `ln` must be `4` plus an even number and equal the bytes that follow it (M1 p.55: what
//! follows the four comes two bytes at a time).

use super::{BarNumber, MAX_ADDITIONAL_PAIRS, Message, MeterPair, TimeSignature};
use crate::grammar::Parsed;
use crate::read::{ReadResult, u7, u14};
use crate::universal::MalformedError;

/// `nn dd`.
fn pair(input: &mut &[u8]) -> ReadResult<MeterPair> {
    Ok(MeterPair {
        numerator: u7(input)?,
        denominator: u7(input)?,
    })
}

/// `ln nn dd cc bb [nn dd ...]`.
fn signature(input: &mut &[u8]) -> ReadResult<TimeSignature> {
    let length = usize::from(u7(input)?.get());
    if length < 4 || length % 2 != 0 || input.len() != length {
        return Err(MalformedError::Field);
    }
    let mut signature = TimeSignature::new(pair(input)?)
        .with_clocks_per_click(u7(input)?)
        .with_thirty_seconds_per_quarter(u7(input)?);
    for _ in 0..(length - 4) / 2 {
        signature = signature
            .with_additional_pair(pair(input)?)
            .ok_or(MalformedError::Field)?;
    }
    Ok(signature)
}

/// After `03`: the sub-ID#2, and the bar number or the time signature, immediate or delayed.
pub(crate) fn parse(input: &mut &[u8]) -> ReadResult<Option<Parsed<Message>>> {
    Ok(Some(Parsed::unchecked(match u7(input)?.get() {
        0x01 => Message::BarNumber(BarNumber::from(u14(input)?)),
        0x02 => Message::TimeSignatureImmediate(signature(input)?),
        0x42 => Message::TimeSignatureDelayed(signature(input)?),
        _ => return Ok(None),
    })))
}

const _: () = assert!(4 + 2 * MAX_ADDITIONAL_PAIRS <= 127);
