//! The Universal System Exclusive grammar: the payload bytes of a checked
//! [`sysex7::Message`](tutti_ump::sysex7::Message) into a [`Universal`], built from
//! `winnow` combinators.
//!
//! ```text
//! message   := 7E device ( general_information | general_midi ) eof   -- Non-Real Time
//!            | 7F device device_control eof                           -- Real Time
//! general_information := 06 ( 01                                      -- Identity Request
//!                           | 02 manufacturer family model revision ) -- Identity Reply
//! general_midi        := 09 ( 01 | 02 | 03 )                          -- GM1 On, GM Off, GM2 On
//! tuning_nrt          := 08 ( 00 u7                                   -- dump request
//!                           | 01 u7 name key_table chk                -- bulk dump
//!                           | 03 u7 u7 | 04 u7 u7 name key_table chk  -- bank request, key dump
//!                           | 05 u7 u7 name 12*u7 chk                 -- octave dump, 1 byte
//!                           | 06 u7 u7 name 12*u14 chk                -- octave dump, 2 byte
//!                           | 07 u7 u7 count change{count}            -- note change
//!                           | 08 mask 12*u7 | 09 mask 12*u14 )        -- octave tuning
//! tuning_rt           := 08 ( 02 u7 count change{count}               -- note change
//!                           | 07 u7 u7 count change{count}            -- note change, bank
//!                           | 08 mask 12*u7 | 09 mask 12*u14 )        -- octave tuning
//! change              := key frequency                                -- key, 3-byte word
//! mask                := u7(0..=3) u7 u7                              -- channels 15-16, 8-14, 1-7
//! mtc_full            := 01 01 hr mn sc fr                            -- hr is 0rrhhhhh
//! device_control      := 04 ( 01 u14 | 02 u14 | 03 u14 | 04 00 u7 )   -- volume, balance, tuning
//! manufacturer        := 00 xx yy | mm                                -- one byte or three
//! ```
//!
//! Every parser is `fn(&mut &[u8]) -> Res<T>`. A data byte is 7-bit before it
//! gets here (`tutti_ump::sysex7::Message` checked it), and a field is read as the unit type
//! that holds it, so no rule masks or shifts a byte. A message that matches no
//! rule is not an error to the caller: [`parse`] returns `None`, and
//! [`read()`](fn@super::read) says whether it was Universal at all.

use winnow::Parser;
use winnow::combinator::{alt, fail, peek, preceded, seq};
use winnow::error::{AddContext, ContextError, ErrMode, StrContext};
use winnow::stream::Stream;
use winnow::token::{any, literal, rest, take};

use crate::grammar::{Parsed, committed, family, unrecognised};
use crate::machine_control;
use crate::read::{ENDED, Res, u7, u14};
use tutti_midi_set::MidiSet;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::{MidiChannel, U7, U14, U21};

use tutti_midi1::{identity::DeviceIdentity, identity::SoftwareRevision};

use crate::show_control::ShowChecksum;
use crate::{
    controller_destination, dls, file_dump, file_reference, global_parameter, key_based,
    mobile_phone, mtc_cueing, mtc_user_bits, notation, sample_dump, scalable_polyphony,
    show_control, visual_control,
};

use super::{
    Addressed, BadChecksum, Checksum, GeneralMidiMode, Malformation, MtcTimeCode, Recipient,
    Timing, Universal, UniversalRead, timing_of,
};
use crate::tuning::{
    KeyChange, KeyChanges, KeyTable, MAX_KEY_CHANGES, OctaveOffsets, TuningFrequency,
    TuningMessage, TuningName,
};

/// The label a cut carries when bytes remain after a message's last field.
const TRAILING: &str = "trailing bytes";

fn device(input: &mut &[u8]) -> Res<Recipient> {
    u7.map(Recipient::from).parse_next(input)
}

/// The manufacturer id of an Identity Reply: one byte, or `00` and two more
/// (M1 p.40: an id beginning with 00H extends the message by two bytes).
fn manufacturer(input: &mut &[u8]) -> Res<ManufacturerId> {
    alt((
        preceded(literal(0x00_u8), (u7, u7))
            .verify_map(|(a, b)| ManufacturerId::try_from([U7::new(0).unwrap(), a, b]).ok()),
        u7.verify_map(|m| ManufacturerId::new(u16::from(m.get()))),
    ))
    .parse_next(input)
}

/// The Identity Reply's fields after its sub-ids (M1 p.40).
fn identity(input: &mut &[u8]) -> Res<DeviceIdentity> {
    seq!(DeviceIdentity {
        manufacturer: manufacturer,
        family: (u7, u7).map(|(a, b)| [a, b]),
        model: (u7, u7).map(|(a, b)| [a, b]),
        revision: (u7, u7, u7, u7).map(|(a, b, c, d)| SoftwareRevision::from([a, b, c, d])),
    })
    .parse_next(input)
}

/// `06`, General Information (M1 p.40).
fn general_information(input: &mut &[u8]) -> Res<Parsed<Universal>> {
    family(0x06, |input, sub| {
        Ok(match sub {
            0x01 => Some(Universal::IdentityRequest),
            0x02 => Some(Universal::IdentityReply(identity.parse_next(input)?)),
            _ => None,
        }
        .map(Parsed::unchecked))
    })
    .parse_next(input)
}

/// `09`, General MIDI (M1 p.52).
fn general_midi(input: &mut &[u8]) -> Res<Parsed<Universal>> {
    family(0x09, |_, sub| {
        Ok(match sub {
            0x01 => Some(GeneralMidiMode::On),
            0x02 => Some(GeneralMidiMode::Off),
            0x03 => Some(GeneralMidiMode::Level2On),
            _ => None,
        }
        .map(|mode| Parsed::unchecked(Universal::GeneralMidi(mode))))
    })
    .parse_next(input)
}

/// `04`, Device Control: Master Volume and Balance (M1 p.57), Master Fine and
/// Coarse Tuning (CA-025). Coarse Tuning's data is `00 msb`, the LSB always being
/// 0, so only the MSB is read.
fn device_control(input: &mut &[u8]) -> Res<Parsed<Universal>> {
    family(0x04, |input, sub| {
        Ok(match sub {
            0x01 => Some(Universal::MasterVolume(u14.parse_next(input)?)),
            0x02 => Some(Universal::MasterBalance(u14.parse_next(input)?)),
            0x03 => Some(Universal::MasterFineTuning(u14.parse_next(input)?)),
            0x04 => Some(Universal::MasterCoarseTuning(
                preceded(u7, u7).parse_next(input)?,
            )),
            _ => None,
        }
        .map(Parsed::unchecked))
    })
    .parse_next(input)
}

/// `01`, MIDI Time Code: `01 hr mn sc fr`, the Full Message (M1 p.53 and T-9), the position's
/// four bytes with the hours byte carrying the rate code above the hours, and `02`, the User Bits.
fn mtc(input: &mut &[u8]) -> Res<Parsed<Universal>> {
    family(0x01, |input, sub| {
        Ok(match sub {
            0x01 => {
                let (hr, mn, sc, fr) = (u7, u7, u7, u7).parse_next(input)?;
                Some(Universal::MtcFullMessage(
                    MtcTimeCode::from_hours_byte(hr, mn, sc, fr)
                        .ok_or_else(|| ErrMode::Backtrack(ContextError::new()))?,
                ))
            }
            0x02 => Some(Universal::MtcUserBits(
                mtc_user_bits::parse.parse_next(input)?,
            )),
            _ => None,
        }
        .map(Parsed::unchecked))
    })
    .parse_next(input)
}

/// A 14-bit value sent most significant byte first, as MTS sends its
/// fractions and offsets (`0abcdefg 0hijklmn`, `40 00` is the middle).
fn u14_msb_first(input: &mut &[u8]) -> Res<U14> {
    (u7, u7)
        .map(|(msb, lsb)| U14::from_halves(msb, lsb))
        .parse_next(input)
}

/// Frequency data: `xx yy zz` (MTS, Frequency Data Format).
fn frequency(input: &mut &[u8]) -> Res<TuningFrequency> {
    (u7, u14_msb_first)
        .map(|(semitone, fraction)| TuningFrequency::from_parts(semitone, fraction))
        .parse_next(input)
}

fn note(input: &mut &[u8]) -> Res<NoteNumber> {
    any.verify_map(NoteNumber::new).parse_next(input)
}

fn name(input: &mut &[u8]) -> Res<TuningName> {
    array::<_, 16, _>(u7).map(TuningName::new).parse_next(input)
}

fn array<'i, T: Copy + Default, const N: usize, P>(
    mut item: P,
) -> impl FnMut(&mut &'i [u8]) -> Res<[T; N]>
where
    P: Parser<&'i [u8], T, winnow::error::ErrMode<ContextError>>,
{
    move |input: &mut &'i [u8]| {
        let mut out = [T::default(); N];
        for slot in &mut out {
            *slot = item.parse_next(input)?;
        }
        Ok(out)
    }
}

/// 128 frequency words, key 0 first.
fn key_table(input: &mut &[u8]) -> Res<KeyTable> {
    let mut words = [TuningFrequency::NO_CHANGE; 128];
    for word in &mut words {
        *word = frequency.parse_next(input)?;
    }
    Ok(KeyTable::new(words))
}

/// `ll` and then `ll` changes (`kk xx yy zz`): the count is the message's own
/// length (8 + (ll x 4) bytes in all), so a
/// message whose count disagrees with its bytes does not match.
fn key_changes(input: &mut &[u8]) -> Res<KeyChanges> {
    let count = u7.parse_next(input)?.get();
    if usize::from(count) > MAX_KEY_CHANGES {
        return fail.parse_next(input);
    }
    let mut changes = KeyChanges::new();
    for _ in 0..count {
        let (key, frequency) = (note, frequency).parse_next(input)?;
        changes
            .push_within_capacity(KeyChange { key, frequency })
            .map_err(|_| winnow::error::ErrMode::Backtrack(ContextError::new()))?;
    }
    Ok(changes)
}

/// The three channel bytes of Scale/Octave Tuning, `ff gg hh`: channels 15 and
/// 16 in the low two bits of `ff`, 8 to 14 in `gg` and 1 to 7 in `hh`. The
/// five other bits of `ff` are reserved and must be 0, so a message with one set does not match.
fn channel_mask(input: &mut &[u8]) -> Res<MidiSet<MidiChannel>> {
    take(3usize)
        .verify_map(|bytes: &[u8]| U21::from_be7([bytes[0], bytes[1], bytes[2]]))
        .verify_map(|word| u16::try_from(word.get()).ok())
        .verify_map(MidiSet::new)
        .parse_next(input)
}

/// The two forms of octave offsets (MTS): one byte of cents or two bytes of fine steps.
#[derive(Clone, Copy)]
enum OctaveForm {
    Cents,
    Fine,
}

fn octave_offsets(form: OctaveForm) -> impl FnMut(&mut &[u8]) -> Res<OctaveOffsets> {
    move |input: &mut &[u8]| match form {
        OctaveForm::Cents => array::<_, 12, _>(u7)
            .map(OctaveOffsets::Cents)
            .parse_next(input),
        OctaveForm::Fine => array::<_, 12, _>(u14_msb_first)
            .map(OctaveOffsets::Fine)
            .parse_next(input),
    }
}

/// `08`, the MIDI Tuning Standard, as `timing` carries it.
fn tuning(timing: Timing) -> impl FnMut(&mut &[u8]) -> Res<Parsed<Universal>> {
    family(0x08, move |input, sub| {
        let plain = |message| Parsed::unchecked(Universal::Tuning(message));
        Ok(Some(match (timing, sub) {
            (Timing::RealTime, 0x02) => {
                let program = u7.parse_next(input)?;
                let changes = key_changes.parse_next(input)?;
                plain(TuningMessage::RealTimeNoteChange {
                    bank: None,
                    program,
                    changes,
                })
            }
            (_, 0x07) => {
                let (bank, program) = (u7, u7).parse_next(input)?;
                let changes = key_changes.parse_next(input)?;
                plain(match timing {
                    Timing::RealTime => TuningMessage::RealTimeNoteChange {
                        bank: Some(bank),
                        program,
                        changes,
                    },
                    Timing::NonRealTime => TuningMessage::NoteChange {
                        bank,
                        program,
                        changes,
                    },
                })
            }
            (_, 0x08 | 0x09) => {
                let channels = channel_mask.parse_next(input)?;
                let form = if sub == 0x08 {
                    OctaveForm::Cents
                } else {
                    OctaveForm::Fine
                };
                let offsets = octave_offsets(form).parse_next(input)?;
                plain(TuningMessage::OctaveTuning {
                    timing,
                    channels,
                    offsets,
                })
            }
            (Timing::NonRealTime, 0x00) => {
                let program = u7.parse_next(input)?;
                plain(TuningMessage::DumpRequest {
                    bank: None,
                    program,
                })
            }
            (Timing::NonRealTime, 0x03) => {
                let (bank, program) = (u7, u7).parse_next(input)?;
                plain(TuningMessage::DumpRequest {
                    bank: Some(bank),
                    program,
                })
            }
            // The spec lets receivers ignore the checksum of that message: the
            // original Bulk Tuning Dump carries none that is checked.
            (Timing::NonRealTime, 0x01) => {
                let program = u7.parse_next(input)?;
                let (name, table) = (name, key_table).parse_next(input)?;
                u7.parse_next(input)?;
                plain(TuningMessage::KeyDump {
                    bank: None,
                    program,
                    name,
                    table,
                })
            }
            (Timing::NonRealTime, 0x04) => {
                let (bank, program) = (u7, u7).parse_next(input)?;
                let (name, table) = (name, key_table).parse_next(input)?;
                let checksum = u7.parse_next(input)?;
                Parsed::checked(
                    Universal::Tuning(TuningMessage::KeyDump {
                        bank: Some(bank),
                        program,
                        name,
                        table,
                    }),
                    Checksum::Xor(checksum),
                )
            }
            (Timing::NonRealTime, 0x05 | 0x06) => {
                let (bank, program) = (u7, u7).parse_next(input)?;
                let name = name.parse_next(input)?;
                let form = if sub == 0x05 {
                    OctaveForm::Cents
                } else {
                    OctaveForm::Fine
                };
                let offsets = octave_offsets(form).parse_next(input)?;
                let checksum = u7.parse_next(input)?;
                Parsed::checked(
                    Universal::Tuning(TuningMessage::OctaveDump {
                        bank,
                        program,
                        name,
                        offsets,
                    }),
                    Checksum::Xor(checksum),
                )
            }
            _ => return Ok(None),
        }))
    })
}

/// `06` and its commands, or `07` and its responses from `to`, the rest of the
/// message (RP-013 p.2).
fn machine_control(destination: Recipient) -> impl FnMut(&mut &[u8]) -> Res<Parsed<UniversalRead>> {
    move |input: &mut &[u8]| {
        let sub_id = peek(any).parse_next(input)?;
        if !matches!(sub_id, 0x06 | 0x07) {
            return unrecognised();
        }
        any.parse_next(input)?;
        let bytes = rest.parse_next(input)?;
        let read = match (sub_id, destination) {
            (0x06, _) => machine_control::commands(bytes)
                .map(|commands| {
                    UniversalRead::Universal(Addressed {
                        destination,
                        message: Universal::MachineControl(commands),
                    })
                })
                .or_else(|| {
                    machine_control::truncated_segment(bytes).map(|before| {
                        UniversalRead::MachineControlTruncated {
                            destination,
                            before,
                        }
                    })
                }),
            (_, Recipient::Device(from)) => machine_control::fields(bytes)
                .map(|fields| UniversalRead::MachineControlResponse { from, fields }),
            _ => None,
        };
        committed(read.ok_or_else(|| ErrMode::Backtrack(ContextError::new())))
            .map(Parsed::unchecked)
    }
}

/// The addressed form: what it is, and the checksum byte of a dump that has one to check. A
/// sub-ID that is none of the grammar's backtracks; once one is, any failure is a cut.
fn addressed(input: &mut &[u8]) -> Res<Parsed<UniversalRead>> {
    let class = any.verify_map(timing_of).parse_next(input)?;
    let destination = committed(device.parse_next(input))?;
    // A payload that ends before its sub-ID#1 is cut short, not of another kind.
    committed(peek(any).parse_next(input))?;
    let sent = move |message| {
        UniversalRead::Universal(Addressed {
            destination,
            message,
        })
    };
    let read = match class {
        Timing::NonRealTime => alt((
            alt((general_information, general_midi)).map(|read| read.map(sent)),
            tuning(Timing::NonRealTime).map(|read| read.map(sent)),
            sample_dump::parse.map(|read| read.map(|m| sent(Universal::SampleDump(m)))),
            file_dump::parse.map(|read| read.map(|m| sent(Universal::FileDump(m)))),
            mtc_cueing::parse_set_up.map(|read| read.map(|m| sent(Universal::MtcSetUp(m)))),
            dls::parse.map(|read| read.map(|m| sent(Universal::Dls(m)))),
            file_reference::parse.map(|read| read.map(|m| sent(Universal::FileReference(m)))),
            visual_control::parse.map(|read| read.map(|m| sent(Universal::VisualControl(m)))),
        ))
        .parse_next(input)?,
        Timing::RealTime => alt((
            alt((
                mtc.map(|read| read.map(sent)),
                machine_control(destination),
                device_control.map(|read| read.map(sent)),
                tuning(Timing::RealTime).map(|read| read.map(sent)),
                show_control::parse.map(|read| read.map(|m| sent(Universal::ShowControl(m)))),
                notation::parse.map(|read| read.map(|m| sent(Universal::Notation(m)))),
                mtc_cueing::parse_cueing.map(|read| read.map(|m| sent(Universal::MtcCueing(m)))),
            )),
            alt((
                global_parameter::parsed
                    .map(|read| read.map(|m| sent(Universal::GlobalParameter(m)))),
                controller_destination::parse
                    .map(|read| read.map(|m| sent(Universal::ControllerDestination(m)))),
                key_based::parse.map(|read| read.map(|m| sent(Universal::KeyBasedControl(m)))),
                scalable_polyphony::parse
                    .map(|read| read.map(|m| sent(Universal::ScalablePolyphony(m)))),
                mobile_phone::parse.map(|read| read.map(|m| sent(Universal::MobilePhone(m)))),
            )),
        ))
        .parse_next(input)?,
    };
    if !input.is_empty() {
        return Err(ErrMode::Cut(ContextError::new().add_context(
            input,
            &input.checkpoint(),
            StrContext::Label(TRAILING),
        )));
    }
    Ok(read)
}

/// The payload of a Universal SysEx message (between `F0` and `F7`) as what it
/// is: a message and who it names, a Machine Control message only a receiver
/// makes, a dump that fails its checksum, a sub-ID this crate does not read
/// (`Unrecognized`), or a read sub-ID whose body does not parse (`Malformed`).
///
/// A checksum the message carries is checked against the one its kind computes (see
/// [`Checksum`]): the XOR of the bytes of the message, leaving out the F0, F7 and the checksum
/// field, masked with 7F, for a tuning, Sample Dump or File Dump message.
pub(super) fn parse(payload: &[u8]) -> UniversalRead {
    let mut input = payload;
    let Parsed {
        message: read,
        checksum,
    } = match addressed.parse_next(&mut input) {
        Ok(read) => read,
        Err(ErrMode::Cut(error)) => {
            let cause = if error
                .context()
                .any(|c| matches!(c, StrContext::Label(TRAILING)))
            {
                Malformation::TrailingBytes
            } else if error
                .context()
                .any(|c| matches!(c, StrContext::Label(ENDED)))
            {
                Malformation::Truncated
            } else {
                Malformation::Field
            };
            return match payload.get(1).and_then(|&device| U7::new(device)) {
                Some(device) => UniversalRead::Malformed {
                    destination: Recipient::from(device),
                    cause,
                },
                None => UniversalRead::HeaderTruncated,
            };
        }
        Err(_) => return UniversalRead::Unrecognized,
    };
    // A message with a checksum is an `Addressed` one.
    if let (Some(found), UniversalRead::Universal(Addressed { destination, .. })) = (checksum, read)
    {
        let expected = match found {
            Checksum::Xor(_) => payload
                .split_last()
                .map(|(_, body)| Checksum::Xor(U7::masked(body.iter().fold(0, |acc, b| acc ^ b)))),
            // `7E <device_ID> 0C 01` precede the address the sum starts at, and the checksum is
            // the last byte.
            Checksum::AddressSum(_) => match payload {
                [_, _, _, _, body @ .., _] => {
                    let total: u32 = body.iter().map(|byte| u32::from(*byte)).sum();
                    let check = (128 - total % 128) % 128;
                    u8::try_from(check)
                        .ok()
                        .and_then(U7::new)
                        .map(Checksum::AddressSum)
                }
                _ => None,
            },
            // `7F <device_ID> 02` precede the bytes the sum is over.
            Checksum::TwoPhase(_) => match payload {
                [_, device, _, body @ ..] => Some(Checksum::TwoPhase(ShowChecksum::of(
                    U7::masked(*device),
                    body.iter().copied(),
                ))),
                _ => None,
            },
        };
        if let Some(expected) = expected.filter(|expected| *expected != found) {
            return UniversalRead::BadChecksum(BadChecksum {
                destination,
                expected,
                found,
            });
        }
    }
    read
}
