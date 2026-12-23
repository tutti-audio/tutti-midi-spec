//! The Notation Information grammar: the bytes after the Real Time header `7F <device ID>` as a
//! [`Message`], built from `winnow` combinators.
//!
//! ```text
//! notation := 03 ( 01 u14                                     -- Bar Number
//!                | 02 signature | 42 signature )               -- Time Signature, immediate, delayed
//! signature := ln nn dd cc bb ( nn dd ){(ln - 4) / 2}          -- ln counts the bytes after it
//! ```
//!
//! `ln` must be `4` plus an even number and equal the bytes that follow it (M1 p.55: "the
//! additional data must always be in pairs").

use winnow::Parser;
use winnow::combinator::fail;

use super::{BarNumber, MAX_ADDITIONAL_PAIRS, Message, MeterPair, TimeSignature};
use crate::grammar::{Parsed, family};
use crate::read::{ReadResult, u7, u14};

fn pair(input: &mut &[u8]) -> ReadResult<MeterPair> {
    (u7, u7)
        .map(|(numerator, denominator)| MeterPair {
            numerator,
            denominator,
        })
        .parse_next(input)
}

/// `ln nn dd cc bb [nn dd ...]`.
fn signature(input: &mut &[u8]) -> ReadResult<TimeSignature> {
    {
        let length = usize::from(u7.parse_next(input)?.get());
        if length < 4 || length % 2 != 0 || input.len() != length {
            return fail.parse_next(input);
        }
        let (meter, clocks_per_click, thirty_seconds_per_quarter) =
            (pair, u7, u7).parse_next(input)?;
        let mut signature = TimeSignature::new(meter)
            .with_clocks_per_click(clocks_per_click)
            .with_thirty_seconds_per_quarter(thirty_seconds_per_quarter);
        for _ in 0..(length - 4) / 2 {
            let next = pair.parse_next(input)?;
            match signature.with_additional_pair(next) {
                Some(more) => signature = more,
                None => return fail.parse_next(input),
            }
        }
        Ok(signature)
    }
}

/// `03`, and its sub-ID#2: the bar number, and the time signature, immediate or delayed.
pub(crate) fn parse(input: &mut &[u8]) -> ReadResult<Parsed<Message>> {
    family(0x03, |input, sub| {
        Ok(Some(Parsed::unchecked(match sub {
            0x01 => Message::BarNumber(BarNumber::from(u14.parse_next(input)?)),
            0x02 => Message::TimeSignatureImmediate(signature(input)?),
            0x42 => Message::TimeSignatureDelayed(signature(input)?),
            _ => return Ok(None),
        })))
    })
    .parse_next(input)
}

const _: () = assert!(4 + 2 * MAX_ADDITIONAL_PAIRS <= 127);
