//! Universal System Exclusive: the grammar of M1 pp.40, 52 and 57 and CA-025,
//! and the instrument's edge that reassembles, filters by device id and reads.

use tutti_midi1::U14;
use tutti_music::{SmpteFrameRate, SmpteTimecode};
use tutti_ump::sysex7;
use tutti_universal_sysex::device_control;
use tutti_universal_sysex::general_information;
use tutti_universal_sysex::gm;
use tutti_universal_sysex::machine_control;
use tutti_universal_sysex::mtc::{self, QuarterFrameCycle};
use tutti_universal_sysex::tuning;
use tutti_universal_sysex::universal;
use tutti_universal_sysex::universal::{MalformedError, NonRealTime, RealTime};
use tutti_universal_sysex::{Addressed, DeviceId, Recipient, Universal, read};

use tutti_midi1::{device_inquiry::IdentityReply, device_inquiry::SoftwareRevisionLevel};

use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::system::{MessageType, QuarterFrame};
use tutti_midi1::{MidiChannel, U7, data_types::U4};
use tutti_ump::{Address, Group, Message, Ump};
use tutti_units::OutOfRange;
use tutti_units::{Losses, Seconds};

fn parse(bytes: &[u8]) -> universal::Read {
    read(sysex7::Message::try_from(bytes).expect("a framed message"))
}

fn read_universal(bytes: &[u8]) -> Addressed {
    match parse(bytes) {
        universal::Read::Universal(a) => a,
        other => panic!("{other:?}"),
    }
}

/// The base-set Command or Information Field name `code`.
fn name(code: u8) -> machine_control::InformationFieldName {
    machine_control::InformationFieldName::base(U7::new(code).unwrap()).unwrap()
}

fn u7s<const N: usize>(bytes: [u8; N]) -> [U7; N] {
    bytes.map(|byte| U7::new(byte).unwrap())
}

/// M1 p.40: `F0 7E <device ID> 06 01 F7` is the Identity Request.
///
/// Spec: m1/p.40#5
#[test]
fn an_identity_request_is_the_inquiry_of_p40() {
    let a = read_universal(&[0xF0, 0x7E, 0x7F, 0x06, 0x01, 0xF7]);
    assert_eq!(
        a.message,
        Universal::NonRealTime(NonRealTime::GeneralInformation(
            general_information::Message::IdentityRequest
        ))
    );
    assert_eq!(a.device_id, Recipient::AllCall);
    let a = read_universal(&[0xF0, 0x7E, 0x05, 0x06, 0x01, 0xF7]);
    assert_eq!(a.device_id, Recipient::Device(DeviceId::new(5).unwrap()));
}

/// M1 p.40: `06 02 mm ff ff dd dd ss ss ss ss`, the 14-bit family and member
/// codes LSB first, and a manufacturer id that begins with 00 extended by two
/// bytes.
///
/// Spec: m1/p.40#6
#[test]
fn an_identity_reply_has_a_one_or_three_byte_manufacturer() {
    let one = read_universal(&[
        0xF0, 0x7E, 0x00, 0x06, 0x02, 0x41, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0xF7,
    ]);
    assert_eq!(
        one.message,
        Universal::NonRealTime(NonRealTime::GeneralInformation(
            general_information::Message::IdentityReply(IdentityReply {
                manufacturer: ManufacturerId::new([0x41, 0, 0]).unwrap(),
                family_code: U14::from_le_bytes([1, 2]).unwrap(),
                family_member_code: U14::from_le_bytes([3, 4]).unwrap(),
                software_revision_level: SoftwareRevisionLevel::from(u7s([5, 6, 7, 8])),
            })
        ))
    );
    let three = read_universal(&[
        0xF0, 0x7E, 0x00, 0x06, 0x02, 0x00, 0x21, 0x09, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07,
        0x08, 0xF7,
    ]);
    let Universal::NonRealTime(NonRealTime::GeneralInformation(
        general_information::Message::IdentityReply(id),
    )) = three.message
    else {
        panic!()
    };
    assert_eq!(
        id.manufacturer,
        ManufacturerId::new([0, 0x21, 0x09]).unwrap()
    );
    assert_eq!(id.software_revision_level.get(), u7s([5, 6, 7, 8]));
}

/// M1 p.52: `09 01` is General MIDI On and `09 02` Off.
///
/// Spec: m1/p.52#1
#[test]
fn general_midi_on_and_off_are_09_01_and_09_02() {
    assert_eq!(
        read_universal(&[0xF0, 0x7E, 0x7F, 0x09, 0x01, 0xF7]).message,
        Universal::NonRealTime(NonRealTime::GeneralMidi(gm::Mode::SystemOn))
    );
    assert_eq!(
        read_universal(&[0xF0, 0x7E, 0x7F, 0x09, 0x02, 0xF7]).message,
        Universal::NonRealTime(NonRealTime::GeneralMidi(gm::Mode::SystemOff))
    );
    // GM2 section 4.9.1: `F0 7E <device ID> 09 03 F7` is General MIDI 2 System On.
    assert_eq!(
        read_universal(&[0xF0, 0x7E, 0x7F, 0x09, 0x03, 0xF7]).message,
        Universal::NonRealTime(NonRealTime::GeneralMidi(gm::Mode::Level2SystemOn))
    );
}

fn value(message: Universal) -> u16 {
    match message {
        Universal::RealTime(RealTime::DeviceControl(device_control::Message::MasterVolume(v)))
        | Universal::RealTime(RealTime::DeviceControl(device_control::Message::MasterBalance(v)))
        | Universal::RealTime(RealTime::DeviceControl(
            device_control::Message::MasterFineTuning(v),
        )) => v.get(),
        Universal::RealTime(RealTime::DeviceControl(
            device_control::Message::MasterCoarseTuning(v),
        )) => u16::from(v.get()),
        other => panic!("{other:?}"),
    }
}

/// M1 p.57: Master Volume and Balance carry two data bytes, least significant first; `00 00` is
/// off or hard left and `7F 7F` hard right.
///
/// Spec: m1/p.57#1
#[test]
fn master_volume_and_balance_are_fourteen_bits_lsb_first() {
    let volume = |lsb, msb| read_universal(&[0xF0, 0x7F, 0x7F, 0x04, 0x01, lsb, msb, 0xF7]).message;
    assert!(matches!(
        volume(0, 0),
        Universal::RealTime(RealTime::DeviceControl(
            device_control::Message::MasterVolume(_)
        ))
    ));
    assert_eq!(value(volume(0x00, 0x00)), 0);
    assert_eq!(value(volume(0x7F, 0x7F)), 0x3FFF);
    // lsb 0x01, msb 0x02 is 2 * 128 + 1: the lsb comes first.
    assert_eq!(value(volume(0x01, 0x02)), 0x0101);
    let balance = read_universal(&[0xF0, 0x7F, 0x7F, 0x04, 0x02, 0x00, 0x40, 0xF7]).message;
    assert!(matches!(
        balance,
        Universal::RealTime(RealTime::DeviceControl(
            device_control::Message::MasterBalance(_)
        ))
    ));
    assert_eq!(value(balance), 0x2000);
}

/// CA-025: Master Fine Tuning is `04 03 lsb msb`, `00 40` the centre; Master
/// Coarse Tuning is `04 04 00 msb`, `00 40` the centre and `00 7F` +63.
///
/// Spec: ca-025#1
#[test]
fn master_fine_and_coarse_tuning_follow_ca25() {
    let fine = read_universal(&[0xF0, 0x7F, 0x7F, 0x04, 0x03, 0x00, 0x40, 0xF7]).message;
    assert!(matches!(
        fine,
        Universal::RealTime(RealTime::DeviceControl(
            device_control::Message::MasterFineTuning(_)
        ))
    ));
    assert_eq!(value(fine), 0x2000);
    let coarse = |msb| read_universal(&[0xF0, 0x7F, 0x7F, 0x04, 0x04, 0x00, msb, 0xF7]).message;
    assert!(matches!(
        coarse(0),
        Universal::RealTime(RealTime::DeviceControl(
            device_control::Message::MasterCoarseTuning(_)
        ))
    ));
    assert_eq!(value(coarse(0x40)), 0x40);
    assert_eq!(value(coarse(0x7F)), 0x7F);
}

/// RP-004 p.5: the MTC Full Message is `F0 7F <id> 01 01 hr mn sc fr F7`
/// with `hr` as `0rrhhhhh`: the two rate bits sit above the five hour bits.
///
/// Spec: m1/p.53#2
#[test]
fn an_mtc_full_message_reads_its_position_and_rate_code() {
    let full =
        |hr, mn, sc, fr| read_universal(&[0xF0, 0x7F, 0x7F, 0x01, 0x01, hr, mn, sc, fr, 0xF7]);
    for (code, rate) in [
        (0u8, mtc::Rate::Fps24),
        (1, mtc::Rate::Fps25),
        (2, mtc::Rate::Fps30DropFrame),
        (3, mtc::Rate::Fps30),
    ] {
        let a = full(code << 5 | 23, 59, 58, 17);
        assert_eq!(a.device_id, Recipient::AllCall);
        assert_eq!(
            a.message,
            Universal::RealTime(RealTime::MidiTimeCode(mtc::Message::FullMessage(
                mtc::TimeCode::new(
                    rate,
                    mtc::Labels {
                        hours: 23,
                        minutes: 59,
                        seconds: 58,
                        frames: 17
                    }
                )
                .unwrap()
            )))
        );
    }
}

/// RP-004 p.5: the Full Message the generator writes is the bytes the
/// reader reads, with `hr` as `0rrhhhhh`; the payload of 25 fps `01:02:03:04`
/// is `7F 7F 01 01 21 02 03 04`.
///
/// Spec: m1/p.53#3
#[test]
fn an_mtc_full_message_writes_the_bytes_of_t9_and_reads_back() {
    let at = mtc::TimeCode::new(
        mtc::Rate::Fps25,
        mtc::Labels {
            hours: 1,
            minutes: 2,
            seconds: 3,
            frames: 4,
        },
    )
    .unwrap();
    assert_eq!(
        full_message_payload(at),
        [0x7F, 0x7F, 0x01, 0x01, 0x21, 0x02, 0x03, 0x04]
    );
    for rate in mtc::Rate::ALL {
        let time = mtc::TimeCode::new(
            rate,
            mtc::Labels {
                hours: 23,
                minutes: 59,
                seconds: 58,
                frames: 17,
            },
        )
        .unwrap();
        let mut framed = vec![0xF0];
        framed.extend(full_message_payload(time));
        framed.push(0xF7);
        assert_eq!(
            read_universal(&framed).message,
            Universal::RealTime(RealTime::MidiTimeCode(mtc::Message::FullMessage(time)))
        );
    }
}

/// RP-004 pp.2 and 5: the hours byte is `0rrhhhhh` and the last Quarter Frame
/// carries its high half as `0rrh`, so one layout states the Full Message, the
/// MMC time code and the cycle, for every rate and every hour. The expected
/// bytes are built from the spec's rate codes (0 to 3) and the hour, not from
/// the encoder.
///
/// Spec: m1/p.53#4
#[test]
fn the_hours_byte_is_the_rate_over_the_hours_in_every_encoding() {
    for (code, rate) in [
        (0u8, mtc::Rate::Fps24),
        (1, mtc::Rate::Fps25),
        (2, mtc::Rate::Fps30DropFrame),
        (3, mtc::Rate::Fps30),
    ] {
        for hours in 0..24u8 {
            let time = mtc::TimeCode::new(
                rate,
                mtc::Labels {
                    hours,
                    minutes: 0,
                    seconds: 0,
                    frames: 0,
                },
            )
            .unwrap();
            let spec = (code << 5) | hours;
            assert_eq!(time.hours_byte().get(), spec, "{rate:?} hour {hours}");
            assert_eq!(full_message_payload(time)[4], spec);
            let nibbles = nibbles(time);
            assert_eq!(nibbles[6], hours & 0x0F, "hours low nibble");
            assert_eq!(
                nibbles[7],
                (code << 1) | (hours >> 4),
                "rate over hours high"
            );
            assert_eq!(time.rate(), rate);
            assert_eq!(mtc::TimeCode::from_cycle(cycle_of(nibbles)), Some(time));
        }
    }
}

/// RP-004 p.5: the type travels with the hours, so a time code holds its rate once: the SMPTE position it reads as is counted
/// at the rate it was made with, and the position's labels are its own.
///
/// Spec: m1/p.53#11
#[test]
fn an_mtc_time_code_reads_as_a_smpte_position_at_its_one_rate() {
    for rate in mtc::Rate::ALL {
        let time = mtc::TimeCode::new(
            rate,
            mtc::Labels {
                hours: 1,
                minutes: 2,
                seconds: 3,
                frames: 4,
            },
        )
        .unwrap();
        assert_eq!(time.timecode().frame_rate(), SmpteFrameRate::from(rate));
        assert_eq!(
            (
                time.timecode().hours(),
                time.timecode().minutes(),
                time.timecode().seconds(),
                time.timecode().frames()
            ),
            (1, 2, 3, 4)
        );
        assert_eq!(mtc::TimeCode::try_from(time.timecode()), Ok(time));
    }
}

/// RP-004 pp.2 and 5: a frame number is below the rate's frame count (24, 25, 30), and
/// MTC has no code for a rate outside 24, 25, 29.97 drop and 30 fps.
///
/// Spec: m1/p.53#5
#[test]
fn a_frame_at_or_past_the_rate_count_and_a_non_mtc_rate_are_refused() {
    for rate in mtc::Rate::ALL {
        let count = u8::try_from(SmpteFrameRate::from(rate).labels_per_second()).unwrap();
        assert!(
            mtc::TimeCode::new(
                rate,
                mtc::Labels {
                    hours: 0,
                    minutes: 0,
                    seconds: 0,
                    frames: count - 1
                }
            )
            .is_some(),
            "{rate:?}"
        );
        assert_eq!(
            mtc::TimeCode::new(
                rate,
                mtc::Labels {
                    hours: 0,
                    minutes: 0,
                    seconds: 0,
                    frames: count
                }
            ),
            None,
            "{rate:?}"
        );
        assert_eq!(
            mtc::TimeCode::new(
                rate,
                mtc::Labels {
                    hours: 0,
                    minutes: 0,
                    seconds: 0,
                    frames: 31
                }
            ),
            None,
            "{rate:?}"
        );
    }
    let non_drop = SmpteTimecode::new(0, 0, 1, 5, SmpteFrameRate::Fps2997Ndf).unwrap();
    assert_eq!(
        mtc::TimeCode::try_from(non_drop),
        Err(mtc::TimeCodeError::Rate(mtc::RateError(
            SmpteFrameRate::Fps2997Ndf
        )))
    );
}

/// UMP section 7.7 (System Exclusive 7): the Full Message of 25 fps
/// `01:02:03:04` is a Start of `7F 7F 01 01 21 02` and an End of `03 04`, in
/// words `3616_7F7F 0101_2102` and `3632_0304 0`, on Group 6.
///
/// Spec: m2-104/7.7#1
#[test]
fn an_mtc_full_message_is_a_start_and_an_end_packet() {
    let at = mtc::TimeCode::new(
        mtc::Rate::Fps25,
        mtc::Labels {
            hours: 1,
            minutes: 2,
            seconds: 3,
            frames: 4,
        },
    )
    .unwrap();
    let bytes = full_message_payload(at);
    let payload = sysex7::Payload::try_from(&bytes[..]).unwrap();
    let packets: Vec<Ump> =
        sysex7::Packets::from_payload(tutti_ump::Group::new(6).unwrap(), payload).collect();
    assert_eq!(
        packets
            .iter()
            .map(|packet| <[u32; 4]>::from(*packet))
            .collect::<Vec<_>>(),
        [[0x3616_7F7F, 0x0101_2102, 0, 0], [0x3632_0304, 0, 0, 0]]
    );
}

/// The payload of the Full Message of `time` to every device.
fn full_message_payload(time: mtc::TimeCode) -> Vec<u8> {
    Addressed {
        device_id: Recipient::AllCall,
        message: Universal::RealTime(RealTime::MidiTimeCode(mtc::Message::FullMessage(time))),
    }
    .payload()
    .as_slice()
    .iter()
    .map(|byte| byte.get())
    .collect()
}

/// The eight nibbles of a position's cycle, in piece order.
fn nibbles(time: mtc::TimeCode) -> [u8; 8] {
    time.quarter_frames()
        .frames()
        .map(|frame| frame.nibble().get())
}

/// The cycle a receiver accumulates from eight nibbles, one Quarter Frame per piece.
fn cycle_of(nibbles: [u8; 8]) -> QuarterFrameCycle {
    nibbles
        .iter()
        .zip(0u8..)
        .fold(QuarterFrameCycle::ZERO, |cycle, (&nibble, piece)| {
            cycle.with(QuarterFrame::new(
                MessageType::new(piece).unwrap(),
                U4::new(nibble).unwrap(),
            ))
        })
}

/// RP-004 pp.1 and 2 (Quarter Frame Messages): piece `n` carries the nibbles frames
/// low, frames high, seconds low, seconds high, minutes low, minutes high,
/// hours low, hours high over the rate code (`0rrh`), so `19:20:21:22` at 30 fps
/// is the nibbles `6 1 5 1 4 1 3 7` and the data bytes `0n` through `7n`.
///
/// Spec: m1/p.53#6, rp-004/qf#6
#[test]
fn the_quarter_frame_pieces_of_a_position_are_the_nibbles_of_t9() {
    let at = mtc::TimeCode::new(
        mtc::Rate::Fps30,
        mtc::Labels {
            hours: 19,
            minutes: 20,
            seconds: 21,
            frames: 22,
        },
    )
    .unwrap();
    assert_eq!(nibbles(at), [6, 1, 5, 1, 4, 1, 3, 7]);
    assert_eq!(
        at.quarter_frames().frames().map(|q| q.data().get()),
        [0x06, 0x11, 0x25, 0x31, 0x44, 0x51, 0x63, 0x77]
    );
    // Each frame carries its own piece number and that piece's nibble.
    for (piece, frame) in at.quarter_frames().frames().into_iter().enumerate() {
        assert_eq!(usize::from(frame.message_type().get()), piece);
        assert_eq!(frame.nibble().get(), nibbles(at)[piece]);
    }
    assert_eq!(mtc::TimeCode::from_cycle(at.quarter_frames()), Some(at));
}

/// RP-004 p.2: the eight nibbles carry the whole position and a receiver ignores the
/// reserved bits above a field. A nibble set no clock reads (frame 31) is `None`.
///
/// Spec: m1/p.53#12
#[test]
fn cycles_invert_for_every_rate_and_refuse_a_position_no_clock_reads() {
    for rate in mtc::Rate::ALL {
        for (h, m, s, f) in [
            (0, 0, 0, 0),
            (
                23,
                59,
                59,
                u8::try_from(SmpteFrameRate::from(rate).labels_per_second() - 1).unwrap(),
            ),
        ] {
            let at = mtc::TimeCode::new(
                rate,
                mtc::Labels {
                    hours: h,
                    minutes: m,
                    seconds: s,
                    frames: f,
                },
            )
            .unwrap();
            assert_eq!(mtc::TimeCode::from_cycle(at.quarter_frames()), Some(at));
        }
    }
    assert_eq!(
        mtc::TimeCode::from_cycle(cycle_of([15, 1, 0, 0, 0, 0, 0, 6])),
        None
    );
    let origin = mtc::TimeCode::from_frame_count(0, mtc::Rate::Fps24);
    let mut n = nibbles(origin);
    n[1] |= 0x0E;
    n[3] |= 0x0C;
    assert_eq!(mtc::TimeCode::from_cycle(cycle_of(n)), Some(origin));
}

/// RP-004 p.5: a position no clock reads is not a Full Message: the frame field is below
/// the rate's label count, and the hours below 24.
///
/// Spec: m1/p.53#13
#[test]
fn an_mtc_full_message_out_of_range_is_unread() {
    let bytes = |hr, mn, sc, fr| [0xF0, 0x7F, 0x7F, 0x01, 0x01, hr, mn, sc, fr, 0xF7];
    for (hr, mn, sc, fr) in [
        (24u8, 0u8, 0u8, 0u8),
        (0, 60, 0, 0),
        (0, 0, 60, 0),
        (0, 0, 0, 24),
        (1 << 5, 0, 0, 25),
        (3 << 5, 0, 0, 30),
    ] {
        assert_eq!(
            parse(&bytes(hr, mn, sc, fr)),
            universal::Read::Malformed {
                device_id: Recipient::AllCall,
                error: MalformedError::Field,
            },
            "{hr} {mn} {sc} {fr}"
        );
    }
    assert!(
        mtc::TimeCode::new(
            mtc::Rate::Fps25,
            mtc::Labels {
                hours: 0,
                minutes: 0,
                seconds: 0,
                frames: 24
            }
        )
        .is_some()
    );
    assert!(
        mtc::TimeCode::new(
            mtc::Rate::Fps25,
            mtc::Labels {
                hours: 0,
                minutes: 0,
                seconds: 0,
                frames: 25
            }
        )
        .is_none()
    );
}

/// M1 p.34: a receiver ignores a non-Universal message whose ID is not its own,
/// so none is read as a Universal one: a manufacturer's SysEx is `Manufacturer`, a Universal
/// message with a sub-ID not read (an undefined GM sub-ID, MIDI-CI) is `Unrecognized`, and a cut or
/// overlong one of a read sub-ID is `Malformed`.
///
/// Spec: m1/p.34#7
#[test]
fn what_is_not_read_is_foreign_unrecognized_or_malformed() {
    assert_eq!(
        parse(&[0xF0, 0x41, 0x10, 0x42, 0xF7]),
        universal::Read::Manufacturer,
        "a manufacturer"
    );
    assert_eq!(
        parse(&[0xF0, 0xF7]),
        universal::Read::Manufacturer,
        "an empty message"
    );
    for unrecognized in [
        &[0xF0, 0x7E, 0x7F, 0x09, 0x04, 0xF7][..],
        &[0xF0, 0x7E, 0x7F, 0x0D, 0x70, 0x01, 0xF7],
        &[0xF0, 0x7F, 0x7F, 0x04, 0x09, 0x00, 0x00, 0xF7],
    ] {
        assert_eq!(
            parse(unrecognized),
            universal::Read::Unrecognized,
            "{unrecognized:02X?}"
        );
    }
    // A header that ends before the Device ID names no one.
    assert_eq!(parse(&[0xF0, 0x7E, 0xF7]), universal::Read::HeaderTruncated);
    // A recognised message whose body ends early, or has bytes over, is malformed by that cause.
    for (malformed, error) in [
        (
            &[0xF0, 0x7F, 0x7F, 0x04, 0x01, 0x00, 0xF7][..],
            MalformedError::Truncated,
        ),
        (
            &[0xF0, 0x7F, 0x7F, 0x04, 0x01, 0x00, 0x40, 0x01, 0xF7],
            MalformedError::TrailingBytes,
        ),
        (
            &[0xF0, 0x7E, 0x7F, 0x09, 0x01, 0x00, 0xF7],
            MalformedError::TrailingBytes,
        ),
        (
            &[0xF0, 0x7E, 0x7F, 0x06, 0x02, 0x41, 0x01, 0xF7],
            MalformedError::Truncated,
        ),
    ] {
        assert_eq!(
            parse(malformed),
            universal::Read::Malformed {
                device_id: Recipient::AllCall,
                error,
            },
            "{malformed:02X?}"
        );
    }
}

fn packets(group: u8, bytes: &[u8]) -> Vec<Ump> {
    sysex7::Message::try_from(bytes)
        .unwrap()
        .packets(Group::new(group).unwrap())
        .collect()
}

fn reader(own: u8) -> universal::Reader {
    universal::Reader::new(Group::new(0).unwrap(), DeviceId::new(own).unwrap())
}

fn non_real_time_tuning(message: tuning::NonRealTime) -> Universal {
    Universal::NonRealTime(NonRealTime::MidiTuningStandard(message))
}

fn real_time_tuning(message: tuning::RealTime) -> Universal {
    Universal::RealTime(RealTime::MidiTuningStandard(message))
}

fn feed(reader: &mut universal::Reader, umps: impl IntoIterator<Item = Ump>) -> Vec<Addressed> {
    umps.into_iter()
        .filter_map(|u| reader.push(u))
        .map(|received| match received {
            universal::Received::Message(addressed) => addressed,
            other => panic!("{other:?}"),
        })
        .collect()
}

const VOLUME: [u8; 8] = [0xF0, 0x7F, 0x7F, 0x04, 0x01, 0x00, 0x40, 0xF7];
/// An Identity Reply: a 13-byte payload, so three SysEx7 packets.
const REPLY: [u8; 15] = [
    0xF0, 0x7E, 0x7F, 0x06, 0x02, 0x41, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0xF7,
];

/// M1 p.40: device id 7FH makes every device respond whatever id it is set to;
/// otherwise only the device with that id does.
///
/// Spec: m1/p.40#7, m1/rx/device-id-addressing
#[test]
fn the_all_call_and_the_own_id_are_heard_and_no_other() {
    let mut r = reader(5);
    let device_id = |id: u8| {
        let mut bytes = VOLUME;
        bytes[2] = id;
        bytes
    };
    let all = feed(&mut r, packets(0, &device_id(0x7F)));
    assert_eq!(
        all.iter().map(|h| h.device_id).collect::<Vec<_>>(),
        [Recipient::AllCall]
    );
    let own = feed(&mut r, packets(0, &device_id(5)));
    assert_eq!(
        own.iter().map(|h| h.device_id).collect::<Vec<_>>(),
        [Recipient::Device(DeviceId::new(5).unwrap())]
    );
    assert!(feed(&mut r, packets(0, &device_id(6))).is_empty());
}

/// A message longer than one packet is reassembled (M2-104 section 7.7): it is
/// heard when its End arrives, once.
///
/// Spec: m2-104/7.7#2
#[test]
fn a_message_in_several_packets_is_heard_at_its_end() {
    let mut r = reader(0);
    let umps = packets(0, &REPLY);
    assert!(umps.len() > 1, "the test needs a divided message");
    let (last, first) = umps.split_last().unwrap();
    assert!(feed(&mut r, first.iter().copied()).is_empty());
    assert_eq!(feed(&mut r, [*last]).len(), 1);
}

/// M2-104 section 7.7.1: a message of the Group that is not a Continue ends an
/// open SysEx, so a Note On in the middle drops it; a message of another
/// Group is interspersed freely.
///
/// Spec: m2-104/7.7.1#1
#[test]
fn a_message_of_the_group_ends_an_open_one_and_another_group_does_not() {
    let note = Ump::from(Message::midi1(
        Address {
            group: Group::new(0).unwrap(),
            channel: MidiChannel::new(0).unwrap(),
        },
        tutti_midi1::channel_voice::Message::note_on(
            NoteNumber::new(60).unwrap(),
            U7::new(64).unwrap(),
        ),
    ));
    let other_group_note = Ump::from(Message::midi1(
        Address {
            group: Group::new(1).unwrap(),
            channel: MidiChannel::new(0).unwrap(),
        },
        tutti_midi1::channel_voice::Message::note_on(
            NoteNumber::new(60).unwrap(),
            U7::new(64).unwrap(),
        ),
    ));
    let umps = packets(0, &REPLY);
    let mut r = reader(0);
    let cut = [umps[0], note].into_iter().chain(umps[1..].iter().copied());
    assert!(feed(&mut r, cut).is_empty());
    assert_eq!(r.losses(), Losses::lost(1));
    let mut r = reader(0);
    let kept = [umps[0], other_group_note]
        .into_iter()
        .chain(umps[1..].iter().copied());
    assert_eq!(feed(&mut r, kept).len(), 1);
    // The same message on another Group is not this reader's.
    assert!(feed(&mut reader(0), packets(1, &REPLY)).is_empty());
}

/// A message longer than the reader's room is dropped whole and counted, and
/// the next one is read.
///
/// Spec: m2-104/7.7#4
#[test]
fn an_overlong_message_is_dropped_counted_and_the_next_is_read() {
    let mut long = vec![0xF0, 0x41];
    long.extend(std::iter::repeat_n(0x11, 600));
    long.push(0xF7);
    let mut r = reader(0);
    assert!(feed(&mut r, packets(0, &long)).is_empty());
    assert_eq!(r.losses(), Losses::lost(1));
    assert_eq!(feed(&mut r, packets(0, &VOLUME)).len(), 1);
}

/// A framed Key-Based Tuning Dump of the equal temperament to all devices (MTS, `7E dev 08 04`),
/// with its checksum.
fn key_dump() -> Vec<u8> {
    let mut payload = vec![0x7E, 0x7F, 0x08, 0x04, 0x00, 0x00];
    payload.extend_from_slice(b"Equal           ");
    for k in 0..128u8 {
        payload.extend([k, 0, 0]);
    }
    payload.push(payload.iter().fold(0, |a, b| a ^ b) & 0x7F);
    let mut framed = vec![0xF0];
    framed.extend(&payload);
    framed.push(0xF7);
    framed
}

/// A Key-Based Tuning Dump is 409 bytes with its framing: it crosses the SysEx7
/// packets whole and is read; a copy with a bad checksum is counted and not
/// passed on, but only when it was for this device or for all.
///
/// Spec: m2-104/7.7#5
#[test]
fn a_tuning_dump_crosses_the_reader_and_a_corrupt_one_is_counted() {
    let mut framed = key_dump();
    assert_eq!(framed.len(), 409);

    let mut r = reader(0);
    let heard = feed(&mut r, packets(0, &framed));
    assert_eq!(heard.len(), 1);
    assert!(matches!(
        heard[0].message,
        Universal::NonRealTime(NonRealTime::MidiTuningStandard(
            tuning::NonRealTime::KeyBasedTuningDump { .. }
        ))
    ));
    assert_eq!(r.losses(), Losses::ZERO);

    // The checksum is wrong, for all devices: counted, not passed on.
    let n = framed.len();
    framed[n - 2] ^= 0x01;
    assert!(feed(&mut r, packets(0, &framed)).is_empty());
    assert_eq!(r.losses(), Losses::lost(1));
    // For another device it is none of this reader's business.
    framed[2] = 9;
    assert!(feed(&mut r, packets(0, &framed)).is_empty());
    assert_eq!(r.losses(), Losses::lost(1));
}

/// The reader allocates nothing after `new` (its documented guarantee): a full-size dump, a
/// message longer than its room and a dump with a bad checksum all cross `push` under
/// `assert_no_alloc`, and the two that are not delivered are counted.
///
/// Spec: m2-104/7.7#20
#[test]
fn the_reader_allocates_nothing_for_a_full_dump_an_overlong_message_and_a_bad_checksum() {
    let good = key_dump();
    let mut bad = good.clone();
    let n = bad.len();
    bad[n - 2] ^= 0x01;
    let mut long = vec![0xF0, 0x41];
    long.extend(std::iter::repeat_n(0x11, 600));
    long.push(0xF7);
    let umps: Vec<Ump> = [&good, &bad, &long]
        .into_iter()
        .flat_map(|bytes| packets(0, bytes))
        .collect();
    let mut r = reader(0);
    let mut heard = 0;
    assert_no_alloc::assert_no_alloc(|| {
        for &ump in &umps {
            heard += usize::from(r.push(ump).is_some());
        }
        r.reset();
    });
    assert_eq!(heard, 1);
    assert_eq!(r.losses(), Losses::lost(2));
}

/// **A message the reader cannot deliver and that is for it is counted once**: a Universal
/// message of a sub-ID it reads that does not parse (Master Volume with one data byte, where M1 p.57 gives two;
/// trailing bytes after a whole message; a cut tuning or MTC Full Message), a Universal header
/// cut before its Device ID. One for another device, a manufacturer's message, a sub-ID it does not
/// recognise (MIDI-CI `0D`, which a receiver ignores, M1; GM System On `09 01` is delivered) and a Machine
/// Control Response (RP-013 p.2, a device answering its controller, which no `Universal` can
/// hold) are not losses.
///
/// Spec: m1/p.57#2
#[test]
fn a_universal_message_the_reader_cannot_deliver_is_counted_when_it_is_for_it() {
    let own = 5;
    let lost = |bytes: &[u8]| {
        let mut r = reader(own);
        assert!(feed(&mut r, packets(0, bytes)).is_empty(), "{bytes:02X?}");
        r.losses()
    };
    let cut_volume = |device: u8| [0xF0, 0x7F, device, 0x04, 0x01, 0x7F, 0xF7];
    assert_eq!(lost(&cut_volume(0x7F)), Losses::lost(1), "to all");
    assert_eq!(lost(&cut_volume(own)), Losses::lost(1), "to this device");
    assert_eq!(lost(&cut_volume(6)), Losses::ZERO, "to another device");

    let trailing = [0xF0, 0x7F, 0x7F, 0x04, 0x01, 0x00, 0x40, 0x00, 0xF7];
    assert_eq!(lost(&trailing), Losses::lost(1), "bytes after the message");
    let unknown = |device: u8| [0xF0, 0x7E, device, 0x09, 0x05, 0xF7];
    assert_eq!(lost(&unknown(0x7F)), Losses::ZERO, "an unread GM sub-id");
    assert_eq!(lost(&unknown(own)), Losses::ZERO);
    assert_eq!(
        lost(&[0xF0, 0x7E, 0x7F, 0x0D, 0x70, 0x01, 0xF7]),
        Losses::ZERO,
        "MIDI-CI"
    );
    let mut r = reader(own);
    assert_eq!(
        feed(&mut r, packets(0, &[0xF0, 0x7E, 0x7F, 0x09, 0x01, 0xF7])).len(),
        1,
        "GM System On is read and delivered"
    );
    assert_eq!(r.losses(), Losses::ZERO);
    assert_eq!(
        lost(&[0xF0, 0x7F, 0x7F, 0x08, 0x02, 0x00, 0xF7]),
        Losses::lost(1),
        "a cut tuning message"
    );
    assert_eq!(
        lost(&[0xF0, 0x7F, 0x7F, 0x01, 0x01, 0x00, 0xF7]),
        Losses::lost(1),
        "a cut MTC Full Message"
    );
    assert_eq!(lost(&[0xF0, 0x7F, 0xF7]), Losses::lost(1), "no Device ID");

    // Not Universal, and a response from device 1: neither is the reader's to deliver.
    assert_eq!(lost(&[0xF0, 0x41, 0x01, 0x02, 0xF7]), Losses::ZERO);
    let response = [0xF0, 0x7F, 0x01, 0x07, 0x45, 0x01, 0x60, 0xF7];
    assert!(matches!(
        parse(&response),
        universal::Read::MachineControlResponse { .. }
    ));
    assert_eq!(lost(&response), Losses::ZERO);

    // Each is counted once, and the counts add.
    let mut r = reader(own);
    for bytes in [&cut_volume(0x7F)[..], &trailing, &[0xF0, 0x7F, 0xF7]] {
        assert!(feed(&mut r, packets(0, bytes)).is_empty());
    }
    assert_eq!(r.losses(), Losses::lost(3));
}

/// **`reset` between blocks drops the open message, counted once**, as the assembler's does (M2-104 7.7:
/// a gap upstream must not splice a later block's packets onto it): the packets after the gap
/// start nothing and the next whole message is read.
///
/// Spec: m2-104/7.7#3
#[test]
fn a_reset_between_blocks_drops_the_open_message_and_the_next_one_is_read() {
    let umps = packets(0, &REPLY);
    let (first, rest) = umps.split_first().unwrap();
    let mut r = reader(0);
    assert!(r.push(*first).is_none());
    r.reset();
    assert_eq!(r.losses(), Losses::lost(1));
    assert!(feed(&mut r, rest.iter().copied()).is_empty());
    assert_eq!(
        r.losses(),
        Losses::lost(1),
        "the rest of it is skipped, not counted again"
    );
    assert_eq!(feed(&mut r, packets(0, &REPLY)).len(), 1);
}

/// **`reset` forgets an open message, which is a loss**, and the reader then reads the next
/// message from its start. A clone is a reader of the same Group and device with nothing open
/// and no loss counted.
///
/// Spec: m2-104/7.7#6
#[test]
fn a_reset_mid_message_is_a_loss_and_a_clone_starts_between_messages() {
    let umps = packets(0, &REPLY);
    let (first, rest) = umps.split_first().unwrap();
    let mut r = reader(0);
    assert!(r.push(*first).is_none());
    r.reset();
    assert_eq!(r.losses(), Losses::lost(1));
    // The rest of the old message is no message: its Continue and End packets start nothing.
    assert!(feed(&mut r, rest.iter().copied()).is_empty());
    assert_eq!(feed(&mut r, packets(0, &REPLY)).len(), 1);

    let mut open = reader(0);
    assert!(open.push(*first).is_none());
    let mut clone = open.clone();
    assert_eq!(clone.device(), open.device());
    assert_eq!(clone.losses(), Losses::ZERO);
    // The clone has nothing open: the tail of the message alone is not heard, and a whole one is.
    assert!(feed(&mut clone, rest.iter().copied()).is_empty());
    assert_eq!(feed(&mut clone, packets(0, &REPLY)).len(), 1);
    // The original still has its message open and completes it.
    assert_eq!(feed(&mut open, rest.iter().copied()).len(), 1);
}

/// **A device's own id is `00` to `7E`: `7F` is the all-call** (M1 p.40), which
/// every device answers and none has as its own, so it is refused as an id and
/// read as `Recipient::AllCall` in a header.
///
/// Spec: m1/p.40#8
#[test]
fn the_all_call_is_no_devices_own_id() {
    assert_eq!(DeviceId::new(0x7F), None);
    assert_eq!(DeviceId::try_from(0x7F), Err(OutOfRange::<DeviceId>(0x7F)));
    assert_eq!(DeviceId::new(0x7E).map(DeviceId::get), Some(0x7E));
    assert_eq!(Recipient::from(U7::new(0x7F).unwrap()), Recipient::AllCall);
    assert_eq!(
        Recipient::from(U7::new(0x7E).unwrap()),
        Recipient::Device(DeviceId::new(0x7E).unwrap())
    );
}

// --- MIDI Machine Control (RP-013) ---

mod mmc {
    use super::*;
    use tutti_universal_sysex::machine_control::{
        MAX_DATA, McpSuccess, McsSuccess, MotionControlProcess, MotionControlState,
        MotionControlTally,
    };

    /// The data bytes `wire`, each of which is below 128.
    fn u7_vec(wire: &[u8]) -> Vec<U7> {
        wire.iter().map(|&b| U7::new(b).unwrap()).collect()
    }

    fn framed(device: u8, sub_id: u8, data: &[u8]) -> Vec<u8> {
        let mut bytes = vec![0xF0, 0x7F, device, sub_id];
        bytes.extend_from_slice(data);
        bytes.push(0xF7);
        bytes
    }

    fn to_commands(device: u8, data: &[u8]) -> (Recipient, Vec<machine_control::Command>) {
        match read_universal(&framed(device, 0x06, data)) {
            Addressed {
                device_id,
                message: Universal::RealTime(RealTime::MachineControl(commands)),
            } => (device_id, commands.iter().collect()),
            other => panic!("{other:?}"),
        }
    }

    /// The error codes a command message of `data` names.
    fn errors_of(data: &[u8]) -> Vec<machine_control::ErrorKind> {
        match parse(&framed(0x7F, 0x06, data)) {
            universal::Read::MachineControlErrors { commands, .. } => commands
                .iter()
                .filter_map(Result::err)
                .map(|e| e.error)
                .collect(),
            other => panic!("{other:?}"),
        }
    }

    fn one_command(data: &[u8]) -> machine_control::Command {
        let (_, mut commands) = to_commands(0x7F, data);
        assert_eq!(commands.len(), 1, "{commands:?}");
        commands.remove(0)
    }

    fn response(source: u8, data: &[u8]) -> (DeviceId, Vec<machine_control::InformationField>) {
        match parse(&framed(source, 0x07, data)) {
            universal::Read::MachineControlResponse { from, fields } => {
                (from, fields.iter().collect())
            }
            other => panic!("{other:?}"),
        }
    }

    fn fields(source: u8, data: &[u8]) -> Vec<machine_control::InformationField> {
        response(source, data).1
    }

    /// The label of `h:m:s:f` at 30 frames.
    fn label(h: u8, m: u8, s: u8, f: u8) -> machine_control::TimeLabel {
        machine_control::TimeLabel::new(
            mtc::TimeCode::new(
                mtc::Rate::Fps30,
                mtc::Labels {
                    hours: h,
                    minutes: m,
                    seconds: s,
                    frames: f,
                },
            )
            .unwrap(),
        )
    }

    /// RP-013 p.55: the Time Standard field's byte is the rate code
    /// in bits 5 and 6 over zero hours, so each code reads as its rate.
    ///
    /// Spec: rp-013/p.14#1, m1/p.53#8
    #[test]
    fn the_time_standard_byte_is_the_rate_code_over_zero_hours() {
        for (code, rate) in [
            (0u8, mtc::Rate::Fps24),
            (1, mtc::Rate::Fps25),
            (2, mtc::Rate::Fps30DropFrame),
            (3, mtc::Rate::Fps30),
        ] {
            assert_eq!(
                fields(1, &[0x45, 0x01, code << 5]),
                [machine_control::InformationField::TimeStandard(rate)],
                "{rate:?}"
            );
        }
    }

    /// RP-013 p.15: the commands without data are the codes `01` to `0D`, each
    /// one byte.
    ///
    /// Spec: rp-013/p.15#1
    #[test]
    fn the_commands_without_data_are_their_table_codes() {
        let table = [
            (0x01, machine_control::Command::Stop),
            (0x02, machine_control::Command::Play),
            (0x03, machine_control::Command::DeferredPlay),
            (0x04, machine_control::Command::FastForward),
            (0x05, machine_control::Command::Rewind),
            (0x06, machine_control::Command::RecordStrobe),
            (0x07, machine_control::Command::RecordExit),
            (0x08, machine_control::Command::RecordPause),
            (0x09, machine_control::Command::Pause),
            (0x0A, machine_control::Command::Eject),
            (0x0B, machine_control::Command::Chase),
            (0x0C, machine_control::Command::CommandErrorReset),
            (0x0D, machine_control::Command::MmcReset),
            (0x7C, machine_control::Command::Wait),
            (0x7F, machine_control::Command::Resume),
        ];
        for (code, command) in table {
            assert_eq!(one_command(&[code]), command, "{code:02X}");
            let mut list = machine_control::Sequence::<machine_control::Command>::new();
            list.push(&command).unwrap();
            assert_eq!(list.as_slice(), u7_vec(&[code]), "{command:?} encodes");
        }
    }

    /// RP-013 pp.3 and 6: the device ID is the device_id, `7F` is the all-call, and
    /// any other ID names a device or a group.
    ///
    /// Spec: rp-013/p.5#1
    #[test]
    fn a_command_is_addressed_to_a_device_a_group_or_all() {
        assert_eq!(to_commands(0x7F, &[0x02]).0, Recipient::AllCall);
        assert_eq!(
            to_commands(0x01, &[0x02]).0,
            Recipient::Device(DeviceId::new(1).unwrap())
        );
        let mut list = machine_control::Sequence::<machine_control::Command>::new();
        list.push(&machine_control::Command::Play).unwrap();
        assert_eq!(
            list.payload(Recipient::Device(DeviceId::new(0x21).unwrap())),
            [0x7F, 0x21, 0x06, 0x02]
        );
        assert_eq!(list.payload(Recipient::AllCall), [0x7F, 0x7F, 0x06, 0x02]);
    }

    /// RP-013 p.1: more than one command goes in one message.
    ///
    /// Spec: rp-013/p.4#1
    #[test]
    fn a_message_holds_several_commands_in_order() {
        let (device_id, commands) = to_commands(0x01, &[0x07, 0x03]);
        assert_eq!(device_id, Recipient::Device(DeviceId::new(1).unwrap()));
        assert_eq!(
            commands,
            [
                machine_control::Command::RecordExit,
                machine_control::Command::DeferredPlay
            ]
        );
    }

    /// RP-013 p.75, the example that returns to zero: `44 06 01 60 00 00 00 00` locates to
    /// `00:00:00:00` at 30 frames; p.77 locates to `01:02:08:20` with `61 02 08 14 00`.
    ///
    /// Spec: rp-013/p.75#1
    #[test]
    fn a_locate_target_is_the_time_of_the_examples() {
        let zero = one_command(&[0x44, 0x06, 0x01, 0x60, 0, 0, 0, 0]);
        assert_eq!(
            zero,
            machine_control::Command::Locate(machine_control::Locate::Target(
                machine_control::Position {
                    label: label(0, 0, 0, 0),
                    subframes: machine_control::Subframes::new(0).unwrap(),
                }
            ))
        );
        let review = one_command(&[0x44, 0x06, 0x01, 0x61, 0x02, 0x08, 0x14, 0x00]);
        let machine_control::Command::Locate(machine_control::Locate::Target(target)) = review
        else {
            panic!()
        };
        assert_eq!(target.label, label(1, 2, 8, 20));
        let mut list = machine_control::Sequence::<machine_control::Command>::new();
        list.push(&review).unwrap();
        assert_eq!(
            list.as_slice(),
            u7_vec(&[0x44, 0x06, 0x01, 0x61, 0x02, 0x08, 0x14, 0x00])
        );
    }

    /// RP-013 p.8: the hours byte is `0 tt hhhhh`, minutes `0 c mmmmmm`, seconds
    /// `0 k ssssss`, frames `0 g i fffff`, then subframes `0 bbbbbbb`.
    ///
    /// Spec: rp-013/p.8#1
    #[test]
    fn a_time_code_is_its_flags_and_fields() {
        let target = one_command(&[
            0x44, 0x06, 0x01, 0x57, /* 0 10 10111 */
            0x7B, /* 0 1 111011 */
            0x3B, 0x5D, /* 0 1 0 11101 */
            99,
        ]);
        let machine_control::Command::Locate(machine_control::Locate::Target(p)) = target else {
            panic!()
        };
        assert_eq!(p.label.time_code().rate(), mtc::Rate::Fps30DropFrame);
        assert_eq!(
            (
                p.label.time_code().timecode().hours(),
                p.label.time_code().timecode().minutes(),
                p.label.time_code().timecode().seconds(),
                p.label.time_code().timecode().frames()
            ),
            (23, 59, 59, 29)
        );
        assert!(
            p.label.is_color_frame()
                && p.label.sign() == machine_control::Sign::Negative
                && !p.label.is_blank()
        );
        assert_eq!(p.subframes.get(), 99);
    }

    /// RP-013 p.8: a field out of range, subframes of 100, a blank code with
    /// numbers in it, a frame above the rate's labels and status where subframes
    /// are due do not read.
    ///
    /// Spec: rp-013/p.8#2
    #[test]
    fn a_time_code_out_of_range_is_not_read() {
        let locate =
            |h, m, s, f, ff| parse(&framed(0x7F, 0x06, &[0x44, 0x06, 0x01, h, m, s, f, ff]));
        let unrecognized = |read| match read {
            universal::Read::MachineControlErrors { commands, .. } => commands
                .iter()
                .filter_map(Result::err)
                .map(|e| e.error)
                .collect::<Vec<_>>(),
            other => panic!("{other:?}"),
        };
        assert!(matches!(
            locate(0x00, 0, 0, 0, 0),
            universal::Read::Universal(_)
        ));
        assert_eq!(
            unrecognized(locate(0x18, 0, 0, 0, 0)),
            [machine_control::ErrorKind::UnrecognizedCommandData],
            "hour 24"
        );
        assert_eq!(
            unrecognized(locate(0x00, 60, 0, 0, 0)),
            [machine_control::ErrorKind::UnrecognizedCommandData],
            "minute 60"
        );
        assert_eq!(
            unrecognized(locate(0x00, 0, 0, 24, 0)),
            [machine_control::ErrorKind::UnrecognizedCommandData],
            "frame 24 at 24 fps"
        );
        assert_eq!(
            unrecognized(locate(0x00, 0, 0, 0, 100)),
            [machine_control::ErrorKind::UnrecognizedCommandData],
            "subframes 100"
        );
        assert_eq!(
            unrecognized(locate(0x00, 0, 0x40, 1, 0)),
            [machine_control::ErrorKind::UnrecognizedCommandData],
            "blank with a frame"
        );
        assert_eq!(
            unrecognized(locate(0x00, 0, 0, 0x20, 0)),
            [machine_control::ErrorKind::UnrecognizedCommandData],
            "status where subframes are due"
        );
    }

    /// RP-013 p.28: LOCATE `00` takes a general purpose register, `08` to `0F`.
    ///
    /// Spec: rp-013/p.28#2
    #[test]
    fn a_locate_can_name_a_register() {
        assert_eq!(
            one_command(&[0x44, 0x02, 0x00, 0x08]),
            machine_control::Command::Locate(machine_control::Locate::Field(name(0x08)))
        );
    }

    /// RP-013 p.11: the standard speed is `0 g sss ppp`, `0 qqqqqqq`,
    /// `0 rrrrrrr`; shift 0 puts the binary point after three bits, so
    /// `01 00 00` is play speed and `41 00 00` the same in reverse.
    ///
    /// Spec: rp-013/p.11#1
    #[test]
    fn a_speed_is_the_standard_three_bytes() {
        assert_eq!(
            one_command(&[0x45, 0x03, 0x01, 0x00, 0x00]),
            machine_control::Command::VariablePlay(machine_control::Speed::PLAY)
        );
        let machine_control::Command::Shuttle(reverse) =
            one_command(&[0x47, 0x03, 0x41, 0x00, 0x00])
        else {
            panic!()
        };
        assert_eq!(reverse.direction(), machine_control::Direction::Reverse);
        assert_eq!(
            (reverse.shift().get(), reverse.mantissa().get()),
            (0, 1 << 14)
        );
        // Shift 7: ten integer bits, seven fraction bits.
        let machine_control::Command::Search(fast) = one_command(&[0x46, 0x03, 0x3F, 0x7F, 0x7F])
        else {
            panic!()
        };
        assert_eq!(
            (
                fast.shift().get(),
                fast.fraction_bits(),
                fast.mantissa().get()
            ),
            (7, 7, 0x1FFFF)
        );
        assert_eq!(fast.to_ratio(), 131_071.0 / 128.0);
        assert_eq!(reverse.to_ratio(), -1.0);
        let mut list = machine_control::Sequence::<machine_control::Command>::new();
        list.push(&machine_control::Command::DeferredVariablePlay(
            machine_control::Speed::PLAY,
        ))
        .unwrap();
        list.push(&machine_control::Command::RecordStrobeVariable(reverse))
            .unwrap();
        assert_eq!(
            list.as_slice(),
            u7_vec(&[0x54, 0x03, 0x01, 0, 0, 0x55, 0x03, 0x41, 0, 0])
        );
    }

    /// RP-013 pp.26 to 28: READ lists names; UPDATE `00` begins and `01`
    /// ends; a `7F` in the end list stops every update.
    ///
    /// Spec: rp-013/p.26#1
    #[test]
    fn read_and_update_carry_names() {
        let machine_control::Command::Read(names) = one_command(&[0x42, 0x01, 0x01]) else {
            panic!()
        };
        assert_eq!(names.iter().collect::<Vec<_>>(), [name(0x01)]);
        let machine_control::Command::Update(machine_control::Update::Begin(names)) =
            one_command(&[0x43, 0x02, 0x00, 0x48])
        else {
            panic!()
        };
        assert_eq!(names.iter().collect::<Vec<_>>(), [name(0x48)]);
        let machine_control::Command::Update(machine_control::Update::End(names)) =
            one_command(&[0x43, 0x02, 0x01, 0x7F])
        else {
            panic!()
        };
        assert_eq!(names.iter().collect::<Vec<_>>(), [name(0x7F)]);
        assert_eq!(
            errors_of(&[0x43, 0x01, 0x02]),
            [machine_control::ErrorKind::UnrecognizedSubCommand],
            "an UPDATE sub-command other than 00 and 01"
        );
    }

    /// RP-013 p.75: WRITE carries `name data` pairs: `40 06 01 60 00 00 20 00`
    /// loads SELECTED TIME CODE with status in place of subframes.
    ///
    /// Spec: rp-013/p.75#2
    #[test]
    fn a_write_loads_fields() {
        let machine_control::Command::Write(fields) =
            one_command(&[0x40, 0x06, 0x01, 0x60, 0x00, 0x00, 0x20, 0x00])
        else {
            panic!()
        };
        assert_eq!(
            fields.iter().collect::<Vec<_>>(),
            [machine_control::InformationField::TimeCode(
                machine_control::TimeCodeName::SelectedTimeCode,
                machine_control::StandardTimeCode {
                    label: label(0, 0, 0, 0),
                    tail: machine_control::TimeTail::Status(machine_control::CodeStatus {
                        estimated: false,
                        invalid: false,
                        field_one: false,
                        no_time_code: false
                    }),
                }
            )]
        );
    }

    /// RP-013 p.39: GROUP assigns devices to a group number, and
    /// `GROUP [DIS-ASSIGN] 7F 7F` takes every device out of every group.
    ///
    /// Spec: rp-013/p.39#1
    #[test]
    fn group_assigns_and_disassigns() {
        let machine_control::Command::Group(machine_control::Group::Assign { group, devices }) =
            one_command(&[0x52, 0x04, 0x00, 0x21, 0x01, 0x02])
        else {
            panic!()
        };
        assert_eq!(group, DeviceId::new(0x21).unwrap());
        assert_eq!(
            devices.iter().collect::<Vec<_>>(),
            [
                Recipient::Device(DeviceId::new(1).unwrap()),
                Recipient::Device(DeviceId::new(2).unwrap())
            ]
        );
        let machine_control::Command::Group(machine_control::Group::Disassign { group, devices }) =
            one_command(&[0x52, 0x03, 0x01, 0x7F, 0x7F])
        else {
            panic!()
        };
        assert_eq!(group, Recipient::AllCall);
        assert_eq!(devices.iter().collect::<Vec<_>>(), [Recipient::AllCall]);
        assert_eq!(
            errors_of(&[0x52, 0x03, 0x00, 0x7F, 0x01]),
            [machine_control::ErrorKind::IllegalGroupName],
            "7F is no group's number"
        );
    }

    /// RP-013 pp.34 to 38: PROCEDURE and EVENT, their sub-commands and their
    /// reserved `7F` names, with p.37's loop example (an event whose command is
    /// PROCEDURE EXECUTE).
    ///
    /// Spec: rp-013/p.34#1
    #[test]
    fn procedures_and_events_have_their_sub_commands() {
        let machine_control::Command::Procedure(machine_control::Procedure::Assemble {
            procedure,
            commands,
        }) = one_command(&[0x50, 0x06, 0x00, 0x05, 0x44, 0x02, 0x00, 0x08])
        else {
            panic!()
        };
        assert_eq!(procedure, machine_control::Slot::new(5).unwrap());
        assert_eq!(commands.iter().count(), 1);
        assert_eq!(
            one_command(&[0x50, 0x02, 0x01, 0x7F]),
            machine_control::Command::Procedure(machine_control::Procedure::Delete(
                machine_control::Selection::All
            ))
        );
        assert_eq!(
            one_command(&[0x50, 0x02, 0x03, 0x05]),
            machine_control::Command::Procedure(machine_control::Procedure::Execute(
                machine_control::Slot::new(5).unwrap()
            ))
        );
        assert_eq!(
            errors_of(&[0x50, 0x02, 0x03, 0x7F]),
            [machine_control::ErrorKind::IllegalProcedureName],
            "7F is reserved, not a name to execute"
        );
        let machine_control::Command::Event(event) = one_command(&[
            0x51, 0x09, 0x00, 0x01, 0x40, 0x01, 0x09, 0x50, 0x02, 0x03, 0x05,
        ]) else {
            panic!()
        };
        let tutti_universal_sysex::machine_control::Event::Define { flags, command, .. } = event
        else {
            panic!()
        };
        assert_eq!(
            flags,
            machine_control::EventFlags {
                direction: machine_control::EventDirection::Forward,
                all_speeds: false,
                keep: true
            }
        );
        assert_eq!(command.iter().count(), 1);
    }

    /// RP-013 p.5: a command string too long for one message goes in segments;
    /// the first is flagged `40` and counts down the rest.
    ///
    /// Spec: rp-013/p.5#2
    #[test]
    fn a_segment_is_flagged_first_and_counts_down() {
        let machine_control::Command::CommandSegment(segment) =
            one_command(&[0x53, 0x05, 0x42, 0x01, 0x02, 0x03, 0x04])
        else {
            panic!()
        };
        assert_eq!(segment.place(), machine_control::SegmentPlace::First);
        assert_eq!(segment.remaining().get(), 2);
        assert_eq!(segment.bytes().as_slice(), u7_vec(&[1, 2, 3, 4]));
        let machine_control::Command::CommandSegment(last) =
            one_command(&[0x53, 0x04, 0x00, 0x0A, 0x0B, 0x0C])
        else {
            panic!()
        };
        assert!(
            last.place() == machine_control::SegmentPlace::Later && last.remaining().get() == 0
        );
    }

    /// RP-013 p.6: a code the specification leaves undefined is skipped by its
    /// length: none under `40`, a count from `40`, and extension sets `00 nn`.
    ///
    /// What a Machine Control message of `parts` cut after each of its bytes reads as, beside
    /// what it should: `None` (read) where the cut ends a command or field, and `Truncated`
    /// everywhere else: a response is refused so, and a command message names it as the error
    /// of the cut command.
    fn assert_cuts_are_truncated(device: u8, sub_id: u8, parts: &[&[u8]]) {
        let data: Vec<u8> = parts.concat();
        let ends: Vec<usize> = parts
            .iter()
            .scan(0, |end, part| {
                *end += part.len();
                Some(*end)
            })
            .collect();
        let got: Vec<_> = (0..=data.len())
            .map(|cut| match parse(&framed(device, sub_id, &data[..cut])) {
                universal::Read::Malformed { error, .. } => (cut, Some(error)),
                universal::Read::Universal(_) | universal::Read::MachineControlResponse { .. } => {
                    (cut, None)
                }
                universal::Read::MachineControlErrors { commands, .. } => (
                    cut,
                    commands.iter().find_map(Result::err).map(|e| e.cause()),
                ),
                other => panic!("cut at {cut}: {other:?}"),
            })
            .collect();
        let expected: Vec<_> = (0..=data.len())
            .map(|cut| {
                (
                    cut,
                    (!ends.contains(&cut)).then_some(MalformedError::Truncated),
                )
            })
            .collect();
        assert_eq!(got, expected, "{data:02X?}");
    }

    /// A command string that ends before a command, or inside one (its name's extension
    /// prefix, its count or its data), is cut short.
    ///
    /// Spec: rp-013/p.6#2
    #[test]
    fn a_command_string_cut_inside_a_command_is_truncated() {
        assert_cuts_are_truncated(
            0x7F,
            0x06,
            &[
                // WRITE, LOCATE (target) and MASKED WRITE.
                &[0x40, 0x06, 0x01, 0x60, 0x00, 0x00, 0x20, 0x00],
                &[0x44, 0x06, 0x01, 0x61, 0x01, 0x01, 0x0F, 0x00],
                &[0x41, 0x04, 0x4F, 0x02, 0x7F, 0x01],
                // Reserved codes behind one and two extension prefixes.
                &[0x00, 0x56, 0x02, 0x01, 0x02],
                &[0x00, 0x00, 0x01],
                &[0x02],
            ],
        );
    }

    /// A response string that ends before a field, or inside one (a time code, a short time
    /// code, a count or its data), is cut short.
    ///
    /// Spec: rp-013/p.6#1
    #[test]
    fn a_response_string_cut_inside_a_field_is_truncated() {
        assert_cuts_are_truncated(
            5,
            0x07,
            &[
                // SELECTED TIME CODE and its short form.
                &[0x01, 0x61, 0x01, 0x01, 0x0F, 0x00],
                &[0x21, 0x0F, 0x00],
                // UPDATE RATE and VELOCITY TALLY.
                &[0x41, 0x01, 0x05],
                &[0x49, 0x03, 0x00, 0x00, 0x00],
                // Reserved codes behind one and two extension prefixes.
                &[0x00, 0x56, 0x02, 0x01, 0x02],
                &[0x00, 0x00, 0x21, 0x01, 0x02],
                &[0x7C],
            ],
        );
    }

    /// A byte that is there and has no meaning is a wrong field, not a cut: so is a count that
    /// ends the data of a command or field, all of it there, before its last value. A command
    /// message names it as the error of its command.
    #[test]
    fn a_wrong_value_that_is_there_is_a_wrong_field() {
        let cases: [(u8, &[u8]); 7] = [
            // LOCATE to minute 60, then to a target of one byte.
            (0x06, &[0x44, 0x06, 0x01, 0x00, 0x3C, 0x00, 0x00, 0x00]),
            (0x06, &[0x44, 0x02, 0x01, 0x61]),
            // MASKED WRITE without its mask and data.
            (0x06, &[0x41, 0x02, 0x4F, 0x02]),
            // SELECTED TIME CODE at minute 60.
            (0x07, &[0x01, 0x00, 0x3C, 0x00, 0x00, 0x00]),
            // TIME STANDARD above the rate codes, and VELOCITY TALLY of two bytes.
            (0x07, &[0x45, 0x01, 0x01]),
            (0x07, &[0x49, 0x02, 0x00, 0x00]),
            // A third extension level.
            (0x07, &[0x00, 0x00, 0x00]),
        ];
        let got: Vec<_> = cases
            .iter()
            .map(|&(sub_id, data)| match parse(&framed(5, sub_id, data)) {
                universal::Read::Malformed { error, .. } => (sub_id, data, Some(error)),
                universal::Read::MachineControlErrors { commands, .. } => (
                    sub_id,
                    data,
                    commands.iter().find_map(Result::err).map(|e| e.cause()),
                ),
                _ => (sub_id, data, None),
            })
            .collect();
        let expected: Vec<_> = cases
            .iter()
            .map(|&(sub_id, data)| (sub_id, data, Some(MalformedError::Field)))
            .collect();
        assert_eq!(got, expected);
    }

    /// Spec: rp-013/p.6#1
    #[test]
    fn undefined_codes_are_skipped_by_their_length() {
        let (_, commands) = to_commands(0x7F, &[0x0E, 0x56, 0x02, 0x01, 0x02, 0x00, 0x01, 0x02]);
        assert_eq!(commands.len(), 4, "{commands:?}");
        assert!(
            matches!(commands[0], machine_control::Command::Reserved(r) if r.name.code() == name(0x0E).code())
        );
        assert!(
            matches!(commands[1], machine_control::Command::Reserved(r) if r.data.as_slice() == u7_vec(&[1, 2]))
        );
        assert!(matches!(commands[2], machine_control::Command::Reserved(r)
            if r.name.extension() == tutti_universal_sysex::machine_control::Extension::First));
        assert_eq!(commands[3], machine_control::Command::Play);
        assert_eq!(
            errors_of(&[0x00, 0x00, 0x00]),
            [machine_control::ErrorKind::IllegalNameExtension],
            "a third extension level"
        );
    }

    /// RP-013 p.2: a message holds at most 48 bytes after the sub-ID, and a
    /// list cannot be built longer.
    ///
    /// Spec: rp-013/p.2#3
    #[test]
    fn a_message_is_at_most_48_bytes() {
        assert_eq!(MAX_DATA, 48);
        let long = |n: usize| framed(0x7F, 0x06, &vec![0x01; n]);
        assert!(matches!(parse(&long(48)), universal::Read::Universal(_)));
        assert_eq!(
            errors_of(&[0x01; 49]),
            [machine_control::ErrorKind::ReceiveBufferOverflow]
        );
        assert_eq!(
            parse(&framed(0x7F, 0x06, &[])),
            universal::Read::Malformed {
                device_id: Recipient::AllCall,
                error: MalformedError::Truncated,
            },
            "no command"
        );
        let mut list = machine_control::Sequence::<machine_control::Command>::new();
        for _ in 0..48 {
            list.push(&machine_control::Command::Stop).unwrap();
        }
        let before = list;
        assert!(list.push(&machine_control::Command::Stop).is_err());
        assert_eq!(list, before, "a refused push changes nothing");
    }

    /// RP-013 p.1: the sysex is `F0 7F <device> 06 <commands> F7`; its eleven bytes
    /// go out as two SysEx7 packets.
    ///
    /// Spec: rp-013/p.2#4
    #[test]
    fn a_message_goes_out_as_sysex7_packets() {
        let mut list = machine_control::Sequence::<machine_control::Command>::new();
        list.push(&machine_control::Command::Locate(
            machine_control::Locate::Target(machine_control::Position {
                label: label(1, 2, 8, 20),
                subframes: machine_control::Subframes::new(0).unwrap(),
            }),
        ))
        .unwrap();
        let payload = list.payload(Recipient::Device(DeviceId::new(1).unwrap()));
        assert_eq!(
            payload,
            [
                0x7F, 0x01, 0x06, 0x44, 0x06, 0x01, 0x61, 0x02, 0x08, 0x14, 0x00
            ]
        );
        let packets: Vec<Ump> = sysex7::Packets::from_payload(
            Group::MIN,
            sysex7::Payload::try_from(payload.as_bytes()).unwrap(),
        )
        .collect();
        assert_eq!(packets.len(), 2, "eleven bytes: a start and an end");
    }

    /// RP-013 p.3: a response's device ID is its source, one device's own; a
    /// response from `7F` is not read, and a command with the sub-ID `07` is a
    /// response.
    ///
    /// Spec: rp-013/p.4#2
    #[test]
    fn a_response_has_a_source_device() {
        assert_eq!(
            fields(5, &[0x7C]),
            [machine_control::InformationField::Wait]
        );
        assert_eq!(
            fields(5, &[0x7F]),
            [machine_control::InformationField::Resume]
        );
        assert_eq!(response(5, &[0x7C]).0, DeviceId::new(5).unwrap());
        assert_eq!(
            parse(&framed(0x7F, 0x07, &[0x7C])),
            universal::Read::Malformed {
                device_id: Recipient::AllCall,
                error: MalformedError::Field,
            }
        );
    }

    /// RP-013 p.78: SELECTED TIME CODE answers `43 02 15 21 00`, which is
    /// `03:02:21:01` at 30 drop frame with status in the last byte.
    ///
    /// Spec: rp-013/p.78#1
    #[test]
    fn a_time_code_response_reads_as_the_example_says() {
        let [machine_control::InformationField::TimeCode(name, code)] =
            fields(1, &[0x01, 0x43, 0x02, 0x15, 0x21, 0x00])[..]
        else {
            panic!()
        };
        assert_eq!(name, machine_control::TimeCodeName::SelectedTimeCode);
        assert_eq!(code.label.time_code().rate(), mtc::Rate::Fps30DropFrame);
        assert_eq!(
            (
                code.label.time_code().timecode().hours(),
                code.label.time_code().timecode().minutes(),
                code.label.time_code().timecode().seconds(),
                code.label.time_code().timecode().frames()
            ),
            (3, 2, 21, 1)
        );
        assert!(matches!(code.tail, machine_control::TimeTail::Status(_)));
    }

    /// RP-013 p.9: a short time code is frames and subframes or status, and its
    /// name is the five-byte name plus `20`.
    ///
    /// Spec: rp-013/p.9#1
    #[test]
    fn a_short_time_code_is_two_bytes() {
        let [machine_control::InformationField::ShortTimeCode(name, short)] =
            fields(1, &[0x21, 0x05, 0x32])[..]
        else {
            panic!()
        };
        assert_eq!(name, machine_control::TimeCodeName::SelectedTimeCode);
        assert_eq!(short.frames().get(), 5);
        assert_eq!(
            short.tail(),
            machine_control::TimeTail::Subframes(machine_control::Subframes::new(0x32).unwrap())
        );
    }

    /// RP-013 pp.56 and 57, with p.79's tally: `48 03 05 44 01` is REWIND while
    /// LOCATE is active; `48 03 01 44 11` is STOP with the locate complete.
    ///
    /// Spec: rp-013/p.56#1
    #[test]
    fn a_motion_control_tally_is_state_process_and_success() {
        let [machine_control::InformationField::MotionControlTally(rewind)] =
            fields(1, &[0x48, 0x03, 0x05, 0x44, 0x01])[..]
        else {
            panic!()
        };
        assert_eq!(
            rewind,
            MotionControlTally {
                state: MotionControlState::Rewind,
                process: MotionControlProcess::Locate,
                state_success: McsSuccess::Achieved,
                process_success: McpSuccess::Active,
            }
        );
        let [machine_control::InformationField::MotionControlTally(done)] =
            fields(1, &[0x48, 0x03, 0x01, 0x44, 0x11])[..]
        else {
            panic!()
        };
        assert_eq!(done.process_success, McpSuccess::Complete);
        assert_eq!(
            parse(&framed(1, 0x07, &[0x48, 0x03, 0x01, 0x44, 0x07])),
            universal::Read::Malformed {
                device_id: Recipient::Device(DeviceId::new(1).unwrap()),
                error: MalformedError::Field,
            },
            "success code 7 is undefined"
        );
    }

    /// RP-013 p.78: the SIGNATURE `40 2E 01 00 00 00 14 ...` reads its two
    /// bitmaps; `61` in command byte 1 sets commands `07`, `0C` and `0D`.
    ///
    /// Spec: rp-013/p.78#2, rp-013/p.49#1, rp-013/p.48#4
    #[test]
    fn a_signature_is_two_bitmaps_of_names() {
        let mut data = vec![0x40, 0x2E, 0x01, 0x00, 0x00, 0x00, 0x14];
        data.extend_from_slice(&[
            0x7F, 0x61, 0, 0, 0, 0, 0, 0, 0, 0, 0x7F, 0x70, 0x7F, 0, 0, 0, 0, 0, 0, 0x09,
        ]);
        data.push(0x14);
        data.extend_from_slice(&[
            0x02, 0x1E, 0, 0, 0, 0x02, 0x13, 0, 0, 0, 0x3F, 0x62, 0x07, 0x01, 0x0C, 0x37, 0, 0, 0,
            0x09,
        ]);
        let [machine_control::InformationField::Signature(s)] = fields(1, &data)[..] else {
            panic!()
        };
        assert_eq!((s.major.get(), s.minor.get()), (1, 0));
        for supported in [0x01, 0x06, 0x07, 0x0C, 0x0D] {
            assert!(s.commands.supports(name(supported)), "{supported:02X}");
        }
        assert!(!s.commands.supports(name(0x08)));
        assert!(s.commands.supports(name(0x44)), "LOCATE: byte 10, bit 4");
        assert!(s.fields.supports(name(0x48)), "MOTION CONTROL TALLY");
        assert!(!s.fields.supports(name(0x49)));
        // Written back, the same bytes.
        let mut list = machine_control::Sequence::<machine_control::InformationField>::new();
        list.push(&machine_control::InformationField::Signature(s))
            .unwrap();
        assert_eq!(list.as_slice(), u7_vec(&data));
    }

    /// RP-013 p.50: RESPONSE ERROR names the fields a READ asked for and the
    /// device lacks.
    ///
    /// Spec: rp-013/p.50#1, rp-013/p.50#5
    #[test]
    fn a_response_error_names_the_unsupported_fields() {
        let [machine_control::InformationField::ResponseError(names)] =
            fields(1, &[0x42, 0x02, 0x10, 0x11])[..]
        else {
            panic!()
        };
        assert_eq!(names.iter().count(), 2);
    }

    /// RP-013 pp.51 to 53: COMMAND ERROR carries its flags, level, code and
    /// the command at fault; after power up it is `04 00 00 7F 00`.
    ///
    /// Spec: rp-013/p.51#1
    #[test]
    fn a_command_error_reads_its_parts() {
        let [machine_control::InformationField::CommandError(clear)] =
            fields(1, &[0x43, 0x04, 0x00, 0x00, 0x7F, 0x00])[..]
        else {
            panic!()
        };
        assert_eq!(
            clear.error,
            machine_control::ErrorCode::Kind(machine_control::ErrorKind::NoErrors)
        );
        assert!(clear.command.is_none() && !clear.flags.halted);
        let [machine_control::InformationField::CommandError(error)] =
            fields(1, &[0x43, 0x06, 0x11, 0x3F, 0x40, 0x02, 0x00, 0x44])[..]
        else {
            panic!()
        };
        assert!(error.flags.halted && error.flags.unsolicited);
        assert_eq!(
            error.error,
            machine_control::ErrorCode::Kind(machine_control::ErrorKind::UnsupportedCommand)
        );
        assert_eq!(error.command.unwrap().offset.get(), 0);
    }

    /// RP-013 pp.52 and 53, COMMAND ERROR CODE LIST: every code of the table reads as its
    /// error, writes its own byte, and a code the table does not list is not read; a code
    /// under the extension byte `00` is an extended code, classed by its final byte.
    ///
    /// Spec: rp-013/p.52#1
    #[test]
    fn every_command_error_code_of_the_table_reads_as_its_error() {
        let table = [
            (0x01, machine_control::ErrorKind::ReceiveBufferOverflow),
            (0x02, machine_control::ErrorKind::CommandSysexLength),
            (0x03, machine_control::ErrorKind::CommandCount),
            (0x04, machine_control::ErrorKind::FieldCountDuringWrite),
            (0x05, machine_control::ErrorKind::IllegalGroupName),
            (0x06, machine_control::ErrorKind::IllegalProcedureName),
            (0x07, machine_control::ErrorKind::IllegalEventName),
            (0x08, machine_control::ErrorKind::IllegalNameExtension),
            (0x09, machine_control::ErrorKind::Segmentation),
            (0x20, machine_control::ErrorKind::UpdateListOverflow),
            (0x21, machine_control::ErrorKind::GroupBufferOverflow),
            (0x22, machine_control::ErrorKind::UndefinedProcedure),
            (0x23, machine_control::ErrorKind::ProcedureBufferOverflow),
            (0x24, machine_control::ErrorKind::UndefinedEvent),
            (0x25, machine_control::ErrorKind::EventBufferOverflow),
            (0x26, machine_control::ErrorKind::BlankTimeCode),
            (0x40, machine_control::ErrorKind::UnsupportedCommand),
            (0x41, machine_control::ErrorKind::UnrecognizedSubCommand),
            (0x42, machine_control::ErrorKind::UnrecognizedCommandData),
            (
                0x43,
                machine_control::ErrorKind::UnsupportedFieldInCommandData,
            ),
            (
                0x44,
                machine_control::ErrorKind::UnsupportedFieldInProcedure,
            ),
            (0x45, machine_control::ErrorKind::EventTriggerUnavailable),
            (0x46, machine_control::ErrorKind::NestedProcedureAssemble),
            (0x47, machine_control::ErrorKind::RecursiveProcedureExecute),
            (0x48, machine_control::ErrorKind::NestedEventDefine),
            (
                0x49,
                machine_control::ErrorKind::ProcedureAssembleInEventDefine,
            ),
            (0x60, machine_control::ErrorKind::WriteToUnsupportedField),
            (0x61, machine_control::ErrorKind::WriteToReadOnlyField),
            (0x62, machine_control::ErrorKind::UnrecognizedFieldData),
            (
                0x63,
                machine_control::ErrorKind::UnsupportedFieldInFieldData,
            ),
            // `7F`, no error recorded since the start or a reset: the code of the cleared field (p.51).
            (0x7F, machine_control::ErrorKind::NoErrors),
        ];
        for (code, kind) in table {
            assert_eq!(kind.get(), code, "{kind:?}");
            let [machine_control::InformationField::CommandError(report)] =
                fields(1, &[0x43, 0x04, 0x00, 0x00, code, 0x00])[..]
            else {
                panic!("{code:#04x}")
            };
            assert_eq!(
                report.error,
                machine_control::ErrorCode::Kind(kind),
                "{code:#04x}"
            );
        }
        // The codes between the table's classes are not errors.
        for code in [0x0A, 0x1F, 0x27, 0x4A, 0x5F, 0x64, 0x7E] {
            assert_eq!(
                parse(&framed(1, 0x07, &[0x43, 0x04, 0x00, 0x00, code, 0x00])),
                universal::Read::Malformed {
                    device_id: Recipient::Device(DeviceId::new(1).unwrap()),
                    error: MalformedError::Field,
                },
                "{code:#04x}"
            );
        }
        // `00 20` is the extended class of the immediate operational errors.
        let [machine_control::InformationField::CommandError(report)] =
            fields(1, &[0x43, 0x05, 0x00, 0x00, 0x00, 0x20, 0x00])[..]
        else {
            panic!()
        };
        assert!(matches!(
            report.error,
            machine_control::ErrorCode::Extended(_)
        ));
    }

    /// RP-013 p.9: the status byte is `0 e v d n xxx` and its reserved bits are
    /// zero.
    ///
    /// Spec: rp-013/p.8#3
    #[test]
    fn a_status_byte_with_a_reserved_bit_is_not_read() {
        assert!(matches!(
            fields(1, &[0x01, 0x60, 0, 0, 0x20, 0b0100_1000])[..],
            [machine_control::InformationField::TimeCode(..)]
        ));
        assert_eq!(
            parse(&framed(1, 0x07, &[0x01, 0x60, 0, 0, 0x20, 0b0000_0001])),
            universal::Read::Malformed {
                device_id: Recipient::Device(DeviceId::new(1).unwrap()),
                error: MalformedError::Field,
            }
        );
    }

    /// RP-013 p.12: the standard track bitmap starts with the video, a
    /// reserved bit, time code, aux A, aux B, tracks 1 and 2, then seven
    /// tracks to a byte.
    ///
    /// Spec: rp-013/p.11#2, rp-013/p.11#6, rp-013/p.61#9
    #[test]
    fn a_track_bitmap_places_each_track() {
        let audio = |n| machine_control::Track::Audio(machine_control::AudioTrack::new(n).unwrap());
        let [machine_control::InformationField::TrackRecordReady(bitmap)] =
            fields(1, &[0x4F, 0x02, 0b0100000, 0b0000001])[..]
        else {
            panic!()
        };
        assert!(bitmap.contains(audio(1)));
        assert!(bitmap.contains(audio(3)));
        assert!(!bitmap.contains(audio(2)) && !bitmap.contains(machine_control::Track::Video));
        assert!(!bitmap.contains(audio(300)), "past the bytes sent");
        let built = machine_control::StandardTrackBitmap::NONE
            .with(audio(1))
            .with(audio(10));
        assert_eq!(built.as_slice(), u7_vec(&[0b0100000, 0, 1]));
        // The last audio track fills the last byte.
        assert_eq!(
            machine_control::StandardTrackBitmap::NONE
                .with(audio(317))
                .as_slice()
                .len(),
            46
        );
        assert!(
            machine_control::StandardTrackBitmap::new(&u7_vec(&[0b10])).is_none(),
            "the reserved bit"
        );
    }

    /// RP-013 p.71: PROCEDURE RESPONSE `7F` alone means no procedure is set.
    ///
    /// Spec: rp-013/p.71#1
    #[test]
    fn procedure_and_event_responses_can_be_invalid() {
        assert!(matches!(
            fields(1, &[0x60, 0x01, 0x7F])[..],
            [machine_control::InformationField::ProcedureResponse(
                tutti_universal_sysex::machine_control::ProcedureResponse::Invalid
            )]
        ));
        assert!(matches!(
            fields(1, &[0x61, 0x01, 0x7F])[..],
            [machine_control::InformationField::EventResponse(
                tutti_universal_sysex::machine_control::EventResponse::Invalid
            )]
        ));
    }

    /// RP-013 p.1: the commands are the bytes after `F0 7F <device> 06`, and
    /// every command written there reads back as itself.
    ///
    /// Spec: rp-013/p.2#6
    #[test]
    fn what_is_written_is_what_is_read() {
        let commands = [
            machine_control::Command::Locate(machine_control::Locate::Field(name(0x09))),
            machine_control::Command::Update(machine_control::Update::Begin({
                let mut n = tutti_universal_sysex::machine_control::Sequence::<
                    machine_control::InformationFieldName,
                >::new();
                n.push(&name(0x48)).unwrap();
                n
            })),
            machine_control::Command::Step(machine_control::Step::new(
                machine_control::Direction::Reverse,
                machine_control::StepCount::new(3).unwrap(),
            )),
            machine_control::Command::AssignSystemMaster(
                tutti_universal_sysex::machine_control::SystemMaster::Nobody,
            ),
            machine_control::Command::GeneratorCommand(
                tutti_universal_sysex::machine_control::generator::Action::CopyJam,
            ),
            machine_control::Command::MidiTimeCodeCommand(
                tutti_universal_sysex::machine_control::mtc::Action::Follow,
            ),
            machine_control::Command::Move(tutti_universal_sysex::machine_control::Move {
                destination: name(0x08),
                source: name(0x01),
            }),
            machine_control::Command::Add(tutti_universal_sysex::machine_control::Arithmetic {
                destination: name(0x09),
                first: name(0x08),
                second: name(0x0A),
            }),
            machine_control::Command::DropFrameAdjust(name(0x09)),
            machine_control::Command::Event(tutti_universal_sysex::machine_control::Event::Test(
                machine_control::Slot::new(1).unwrap(),
            )),
        ];
        for command in commands {
            let mut list = machine_control::Sequence::<machine_control::Command>::new();
            list.push(&command).unwrap();
            let wire: Vec<u8> = list.as_slice().iter().map(|byte| byte.get()).collect();
            let payload = list.payload(Recipient::AllCall);
            assert_eq!(payload.as_bytes()[..3], [0x7F, 0x7F, 0x06]);
            assert_eq!(payload.as_bytes()[3..], wire);
            let again = one_command(&wire);
            assert_eq!(again, command);
        }
    }

    /// RP-013 pp.11 and 30: the direction is bit 6 of the speed's first byte
    /// and of STEP's byte.
    ///
    /// Spec: rp-013/p.11#3
    #[test]
    fn a_direction_is_bit_six_of_a_speed_and_a_step() {
        assert_eq!(machine_control::Direction::Forward.get(), 0);
        assert_eq!(machine_control::Direction::Reverse.get(), 1);
        let mut list = machine_control::Sequence::<machine_control::Command>::new();
        for direction in [
            machine_control::Direction::Forward,
            machine_control::Direction::Reverse,
        ] {
            let speed = machine_control::Speed::new(
                direction,
                machine_control::Shift::new(0).unwrap(),
                machine_control::Mantissa::new(1 << 14).unwrap(),
            );
            list.push(&machine_control::Command::Shuttle(speed))
                .unwrap();
            list.push(&machine_control::Command::Step(machine_control::Step::new(
                direction,
                machine_control::StepCount::new(3).unwrap(),
            )))
            .unwrap();
        }
        let machine_control::Command::Shuttle(speed) = one_command(&[0x47, 0x03, 0x41, 0x00, 0x00])
        else {
            panic!()
        };
        assert_eq!(speed.direction(), machine_control::Direction::Reverse);
        assert_eq!(
            list.as_slice(),
            u7_vec(&[
                0x47, 0x03, 0x01, 0, 0, 0x48, 0x01, 0x03, 0x47, 0x03, 0x41, 0, 0, 0x48, 0x01, 0x43
            ])
        );
    }

    /// RP-013 pp.8 and 9: the sign is bit 6 of the frames byte, in the time
    /// label and in the short time code.
    ///
    /// Spec: rp-013/p.8#4
    #[test]
    fn a_sign_is_bit_six_of_the_frames_byte() {
        assert_eq!(machine_control::Sign::Positive.get(), 0);
        assert_eq!(machine_control::Sign::Negative.get(), 1);
        assert_eq!(label(1, 2, 3, 4).sign(), machine_control::Sign::Positive);
        let negative = label(1, 2, 3, 4).with_sign(machine_control::Sign::Negative);
        let mut list = machine_control::Sequence::<machine_control::Command>::new();
        list.push(&machine_control::Command::Locate(
            machine_control::Locate::Target(machine_control::Position {
                label: negative,
                subframes: machine_control::Subframes::new(0).unwrap(),
            }),
        ))
        .unwrap();
        assert_eq!(list.as_slice()[6].get(), 0x44);
        let [machine_control::InformationField::ShortTimeCode(_, short)] =
            fields(1, &[0x21, 0x45, 0x32])[..]
        else {
            panic!()
        };
        assert_eq!(
            (short.frames().get(), short.sign()),
            (5, machine_control::Sign::Negative)
        );
        let short = machine_control::StandardShortTimeCode::new(
            machine_control::ShortFrames::new(5).unwrap(),
            machine_control::Sign::Positive,
            short.tail(),
        );
        assert_eq!(short.sign(), machine_control::Sign::Positive);
    }

    /// The segment `place`, `remaining`, `bytes` as the command that carries it.
    fn segment(
        place: machine_control::SegmentPlace,
        remaining: u8,
        bytes: &[u8],
    ) -> machine_control::Segment {
        machine_control::Segment::new(
            place,
            machine_control::SegmentCount::new(remaining).unwrap(),
            machine_control::SegmentBytes::new(&u7_vec(bytes)).unwrap(),
        )
    }

    /// The wire bytes of `segment` as a COMMAND SEGMENT message to all.
    fn segment_message(segment: machine_control::Segment) -> Vec<u8> {
        let mut commands = machine_control::Sequence::<machine_control::Command>::new();
        commands
            .push(&machine_control::Command::CommandSegment(segment))
            .unwrap();
        commands.payload(Recipient::AllCall).as_bytes().to_vec()
    }

    /// RP-013 p.6: the string `aa .. mm` goes as three segments whose counts
    /// are the segment byte count plus one (`05`, `05`, `04`) and whose
    /// identification bytes are `42`, `01`, `00`.
    ///
    /// Spec: rp-013/p.5#3
    #[test]
    fn the_specs_three_segment_example_has_its_counts_and_identifications() {
        use machine_control::SegmentPlace::{First, Later};
        let a = segment_message(segment(First, 2, &[1, 2, 3, 4]));
        let b = segment_message(segment(Later, 1, &[5, 6, 7, 8]));
        let c = segment_message(segment(Later, 0, &[9, 10, 11]));
        assert_eq!(a, [0x7F, 0x7F, 0x06, 0x53, 0x05, 0x42, 1, 2, 3, 4]);
        assert_eq!(b, [0x7F, 0x7F, 0x06, 0x53, 0x05, 0x01, 5, 6, 7, 8]);
        assert_eq!(c, [0x7F, 0x7F, 0x06, 0x53, 0x04, 0x00, 9, 10, 11]);
    }

    /// Takes in the segment messages of `bytes` and returns what the last
    /// completed, or the first refusal.
    fn reassemble(
        reassembler: &mut machine_control::Reassembler<machine_control::Command>,
        segments: &[machine_control::Segment],
    ) -> Result<Option<Vec<machine_control::Command>>, machine_control::SegmentError> {
        let mut done = None;
        for &segment in segments {
            done = reassembler
                .push(segment)?
                .map(|s| s.map(|command| command.expect("error free")).collect());
        }
        Ok(done)
    }

    /// RP-013 p.40: the segments are executed as if they had arrived in one
    /// sysex, and a division need not fall on a command boundary: a LOCATE
    /// (`44 06 01 hr mn sc fr ff`) cut after its fourth byte is still one LOCATE.
    ///
    /// Spec: rp-013/p.40#2
    #[test]
    fn segments_make_the_commands_of_one_string_across_a_command() {
        use machine_control::SegmentPlace::{First, Later};
        let locate = [0x44, 0x06, 0x01, 0x61, 0x02, 0x08, 0x14, 0x00];
        let mut string = vec![0x02];
        string.extend(locate);
        string.push(0x01);
        let [a, b, c] = [&string[..4], &string[4..8], &string[8..]];
        let mut r = machine_control::Reassembler::<machine_control::Command>::new();
        let done = reassemble(
            &mut r,
            &[
                segment(First, 2, a),
                segment(Later, 1, b),
                segment(Later, 0, c),
            ],
        );
        let commands = done.unwrap().unwrap();
        assert_eq!(commands.len(), 3);
        assert_eq!(commands[0], machine_control::Command::Play);
        assert!(matches!(
            commands[1],
            machine_control::Command::Locate(machine_control::Locate::Target(_))
        ));
        assert_eq!(commands[2], machine_control::Command::Stop);
        assert!(!r.is_in_progress());
    }

    /// A one-segment string is first and last, and the reassembler takes the
    /// next string after it.
    ///
    /// Spec: rp-013/p.5#5
    #[test]
    fn a_string_of_one_segment_completes_and_the_next_starts_clean() {
        use machine_control::SegmentPlace::First;
        let mut r = machine_control::Reassembler::<machine_control::Command>::new();
        for _ in 0..2 {
            let done = reassemble(&mut r, &[segment(First, 0, &[0x02, 0x01])]);
            assert_eq!(
                done.unwrap().unwrap(),
                [
                    machine_control::Command::Play,
                    machine_control::Command::Stop
                ],
                "the first string's bytes do not stay"
            );
        }
    }

    /// RP-013 p.40 (d): segments out of order, and a segment missing, are
    /// Segmentation Errors (`09`), and cancel the string.
    ///
    /// Spec: rp-013/p.40#3
    #[test]
    fn a_missing_or_out_of_order_segment_is_refused_and_cancels() {
        use machine_control::SegmentPlace::{First, Later};
        let mut r = machine_control::Reassembler::<machine_control::Command>::new();
        let first = segment(First, 2, &[1, 2]);
        let second = segment(Later, 1, &[3, 4]);
        let third = segment(Later, 0, &[5]);
        // The middle one is missing.
        assert_eq!(
            reassemble(&mut r, &[first, third]),
            Err(machine_control::SegmentError::OutOfOrder {
                expected: machine_control::SegmentCount::new(1).unwrap(),
                got: machine_control::SegmentCount::new(0).unwrap()
            })
        );
        assert!(!r.is_in_progress());
        // Out of order: the third before the second.
        r.push(first).unwrap();
        assert_eq!(
            r.push(third).unwrap_err(),
            machine_control::SegmentError::OutOfOrder {
                expected: machine_control::SegmentCount::new(1).unwrap(),
                got: machine_control::SegmentCount::new(0).unwrap()
            }
        );
        // The string was cancelled, so the second now has no first.
        assert_eq!(
            r.push(second).unwrap_err(),
            machine_control::SegmentError::MissingFirst
        );
        assert_eq!(machine_control::ErrorKind::Segmentation.get(), 0x09);
    }

    /// RP-013 p.40 (c): a later segment with no first one is refused; and a first
    /// inside a string is out of order, which cancels the string and is not taken
    /// in, so pushing it again starts its string.
    ///
    /// Spec: rp-013/p.40#4
    #[test]
    fn a_later_segment_needs_a_first_and_a_first_restarts_after_its_refusal() {
        use machine_control::SegmentPlace::{First, Later};
        let mut r = machine_control::Reassembler::<machine_control::Command>::new();
        assert_eq!(
            r.push(segment(Later, 0, &[1])).unwrap_err(),
            machine_control::SegmentError::MissingFirst
        );
        r.push(segment(First, 1, &[0x02])).unwrap();
        assert!(r.is_in_progress());
        let restart = segment(First, 1, &[0x01]);
        assert_eq!(
            r.push(restart).unwrap_err(),
            machine_control::SegmentError::FirstInsideString
        );
        assert!(!r.is_in_progress());
        // The new string is whole from the refused first, with none of the old.
        assert!(r.push(restart).unwrap().is_none());
        let done = r.push(segment(Later, 0, &[0x02])).unwrap().unwrap();
        assert_eq!(
            done.collect::<Vec<_>>(),
            [
                Ok(machine_control::Command::Stop),
                Ok(machine_control::Command::Play)
            ]
        );
    }

    /// **A byte above 127 is refused at the wire edge by name** (M1 p.6: a data
    /// byte is seven bits): each value that holds wire bytes converts
    /// with `TryFrom<&[u8]>`, and a top-bit byte is `NotSevenBit`, a count
    /// past the value's room `TooLong`, whichever comes first in the bytes.
    ///
    /// Spec: rp-013/p.2#5
    #[test]
    fn a_top_bit_byte_is_refused_by_name_where_wire_bytes_come_in() {
        let top = [0x01, 0x80, 0x02];
        assert_eq!(
            machine_control::Fragment::try_from(&top[..]),
            Err(machine_control::BytesError::NotSevenBit)
        );
        assert_eq!(
            machine_control::SegmentBytes::try_from(&top[..]),
            Err(machine_control::BytesError::NotSevenBit)
        );
        assert_eq!(
            machine_control::SupportBitmap::try_from(&top[..]),
            Err(machine_control::BytesError::NotSevenBit)
        );
        assert_eq!(
            machine_control::Fragment::try_from(&[0x02; machine_control::Fragment::MAX + 1][..]),
            Err(machine_control::BytesError::TooLong {
                max: machine_control::Fragment::MAX
            })
        );
        assert_eq!(
            machine_control::SegmentBytes::try_from(&[0x02; 46][..]),
            Err(machine_control::BytesError::TooLong { max: 45 })
        );
        let fragment = machine_control::Fragment::try_from(&[0x01, 0x7F][..]).unwrap();
        assert_eq!(fragment.as_slice(), u7_vec(&[0x01, 0x7F]));
        let segment = machine_control::SegmentBytes::try_from(&[0x02; 45][..]).unwrap();
        assert_eq!(segment.as_slice(), [U7::new(2).unwrap(); 45]);
        assert!(machine_control::SupportBitmap::try_from(&[0x7F; 3][..]).is_ok());
    }

    /// **A message with a top-bit data byte never reaches the MMC reader**: the
    /// SysEx7 edge refuses it by name, so the MMC grammar reads seven-bit bytes.
    ///
    /// Spec: rp-013/p.2#7
    #[test]
    fn a_top_bit_byte_in_an_mmc_message_is_refused_at_the_sysex_edge() {
        assert_eq!(
            sysex7::Message::try_from(&framed(0x7F, 0x06, &[0x02, 0x80])[..]),
            Err(sysex7::Error::NotSevenBit { index: 5 })
        );
        assert_eq!(
            sysex7::Message::try_from(&framed(1, 0x07, &[0x4F, 0x01, 0x80])[..]),
            Err(sysex7::Error::NotSevenBit { index: 6 })
        );
    }

    /// A segment holds at most 45 string bytes: a message holds 48 and the
    /// segment command takes three, so 46 cannot be written.
    ///
    /// Spec: rp-013/p.5#6
    #[test]
    fn a_segment_holds_at_most_forty_five_bytes() {
        assert!(machine_control::SegmentBytes::new(&[U7::new(2).unwrap(); 45]).is_some());
        assert!(machine_control::SegmentBytes::new(&[U7::new(2).unwrap(); 46]).is_none());
        let full = segment(machine_control::SegmentPlace::First, 0, &[0x02; 45]);
        assert_eq!(segment_message(full).len(), 3 + MAX_DATA);
    }

    /// RP-013 p.40: a COMMAND SEGMENT that is not the first command of its
    /// sysex (a), or whose count is not exactly the bytes left in it (b), is a
    /// Segmentation Error: no command from the segment on is delivered, only
    /// those before it. No writer can name such a message: it is a
    /// `universal::Read`, not a `Universal`.
    ///
    /// Spec: rp-013/p.40#1, rp-013/p.40#5
    #[test]
    fn a_segment_that_is_not_the_whole_message_is_a_segmentation_error() {
        let refused = |data: &[u8]| match parse(&framed(0x7F, 0x06, data)) {
            universal::Read::MachineControlErrors {
                device_id,
                commands,
            } => {
                assert_eq!(device_id, Recipient::AllCall);
                let mut heard = commands.iter();
                let before = heard.by_ref().map_while(Result::ok).collect::<Vec<_>>();
                assert_eq!(heard.next(), None, "the error is the last item");
                assert_eq!(
                    commands.iter().find_map(Result::err).map(|e| e.error),
                    Some(machine_control::ErrorKind::Segmentation)
                );
                before
            }
            other => panic!("{other:?}"),
        };
        let play_stop = [
            machine_control::Command::Play,
            machine_control::Command::Stop,
        ];
        // (b): the count is more than the bytes left, or fewer.
        assert_eq!(refused(&[0x53, 0x09, 0x01, 0x02]), []);
        assert_eq!(refused(&[0x53, 0x02, 0x00, 0x02, 0x01]), []);
        // (a): a segment after other commands, whole or cut short.
        assert_eq!(refused(&[0x02, 0x01, 0x53, 0x02, 0x00, 0x02]), play_stop);
        assert_eq!(refused(&[0x02, 0x01, 0x53, 0x09, 0x01]), play_stop);
        // A segment alone and whole, and a cut-short command that is not a
        // segment, are not this.
        assert!(matches!(
            read_universal(&framed(0x7F, 0x06, &[0x53, 0x02, 0x00, 0x02])).message,
            Universal::RealTime(RealTime::MachineControl(_))
        ));
        assert_eq!(
            errors_of(&[0x44, 0x09, 0x01]),
            [machine_control::ErrorKind::CommandCount]
        );
    }

    /// RP-013 p.40: COMMAND SEGMENT is the only command of its sysex, so a
    /// sequence takes no command beside it, in either order.
    ///
    /// Spec: rp-013/p.40#7
    #[test]
    fn a_command_segment_shares_its_message_with_no_command() {
        use machine_control::{BytesError, Command, SegmentPlace, Sequence};
        let part = segment(SegmentPlace::First, 1, &[0x02]);
        let mut after = Sequence::<Command>::new();
        after.push(&Command::Play).unwrap();
        assert_eq!(
            after.push(&Command::CommandSegment(part)),
            Err(BytesError::NotAlone)
        );
        assert_eq!(after.iter().collect::<Vec<_>>(), [Command::Play]);
        let mut before = Sequence::<Command>::new();
        before.push(&Command::CommandSegment(part)).unwrap();
        assert_eq!(before.push(&Command::Play), Err(BytesError::NotAlone));
        assert_eq!(
            before.iter().collect::<Vec<_>>(),
            [Command::CommandSegment(part)]
        );
    }

    /// RP-013 p.40: a non-segmented message when a later segment was due
    /// cancels the string.
    ///
    /// Spec: rp-013/p.40#6
    #[test]
    fn cancel_drops_the_string_in_progress() {
        use machine_control::SegmentPlace::{First, Later};
        let mut r = machine_control::Reassembler::<machine_control::Command>::new();
        r.push(segment(First, 1, &[0x02])).unwrap();
        r.cancel();
        assert_eq!(
            r.push(segment(Later, 0, &[0x01])).unwrap_err(),
            machine_control::SegmentError::MissingFirst
        );
    }

    /// A string that ends inside a command (RP-013 p.6): `44 06 01` is a LOCATE without its
    /// time, a count past the end of the string (`03`, p.52). The command before it is taken.
    ///
    /// Spec: rp-013/p.6#2
    #[test]
    fn a_string_that_ends_inside_a_command_names_the_error() {
        use machine_control::SegmentPlace::{First, Later};
        let mut r = machine_control::Reassembler::<machine_control::Command>::new();
        r.push(segment(First, 1, &[0x02, 0x44, 0x06])).unwrap();
        let heard: Vec<_> = r
            .push(segment(Later, 0, &[0x01]))
            .unwrap()
            .expect("the last segment")
            .map(|command| command.map_err(|e| e.error))
            .collect();
        assert_eq!(
            heard,
            [
                Ok(machine_control::Command::Play),
                Err(machine_control::ErrorKind::CommandCount)
            ]
        );
        assert!(!r.is_in_progress());
    }

    /// RESPONSE SEGMENT (RP-013 p.73) strings are fields: a Motion Control
    /// Tally (`48 03 05 44 01`) cut across two segments reads as one field.
    ///
    /// Spec: rp-013/p.73#1
    #[test]
    fn response_segments_reassemble_fields() {
        use machine_control::SegmentPlace::{First, Later};
        let mut r = machine_control::Reassembler::<machine_control::InformationField>::new();
        assert!(
            r.push(segment(First, 1, &[0x48, 0x03, 0x05]))
                .unwrap()
                .is_none()
        );
        let done = r.push(segment(Later, 0, &[0x44, 0x01])).unwrap().unwrap();
        let [machine_control::InformationField::MotionControlTally(tally)] =
            done.iter().collect::<Vec<_>>()[..]
        else {
            panic!()
        };
        assert_eq!(tally.state, MotionControlState::Rewind);
    }

    /// A string splits into 45-byte segments (a message holds 48 bytes, and
    /// COMMAND SEGMENT takes its code, count and identification), counting down
    /// from the first, and the pieces join back to the string.
    ///
    /// Spec: rp-013/p.5#7
    #[test]
    fn a_long_string_splits_into_counted_segments_that_join_back() {
        let string = u7_vec(&(0..100u8).map(|i| i & 0x7F).collect::<Vec<u8>>());
        let segments: Vec<machine_control::Segment> =
            machine_control::Segments::new(&string).unwrap().collect();
        let shape: Vec<_> = segments
            .iter()
            .map(|s| (s.place(), s.remaining().get(), s.bytes().as_slice().len()))
            .collect();
        assert_eq!(
            shape,
            [
                (machine_control::SegmentPlace::First, 2, 45),
                (machine_control::SegmentPlace::Later, 1, 45),
                (machine_control::SegmentPlace::Later, 0, 10)
            ]
        );
        let joined: Vec<U7> = segments
            .iter()
            .flat_map(|s| s.bytes().as_slice().to_vec())
            .collect();
        assert_eq!(joined, string);
        // Each is a message of at most 48 data bytes.
        for s in segments {
            assert!(segment_message(s).len() <= 3 + MAX_DATA);
        }
        assert_eq!(machine_control::Segments::new(&string).unwrap().len(), 3);
    }

    /// RP-013 p.40: the identification byte counts down from 63, so 64 segments of 45 bytes
    /// are the most; one byte more is refused.
    ///
    /// Spec: rp-013/p.5#8
    #[test]
    fn the_longest_segmented_string_is_sixty_four_segments() {
        let longest = vec![U7::new(2).unwrap(); 2880];
        let segments: Vec<machine_control::Segment> =
            machine_control::Segments::new(&longest).unwrap().collect();
        assert_eq!(segments.len(), 64);
        assert_eq!(segments[0].remaining().get(), 63);
        assert_eq!(segments[63].remaining().get(), 0);
        let mut r = machine_control::Reassembler::<machine_control::Command>::new();
        let done = reassemble(&mut r, &segments).unwrap().unwrap();
        assert_eq!(done.len(), 2880);
        assert_eq!(
            machine_control::Segments::new(&[U7::new(2).unwrap(); 2881]).unwrap_err(),
            machine_control::BytesError::TooLong { max: 2880 }
        );
        assert_eq!(machine_control::Segments::new(&[]).unwrap().count(), 0);
    }

    /// RP-013 p.40: the segments act as one sysex. The longest string (sixty-four segments of
    /// 45 bytes) is rejoined whole, and without allocating (the reassembler's own guarantee).
    ///
    /// Spec: rp-013/p.5#9
    #[test]
    fn the_reassembler_takes_the_longest_string_without_allocating() {
        let longest = vec![U7::new(2).unwrap(); 2880];
        let segments: Vec<machine_control::Segment> =
            machine_control::Segments::new(&longest).unwrap().collect();
        let mut r = machine_control::Reassembler::<machine_control::Command>::new();
        let mut commands = 0;
        assert_no_alloc::assert_no_alloc(|| {
            for &segment in &segments {
                if let Ok(Some(string)) = r.push(segment) {
                    commands = string.filter(Result::is_ok).count();
                }
            }
        });
        assert_eq!(commands, 2880);
        assert!(!r.is_in_progress());
    }

    /// RP-013 p.8: a time code whose last byte is status (`0 e v d n xxx`) is no position:
    /// only the `{ff}` form carries subframes, and the refusal gives the time code back.
    ///
    /// Spec: rp-013/p.8#5
    #[test]
    fn a_time_code_with_status_is_no_position() {
        let label = machine_control::TimeLabel::new(
            mtc::TimeCode::new(
                mtc::Rate::Fps30,
                mtc::Labels {
                    hours: 1,
                    minutes: 2,
                    seconds: 3,
                    frames: 4,
                },
            )
            .unwrap(),
        );
        let status = machine_control::CodeStatus {
            estimated: false,
            invalid: true,
            field_one: false,
            no_time_code: false,
        };
        let code = machine_control::StandardTimeCode {
            label,
            tail: machine_control::TimeTail::Status(status),
        };
        assert_eq!(
            machine_control::Position::try_from(code),
            Err(machine_control::PositionError(code))
        );
        let subframes = machine_control::Subframes::new(50).unwrap();
        let code = machine_control::StandardTimeCode {
            label,
            tail: machine_control::TimeTail::Subframes(subframes),
        };
        assert_eq!(
            machine_control::Position::try_from(code),
            Ok(machine_control::Position { label, subframes })
        );
    }

    /// RP-013 p.5: the first segment of a string carries bit 6.
    ///
    /// Spec: rp-013/p.5#4
    #[test]
    fn a_segment_place_is_bit_six_of_its_byte() {
        assert_eq!(machine_control::SegmentPlace::Later.get(), 0);
        assert_eq!(machine_control::SegmentPlace::First.get(), 1);
    }

    /// A position is the label of the frame it falls in and the hundredths of
    /// the way through it: 12.5 frames is frame 12 and 50 subframes, a whole
    /// frame is 0, and 24.999 frames is 99, never 100.
    ///
    /// Spec: rp-013/p.8#9
    #[test]
    fn a_position_splits_into_a_label_and_hundredths_of_a_frame() {
        let time_code_at = |seconds: f64| {
            let rate = mtc::Rate::Fps25;
            let (whole, fraction) = SmpteFrameRate::from(rate)
                .to_frames(Seconds::new(seconds))
                .split()?;
            machine_control::Position::from_frames(whole, fraction, rate)
        };
        let half = time_code_at(0.5).unwrap();
        assert_eq!(half.label.time_code().timecode().frames(), 12);
        assert_eq!(half.subframes.get(), 50);
        let whole = time_code_at(2.0).unwrap();
        assert_eq!(
            (
                whole.label.time_code().timecode().seconds(),
                whole.label.time_code().timecode().frames()
            ),
            (2, 0)
        );
        assert_eq!(whole.subframes.get(), 0);
        let nearly = time_code_at(24.999 / 25.0).unwrap();
        assert_eq!(nearly.label.time_code().timecode().frames(), 24);
        assert_eq!(nearly.subframes.get(), 99);
    }

    /// RP-013 p.8: hours run 0 to 23, so a position is a time of the day: a day or more, a time
    /// before zero and a time no frame count holds (NaN, an infinity) name no
    /// label.
    ///
    /// Spec: rp-013/p.8#10
    #[test]
    fn a_position_outside_the_day_is_refused() {
        let time_code_at = |seconds: f64| {
            let rate = mtc::Rate::Fps30;
            let (whole, fraction) = SmpteFrameRate::from(rate)
                .to_frames(Seconds::new(seconds))
                .split()?;
            machine_control::Position::from_frames(whole, fraction, rate)
        };
        let label = |p: machine_control::Position| {
            let t = p.label.time_code().timecode();
            (t.hours(), t.minutes(), t.seconds(), t.frames())
        };
        assert_eq!(time_code_at(f64::NAN), None);
        assert_eq!(time_code_at(f64::INFINITY), None);
        assert_eq!(time_code_at(1e300), None);
        assert_eq!(time_code_at(86_400.0), None);
        assert_eq!(time_code_at(86_401.5), None);
        assert_eq!(time_code_at(-1.0), None);
        assert_eq!(time_code_at(-0.5), None);
        assert_eq!(label(time_code_at(0.0).unwrap()), (0, 0, 0, 0));
        assert_eq!(label(time_code_at(86_399.0).unwrap()), (23, 59, 59, 0));
        assert_eq!(label(time_code_at(86_399.99).unwrap()), (23, 59, 59, 29));
    }
}

/// RP-013 p.8: a subframe count is hundredths of a frame, 0 to 99.
///
/// Spec: rp-013/p.8#6
#[test]
fn a_subframe_count_keeps_the_range_contract() {
    tutti_test_support::range_contract::check_range_contract(
        &tutti_test_support::range_contract::RangeContract {
            new: machine_control::Subframes::new,
            get: machine_control::Subframes::get,
            valid: &[0, 50, 99],
            invalid: &[100, 127, 255],
        },
    );
}

/// The ranged ids keep the range-checked contract: `00` to `7E`, and serde
/// refuses `7F` and every byte above.
///
/// Spec: rp-013/p.2#8
#[test]
fn a_device_id_and_a_slot_keep_the_range_contract() {
    use tutti_test_support::range_contract::{
        RangeContract, check_range_contract, check_range_serde,
    };
    let ids = RangeContract {
        new: DeviceId::new,
        get: DeviceId::get,
        valid: &[0, 1, 0x7E],
        invalid: &[0x7F, 0x80, 0xFF],
    };
    check_range_contract(&ids);
    check_range_serde(&ids);
    let slots = RangeContract {
        new: machine_control::Slot::new,
        get: machine_control::Slot::get,
        valid: &[0, 1, 0x7E],
        invalid: &[0x7F, 0x80, 0xFF],
    };
    check_range_contract(&slots);
    check_range_serde(&slots);
}

/// RP-013 pp.11, 12 and 40: a speed's shift is three bits, its mantissa 17, a step's
/// count and a segment count six, and an audio track of the bitmap is 1 to 317.
///
/// Spec: rp-013/p.11#4
#[test]
fn the_machine_control_fields_keep_the_range_contract() {
    use tutti_test_support::range_contract::{RangeContract, check_range_contract};
    check_range_contract(&RangeContract {
        new: machine_control::Shift::new,
        get: machine_control::Shift::get,
        valid: &[0, 7],
        invalid: &[8, 255],
    });
    check_range_contract(&RangeContract {
        new: machine_control::Mantissa::new,
        get: machine_control::Mantissa::get,
        valid: &[0, 1 << 14, 0x1_FFFF],
        invalid: &[0x2_0000, u32::MAX],
    });
    check_range_contract(&RangeContract {
        new: machine_control::StepCount::new,
        get: machine_control::StepCount::get,
        valid: &[0, 63],
        invalid: &[64, 255],
    });
    check_range_contract(&RangeContract {
        new: machine_control::SegmentCount::new,
        get: machine_control::SegmentCount::get,
        valid: &[0, 63],
        invalid: &[64, 255],
    });
    check_range_contract(&RangeContract {
        new: machine_control::AudioTrack::new,
        get: machine_control::AudioTrack::get,
        valid: &[1, 2, 317],
        invalid: &[0, 318, u16::MAX],
    });
}

/// The writer: `Addressed::payload` gives the spec's bytes, and what it writes
/// `read` reads back, a dump's checksum included.
mod write {
    use super::*;
    use tutti_midi_set::Set;
    use tutti_midi1::U14;
    use tutti_universal_sysex::tuning::{KeyChange, KeyChanges, KeyTable, Offsets};

    fn payload(device_id: Recipient, message: Universal) -> Vec<u8> {
        Addressed { device_id, message }
            .payload()
            .as_slice()
            .iter()
            .map(|b| b.get())
            .collect()
    }

    fn reads_back(device_id: Recipient, message: Universal) {
        let mut framed = vec![0xF0];
        framed.extend(payload(device_id, message));
        framed.push(0xF7);
        assert_eq!(read_universal(&framed), Addressed { device_id, message });
    }

    /// M1 p.57: Master Volume is `04 01` and a 14-bit value, least significant byte
    /// first; M1 p.40: the Identity Request is `06 01`; CA-025: Coarse Tuning is
    /// `04 04 00 mm`.
    ///
    /// Spec: m1/p.57#3, m1/p.40#9, ca-025#2
    #[test]
    fn the_short_messages_are_the_spec_bytes() {
        assert_eq!(
            payload(
                Recipient::AllCall,
                Universal::RealTime(RealTime::DeviceControl(
                    device_control::Message::MasterVolume(U14::new(0x3FFF).unwrap())
                ))
            ),
            [0x7F, 0x7F, 0x04, 0x01, 0x7F, 0x7F]
        );
        assert_eq!(
            payload(
                Recipient::Device(DeviceId::new(2).unwrap()),
                Universal::RealTime(RealTime::DeviceControl(
                    device_control::Message::MasterBalance(U14::new(0x2001).unwrap())
                ))
            ),
            [0x7F, 0x02, 0x04, 0x02, 0x01, 0x40]
        );
        assert_eq!(
            payload(
                Recipient::AllCall,
                Universal::NonRealTime(NonRealTime::GeneralInformation(
                    general_information::Message::IdentityRequest
                ))
            ),
            [0x7E, 0x7F, 0x06, 0x01]
        );
        assert_eq!(
            payload(
                Recipient::AllCall,
                Universal::RealTime(RealTime::DeviceControl(
                    device_control::Message::MasterCoarseTuning(U7::new(0x40).unwrap())
                ))
            ),
            [0x7F, 0x7F, 0x04, 0x04, 0x00, 0x40]
        );
        assert_eq!(
            payload(
                Recipient::AllCall,
                Universal::NonRealTime(NonRealTime::GeneralMidi(gm::Mode::SystemOff))
            ),
            [0x7E, 0x7F, 0x09, 0x02]
        );
    }

    /// Spec: m1/p.40#15
    #[test]
    fn identity_replies_read_back_with_one_and_three_byte_manufacturers() {
        for manufacturer in [
            ManufacturerId::new([0x41, 0, 0]).unwrap(),
            ManufacturerId::new([0, 0x00, 0x21]).unwrap(),
        ] {
            reads_back(
                Recipient::Device(DeviceId::new(9).unwrap()),
                Universal::NonRealTime(NonRealTime::GeneralInformation(
                    general_information::Message::IdentityReply(IdentityReply {
                        manufacturer,
                        family_code: U14::from_le_bytes([1, 2]).unwrap(),
                        family_member_code: U14::from_le_bytes([3, 4]).unwrap(),
                        software_revision_level: SoftwareRevisionLevel::from(u7s([5, 6, 7, 8])),
                    }),
                )),
            );
        }
    }

    /// The MTS messages as the specification lays their bytes out (MIDI Tuning Updated
    /// Specification): the Key-Based Tuning Dump `7E dev 08 04 bb tt <name> [xx yy zz]*128
    /// chksum` (the checksum the XOR of the bytes between the header and itself: with an even
    /// number of equal bytes the name and the table cancel), the Real-Time Single Note Tuning
    /// Change with bank `7F dev 08 07 bb tt ll [kk xx yy zz]`, and the Real-Time Scale/Octave
    /// 1-byte form `7F dev 08 08 ff gg hh [ss]*12`, whose channel bytes carry channels 15 and
    /// 16 in `ff`, 8 to 14 in `gg` and 1 to 7 in `hh`, and in which `40` is 0 cents.
    ///
    /// Spec: mts/tuning#5
    #[test]
    fn the_tuning_messages_are_the_spec_bytes() {
        let name = tuning::Name::new(u7s([0x41; 16]));
        let dump = tuning::NonRealTime::KeyBasedTuningDump {
            bank: U7::new(1).unwrap(),
            program: U7::new(3).unwrap(),
            name,
            table: KeyTable::new([tuning::FrequencyData::NO_CHANGE; 128]),
        };
        let mut expected = vec![0x7E, 0x7F, 0x08, 0x04, 0x01, 0x03];
        expected.extend([0x41; 16]);
        expected.extend([0x7F; 3 * 128]);
        // 7E ^ 7F ^ 08 ^ 04 ^ 01 ^ 03 = 0F; sixteen 41 and 128 of 7F ^ 7F ^ 7F cancel.
        expected.push(0x0F);
        assert_eq!(
            payload(Recipient::AllCall, non_real_time_tuning(dump)),
            expected
        );

        let mut changes = KeyChanges::new();
        changes
            .push_within_capacity(KeyChange {
                key: NoteNumber::new(60).unwrap(),
                frequency: tuning::FrequencyData::from_parts(
                    U7::new(61).unwrap(),
                    U14::new(0x1234).unwrap(),
                ),
            })
            .unwrap();
        let change =
            tuning::RealTime::SingleNoteTuningChangeWithBank(tuning::SingleNoteTuningChangeBank {
                bank: U7::new(4).unwrap(),
                program: U7::new(2).unwrap(),
                changes,
            });
        assert_eq!(
            payload(Recipient::AllCall, real_time_tuning(change)),
            [
                0x7F, 0x7F, 0x08, 0x07, 0x04, 0x02, 0x01, 0x3C, 0x3D, 0x24, 0x34
            ]
        );

        let octave = tuning::RealTime::ScaleOctaveTuning1Byte(tuning::ScaleOctave {
            channels: Set::new(0b1010_0000_0000_0101).unwrap(),
            offsets: Offsets::<U7>::ZERO,
        });
        let mut expected = vec![0x7F, 0x7F, 0x08, 0x08, 0x02, 0x40, 0x05];
        expected.extend([0x40; 12]);
        assert_eq!(
            payload(Recipient::AllCall, real_time_tuning(octave)),
            expected
        );
    }

    /// The Key-Based Dump ends in the XOR checksum of MTS, which `read` verifies:
    /// a message that read back as one and not as `BadChecksum` carries a good one.
    ///
    /// Spec: mts/tuning#6
    #[test]
    fn tuning_messages_read_back() {
        let name = tuning::Name::new(u7s([0x41; 16]));
        let mut words = [tuning::FrequencyData::NO_CHANGE; 128];
        for (key, word) in words.iter_mut().enumerate() {
            *word = tuning::FrequencyData::from_parts(
                U7::new(key as u8).unwrap(),
                U14::new(key as u16 * 3).unwrap(),
            );
        }
        let mut changes = KeyChanges::new();
        changes
            .push_within_capacity(KeyChange {
                key: NoteNumber::new(60).unwrap(),
                frequency: tuning::FrequencyData::from_parts(
                    U7::new(61).unwrap(),
                    U14::new(0x1234).unwrap(),
                ),
            })
            .unwrap();
        let fine = Offsets::<U14>::ZERO;
        let change = tuning::SingleNoteTuningChangeBank {
            bank: U7::new(4).unwrap(),
            program: U7::new(2).unwrap(),
            changes,
        };
        let scale_octave = tuning::ScaleOctave {
            channels: Set::new(0b1010_0000_0000_0101).unwrap(),
            offsets: Offsets::<U7>::ZERO,
        };
        for message in [
            tuning::NonRealTime::BulkTuningDumpRequest {
                program: U7::new(3).unwrap(),
            },
            tuning::NonRealTime::BulkTuningDumpRequestBank {
                bank: U7::new(1).unwrap(),
                program: U7::new(3).unwrap(),
            },
            tuning::NonRealTime::BulkDumpReply {
                program: U7::new(3).unwrap(),
                name,
                table: KeyTable::new(words),
            },
            tuning::NonRealTime::KeyBasedTuningDump {
                bank: U7::new(1).unwrap(),
                program: U7::new(3).unwrap(),
                name,
                table: KeyTable::new(words),
            },
            tuning::NonRealTime::ScaleOctaveTuningDump2Byte {
                bank: U7::new(1).unwrap(),
                program: U7::new(2).unwrap(),
                name,
                offsets: fine,
            },
            tuning::NonRealTime::SingleNoteTuningChangeWithBank(change),
            tuning::NonRealTime::ScaleOctaveTuning1Byte(scale_octave),
        ] {
            reads_back(Recipient::AllCall, non_real_time_tuning(message));
        }
        for message in [
            tuning::RealTime::NoteChange {
                program: U7::new(2).unwrap(),
                changes,
            },
            tuning::RealTime::SingleNoteTuningChangeWithBank(change),
            tuning::RealTime::ScaleOctaveTuning1Byte(scale_octave),
        ] {
            reads_back(Recipient::AllCall, real_time_tuning(message));
        }
    }

    /// A Machine Control Response is written by its fields, from its source
    /// device, and read back as one from that device.
    ///
    /// Spec: rp-013/p.4#3
    #[test]
    fn a_response_reads_back_from_its_source() {
        let mut fields = machine_control::Sequence::<machine_control::InformationField>::new();
        assert!(
            fields
                .push(&machine_control::InformationField::Wait)
                .is_ok()
        );
        let source = DeviceId::new(5).unwrap();
        let mut framed = vec![0xF0];
        framed.extend(fields.payload(source).unwrap().as_bytes());
        framed.push(0xF7);
        assert_eq!(
            parse(&framed),
            universal::Read::MachineControlResponse {
                from: source,
                fields
            }
        );
    }
}

/// Properties over arbitrary framed 7-bit messages and Quarter Frame cycles, with a fixed seed.
mod properties {
    use super::*;
    use proptest::prelude::*;
    use proptest::test_runner::{Config, RngSeed};
    use tutti_universal_sysex::Universal;

    fn config() -> Config {
        Config {
            cases: 1024,
            failure_persistence: None,
            rng_seed: RngSeed::Fixed(0x4d49_4449_0001),
            ..Config::default()
        }
    }

    /// A framed message, a third of them with a header of a message the grammar reads.
    fn framed_message() -> impl Strategy<Value = Vec<u8>> {
        let seven_bit = || proptest::collection::vec(0u8..128, 0..24);
        let headed = (
            prop::sample::select(vec![0x7Eu8, 0x7F]),
            0u8..128,
            prop::sample::select(vec![
                [0x04u8, 0x01],
                [0x04, 0x02],
                [0x04, 0x03],
                [0x04, 0x04],
                [0x06, 0x01],
                [0x06, 0x02],
                [0x09, 0x01],
                [0x09, 0x02],
                [0x01, 0x01],
                [0x08, 0x02],
                [0x08, 0x07],
                [0x06, 0x02],
            ]),
            seven_bit(),
        )
            .prop_map(|(class, device, [a, b], tail)| {
                let mut body = vec![class, device, a, b];
                body.extend(tail);
                body
            });
        prop_oneof![seven_bit(), headed].prop_map(|body| {
            let mut bytes = vec![0xF0];
            bytes.extend(body);
            bytes.push(0xF7);
            bytes
        })
    }

    proptest! {
        #![proptest_config(config())]

        /// Reading never panics, and what it reads as a Universal message writes bytes that
        /// read as the same message: the reader and the writer agree on every message the
        /// reader takes (a reserved bit the reader ignores is not written back).
        ///
        /// Spec: m1/p.34#8
        #[test]
        fn what_the_reader_takes_the_writer_writes_back(bytes in framed_message()) {
            let message = sysex7::Message::try_from(&bytes[..]).unwrap();
            if let universal::Read::Universal(heard) = read(message) {
                let payload: Vec<u8> = heard.payload().as_slice().iter().map(|b| b.get()).collect();
                prop_assert!(matches!(payload[0], 0x7E | 0x7F));
                prop_assert!(payload.iter().all(|byte| byte & 0x80 == 0));
                let mut again = vec![0xF0];
                again.extend(payload);
                again.push(0xF7);
                prop_assert_eq!(parse(&again), universal::Read::Universal(heard));
            }
        }

        /// The eight Quarter Frames make one time whether they come ascending, as sent running
        /// forward, or descending, as sent in reverse (RP-004 p.3); any order folds the same. A cycle that reads as a position
        /// reads back from that position's own cycle, as the Full Message of the same
        /// position, with a frame below its rate's labels per second.
        ///
        /// Spec: rp-004/mtc#7
        #[test]
        fn the_quarter_frames_of_a_cycle_fold_to_one_position(
            nibbles in prop::array::uniform8(0u8..16),
            order in Just((0u8..8).collect::<Vec<_>>()).prop_shuffle(),
        ) {
            let frame = |piece: u8| {
                QuarterFrame::new(
                    MessageType::new(piece).unwrap(),
                    U4::new(nibbles[usize::from(piece)]).unwrap(),
                )
            };
            let shuffled = order.iter().fold(QuarterFrameCycle::ZERO, |cycle, &p| cycle.with(frame(p)));
            prop_assert_eq!(shuffled, cycle_of(nibbles));
            let forward = (0u8..8).fold(QuarterFrameCycle::ZERO, |cycle, p| cycle.with(frame(p)));
            let reverse = (0u8..8).rev().fold(QuarterFrameCycle::ZERO, |cycle, p| cycle.with(frame(p)));
            prop_assert_eq!(forward, cycle_of(nibbles));
            prop_assert_eq!(reverse, cycle_of(nibbles));
            if let Some(time) = mtc::TimeCode::from_cycle(shuffled) {
                prop_assert_eq!(mtc::TimeCode::from_cycle(time.quarter_frames()), Some(time));
                prop_assert!(
                    u64::from(time.timecode().frames()) < SmpteFrameRate::from(time.rate()).labels_per_second()
                );
                let full = Addressed { device_id: Recipient::AllCall, message: Universal::RealTime(RealTime::MidiTimeCode(mtc::Message::FullMessage(time))) };
                let mut framed = vec![0xF0];
                framed.extend(full.payload().as_slice().iter().map(|b| b.get()));
                framed.push(0xF7);
                prop_assert_eq!(parse(&framed), universal::Read::Universal(full));
            }
        }
    }
}

/// M1 p.34: a Universal message a receiver does not act on is a typed result, and
/// `TryFrom<universal::Read>` names it: the message of a read that is one, and the
/// [`universal::Error`] of every read that is not.
///
/// Spec: m1/p.34#30
#[test]
fn a_read_that_is_no_message_converts_to_its_error() {
    let converted = |bytes: &[u8]| Addressed::try_from(parse(bytes));
    assert!(converted(&VOLUME).is_ok());
    assert_eq!(
        converted(&[0xF0, 0x7E, 0x7F, 0x09, 0x04, 0xF7]),
        Err(universal::Error::Unrecognized)
    );
    assert_eq!(
        converted(&[0xF0, 0x41, 0x10, 0xF7]),
        Err(universal::Error::Manufacturer)
    );
    assert_eq!(
        converted(&[0xF0, 0x7E, 0xF7]),
        Err(universal::Error::HeaderTruncated)
    );
    assert_eq!(
        converted(&[0xF0, 0x7F, 0x7F, 0x04, 0x01, 0x00, 0xF7]),
        Err(universal::Error::Malformed {
            device_id: Recipient::AllCall,
            error: MalformedError::Truncated,
        })
    );
    let error = converted(&[0xF0, 0x7E, 0x7F, 0x09, 0x01, 0x00, 0xF7]).unwrap_err();
    assert_eq!(
        error.to_string(),
        "a malformed message for AllCall: bytes remain after the end of the message"
    );
}

/// A Visual Control message that ends before its address or its data is cut short, not a
/// message with a wrong field.
#[test]
fn a_truncated_visual_control_message_is_truncated() {
    for bytes in [
        // The address and the checksum, no data.
        &[0xF0, 0x7E, 0x7F, 0x0C, 0x01, 0x10, 0x00, 0x00, 0x00, 0xF7][..],
        // Nothing after the sub-IDs.
        &[0xF0, 0x7E, 0x7F, 0x0C, 0x01, 0xF7],
    ] {
        assert_eq!(
            parse(bytes),
            universal::Read::Malformed {
                device_id: Recipient::AllCall,
                error: MalformedError::Truncated,
            },
            "{bytes:02X?}"
        );
    }
}

/// A message that ends where a field is due is cut short, whatever the field: a byte with a
/// range of its own reads the same as any other.
#[test]
fn a_message_that_ends_before_a_field_is_truncated() {
    let cases: [&[u8]; 11] = [
        // The sub-ID#1.
        &[0xF0, 0x7E, 0x7F, 0xF7],
        &[0xF0, 0x7F, 0x7F, 0xF7],
        // Sample Dump Header: the sample format.
        &[0xF0, 0x7E, 0x7F, 0x01, 0x05, 0x00, 0xF7],
        // Extended Dump Header: the sample format.
        &[0xF0, 0x7E, 0x7F, 0x05, 0x05, 0x05, 0x00, 0xF7],
        // File Dump Header: the source device.
        &[0xF0, 0x7E, 0x7F, 0x07, 0x01, 0xF7],
        // MTC Set-Up: the fractional frames of the time.
        &[0xF0, 0x7E, 0x7F, 0x04, 0x01, 0x00, 0x00, 0x00, 0x00, 0xF7],
        // MTC User Bits: the third group.
        &[0xF0, 0x7F, 0x7F, 0x01, 0x02, 0x01, 0x02, 0xF7],
        // Show Control: the command format, then the command.
        &[0xF0, 0x7F, 0x7F, 0x02, 0xF7],
        &[0xF0, 0x7F, 0x7F, 0x02, 0x01, 0xF7],
        // Scale/Octave Tuning: the channel mask.
        &[0xF0, 0x7F, 0x7F, 0x08, 0x08, 0x00, 0xF7],
        // Visual Control: the checksum.
        &[0xF0, 0x7E, 0x7F, 0x0C, 0x01, 0xF7],
    ];
    let expected: Vec<_> = cases
        .iter()
        .map(|&bytes| (bytes, Some(MalformedError::Truncated)))
        .collect();
    let got: Vec<_> = cases
        .iter()
        .map(|&bytes| match parse(bytes) {
            universal::Read::Malformed { error, .. } => (bytes, Some(error)),
            _ => (bytes, None),
        })
        .collect();
    assert_eq!(got, expected);
}

#[test]
fn a_reader_for_any_device_takes_every_recipient_and_counts_its_losses() {
    let group = Group::MIN;
    let mut reader = universal::Reader::for_any_device(group);
    let mut push = |bytes: &[u8]| {
        let message = sysex7::Message::try_from(bytes).expect("a framed message");
        let received = message
            .packets(group)
            .filter_map(|packet| reader.push(packet))
            .count();
        (received, reader.losses())
    };
    // Master Volume to device 5, to device 0x10 and to all.
    for (number, id) in [0x05, 0x10, 0x7F].into_iter().enumerate() {
        let volume = [0xF0, 0x7F, id, 0x04, 0x01, 0x7F, 0x7F, 0xF7];
        assert_eq!(push(&volume), (1, Losses::ZERO), "{number}");
    }
    // A Master Volume cut short, for device 5.
    let cut = [0xF0, 0x7F, 0x05, 0x04, 0x01, 0x7F, 0xF7];
    assert_eq!(push(&cut), (0, Losses::lost(1)));
}

/// One packet at a time, an instrument's edge: each channel voice message with its channel, a
/// Universal message when its last packet arrives, nothing for another group or message.
#[test]
fn a_whole_packet_is_read_as_what_it_is() {
    let channel = MidiChannel::new(3).unwrap();
    let group = Group::new(0).unwrap();
    let mut r = reader(0);
    let note = NoteNumber::new(60).unwrap();
    let midi1 = tutti_midi1::channel_voice::Message::note_on(note, U7::MAX);
    assert_eq!(
        r.read_packet(Message::midi1(channel, midi1).into()),
        Some(universal::Packet::Midi1(channel, midi1))
    );
    let other = Address {
        group: Group::new(1).unwrap(),
        channel,
    };
    assert_eq!(r.read_packet(Message::midi1(other, midi1).into()), None);
    let clock = tutti_midi1::system::Message::RealTime(tutti_midi1::system::RealTime::TimingClock);
    assert_eq!(r.read_packet(Message::System(group, clock).into()), None);

    let reply = packets(0, &REPLY);
    let (last, first) = reply.split_last().unwrap();
    for &ump in first {
        assert_eq!(r.read_packet(ump), None);
    }
    let universal::Read::Universal(whole) = parse(&REPLY) else {
        panic!("a Universal message");
    };
    assert_eq!(
        r.read_packet(*last),
        Some(universal::Packet::Universal(&whole))
    );
}

/// A System Reset throws away the half-received message, so its end completes nothing.
#[test]
fn a_system_reset_drops_the_half_received_message() {
    let mut r = reader(0);
    let reply = packets(0, &REPLY);
    let (last, first) = reply.split_last().unwrap();
    for &ump in first {
        assert_eq!(r.read_packet(ump), None);
    }
    let reset = tutti_midi1::system::Message::RealTime(tutti_midi1::system::RealTime::Reset);
    assert_eq!(
        r.read_packet(Message::System(Group::MIN, reset).into()),
        Some(universal::Packet::SystemReset)
    );
    assert!(!r.is_receiving());
    assert_eq!(r.read_packet(*last), None);
}
