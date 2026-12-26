//! The reader of JSON text for the Header Data of a message (M2-103 §7.1.1) and for Property
//! Data (§6.1). One grammar reads both, in the [`Grammar`] of each: Header Data is an object of
//! number, boolean and string properties with no whitespace, Property Data is any JSON value
//! with whitespace between tokens. [`object`] and [`document`] answer the value or the offset
//! where the text stopped being the grammar.
//!
//! ```text
//! object   := '{' [ member (',' member)* ] '}'
//! member   := string ':' value
//! value    := string | number | 'true' | 'false'    -- Header Data stops here
//!           | 'null' | array | object               -- Property Data goes on
//! array    := '[' [ value (',' value)* ] ']'
//!           -- Header Data has no whitespace anywhere; Property Data has it between
//!           -- tokens, and each name once in an object, to a nesting of
//!           -- `MAX_JSON_DEPTH`
//! string   := '"' (plain | '\' escape)* '"'
//! plain    := bytes 0x20..=0x7F except '"' and '\'
//! escape   := '"' | '\' | '/' | b | f | n | r | t | 'u' hex{4}
//! number   := '-'? ('0' | 1-9 digit*) ('.' digit+)? ([eE] [+-]? digit+)?
//! ```
//!
//! A `\u` escape is a UTF-16 unit; a pair of them is one character and a lone
//! surrogate is malformed.
//!
//! Each rule is a function over `&mut &[u8]`. One that fails leaves its input at the byte where
//! the text stops being the grammar, and the byte that opens a value decides which rule reads
//! it, so nothing is read twice.

use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;

use super::tree::{Decimal, Json, JsonError, MAX_JSON_DEPTH, Object};
use tutti_midi_ci::escape::hex_digits;
use tutti_midi_ci::escape::simple_escape;

/// A rule that does not match; the input it was given is at the offending byte.
struct Stop;

type ReadResult<T> = Result<T, Stop>;

/// One property as written: its name and its value.
pub(super) type Member = (String, Json);

/// What a text may hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Grammar {
    /// Header Data (M2-103 §7.1.1): an object of scalar properties, with no
    /// whitespace.
    Header,
    /// Property Data (§6.1): any JSON value, with whitespace between tokens.
    Data,
}

/// Takes `byte` when it is next.
fn eat(input: &mut &[u8], byte: u8) -> bool {
    match input.split_first() {
        Some((&first, rest)) if first == byte => {
            *input = rest;
            true
        }
        _ => false,
    }
}

fn expect(input: &mut &[u8], byte: u8) -> ReadResult<()> {
    if eat(input, byte) { Ok(()) } else { Err(Stop) }
}

/// The bytes at the front that `keep` holds for, none or more.
fn take_while<'a>(input: &mut &'a [u8], keep: impl Fn(u8) -> bool) -> &'a [u8] {
    let len = input
        .iter()
        .position(|&byte| !keep(byte))
        .unwrap_or(input.len());
    let (taken, rest) = input.split_at(len);
    *input = rest;
    taken
}

fn white(input: &mut &[u8], grammar: Grammar) {
    if grammar == Grammar::Data {
        take_while(input, |b| matches!(b, b' ' | b'\t' | b'\n' | b'\r'));
    }
}

/// The unit a `\` stands for, after the `\`.
fn escape(input: &mut &[u8]) -> ReadResult<u16> {
    let (&letter, rest) = input.split_first().ok_or(Stop)?;
    if letter == b'u' {
        *input = rest;
        let digits = input
            .iter()
            .take(4)
            .take_while(|b| b.is_ascii_hexdigit())
            .count();
        let (hex, rest) = input.split_at(digits);
        *input = rest;
        return hex_digits(hex).ok_or(Stop);
    }
    let unit = simple_escape(letter)
        .and_then(|c| u16::try_from(u32::from(c)).ok())
        .ok_or(Stop)?;
    *input = rest;
    Ok(unit)
}

fn string(input: &mut &[u8]) -> ReadResult<String> {
    let start = *input;
    expect(input, b'"')?;
    let mut units = Vec::new();
    loop {
        let plain = take_while(input, |b| {
            (0x20..=0x7F).contains(&b) && b != b'"' && b != b'\\'
        });
        units.extend(plain.iter().map(|&b| u16::from(b)));
        if eat(input, b'"') {
            break;
        }
        expect(input, b'\\')?;
        units.push(escape(input)?);
    }
    // A lone surrogate makes the whole string no text.
    String::from_utf16(&units).map_err(|_| {
        *input = start;
        Stop
    })
}

/// One or more digits.
fn digits(input: &mut &[u8]) -> ReadResult<()> {
    if take_while(input, |b| b.is_ascii_digit()).is_empty() {
        Err(Stop)
    } else {
        Ok(())
    }
}

/// `0`, or a digit from 1 and any more.
fn whole(input: &mut &[u8]) -> ReadResult<()> {
    if eat(input, b'0') {
        Ok(())
    } else {
        digits(input)
    }
}

/// `.` and its digits, when the point is there; whether it was.
fn fraction(input: &mut &[u8]) -> ReadResult<bool> {
    if !eat(input, b'.') {
        return Ok(false);
    }
    digits(input).map(|()| true)
}

/// `e`, a sign and digits, when the `e` is there; whether it was.
fn exponent(input: &mut &[u8]) -> ReadResult<bool> {
    if !(eat(input, b'e') || eat(input, b'E')) {
        return Ok(false);
    }
    if !eat(input, b'+') {
        eat(input, b'-');
    }
    digits(input).map(|()| true)
}

fn number(input: &mut &[u8]) -> ReadResult<Json> {
    let start = *input;
    eat(input, b'-');
    whole(input)?;
    let has_fraction = fraction(input)?;
    let has_exponent = exponent(input)?;
    let (raw, _) = start.split_at(start.len() - input.len());
    let value = core::str::from_utf8(raw).ok().and_then(|text| {
        if has_fraction || has_exponent {
            text.parse().ok().and_then(Decimal::new).map(Json::Decimal)
        } else {
            text.parse().ok().map(Json::Integer)
        }
    });
    // A number too large to hold is refused where it starts.
    value.ok_or_else(|| {
        *input = start;
        Stop
    })
}

/// The bytes of `word`, then `value`.
fn keyword(input: &mut &[u8], word: &[u8], value: Json) -> ReadResult<Json> {
    for &byte in word {
        expect(input, byte)?;
    }
    Ok(value)
}

/// The value whose first byte is next, `depth` containers in.
fn value(input: &mut &[u8], depth: usize, grammar: Grammar) -> ReadResult<Json> {
    let data = grammar == Grammar::Data;
    match input.first() {
        Some(b'"') => string(input).map(Json::String),
        Some(b'-' | b'0'..=b'9') => number(input),
        Some(b't') => keyword(input, b"true", Json::Bool(true)),
        Some(b'f') => keyword(input, b"false", Json::Bool(false)),
        Some(b'n') if data => keyword(input, b"null", Json::Null),
        // A container opens one level further in, which the bound refuses at its bracket.
        Some(b'[') if data && depth < MAX_JSON_DEPTH => array(input, depth),
        Some(b'{') if data && depth < MAX_JSON_DEPTH => data_object(input, depth),
        _ => Err(Stop),
    }
}

/// A value and the whitespace around it.
fn node(input: &mut &[u8], depth: usize, grammar: Grammar) -> ReadResult<Json> {
    white(input, grammar);
    let value = value(input, depth, grammar)?;
    white(input, grammar);
    Ok(value)
}

/// `open`, then items separated by `,` until `close`, each read by `item`.
fn list(
    input: &mut &[u8],
    (open, close): (u8, u8),
    grammar: Grammar,
    mut item: impl FnMut(&mut &[u8]) -> ReadResult<()>,
) -> ReadResult<()> {
    expect(input, open)?;
    white(input, grammar);
    if eat(input, close) {
        return Ok(());
    }
    loop {
        item(input)?;
        if eat(input, close) {
            return Ok(());
        }
        expect(input, b',')?;
    }
}

fn array(input: &mut &[u8], depth: usize) -> ReadResult<Json> {
    let mut items = Vec::new();
    list(input, (b'[', b']'), Grammar::Data, |input| {
        items.push(node(input, depth + 1, Grammar::Data)?);
        Ok(())
    })?;
    Ok(Json::Array(items))
}

/// `:` and the value of a property, `depth` containers in.
fn property_value(input: &mut &[u8], depth: usize, grammar: Grammar) -> ReadResult<Json> {
    white(input, grammar);
    expect(input, b':')?;
    node(input, depth + 1, grammar)
}

/// An object of Property Data, each name once: a name written again stops the text at it.
fn data_object(input: &mut &[u8], depth: usize) -> ReadResult<Json> {
    let mut members = Vec::new();
    let mut names = BTreeSet::new();
    list(input, (b'{', b'}'), Grammar::Data, |input| {
        white(input, Grammar::Data);
        let at_name = *input;
        let name = string(input)?;
        if !names.insert(name.clone()) {
            *input = at_name;
            return Err(Stop);
        }
        members.push((name, property_value(input, depth, Grammar::Data)?));
        Ok(())
    })?;
    Ok(Json::Object(Object::from_distinct(members)))
}

/// The properties of a Header Data object, in order and as written: a name may repeat.
fn header_members(input: &mut &[u8]) -> ReadResult<Vec<Member>> {
    let mut members = Vec::new();
    list(input, (b'{', b'}'), Grammar::Header, |input| {
        let name = string(input)?;
        members.push((name, property_value(input, 0, Grammar::Header)?));
        Ok(())
    })?;
    Ok(members)
}

/// What `rule` reads from the whole of `bytes`, or the offset of the first byte that is not the
/// grammar.
fn whole_text<T>(bytes: &[u8], rule: fn(&mut &[u8]) -> ReadResult<T>) -> Result<T, usize> {
    let mut input = bytes;
    match rule(&mut input) {
        Ok(value) if input.is_empty() => Ok(value),
        _ => Err(bytes.len() - input.len()),
    }
}

/// The properties of the Header Data object `bytes` holds, in order, or the offset
/// of the first byte that is not the grammar.
pub(super) fn object(bytes: &[u8]) -> Result<Vec<Member>, usize> {
    whole_text(bytes, header_members)
}

/// The value the Property Data text `bytes` holds, or the offset of the first byte
/// that is not the grammar.
pub(super) fn document(bytes: &[u8]) -> Result<Json, usize> {
    whole_text(bytes, |input| node(input, 0, Grammar::Data))
}

impl TryFrom<&[u8]> for Json {
    type Error = JsonError;

    /// Reads JSON text.
    ///
    /// Spaces may come between tokens. Strings are 7-bit ASCII with `\u` escapes (M2-103 §6.1.1),
    /// each name appears once, and nesting is at most [`MAX_JSON_DEPTH`].
    ///
    /// # Errors
    ///
    /// Returns [`JsonError`] with the position where the text stopped making sense.
    fn try_from(bytes: &[u8]) -> Result<Self, JsonError> {
        document(bytes).map_err(|offset| JsonError { offset })
    }
}
