//! MTC Cueing (the MIDI Time Code specification, MIDI Cueing): the Non-Real Time Set-Up
//! messages `F0 7E <device ID> 04 <type> hr mn sc fr ff sl sm <info> F7` and the Real Time
//! messages `F0 7F <device ID> 05 <type> sl sm <info> F7`.

use tutti_ump::sysex7;
use tutti_universal_sysex::machine_control;
use tutti_universal_sysex::mtc;
use tutti_universal_sysex::mtc::cueing;
use tutti_universal_sysex::mtc::cueing::{
    AdditionalInformation, MAX_ADDITIONAL_INFORMATION_NIBBLES,
};
use tutti_universal_sysex::universal;
use tutti_universal_sysex::universal::{MalformedError, NonRealTime, RealTime};
use tutti_universal_sysex::{Addressed, Recipient, Universal, read};

use tutti_midi1::data_types::U4;
use tutti_midi1::{U7, U14};

fn parse(bytes: &[u8]) -> universal::Read {
    read(sysex7::Message::try_from(bytes).expect("a framed message"))
}

fn framed(message: Universal) -> Vec<u8> {
    let payload = Addressed {
        device_id: Recipient::AllCall,
        message,
    }
    .payload();
    let mut bytes = vec![0xF0];
    bytes.extend(payload.as_slice().iter().map(|b| b.get()));
    bytes.push(0xF7);
    bytes
}

fn universal(bytes: &[u8]) -> Universal {
    match parse(bytes) {
        universal::Read::Universal(Addressed { message, .. }) => message,
        other => panic!("{other:02X?}"),
    }
}

fn set_up(bytes: &[u8]) -> cueing::SetUp {
    match universal(bytes) {
        Universal::NonRealTime(NonRealTime::MidiTimeCode(set_up)) => set_up,
        other => panic!("{other:?}"),
    }
}

fn cueing(bytes: &[u8]) -> cueing::Message {
    match universal(bytes) {
        Universal::RealTime(RealTime::MidiCueing(cueing)) => cueing,
        other => panic!("{other:?}"),
    }
}

fn u14(raw: u16) -> U14 {
    U14::new(raw).unwrap()
}

/// 10:59:30:24.99 at 25 frames: `hr` is `0yyzzzzz` with `yy` 01.
fn time() -> cueing::SetUpTime {
    cueing::SetUpTime {
        time_code: mtc::TimeCode::new(
            mtc::Rate::Fps25,
            mtc::Labels {
                hours: 10,
                minutes: 59,
                seconds: 30,
                frames: 24,
            },
        )
        .unwrap(),
        fractional_frames: machine_control::Subframes::new(99).unwrap(),
    }
}

const TIME: [u8; 5] = [0x2A, 0x3B, 0x1E, 0x18, 0x63];

fn set_up_bytes(sub: u8, tail: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0xF0, 0x7E, 0x7F, 0x04, sub];
    bytes.extend_from_slice(&TIME);
    bytes.extend_from_slice(tail);
    bytes.push(0xF7);
    bytes
}

/// The MIDI Cueing table: set-up types `00` to `0E`, the event number `sl sm` LSB first. The
/// event number of a punch is its track; here 300 is `2C 02`.
///
/// Spec: rp-004/mtc#2
#[test]
fn every_set_up_type_is_read_and_written() {
    let n = u14(300);
    let note_on = AdditionalInformation::from_data(&[0x91, 0x46, 0x7F]).unwrap();
    let info_tail = [0x2C, 0x02, 0x01, 0x09, 0x06, 0x04, 0x0F, 0x07];
    let cases: Vec<(u8, Vec<u8>, cueing::SetUpType)> = vec![
        (
            0x01,
            vec![0x2C, 0x02],
            cueing::SetUpType::Event(cueing::Event::PunchIn(n)),
        ),
        (
            0x02,
            vec![0x2C, 0x02],
            cueing::SetUpType::Event(cueing::Event::PunchOut(n)),
        ),
        (0x03, vec![0x2C, 0x02], cueing::SetUpType::DeletePunchIn(n)),
        (0x04, vec![0x2C, 0x02], cueing::SetUpType::DeletePunchOut(n)),
        (
            0x05,
            vec![0x2C, 0x02],
            cueing::SetUpType::Event(cueing::Event::EventStart(n)),
        ),
        (
            0x06,
            vec![0x2C, 0x02],
            cueing::SetUpType::Event(cueing::Event::EventStop(n)),
        ),
        (
            0x07,
            info_tail.to_vec(),
            cueing::SetUpType::Event(cueing::Event::EventStartWithAdditionalInformation(
                n, note_on,
            )),
        ),
        (
            0x08,
            info_tail.to_vec(),
            cueing::SetUpType::Event(cueing::Event::EventStopWithAdditionalInformation(
                n, note_on,
            )),
        ),
        (
            0x09,
            vec![0x2C, 0x02],
            cueing::SetUpType::DeleteEventStart(n),
        ),
        (
            0x0A,
            vec![0x2C, 0x02],
            cueing::SetUpType::DeleteEventStop(n),
        ),
        (
            0x0B,
            vec![0x2C, 0x02],
            cueing::SetUpType::Event(cueing::Event::CuePoint(n)),
        ),
        (
            0x0C,
            info_tail.to_vec(),
            cueing::SetUpType::Event(cueing::Event::CuePointWithAdditionalInformation(n, note_on)),
        ),
        (0x0D, vec![0x2C, 0x02], cueing::SetUpType::DeleteCuePoint(n)),
        (
            0x0E,
            vec![0x2C, 0x02],
            cueing::SetUpType::Event(cueing::Event::EventName(n, AdditionalInformation::empty())),
        ),
    ];
    for (sub, tail, action) in cases {
        let bytes = set_up_bytes(sub, &tail);
        let expected = cueing::SetUp {
            time: time(),
            action,
        };
        assert_eq!(set_up(&bytes), expected, "{sub:02X}");
        assert_eq!(
            framed(Universal::NonRealTime(NonRealTime::MidiTimeCode(expected))),
            bytes.as_slice(),
            "{sub:02X}"
        );
    }
}

/// The MIDI Cueing text: additional information is nibblized, least significant nibble first;
/// "a MIDI Note On message such as 91 46 7F would be nibblized and sent as 01 09 06 04 0F 07", and
/// an Event Name is nibblized ASCII.
///
/// Spec: rp-004/mtc#3, rp-004/cue#13
#[test]
fn additional_information_is_nibblized_least_significant_nibble_first() {
    let info = AdditionalInformation::from_data(&[0x91, 0x46, 0x7F]).unwrap();
    let nibbles: Vec<u8> = info.nibbles().iter().map(|n| n.get()).collect();
    assert_eq!(nibbles, [0x01, 0x09, 0x06, 0x04, 0x0F, 0x07]);
    assert_eq!(info.data().collect::<Vec<_>>(), [0x91, 0x46, 0x7F]);
    // "Hit" is 48 69 74.
    let name = AdditionalInformation::from_data(b"Hit").unwrap();
    let bytes = set_up_bytes(0x0E, &[0x00, 0x00, 0x08, 0x04, 0x09, 0x06, 0x04, 0x07]);
    assert_eq!(
        set_up(&bytes).action,
        cueing::SetUpType::Event(cueing::Event::EventName(u14(0), name))
    );
    assert_eq!(name.data().collect::<Vec<_>>(), b"Hit");
    // An odd number of nibbles is kept, its last nibble has no byte.
    let odd = AdditionalInformation::from_nibbles(&[
        U4::new(1).unwrap(),
        U4::new(2).unwrap(),
        U4::new(3).unwrap(),
    ])
    .unwrap();
    assert_eq!(odd.data().collect::<Vec<_>>(), [0x21]);
    // Bounded: 128 nibbles.
    assert!(
        AdditionalInformation::from_nibbles(
            &[U4::new(0).unwrap(); MAX_ADDITIONAL_INFORMATION_NIBBLES]
        )
        .is_some()
    );
    assert!(
        AdditionalInformation::from_nibbles(
            &[U4::new(0).unwrap(); MAX_ADDITIONAL_INFORMATION_NIBBLES + 1]
        )
        .is_none()
    );
    let mut over = vec![0x00, 0x00];
    over.extend([0x01; MAX_ADDITIONAL_INFORMATION_NIBBLES + 1]);
    assert_eq!(
        parse(&set_up_bytes(0x07, &over)),
        universal::Read::Malformed {
            device_id: Recipient::AllCall,
            error: MalformedError::Field,
        }
    );
    // A byte over 0F is no nibble.
    assert_eq!(
        parse(&set_up_bytes(0x07, &[0, 0, 0x10])),
        universal::Read::Malformed {
            device_id: Recipient::AllCall,
            error: MalformedError::Field,
        }
    );
    // Types without information end after the number.
    assert_eq!(
        parse(&set_up_bytes(0x05, &[0, 0, 0x01])),
        universal::Read::Malformed {
            device_id: Recipient::AllCall,
            error: MalformedError::TrailingBytes,
        }
    );
}

/// The MIDI Cueing text: Special takes the place of the event number with `00 00` Time Code
/// Offset, `01 00` Enable Event List, `02 00` Disable, `03 00` Clear, `04 00` System Stop and
/// `05 00` Event List Request; others are reserved.
///
/// Spec: rp-004/mtc#4
#[test]
fn the_special_set_ups_are_six_and_the_rest_reserved() {
    for (code, special) in [
        (0, cueing::Special::TimeCodeOffset),
        (1, cueing::Special::EnableEventList),
        (2, cueing::Special::DisableEventList),
        (3, cueing::Special::ClearEventList),
        (4, cueing::Special::SystemStop),
        (5, cueing::Special::EventListRequest),
    ] {
        let bytes = set_up_bytes(0x00, &[code, 0x00]);
        let expected = cueing::SetUp {
            time: time(),
            action: cueing::SetUpType::Special(special),
        };
        assert_eq!(set_up(&bytes), expected);
        assert_eq!(
            framed(Universal::NonRealTime(NonRealTime::MidiTimeCode(expected))),
            bytes
        );
    }
    for reserved in [[0x06, 0x00], [0x00, 0x01], [0x7F, 0x7F]] {
        assert_eq!(
            parse(&set_up_bytes(0x00, &reserved)),
            universal::Read::Unrecognized,
            "{reserved:02X?}"
        );
    }
    // A Special cut before its `sl sm` is malformed.
    assert_eq!(
        parse(&set_up_bytes(0x00, &[])),
        universal::Read::Malformed {
            device_id: Recipient::AllCall,
            error: MalformedError::Truncated,
        }
    );
}

/// The time is `hr mn sc fr ff` with `hr` as `0yyzzzzz` (00 24, 01 25, 10 30 drop, 11 30 frames),
/// the fractional frame 00 to 99, and a frame below the rate's labels a second.
///
/// Spec: rp-004/cueing#1
#[test]
fn the_set_up_time_is_a_time_code_with_hundredths_of_a_frame() {
    for (code, rate) in [
        (0u8, mtc::Rate::Fps24),
        (1, mtc::Rate::Fps25),
        (2, mtc::Rate::Fps30DropFrame),
        (3, mtc::Rate::Fps30),
    ] {
        let mut bytes = set_up_bytes(0x01, &[0, 0]);
        bytes[5] = code << 5 | 23;
        bytes[8] = 0x17;
        assert_eq!(set_up(&bytes).time.time_code.rate(), rate);
        assert_eq!(set_up(&bytes).time.time_code.timecode().hours(), 23);
    }
    let mut bytes = set_up_bytes(0x01, &[0, 0]);
    bytes[9] = 100;
    assert_eq!(
        parse(&bytes),
        universal::Read::Malformed {
            device_id: Recipient::AllCall,
            error: MalformedError::Field,
        }
    );
    let mut bytes = set_up_bytes(0x01, &[0, 0]);
    bytes[8] = 25;
    assert_eq!(
        parse(&bytes),
        universal::Read::Malformed {
            device_id: Recipient::AllCall,
            error: MalformedError::Field,
        }
    );
    assert_eq!(
        parse(&[0xF0, 0x7E, 0x7F, 0x04, 0x01, 0x2A, 0x3B, 0xF7]),
        universal::Read::Malformed {
            device_id: Recipient::AllCall,
            error: MalformedError::Truncated,
        }
    );
    // A set-up type above 0E is not read.
    assert_eq!(
        parse(&set_up_bytes(0x0F, &[0, 0])),
        universal::Read::Unrecognized
    );
}

/// The Real Time table: `00` Special (only `04 00`, System Stop), `01 02 05 06 07 08 0B 0C 0E`;
/// `03 04 09 0A 0D` are reserved. The message has no time.
///
/// Spec: rp-004/cueing#2
#[test]
fn the_real_time_messages_have_no_time_and_no_deletes() {
    let n = u14(300);
    let info = AdditionalInformation::from_data(&[0x91, 0x46, 0x7F]).unwrap();
    let info_tail = [0x2C, 0x02, 0x01, 0x09, 0x06, 0x04, 0x0F, 0x07];
    let cases: Vec<(u8, Vec<u8>, cueing::Message)> = vec![
        (0x00, vec![0x04, 0x00], cueing::Message::SystemStop),
        (
            0x01,
            vec![0x2C, 0x02],
            cueing::Message::Event(cueing::Event::PunchIn(n)),
        ),
        (
            0x02,
            vec![0x2C, 0x02],
            cueing::Message::Event(cueing::Event::PunchOut(n)),
        ),
        (
            0x05,
            vec![0x2C, 0x02],
            cueing::Message::Event(cueing::Event::EventStart(n)),
        ),
        (
            0x06,
            vec![0x2C, 0x02],
            cueing::Message::Event(cueing::Event::EventStop(n)),
        ),
        (
            0x07,
            info_tail.to_vec(),
            cueing::Message::Event(cueing::Event::EventStartWithAdditionalInformation(n, info)),
        ),
        (
            0x08,
            info_tail.to_vec(),
            cueing::Message::Event(cueing::Event::EventStopWithAdditionalInformation(n, info)),
        ),
        (
            0x0B,
            vec![0x2C, 0x02],
            cueing::Message::Event(cueing::Event::CuePoint(n)),
        ),
        (
            0x0C,
            info_tail.to_vec(),
            cueing::Message::Event(cueing::Event::CuePointWithAdditionalInformation(n, info)),
        ),
        (
            0x0E,
            info_tail.to_vec(),
            cueing::Message::Event(cueing::Event::EventName(n, info)),
        ),
    ];
    for (sub, tail, expected) in cases {
        let mut bytes = vec![0xF0, 0x7F, 0x7F, 0x05, sub];
        bytes.extend_from_slice(&tail);
        bytes.push(0xF7);
        assert_eq!(cueing(&bytes), expected, "{sub:02X}");
        assert_eq!(
            framed(Universal::RealTime(RealTime::MidiCueing(expected))),
            bytes,
            "{sub:02X}"
        );
    }
    for reserved in [0x03, 0x04, 0x09, 0x0A, 0x0D, 0x0F] {
        assert_eq!(
            parse(&[0xF0, 0x7F, 0x7F, 0x05, reserved, 0x00, 0x00, 0xF7]),
            universal::Read::Unrecognized,
            "{reserved:02X}"
        );
    }
    // "Event Number = 04 00 = System Stop (all others reserved)".
    for special in [[0x00, 0x00], [0x01, 0x00], [0x04, 0x01]] {
        assert_eq!(
            parse(&[0xF0, 0x7F, 0x7F, 0x05, 0x00, special[0], special[1], 0xF7]),
            universal::Read::Unrecognized
        );
    }
    assert_eq!(
        parse(&[0xF0, 0x7F, 0x7F, 0x05, 0x05, 0x00, 0xF7]),
        universal::Read::Malformed {
            device_id: Recipient::AllCall,
            error: MalformedError::Truncated,
        }
    );
}

mod properties {
    use super::*;
    use proptest::prelude::*;
    use proptest::test_runner::{Config, RngSeed};

    fn number() -> impl Strategy<Value = U14> {
        (0u16..0x4000).prop_map(u14)
    }

    fn info() -> impl Strategy<Value = AdditionalInformation> {
        proptest::collection::vec(0u8..16, 0..=MAX_ADDITIONAL_INFORMATION_NIBBLES).prop_map(
            |nibbles| {
                let nibbles: Vec<U4> = nibbles.into_iter().map(|n| U4::new(n).unwrap()).collect();
                AdditionalInformation::from_nibbles(&nibbles).unwrap()
            },
        )
    }

    fn event() -> impl Strategy<Value = cueing::Event> {
        prop_oneof![
            number().prop_map(cueing::Event::PunchIn),
            number().prop_map(cueing::Event::PunchOut),
            number().prop_map(cueing::Event::EventStart),
            number().prop_map(cueing::Event::EventStop),
            (number(), info())
                .prop_map(|(n, i)| cueing::Event::EventStartWithAdditionalInformation(n, i)),
            (number(), info())
                .prop_map(|(n, i)| cueing::Event::EventStopWithAdditionalInformation(n, i)),
            number().prop_map(cueing::Event::CuePoint),
            (number(), info())
                .prop_map(|(n, i)| cueing::Event::CuePointWithAdditionalInformation(n, i)),
            (number(), info()).prop_map(|(n, i)| cueing::Event::EventName(n, i)),
        ]
    }

    fn cue_time() -> impl Strategy<Value = cueing::SetUpTime> {
        (
            prop::sample::select(mtc::Rate::ALL.to_vec()),
            0u8..24,
            0u8..60,
            0u8..60,
            0u8..24,
            0u8..100,
        )
            .prop_map(|(rate, h, m, s, f, ff)| cueing::SetUpTime {
                time_code: mtc::TimeCode::new(
                    rate,
                    mtc::Labels {
                        hours: h,
                        minutes: m,
                        seconds: s,
                        frames: f,
                    },
                )
                .unwrap(),
                fractional_frames: machine_control::Subframes::new(ff).unwrap(),
            })
    }

    fn action() -> impl Strategy<Value = cueing::SetUpType> {
        prop_oneof![
            prop::sample::select(vec![
                cueing::Special::TimeCodeOffset,
                cueing::Special::EnableEventList,
                cueing::Special::DisableEventList,
                cueing::Special::ClearEventList,
                cueing::Special::SystemStop,
                cueing::Special::EventListRequest,
            ])
            .prop_map(cueing::SetUpType::Special),
            event().prop_map(cueing::SetUpType::Event),
            number().prop_map(cueing::SetUpType::DeletePunchIn),
            number().prop_map(cueing::SetUpType::DeletePunchOut),
            number().prop_map(cueing::SetUpType::DeleteEventStart),
            number().prop_map(cueing::SetUpType::DeleteEventStop),
            number().prop_map(cueing::SetUpType::DeleteCuePoint),
        ]
    }

    proptest! {
        #![proptest_config(Config {
            cases: 512,
            failure_persistence: None,
            rng_seed: RngSeed::Fixed(0x4d54_4300_0001),
            ..Config::default()
        })]

        /// What is written reads back as the same message, to every kind of recipient.
        ///
        /// Spec: rp-004/cueing#3
        #[test]
        fn a_written_set_up_reads_back(time in cue_time(), action in action(), device in 0u8..128) {
            let device_id = Recipient::from(U7::new(device).unwrap());
            let message = Universal::NonRealTime(NonRealTime::MidiTimeCode(cueing::SetUp { time, action }));
            let payload = Addressed { device_id, message }.payload();
            let mut bytes = vec![0xF0];
            bytes.extend(payload.as_slice().iter().map(|b| b.get()));
            bytes.push(0xF7);
            prop_assert_eq!(&bytes[..4], [0xF0, 0x7E, device, 0x04]);
            prop_assert!(bytes[4] <= 0x0E);
            prop_assert_eq!(parse(&bytes), universal::Read::Universal(Addressed { device_id, message }));
        }

        /// The same of the Real Time form.
        ///
        /// Spec: rp-004/cueing#4
        #[test]
        fn a_written_cueing_message_reads_back(event in event(), stop in any::<bool>(), device in 0u8..128) {
            let device_id = Recipient::from(U7::new(device).unwrap());
            let message = Universal::RealTime(RealTime::MidiCueing(if stop { cueing::Message::SystemStop } else { cueing::Message::Event(event) }));
            let payload = Addressed { device_id, message }.payload();
            let mut bytes = vec![0xF0];
            bytes.extend(payload.as_slice().iter().map(|b| b.get()));
            bytes.push(0xF7);
            prop_assert_eq!(&bytes[..4], [0xF0, 0x7F, device, 0x05]);
            prop_assert!(bytes[4] <= 0x0E);
            prop_assert_eq!(parse(&bytes), universal::Read::Universal(Addressed { device_id, message }));
        }
    }
}

/// The text of an Event Name is its bytes as sent: CR LF, a bare CR and a bare LF stay three
/// different things.
/// Spec: rp-004/cue#15
#[test]
fn an_event_name_keeps_its_line_ends_apart() {
    let text = b"a\r\nb\rc\nd";
    let name = AdditionalInformation::from_data(text).unwrap();
    let expected = cueing::SetUp {
        time: time(),
        action: cueing::SetUpType::Event(cueing::Event::EventName(u14(300), name)),
    };
    let tail: Vec<u8> = [0x2C, 0x02]
        .into_iter()
        .chain(text.iter().flat_map(|byte| [byte & 0x0F, byte >> 4]))
        .collect();
    let bytes = set_up_bytes(0x0E, &tail);
    assert_eq!(
        framed(Universal::NonRealTime(NonRealTime::MidiTimeCode(expected))),
        bytes.as_slice()
    );
    let cueing::SetUpType::Event(cueing::Event::EventName(_, read)) = set_up(&bytes).action else {
        panic!("not an Event Name");
    };
    assert_eq!(read.data().collect::<Vec<_>>(), text);
}
