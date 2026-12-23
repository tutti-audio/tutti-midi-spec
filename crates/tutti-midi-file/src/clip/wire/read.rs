//! The Clip File reader: bytes into [`ParsedClip`], a grammar over decoded
//! packets.
//!
//! # Input
//!
//! The bytes after `SMF2CLIP` are cut into Universal MIDI Packets once, by
//! `tutti_ump::packets`, and each packet is classified once, by
//! `Ump::decode`, into a [`Packet`]. The grammar then runs over a
//! `&[Packet]` token slice, so a rule matches a whole packet ("a DCTPQ", "a Set
//! Tempo") and no rule reads a bit field: a word is never seen here, only what
//! `tutti-ump` made of it. A byte input would put the 32-bit word framing and
//! the packet lengths (Table 4 of M2-104) into the grammar, which are
//! `tutti-ump`'s.
//!
//! # The grammar
//!
//! Each name below is a function over `&mut &[Packet]` that takes what it
//! matches from the front; the whole is composed with `?` in this order.
//!
//! ```text
//! clip      := "SMF2CLIP" preamble dctpq config start event* end eof
//! preamble  := ( gap(no DCS) SetProfileOn )*          -- M2-116 section 6
//! dctpq     := gap(DCS 0) DCTPQ                        -- sections 3.2.1, 6
//! config    := [SetTempo @0] [SetTimeSignature @0] ( gap Message )*
//!                                                      -- sections 6.1 to 6.1.2
//! start     := gap StartOfClip                         -- section 7
//! event     := gap Message                             -- sections 3.2.2, 7.2
//! end       := gap EndOfClip                           -- section 7
//! eof                                                  -- section 7.3
//! gap       := ( DCS | NOOP | JR | undefined Utility )*
//! ```
//!
//! The magic, the 32-bit alignment and a packet cut off at the end are checked
//! on the bytes, before the grammar. A rule that an input does not match takes
//! nothing and leaves the next one to try; a rule that a file breaks is a
//! [`Refusal`] that ends the parse, so the error names the rule broken rather
//! than the first rule that did not match.

use alloc::vec;
use alloc::vec::Vec;

use tutti_ump::Form;
use tutti_ump::utility::{DeltaClockstamp, TicksPerQuarterNote, Utility};
use tutti_ump::{Message, MessageType, Ump, packets};

use tutti_ump::flex::{Data, Setup};

use tutti_ump::stream::Stream;

use super::{ParseError, ParsedClip, starts_property_exchange};
use crate::Tick;
use crate::clip::ReadError;
use tutti_midi_ci::message::is_set_profile_on;

/// The rule a file breaks, and where the rule that found it began: the packets
/// that were left of the input then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Refusal {
    error: ParseError,
    remaining: usize,
}

type ReadResult<T> = Result<T, Refusal>;

/// What a packet is to the grammar, decided once by `Ump::decode`.
#[derive(Clone, Copy, Debug)]
enum Kind {
    /// A Delta Clockstamp and its ticks (M2-116 section 3.2.2).
    Dcs(u32),
    /// The NOOP message, which restarts the delta count.
    Noop,
    /// The DCTPQ and its ticks per quarter note; `None` for the reserved 0.
    Dctpq(Option<TicksPerQuarterNote>),
    StartOfClip,
    EndOfClip,
    /// Padding that says nothing of timing or structure: a JR message, or a
    /// Utility message with an undefined status (a reader may ignore these).
    Pad,
    /// A message of the clip.
    Message(Message),
    /// A packet that does not decode, kept as its words.
    Raw,
}

/// One packet and what it is.
#[derive(Clone, Copy, Debug)]
struct Packet {
    ump: Ump,
    kind: Kind,
}

fn classify(ump: Ump) -> Packet {
    let kind = match ump.decode() {
        Ok(Message::Utility(Utility::DeltaClockstamp(DeltaClockstamp::Ticks(ticks)))) => {
            Kind::Dcs(ticks.get())
        }
        Ok(Message::Utility(Utility::DeltaClockstamp(DeltaClockstamp::TicksPerQuarterNote(
            ticks,
        )))) => Kind::Dctpq(Some(ticks)),
        Ok(Message::Utility(Utility::DeltaClockstamp(
            DeltaClockstamp::ReservedTicksPerQuarterNote(_),
        ))) => Kind::Dctpq(None),
        Ok(Message::Utility(Utility::Noop)) => Kind::Noop,
        Ok(Message::Utility(Utility::Jr(_))) => Kind::Pad,
        Err(_) if ump.message_type() == MessageType::Utility => Kind::Pad,
        Ok(Message::Stream(Stream::StartOfClip)) => Kind::StartOfClip,
        Ok(Message::Stream(Stream::EndOfClip)) => Kind::EndOfClip,
        Ok(message) => Kind::Message(message),
        Err(_) => Kind::Raw,
    };
    Packet { ump, kind }
}

type Input<'a> = &'a [Packet];

/// A message and the ticks since the one before it.
#[derive(Clone, Copy, Debug)]
struct Timed {
    delta: u64,
    ump: Ump,
}

/// Takes the first packet if `is` reads something from it.
fn next_if<T>(input: &mut Input<'_>, is: impl FnOnce(&Packet) -> Option<T>) -> Option<T> {
    let (first, rest) = input.split_first()?;
    let read = is(first)?;
    *input = rest;
    Some(read)
}

// ---- the gap ---------------------------------------------------------------

/// The timing packets between two messages: a Delta Clockstamp sets the time of
/// all following messages up to the next one (M2-116 section 3.2.2), and a DCS *replaces* the
/// count since the last event, so only a NOOP message, which restarts the
/// count, carries what came before it forward.
#[derive(Clone, Copy, Debug, Default)]
struct Gap {
    /// The value of the last DCS, if no NOOP message came after it.
    dcs: Option<u32>,
    /// What NOOP messages have closed off.
    banked: u64,
    /// The last DCS's ticks.
    pending: u32,
}

impl Gap {
    fn ticks(self) -> u64 {
        self.banked + u64::from(self.pending)
    }

    fn then(mut self, kind: Kind) -> Self {
        match kind {
            Kind::Dcs(ticks) => {
                self.pending = ticks;
                self.dcs = Some(ticks);
            }
            Kind::Noop => {
                self.banked += u64::from(self.pending);
                self.pending = 0;
                self.dcs = None;
            }
            _ => {}
        }
        self
    }
}

fn is_timing(kind: &Kind) -> bool {
    matches!(kind, Kind::Dcs(_) | Kind::Noop | Kind::Pad)
}

fn gap(input: &mut Input<'_>) -> Gap {
    let mut gap = Gap::default();
    while let Some(kind) = next_if(input, |p| is_timing(&p.kind).then_some(p.kind)) {
        gap = gap.then(kind);
    }
    gap
}

// ---- Set Profile On --------------------------------------------------------

/// Whether `message` is the first packet of a Set Profile On message (MIDI-CI
/// sub-ID 2 `0x22`: Universal SysEx `7E <device> 0D 22 ...`), and which.
fn profile_on_status(message: &Message) -> Option<Form> {
    let Message::SysEx7(_, packet) = message else {
        return None;
    };
    (packet.form().opens() && is_set_profile_on(packet.payload())).then(|| packet.form())
}

fn sysex_part(input: &mut Input<'_>, status: Form) -> Option<Ump> {
    next_if(input, |p| match p.kind {
        Kind::Message(Message::SysEx7(_, packet)) if packet.form() == status => Some(p.ump),
        _ => None,
    })
}

/// The first packet of a Set Profile On message.
fn profile_first(packet: &Packet) -> Option<(Ump, Form)> {
    match packet.kind {
        Kind::Message(message) => profile_on_status(&message).map(|status| (packet.ump, status)),
        _ => None,
    }
}

/// One Set Profile On message: a Complete packet, or a Start, Continues and an
/// End, adjacent. `None` leaves the input at the packet that is not the next
/// part.
fn set_profile_on(input: &mut Input<'_>) -> Option<Vec<Ump>> {
    let (first, status) = next_if(input, profile_first)?;
    let mut message = vec![first];
    if status == Form::Complete {
        return Some(message);
    }
    while let Some(part) = sysex_part(input, Form::Continue) {
        message.push(part);
    }
    message.push(sysex_part(input, Form::End)?);
    Some(message)
}

/// How many packets at the head of `header` are Set Profile On messages at
/// tick 0: the ones a write puts before the DCTPQ, where they carry no DCS.
pub(crate) fn leading_profile_len(header: &[(Tick, Ump)]) -> usize {
    let packets: Vec<Packet> = header
        .iter()
        .take_while(|(tick, _)| *tick == Tick::new(0))
        .map(|&(_, ump)| classify(ump))
        .collect();
    let mut rest = &packets[..];
    loop {
        let mut next = rest;
        if set_profile_on(&mut next).is_none() {
            return packets.len() - rest.len();
        }
        rest = next;
    }
}

/// The Set Profile On messages before the DCTPQ, each with no DCS before it
/// (M2-116 section 6: a Set Profile On has none).
fn preamble(input: &mut Input<'_>) -> ReadResult<Vec<Ump>> {
    let mut preamble = Vec::new();
    loop {
        let mut next = *input;
        let before = gap(&mut next);
        if next.first().and_then(profile_first).is_none() {
            return Ok(preamble);
        }
        let remaining = next.len();
        let refused = |error| Refusal { error, remaining };
        if before.dcs.is_some() {
            return Err(refused(ParseError::SetProfileOnDeltaClockstamp));
        }
        let Some(message) = set_profile_on(&mut next) else {
            // A message's parts are adjacent: a DCS cut it, or something else did.
            return Err(refused(match next.first().map(|p| p.kind) {
                Some(Kind::Dcs(_)) => ParseError::SetProfileOnDeltaClockstamp,
                _ => ParseError::DctpqNotFirst,
            }));
        };
        preamble.extend(message);
        *input = next;
    }
}

// ---- the DCTPQ -------------------------------------------------------------

/// What a file with no DCTPQ where one belongs is: stream order decides, as a
/// reader would meet it. A Property Exchange message first, a DCTPQ later
/// (so something came before it), or no DCTPQ at all.
fn error_before_dctpq(input: Input<'_>) -> ParseError {
    for packet in input {
        match packet.kind {
            Kind::Message(m) if starts_property_exchange(&m) => {
                return ParseError::PropertyExchange;
            }
            Kind::Dctpq(_) => return ParseError::DctpqNotFirst,
            _ => {}
        }
    }
    ParseError::MissingDctpq
}

/// The DCTPQ: it has a preceding Delta Clockstamp (DCS) of 0 ticks
/// (M2-116 sections 3.2.1 and 6), after the Set Profile On messages and before any other, and
/// declaring ticks.
fn dctpq(input: &mut Input<'_>) -> ReadResult<TicksPerQuarterNote> {
    let whole = *input;
    let remaining = whole.len();
    let refused = |error| Refusal { error, remaining };
    let before = gap(input);
    let ticks = next_if(input, |p| match p.kind {
        Kind::Dctpq(ticks) => Some(ticks),
        _ => None,
    })
    .ok_or_else(|| refused(error_before_dctpq(whole)))?;
    if before.dcs != Some(0) || before.ticks() != 0 {
        return Err(refused(ParseError::DctpqDeltaClockstamp));
    }
    ticks.ok_or_else(|| refused(ParseError::ZeroDctpq))
}

// ---- the configuration header ----------------------------------------------

fn is_set_tempo(flex: &Data) -> bool {
    matches!(flex, Data::Setup(Setup::SetTempo(_)))
}

fn is_set_time_signature(flex: &Data) -> bool {
    matches!(flex, Data::Setup(Setup::SetTimeSignature(_)))
}

/// A Flex message of the kind `is`, at delta 0: M2-116 section 6.1.1 says the
/// Set Tempo comes first after the DCTPQ with the DCS before the DCTPQ
/// or a DCS of 0, and section 6.1.2 says the Set Time Signature uses the
/// Delta Clockstamp that precedes the DCTPQ or a preceding one of 0 ticks.
fn flex_at_zero(input: &mut Input<'_>, is: fn(&Data) -> bool) -> Option<Timed> {
    let mut next = *input;
    let before = gap(&mut next);
    let ump = next_if(&mut next, |p| match p.kind {
        Kind::Message(Message::FlexData(_, ref flex)) if is(flex) && before.ticks() == 0 => {
            Some(p.ump)
        }
        _ => None,
    })?;
    *input = next;
    Some(Timed { delta: 0, ump })
}

/// A message of the clip, behind its gap, what it is, and the packets left
/// where its gap began. A Property Exchange message is refused (sections 6.4
/// and 7.2) and a DCTPQ is a second (section 6: one); a Start or End of Clip is
/// no message, and `None` leaves it to its own rule.
fn message(input: &mut Input<'_>) -> ReadResult<Option<(Timed, Kind, usize)>> {
    let remaining = input.len();
    let refused = |error| Refusal { error, remaining };
    let mut next = *input;
    let before = gap(&mut next);
    let Some((&Packet { ump, kind }, rest)) = next.split_first() else {
        return Ok(None);
    };
    match kind {
        Kind::Message(m) if starts_property_exchange(&m) => {
            return Err(refused(ParseError::PropertyExchange));
        }
        Kind::Message(_) | Kind::Raw => {}
        Kind::Dctpq(_) => return Err(refused(ParseError::DuplicateDctpq)),
        _ => return Ok(None),
    }
    *input = rest;
    let timed = Timed {
        delta: before.ticks(),
        ump,
    };
    Ok(Some((timed, kind, remaining)))
}

/// What a header message after the first two slots is refused as: a Set Tempo
/// or a Set Time Signature there has missed its slot. A second is a duplicate
/// (sections 6.1 and 6.1.2: at most one), the first is misplaced.
fn out_of_slot(kind: &Kind, tempo: bool, signature: bool) -> Option<ParseError> {
    let Kind::Message(Message::FlexData(_, flex)) = kind else {
        return None;
    };
    if is_set_tempo(flex) {
        Some(if tempo {
            ParseError::DuplicateConfigurationHeaderSetTempo
        } else {
            ParseError::MisplacedConfigurationHeaderSetTempo
        })
    } else if is_set_time_signature(flex) {
        Some(if signature {
            ParseError::DuplicateConfigurationHeaderSetTimeSignature
        } else {
            ParseError::MisplacedConfigurationHeaderSetTimeSignature
        })
    } else {
        None
    }
}

/// The messages that configure a receiver (M2-116 section 6.1), each behind its
/// own DCS (the header holds at most one Set Tempo and one Set Time
/// Signature): the Set Tempo first, the Set Time Signature right behind it (first,
/// if there is no Set Tempo), each at most once and at delta 0, then any other.
fn config(input: &mut Input<'_>) -> ReadResult<Vec<Timed>> {
    let tempo = flex_at_zero(input, is_set_tempo);
    let signature = flex_at_zero(input, is_set_time_signature);
    let (has_tempo, has_signature) = (tempo.is_some(), signature.is_some());
    let mut header: Vec<Timed> = tempo.into_iter().chain(signature).collect();
    while let Some((timed, kind, remaining)) = message(input)? {
        if let Some(error) = out_of_slot(&kind, has_tempo, has_signature) {
            return Err(Refusal { error, remaining });
        }
        header.push(timed);
    }
    Ok(header)
}

/// The Delta Clockstamp and the message that bracket the clip: the gap before
/// it, which for Start of Clip is the header's last (section 6.1: the DCSs
/// add up to the time allocated to the Clip Configuration Header).
fn bracket(
    input: &mut Input<'_>,
    which: fn(&Kind) -> bool,
    missing: ParseError,
) -> ReadResult<u64> {
    let remaining = input.len();
    let before = gap(input);
    next_if(input, |p| which(&p.kind).then_some(())).ok_or(Refusal {
        error: missing,
        remaining,
    })?;
    Ok(before.ticks())
}

// ---- the sequence ----------------------------------------------------------

/// An event of the sequence (section 7.2: any UMP message but Property Exchange),
/// behind its DCS (section 3.2.2); `None` where the sequence ends. A second
/// Start of Clip is refused: section 7 asks for one.
fn event(input: &mut Input<'_>) -> ReadResult<Option<Timed>> {
    if let Some((timed, ..)) = message(input)? {
        return Ok(Some(timed));
    }
    let mut next = *input;
    gap(&mut next);
    match next.first().map(|p| p.kind) {
        Some(Kind::StartOfClip) => Err(Refusal {
            error: ParseError::DuplicateStartOfClip,
            remaining: input.len(),
        }),
        _ => Ok(None),
    }
}

/// A clip as the grammar reads it.
struct Clip {
    ticks_per_quarter: TicksPerQuarterNote,
    preamble: Vec<Ump>,
    header: Vec<Timed>,
    /// The ticks of the DCS before Start of Clip.
    header_gap: u64,
    events: Vec<Timed>,
    /// The ticks of the DCS before End of Clip.
    end_gap: u64,
}

fn clip(input: &mut Input<'_>) -> ReadResult<Clip> {
    let preamble = preamble(input)?;
    let ticks_per_quarter = dctpq(input)?;
    let header = config(input)?;
    let header_gap = bracket(
        input,
        |k| matches!(k, Kind::StartOfClip),
        ParseError::MissingStartOfClip,
    )?;
    let mut events = Vec::new();
    while let Some(timed) = event(input)? {
        events.push(timed);
    }
    let end_gap = bracket(
        input,
        |k| matches!(k, Kind::EndOfClip),
        ParseError::MissingEndOfClip,
    )?;
    // Section 7.3: no data follows the End of Clip message.
    if !input.is_empty() {
        return Err(Refusal {
            error: ParseError::DataAfterEndOfClip,
            remaining: input.len(),
        });
    }
    Ok(Clip {
        ticks_per_quarter,
        preamble,
        header,
        header_gap,
        events,
        end_gap,
    })
}

// ---- the edge --------------------------------------------------------------

/// The rule to report for `error`. A rule that ran out of packets where a
/// cut-off last packet stands (`torn`) names that instead.
fn rule_of(error: ParseError, torn: bool) -> ParseError {
    match error {
        ParseError::MissingDctpq
        | ParseError::MissingStartOfClip
        | ParseError::MissingEndOfClip
            if torn =>
        {
            ParseError::MessageTruncated
        }
        error => error,
    }
}

/// Packets at absolute ticks: each message's delta added to the one before.
fn absolute(timed: &[Timed]) -> Vec<(Tick, Ump)> {
    timed
        .iter()
        .scan(0u64, |tick, t| {
            *tick += t.delta;
            Some((Tick::new(*tick), t.ump))
        })
        .collect()
}

/// The refusal of `error`, found `at` packets into `packets`.
fn refusal(packets: &[Packet], at: usize, error: ParseError) -> ReadError {
    let word = packets[..at].iter().map(|p| p.ump.words().len()).sum();
    ReadError::Parse { word, error }
}

/// Parses a Clip File's `body`, the bytes after its magic.
///
/// # Errors
///
/// [`ReadError::Parse`] naming the rule broken and the word it was found at.
pub(crate) fn parse(body: &[u8]) -> Result<ParsedClip, ReadError> {
    let Some(words) = words_of(body) else {
        let word = body.len() / 4;
        return Err(ReadError::Parse {
            word,
            error: ParseError::Unaligned,
        });
    };
    let mut whole = packets(&words);
    let packets: Vec<Packet> = whole.by_ref().map(classify).collect();
    // The words of a packet the file ends inside of.
    let rest = whole.remainder().len();
    let torn = rest != 0;

    let clip = clip(&mut &packets[..]).map_err(|Refusal { error, remaining }| {
        let error = rule_of(error, torn);
        // A cut-off packet stands past the last whole one.
        let at = if error == ParseError::MessageTruncated {
            packets.len()
        } else {
            packets.len() - remaining
        };
        refusal(&packets, at, error)
    })?;
    if torn {
        return Err(ReadError::Parse {
            word: words.len() - rest,
            error: ParseError::DataAfterEndOfClip,
        });
    }

    let mut header: Vec<(Tick, Ump)> = clip
        .preamble
        .into_iter()
        .map(|ump| (Tick::new(0), ump))
        .collect();
    let after_preamble = absolute(&clip.header);
    let header_end =
        Tick::new(after_preamble.last().map_or(0, |&(tick, _)| tick.get()) + clip.header_gap);
    header.extend(after_preamble);
    let events = absolute(&clip.events);
    let end = Tick::new(events.last().map_or(0, |&(tick, _)| tick.get()) + clip.end_gap);
    Ok(ParsedClip {
        ticks_per_quarter: clip.ticks_per_quarter,
        header,
        events,
        end,
        header_end,
    })
}

/// The header's own rules (M2-116 sections 6.1 to 6.1.2) over `header`, the
/// grammar's `config` on the packets a write would put there, each behind a
/// Delta Clockstamp of its distance from the one before; the leading Set
/// Profile On messages stand before the DCTPQ and are not part of it.
///
/// # Errors
///
/// The [`ParseError`] naming the rule broken.
pub(crate) fn check_header(header: &[(Tick, Ump)]) -> Result<(), ParseError> {
    let leading = leading_profile_len(header);
    for message in super::profiles(header[..leading].iter().map(|&(_, ump)| ump)) {
        message.map_err(ParseError::SetProfileOn)?;
    }
    let mut at = Tick::new(0);
    let packets: Vec<Packet> = header[leading..]
        .iter()
        .flat_map(|&(tick, ump)| {
            let delta =
                u32::try_from(tick.checked_ticks_since(at).unwrap_or(0)).unwrap_or(u32::MAX);
            at = tick;
            [
                Packet {
                    ump,
                    kind: Kind::Dcs(delta),
                },
                classify(ump),
            ]
        })
        .collect();
    config(&mut &packets[..])
        .map(|_| ())
        .map_err(|refusal| refusal.error)
}

/// The big-endian 32-bit words of `bytes`, `None` if it is not a whole number
/// of them.
fn words_of(bytes: &[u8]) -> Option<Vec<u32>> {
    // `as_chunks`: the remainder is empty once the length is a multiple of 4,
    // and each chunk arrives as the `[u8; 4]` `from_be_bytes` takes.
    let (chunks, rest) = bytes.as_chunks::<4>();
    rest.is_empty()
        .then(|| chunks.iter().map(|c| u32::from_be_bytes(*c)).collect())
}
