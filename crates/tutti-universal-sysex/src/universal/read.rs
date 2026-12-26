//! The Universal System Exclusive grammar: the payload bytes of a checked
//! [`sysex7::Message`](tutti_ump::sysex7::Message) into a [`Universal`].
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
//! Every rule is a function over `&mut &[u8]` that reads its field and gives a [`MalformedError`]
//! when it cannot, and a choice is a `match` on the byte that decides it. A data byte is 7-bit
//! before it gets here (`tutti_ump::sysex7::Message` checked it), and a field is read as the unit
//! type that holds it, so no rule masks or shifts a byte. A message that matches no rule is not an
//! error to the caller: [`parse`] returns [`Read::Unrecognized`], and [`read()`](fn@super::read)
//! says whether it was Universal at all.

use crate::bits::{address_sum, xor};
use crate::mtc;

use crate::tuning;

use crate::grammar::Parsed;
use crate::machine_control;
use crate::read::{ReadResult, array, byte, field, u7, u7s, u14, u14_msb_first, value};
use tutti_midi_set::Set;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::{MidiChannel, U7, U14, data_types::U21};

use tutti_midi1::device_inquiry::IdentityReply;

use crate::{
    controller_destination_setting, dls, file_dump, file_reference, key_based_instrument_control,
    mobile_phone_control,
    mtc::{cueing as mtc_cueing, user_bits as mtc_user_bits},
    notation_information, sample_dump, scalable_polyphony, show_control, visual_control,
};

use super::{
    Addressed, BadChecksum, Checksum, Class, MalformedError, NonRealTime, Read, RealTime,
    Recipient, Universal, timing_of,
};
use crate::device_control::{self, global_parameter_control};
use crate::tuning::{KeyChange, KeyChanges, KeyTable, MAX_KEY_CHANGES, Offsets};
use crate::{general_information, gm};

fn device(input: &mut &[u8]) -> ReadResult<Recipient> {
    Ok(Recipient::from(u7(input)?))
}

/// The Identity Reply's fields after its sub-ids (M1 p.40).
fn identity(input: &mut &[u8]) -> ReadResult<IdentityReply> {
    let len = IdentityReply::wire_len(input.first().copied().unwrap_or_default());
    value(input, len, IdentityReply::split_first)
}

/// After `06`, General Information (M1 p.40).
fn general_information(input: &mut &[u8]) -> ReadResult<Option<Parsed<NonRealTime>>> {
    let message = match u7(input)?.get() {
        0x01 => general_information::Message::IdentityRequest,
        0x02 => general_information::Message::IdentityReply(identity(input)?),
        _ => return Ok(None),
    };
    Ok(Some(Parsed::unchecked(NonRealTime::GeneralInformation(
        message,
    ))))
}

/// After `09`, General MIDI (M1 p.52).
fn general_midi(input: &mut &[u8]) -> ReadResult<Option<Parsed<NonRealTime>>> {
    let mode = match u7(input)?.get() {
        0x01 => gm::Mode::SystemOn,
        0x02 => gm::Mode::SystemOff,
        0x03 => gm::Mode::Level2SystemOn,
        _ => return Ok(None),
    };
    Ok(Some(Parsed::unchecked(NonRealTime::GeneralMidi(mode))))
}

/// The data of Master Coarse Tuning, `00 msb`: the LSB is always 0, so only the MSB is read.
fn coarse_tuning(input: &mut &[u8]) -> ReadResult<U7> {
    u7(input)?;
    u7(input)
}

/// After `04`, Device Control: Master Volume and Balance (M1 p.57), Master Fine and Coarse
/// Tuning (CA-025), Global Parameter Control (CA-024).
fn device_control(input: &mut &[u8]) -> ReadResult<Option<Parsed<RealTime>>> {
    use device_control::Message as Control;
    let message = match u7(input)?.get() {
        0x01 => Control::MasterVolume(u14(input)?),
        0x02 => Control::MasterBalance(u14(input)?),
        0x03 => Control::MasterFineTuning(u14(input)?),
        0x04 => Control::MasterCoarseTuning(coarse_tuning(input)?),
        0x05 => Control::GlobalParameterControl(global_parameter_control::parse_body(input)?),
        _ => return Ok(None),
    };
    Ok(Some(Parsed::unchecked(RealTime::DeviceControl(message))))
}

/// `hr mn sc fr`, the Full Message's position, the hours byte carrying the rate code above the
/// hours.
fn full_message(input: &mut &[u8]) -> ReadResult<mtc::TimeCode> {
    let [hr, mn, sc, fr] = u7s(input)?;
    mtc::TimeCode::from_hours_byte(hr, mn, sc, fr).ok_or(MalformedError::Field)
}

/// After `01`, MIDI Time Code: `01`, the Full Message (M1 p.53 and T-9), and `02`, the User Bits.
fn mtc(input: &mut &[u8]) -> ReadResult<Option<Parsed<RealTime>>> {
    let message = match u7(input)?.get() {
        0x01 => mtc::Message::FullMessage(full_message(input)?),
        0x02 => mtc::Message::UserBits(mtc_user_bits::parse(input)?),
        _ => return Ok(None),
    };
    Ok(Some(Parsed::unchecked(RealTime::MidiTimeCode(message))))
}

/// FrequencyData data: `xx yy zz` (MTS, FrequencyData Data Format), the fraction most
/// significant byte first, as MTS sends its fractions and offsets (`40 00` is the middle).
fn frequency(input: &mut &[u8]) -> ReadResult<tuning::FrequencyData> {
    let semitone = u7(input)?;
    let fraction = u14_msb_first(input)?;
    Ok(tuning::FrequencyData::from_parts(semitone, fraction))
}

fn note(input: &mut &[u8]) -> ReadResult<NoteNumber> {
    field(input, NoteNumber::new)
}

fn name(input: &mut &[u8]) -> ReadResult<tuning::Name> {
    Ok(tuning::Name::new(u7s(input)?))
}

/// 128 frequency words, key 0 first.
fn key_table(input: &mut &[u8]) -> ReadResult<KeyTable> {
    Ok(KeyTable::new(array(input, frequency)?))
}

/// `kk xx yy zz`.
fn key_change(input: &mut &[u8]) -> ReadResult<KeyChange> {
    Ok(KeyChange {
        key: note(input)?,
        frequency: frequency(input)?,
    })
}

/// `ll` and then `ll` changes: the count is the message's own length (8 + (ll x 4) bytes in
/// all), so a message whose count disagrees with its bytes does not match.
fn key_changes(input: &mut &[u8]) -> ReadResult<KeyChanges> {
    let count = usize::from(u7(input)?.get());
    if count > MAX_KEY_CHANGES {
        return Err(MalformedError::Field);
    }
    let mut changes = KeyChanges::new();
    for _ in 0..count {
        // Fewer changes than `ll` says: the count disagrees with the bytes. A change that is
        // there in part is cut short.
        if input.is_empty() {
            return Err(MalformedError::Field);
        }
        changes
            .push_within_capacity(key_change(input)?)
            .map_err(|_| MalformedError::Field)?;
    }
    Ok(changes)
}

/// The three channel bytes of Scale/Octave Tuning, `ff gg hh`: channels 15 and 16 in the low two
/// bits of `ff`, 8 to 14 in `gg` and 1 to 7 in `hh`. The five other bits of `ff` are reserved
/// and must be 0, so a message with one set does not match.
fn channel_mask(input: &mut &[u8]) -> ReadResult<Set<MidiChannel>> {
    let word = value(input, 3, U21::split_first_be_bytes)?;
    u16::try_from(word.get())
        .ok()
        .and_then(Set::new)
        .ok_or(MalformedError::Field)
}

fn offsets_one_byte(input: &mut &[u8]) -> ReadResult<Offsets<U7>> {
    Ok(Offsets(u7s(input)?))
}

fn offsets_two_byte(input: &mut &[u8]) -> ReadResult<Offsets<U14>> {
    Ok(Offsets(array(input, u14_msb_first)?))
}

fn change_with_bank(input: &mut &[u8]) -> ReadResult<tuning::SingleNoteTuningChangeBank> {
    Ok(tuning::SingleNoteTuningChangeBank {
        bank: u7(input)?,
        program: u7(input)?,
        changes: key_changes(input)?,
    })
}

/// `ff gg hh` and the offsets `offsets` reads.
fn scale_octave<T>(
    input: &mut &[u8],
    offsets: fn(&mut &[u8]) -> ReadResult<Offsets<T>>,
) -> ReadResult<tuning::ScaleOctave<T>> {
    Ok(tuning::ScaleOctave {
        channels: channel_mask(input)?,
        offsets: offsets(input)?,
    })
}

/// The name and the 128 words of a key dump, and the checksum byte that follows them.
fn key_dump(input: &mut &[u8]) -> ReadResult<(tuning::Name, KeyTable, U7)> {
    Ok((name(input)?, key_table(input)?, u7(input)?))
}

/// After `08`, the MIDI Tuning Standard, Non-Real Time: the rows of CA-020's table that class
/// has.
fn tuning_non_real_time(input: &mut &[u8]) -> ReadResult<Option<Parsed<NonRealTime>>> {
    use tuning::NonRealTime as N;
    let plain = |message| Parsed::unchecked(NonRealTime::MidiTuningStandard(message));
    Ok(Some(match u7(input)?.get() {
        0x00 => plain(N::BulkTuningDumpRequest {
            program: u7(input)?,
        }),
        // The spec lets receivers ignore the checksum of that message: the original Bulk Tuning
        // Dump carries none that is checked.
        0x01 => {
            let program = u7(input)?;
            let (name, table, _) = key_dump(input)?;
            plain(N::BulkDumpReply {
                program,
                name,
                table,
            })
        }
        0x03 => plain(N::BulkTuningDumpRequestBank {
            bank: u7(input)?,
            program: u7(input)?,
        }),
        0x04 => {
            let [bank, program] = u7s(input)?;
            let (name, table, checksum) = key_dump(input)?;
            Parsed::checked(
                NonRealTime::MidiTuningStandard(N::KeyBasedTuningDump {
                    bank,
                    program,
                    name,
                    table,
                }),
                Checksum::Xor(checksum),
            )
        }
        0x05 => {
            let message = N::ScaleOctaveTuningDump1Byte {
                bank: u7(input)?,
                program: u7(input)?,
                name: name(input)?,
                offsets: offsets_one_byte(input)?,
            };
            Parsed::checked(
                NonRealTime::MidiTuningStandard(message),
                Checksum::Xor(u7(input)?),
            )
        }
        0x06 => {
            let message = N::ScaleOctaveTuningDump2Byte {
                bank: u7(input)?,
                program: u7(input)?,
                name: name(input)?,
                offsets: offsets_two_byte(input)?,
            };
            Parsed::checked(
                NonRealTime::MidiTuningStandard(message),
                Checksum::Xor(u7(input)?),
            )
        }
        0x07 => plain(N::SingleNoteTuningChangeWithBank(change_with_bank(input)?)),
        0x08 => plain(N::ScaleOctaveTuning1Byte(scale_octave(
            input,
            offsets_one_byte,
        )?)),
        0x09 => plain(N::ScaleOctaveTuning2Byte(scale_octave(
            input,
            offsets_two_byte,
        )?)),
        _ => return Ok(None),
    }))
}

/// After `08`, the MIDI Tuning Standard, Real Time: the rows of CA-020's table that class has.
fn tuning_real_time(input: &mut &[u8]) -> ReadResult<Option<Parsed<RealTime>>> {
    use tuning::RealTime as R;
    let message = match u7(input)?.get() {
        0x02 => R::NoteChange {
            program: u7(input)?,
            changes: key_changes(input)?,
        },
        0x07 => R::SingleNoteTuningChangeWithBank(change_with_bank(input)?),
        0x08 => R::ScaleOctaveTuning1Byte(scale_octave(input, offsets_one_byte)?),
        0x09 => R::ScaleOctaveTuning2Byte(scale_octave(input, offsets_two_byte)?),
        _ => return Ok(None),
    };
    Ok(Some(Parsed::unchecked(RealTime::MidiTuningStandard(
        message,
    ))))
}

/// After `06`, the commands, or `07`, the responses from one device, to the end of the message
/// (RP-013 p.2).
fn machine_control(
    input: &mut &[u8],
    device_id: Recipient,
    sub_id: u8,
) -> ReadResult<Parsed<Read>> {
    let bytes = core::mem::take(input);
    let read = match (sub_id, device_id) {
        (0x06, _) => match machine_control::commands(bytes)? {
            Ok(commands) => Read::Universal(Addressed {
                device_id,
                message: Universal::RealTime(RealTime::MachineControl(commands)),
            }),
            Err(commands) => Read::MachineControlErrors {
                device_id,
                commands,
            },
        },
        (_, Recipient::Device(from)) => Read::MachineControlResponse {
            from,
            fields: machine_control::fields(bytes)?,
        },
        // A response comes from one device: a group or the all-call is no source.
        _ => return Err(MalformedError::Field),
    };
    Ok(Parsed::unchecked(read))
}

/// After the Non-Real Time sub-ID#1 `sub_id`.
fn non_real_time(input: &mut &[u8], sub_id: u8) -> ReadResult<Option<Parsed<NonRealTime>>> {
    Ok(match sub_id {
        0x01..=0x03 | 0x7B..=0x7F => {
            Some(sample_dump::parse(input, sub_id)?.map(NonRealTime::SampleDump))
        }
        0x04 => mtc_cueing::parse_set_up(input)?.map(|read| read.map(NonRealTime::MidiTimeCode)),
        0x05 => sample_dump::parse_extension(input)?.map(|read| read.map(NonRealTime::SampleDump)),
        0x06 => general_information(input)?,
        0x07 => file_dump::parse(input)?.map(|read| read.map(NonRealTime::FileDump)),
        0x08 => tuning_non_real_time(input)?,
        0x09 => general_midi(input)?,
        0x0A => dls::parse(input)?.map(|read| read.map(NonRealTime::Dls)),
        0x0B => file_reference::parse(input)?.map(|read| read.map(NonRealTime::FileReference)),
        0x0C => visual_control::parse(input)?.map(|read| read.map(NonRealTime::VisualControl)),
        _ => None,
    })
}

/// After the Real Time sub-ID#1 `sub_id`, other than Machine Control's.
fn real_time(input: &mut &[u8], sub_id: u8) -> ReadResult<Option<Parsed<RealTime>>> {
    Ok(match sub_id {
        0x01 => mtc(input)?,
        0x02 => show_control::parse(input)?.map(|read| read.map(RealTime::ShowControl)),
        0x03 => {
            notation_information::parse(input)?.map(|read| read.map(RealTime::NotationInformation))
        }
        0x04 => device_control(input)?,
        0x05 => mtc_cueing::parse_cueing(input)?.map(|read| read.map(RealTime::MidiCueing)),
        0x08 => tuning_real_time(input)?,
        0x09 => controller_destination_setting::parse(input)?
            .map(|read| read.map(RealTime::ControllerDestinationSetting)),
        0x0A => key_based_instrument_control::parse(input)?
            .map(|read| read.map(RealTime::KeyBasedInstrumentControl)),
        0x0B => scalable_polyphony::parse(input)?.map(|read| read.map(RealTime::ScalablePolyphony)),
        0x0C => {
            mobile_phone_control::parse(input)?.map(|read| read.map(RealTime::MobilePhoneControl))
        }
        _ => None,
    })
}

/// The addressed form: what it is, and the checksum byte of a dump that has one to check; `None`
/// for a payload that is not Universal or whose sub-IDs are none of the grammar's.
fn addressed(input: &mut &[u8]) -> ReadResult<Option<Parsed<Read>>> {
    let Some(class) = byte(input).ok().and_then(timing_of) else {
        return Ok(None);
    };
    let device_id = device(input)?;
    let sub_id = byte(input)?;
    let sent = move |message| Read::Universal(Addressed { device_id, message });
    let read = match (class, sub_id) {
        (Class::NonRealTime, _) => {
            non_real_time(input, sub_id)?.map(|read| read.map(|m| sent(Universal::NonRealTime(m))))
        }
        (Class::RealTime, 0x06 | 0x07) => Some(machine_control(input, device_id, sub_id)?),
        (Class::RealTime, _) => {
            real_time(input, sub_id)?.map(|read| read.map(|m| sent(Universal::RealTime(m))))
        }
    };
    if read.is_some() && !input.is_empty() {
        return Err(MalformedError::TrailingBytes);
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
pub(super) fn parse(payload: &[u8]) -> Read {
    let mut input = payload;
    let Parsed {
        message: read,
        checksum,
    } = match addressed(&mut input) {
        Ok(Some(read)) => read,
        Ok(None) => return Read::Unrecognized,
        Err(error) => {
            return match payload.get(1).and_then(|&device| U7::new(device)) {
                Some(device) => Read::Malformed {
                    device_id: Recipient::from(device),
                    error,
                },
                None => Read::HeaderTruncated,
            };
        }
    };
    // A message with a checksum is an `Addressed` one.
    if let (Some(found), Read::Universal(Addressed { device_id, .. })) = (checksum, read) {
        let expected = match found {
            Checksum::Xor(_) => payload
                .split_last()
                .map(|(_, body)| Checksum::Xor(xor(body.iter().copied()))),
            // `7E <device_ID> 0C 01` precede the address the sum starts at, and the checksum is
            // the last byte.
            Checksum::AddressSum(_) => match payload {
                [_, _, _, _, body @ .., _] => {
                    Some(Checksum::AddressSum(address_sum(body.iter().copied())))
                }
                _ => None,
            },
            // `7F <device_ID> 02` precede the bytes the sum is over.
            Checksum::TwoPhase(_) => match payload {
                [_, device, _, body @ ..] => Some(Checksum::TwoPhase(show_control::Checksum::new(
                    U7::masked(*device),
                    body.iter().copied(),
                ))),
                _ => None,
            },
        };
        if let Some(expected) = expected.filter(|expected| *expected != found) {
            let bad = BadChecksum {
                device_id,
                expected,
                found,
            };
            // The answer to a damaged two-phase commit message names its sequence number.
            return match read {
                Read::Universal(Addressed {
                    message: Universal::RealTime(RealTime::ShowControl(message)),
                    ..
                }) => Read::BadShowControlChecksum { bad, message },
                _ => Read::BadChecksum(bad),
            };
        }
    }
    read
}
