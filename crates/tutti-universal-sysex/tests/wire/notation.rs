//! notation_information::Message Information (M1 pp.54 to 56): the Bar Number and the Time Signature.

use tutti_music::TimeSignature;
use tutti_ump::sysex7;
use tutti_universal_sysex::notation_information;
use tutti_universal_sysex::notation_information::{
    BarNumber, CountInBar, MAX_ADDITIONAL_PAIRS, MeterPair, SongBar,
};
use tutti_universal_sysex::universal;
use tutti_universal_sysex::universal::RealTime;
use tutti_universal_sysex::{Addressed, Recipient, Universal, read};

use tutti_midi1::{U7, U14};

fn parse(bytes: &[u8]) -> universal::Read {
    read(sysex7::Message::try_from(bytes).expect("a framed message"))
}

fn message(bytes: &[u8]) -> (Recipient, notation_information::Message) {
    match parse(bytes) {
        universal::Read::Universal(Addressed {
            device_id,
            message: Universal::RealTime(RealTime::NotationInformation(message)),
        }) => (device_id, message),
        other => panic!("{other:02X?}"),
    }
}

fn framed(device_id: Recipient, message: notation_information::Message) -> Vec<u8> {
    let payload = Addressed {
        device_id,
        message: Universal::RealTime(RealTime::NotationInformation(message)),
    }
    .payload();
    let mut bytes = vec![0xF0];
    bytes.extend(payload.as_slice().iter().map(|b| b.get()));
    bytes.push(0xF7);
    bytes
}

fn u7(raw: u8) -> U7 {
    U7::new(raw).unwrap()
}

fn pair(numerator: u8, denominator: u8) -> MeterPair {
    MeterPair {
        numerator: u7(numerator),
        denominator: u7(denominator),
    }
}

/// M1 p.54: `F0 7F <device ID> 03 01 aa aa F7`, `aa aa` LSB first: `00 40` is not running,
/// `01 40` to `00 00` the count-in (`00 00` its last bar), `01 00` to `7E 3F` the bars of the
/// song and `7F 3F` running with the bar unknown.
///
/// Spec: m1/p.54#1
#[test]
fn the_bar_number_has_its_four_ranges() {
    let bar = |lsb: u8, msb: u8| {
        let bytes = [0xF0, 0x7F, 0x7F, 0x03, 0x01, lsb, msb, 0xF7];
        let (device_id, notation_information::Message::BarNumber(bar)) = message(&bytes) else {
            panic!()
        };
        assert_eq!(device_id, Recipient::AllCall);
        assert_eq!(
            framed(device_id, notation_information::Message::BarNumber(bar)),
            bytes
        );
        bar
    };
    assert_eq!(bar(0x00, 0x40), BarNumber::NotRunning);
    // `01 40` is the first number above the "not running" one: 8191 bars before the last.
    assert_eq!(
        bar(0x01, 0x40),
        BarNumber::CountIn(CountInBar::new(8191).unwrap())
    );
    assert_eq!(
        bar(0x7F, 0x7F),
        BarNumber::CountIn(CountInBar::new(1).unwrap())
    );
    assert_eq!(
        bar(0x00, 0x00),
        BarNumber::CountIn(CountInBar::new(0).unwrap())
    );
    assert_eq!(bar(0x01, 0x00), BarNumber::Song(SongBar::new(1).unwrap()));
    assert_eq!(
        bar(0x7E, 0x3F),
        BarNumber::Song(SongBar::new(8190).unwrap())
    );
    assert_eq!(bar(0x7F, 0x3F), BarNumber::Unknown);
    // The raw field of each is the one the table gives.
    assert_eq!(BarNumber::NotRunning.raw(), U14::new(0x2000).unwrap());
    assert_eq!(BarNumber::Unknown.raw(), U14::new(0x1FFF).unwrap());
    assert!(CountInBar::new(8192).is_none());
    assert!(SongBar::new(0).is_none());
    assert!(SongBar::new(8191).is_none());
    // Every 14-bit field is a bar number, and writes back as itself.
    for raw in 0..0x4000u16 {
        let raw = U14::new(raw).unwrap();
        assert_eq!(BarNumber::from(raw).raw(), raw);
    }
}

fn signature(
    meter: MeterPair,
    clocks: u8,
    thirty_seconds: u8,
) -> notation_information::TimeSignature {
    notation_information::TimeSignature::new(meter)
        .with_clocks_per_click(u7(clocks))
        .with_thirty_seconds_per_quarter(u7(thirty_seconds))
}

/// The two rows of the table that carry a time signature, by their message constructor.
type Row = fn(notation_information::TimeSignature) -> notation_information::Message;
const IMMEDIATE: Row = notation_information::Message::TimeSignatureImmediate;
const DELAYED: Row = notation_information::Message::TimeSignatureDelayed;

/// M1 p.54: `F0 7F <device id> 03 02 ln nn dd cc bb F7` (immediate) and `03 42` (delayed), `ln`
/// the number of data bytes to follow: 4. 6/8 is `nn = 6`, `dd = 3` (2^-3), a click every dotted
/// quarter (36 clocks) and 8 32nd notes in a quarter note.
///
/// Spec: m1/p.54#2, m1/notation/click-and-32nds
#[test]
fn a_time_signature_is_immediate_or_delayed_by_bit_6_of_the_sub_id() {
    for (sub, row) in [(0x02, IMMEDIATE), (0x42, DELAYED)] {
        let bytes = [
            0xF0, 0x7F, 0x7F, 0x03, sub, 0x04, 0x06, 0x03, 0x24, 0x08, 0xF7,
        ];
        let (device_id, heard) = message(&bytes);
        assert_eq!(heard, row(signature(pair(6, 3), 36, 8)));
        assert_eq!(framed(device_id, heard), bytes);
    }
}

/// M1 p.55: "the additional data must always be in pairs ... ln = 4 if there are no additional
/// time signatures. It is incremented by multiples of 2": a bar of 3/4 and 2/8 is `ln = 6`.
///
/// Spec: m1/p.55#1
#[test]
fn a_compound_signature_adds_pairs_and_lengthens_ln_by_two_each() {
    let bytes = [
        0xF0, 0x7F, 0x01, 0x03, 0x42, 0x06, 0x03, 0x02, 0x18, 0x08, 0x02, 0x03, 0xF7,
    ];
    let (device_id, heard) = message(&bytes);
    let expected = signature(pair(3, 2), 24, 8)
        .with_additional_pair(pair(2, 3))
        .unwrap();
    assert_eq!(heard, DELAYED(expected));
    let notation_information::Message::TimeSignatureDelayed(read) = heard else {
        panic!()
    };
    assert_eq!(read.additional(), [pair(2, 3)]);
    assert_eq!(framed(device_id, heard), bytes);
    // The most `ln` a data byte holds is 126: 61 further pairs.
    let mut longest = signature(pair(4, 2), 24, 8);
    for _ in 0..MAX_ADDITIONAL_PAIRS {
        longest = longest.with_additional_pair(pair(1, 2)).unwrap();
    }
    assert!(longest.with_additional_pair(pair(1, 2)).is_none());
    let bytes = framed(Recipient::AllCall, IMMEDIATE(longest));
    assert_eq!(bytes[5], 126);
    assert_eq!(message(&bytes).1, IMMEDIATE(longest));
}

/// M1 p.55: `ln` is 4 plus pairs and counts the bytes that follow it; any other length is
/// malformed, and a sub-ID#2 the table does not list is not read.
///
/// Spec: m1/p.55#2
#[test]
fn a_time_signature_whose_length_disagrees_is_malformed() {
    for bytes in [
        // `ln` odd, below 4, short of its bytes, past its bytes.
        &[
            0xF0, 0x7F, 0x7F, 0x03, 0x02, 0x05, 0x06, 0x03, 0x24, 0x08, 0x01, 0xF7,
        ][..],
        &[0xF0, 0x7F, 0x7F, 0x03, 0x02, 0x02, 0x06, 0x03, 0xF7],
        &[
            0xF0, 0x7F, 0x7F, 0x03, 0x02, 0x06, 0x06, 0x03, 0x24, 0x08, 0xF7,
        ],
        &[
            0xF0, 0x7F, 0x7F, 0x03, 0x02, 0x04, 0x06, 0x03, 0x24, 0x08, 0x02, 0x03, 0xF7,
        ],
        &[0xF0, 0x7F, 0x7F, 0x03, 0x01, 0x00, 0xF7],
        &[0xF0, 0x7F, 0x7F, 0x03, 0x01, 0x00, 0x40, 0x00, 0xF7],
        &[0xF0, 0x7F, 0x7F, 0x03, 0xF7],
    ] {
        assert!(
            matches!(
                parse(bytes),
                universal::Read::Malformed {
                    device_id: Recipient::AllCall,
                    ..
                }
            ),
            "{bytes:02X?}"
        );
    }
    for bytes in [
        &[0xF0, 0x7F, 0x7F, 0x03, 0x03, 0x00, 0xF7][..],
        &[
            0xF0, 0x7F, 0x7F, 0x03, 0x22, 0x04, 0x06, 0x03, 0x24, 0x08, 0xF7,
        ],
    ] {
        assert_eq!(parse(bytes), universal::Read::Unrecognized, "{bytes:02X?}");
    }
}

/// A pair is a numerator and a denominator given as a negative power of 2 (M1 p.55). It converts
/// to [`TimeSignature`] where that type has one (the wire allows more), and the other way always.
///
/// Spec: m1/p.54#3
#[test]
fn a_pair_is_a_time_signature_where_the_range_allows() {
    assert_eq!(
        TimeSignature::try_from(pair(6, 3)),
        Ok(TimeSignature::from_numbers(6, 8).unwrap())
    );
    assert_eq!(
        TimeSignature::try_from(pair(4, 0)),
        Ok(TimeSignature::from_numbers(4, 1).unwrap())
    );
    assert_eq!(
        TimeSignature::try_from(pair(64, 6)),
        Ok(TimeSignature::from_numbers(64, 64).unwrap())
    );
    for refused in [pair(0, 2), pair(65, 2), pair(4, 7), pair(4, 127)] {
        assert_eq!(
            TimeSignature::try_from(refused),
            Err(tutti_universal_sysex::notation_information::UnsupportedMeter(refused))
        );
    }
    let seven_eight = TimeSignature::from_numbers(7, 8).unwrap();
    assert_eq!(MeterPair::from(seven_eight), pair(7, 3));
    assert_eq!(
        TimeSignature::try_from(MeterPair::from(seven_eight)),
        Ok(seven_eight)
    );
}

mod properties {
    use super::*;
    use proptest::prelude::*;
    use proptest::test_runner::{Config, RngSeed};

    fn message() -> impl Strategy<Value = notation_information::Message> {
        let pair = || (0u8..128, 0u8..128).prop_map(|(n, d)| super::pair(n, d));
        prop_oneof![
            (0u16..0x4000).prop_map(|raw| notation_information::Message::BarNumber(
                BarNumber::from(U14::new(raw).unwrap())
            )),
            (
                prop::sample::select(vec![IMMEDIATE, DELAYED]),
                pair(),
                (0u8..128, 0u8..128),
                proptest::collection::vec(pair(), 0..=MAX_ADDITIONAL_PAIRS),
            )
                .prop_map(|(row, meter, (clocks, thirty_seconds), more)| {
                    let base = signature(meter, clocks, thirty_seconds);
                    row(more
                        .into_iter()
                        .fold(base, |sig, p| sig.with_additional_pair(p).unwrap()))
                }),
        ]
    }

    proptest! {
        #![proptest_config(Config {
            cases: 512,
            failure_persistence: None,
            rng_seed: RngSeed::Fixed(0x4e4f_5400_0001),
            ..Config::default()
        })]

        /// What is written reads back as the same message, to every kind of recipient.
        ///
        /// Spec: m1/p.34#4
        #[test]
        fn a_written_message_reads_back(message in message(), device in 0u8..128) {
            let device_id = Recipient::from(u7(device));
            let bytes = framed(device_id, message);
            prop_assert_eq!(&bytes[..4], [0xF0, 0x7F, device, 0x03]);
            prop_assert!(matches!(bytes[4], 0x01 | 0x02 | 0x42));
            prop_assert_eq!(parse(&bytes), universal::Read::Universal(Addressed {
                device_id,
                message: Universal::RealTime(RealTime::NotationInformation(message)),
            }));
        }
    }
}

mod tracker {
    use tutti_midi1::U7;
    use tutti_universal_sysex::notation_information::{
        BarNumber, Change, Message, MeterPair, TimeSignature, Tracker,
    };

    fn signature(numerator: u8) -> TimeSignature {
        let meter = MeterPair {
            numerator: U7::new(numerator).unwrap(),
            denominator: U7::new(2).unwrap(),
        };
        TimeSignature::new(meter)
    }

    fn after(tracker: &mut Tracker, message: Option<Message>) -> Vec<Change> {
        let mut changes = Vec::new();
        match message {
            Some(message) => tracker.receive(message, &mut changes),
            None => tracker.receive_clock(&mut changes),
        }
        changes
    }

    /// M1 p.54: a bar past the largest number goes as running with the number not known.
    ///
    /// Spec: m1/notation/count-past-8k
    #[test]
    fn a_bar_past_the_last_number_is_unknown() {
        assert_eq!(BarNumber::from_bar(8191), BarNumber::Unknown);
        assert_eq!(BarNumber::from_bar(8191).raw().get(), 0x1FFF);
        assert_eq!(BarNumber::from_bar(u32::MAX), BarNumber::Unknown);
        assert_eq!(BarNumber::from_bar(8190).raw().get(), 8190);
    }

    /// M1 pp.54-55: a Bar Marker takes effect at the next clock, an immediate signature at the
    /// next clock when clocked, a delayed one at the next Bar Marker.
    ///
    /// Spec: m1/notation/bar-at-next-clock, m1/notation/immediate, m1/notation/delayed
    #[test]
    fn changes_take_effect_at_their_place() {
        let mut tracker = Tracker::new();
        let immediate = |n| Some(Message::TimeSignatureImmediate(signature(n)));
        let now = Change::TimeSignature(signature(3));
        assert_eq!(after(&mut tracker, immediate(3)), [now]);
        assert_eq!(after(&mut tracker, None), []);
        assert_eq!(after(&mut tracker, immediate(5)), []);
        assert_eq!(
            after(&mut tracker, None),
            [Change::TimeSignature(signature(5))]
        );
        let delayed = Message::TimeSignatureDelayed(signature(7));
        assert_eq!(after(&mut tracker, Some(delayed)), []);
        assert_eq!(after(&mut tracker, None), []);
        let bar = BarNumber::from_bar(9);
        assert_eq!(after(&mut tracker, Some(Message::BarNumber(bar))), []);
        assert_eq!(
            after(&mut tracker, None),
            [Change::TimeSignature(signature(7)), Change::Bar(bar)]
        );
    }

    /// M1 p.54: with time code and no clocks, a Bar Marker takes effect at the next Quarter Frame.
    ///
    /// Spec: m1/notation/bar-at-next-quarter-frame
    #[test]
    fn without_clocks_a_quarter_frame_places_the_bar() {
        let mut tracker = Tracker::new();
        let bar = BarNumber::from_bar(2);
        let mut changes = Vec::new();
        tracker.receive(Message::BarNumber(bar), &mut changes);
        tracker.receive_quarter_frame(&mut changes);
        assert_eq!(changes, [Change::Bar(bar)]);
        // With clocks running, Quarter Frames place nothing.
        tracker.receive_clock(&mut changes);
        changes.clear();
        tracker.receive(Message::BarNumber(bar), &mut changes);
        tracker.receive_quarter_frame(&mut changes);
        assert!(changes.is_empty());
        tracker.end_clocks();
        tracker.receive_quarter_frame(&mut changes);
        assert_eq!(changes, [Change::Bar(bar)]);
    }
}
