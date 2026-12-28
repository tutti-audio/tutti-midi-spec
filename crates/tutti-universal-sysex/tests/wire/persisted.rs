//! The values a project saves read back through their checks: what is written
//! reads back equal, and a document that names no value is refused with its text.

use tutti_midi_set::Set;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_music::SmpteFrameRate;
use tutti_universal_sysex::mtc;
use tutti_universal_sysex::tuning;
use tutti_universal_sysex::tuning::{KeyChange, KeyChanges, KeyTable, Offsets};
use tutti_universal_sysex::{DeviceId, Recipient};

fn round_trip<T>(value: &T) -> T
where
    T: serde::Serialize + serde::de::DeserializeOwned,
{
    serde_json::from_str(&serde_json::to_string(value).unwrap()).unwrap()
}

/// **An MTC time code reads back through the label ranges of its rate**: a
/// frame label below the rate's count reads back as written, one at the count is
/// refused.
///
/// Spec: rp-004/mtc#6
#[test]
fn an_mtc_time_code_reads_back_only_when_its_labels_are_in_range_for_its_rate() {
    for rate in mtc::Rate::ALL {
        let labels = SmpteFrameRate::from(rate).labels_per_second();
        let at = mtc::TimeCode::new(
            rate,
            mtc::Labels {
                hours: 1,
                minutes: 2,
                seconds: 3,
                frames: u8::try_from(labels - 1).unwrap(),
            },
        )
        .unwrap();
        assert_eq!(round_trip(&at), at);
        let mut json = serde_json::to_value(at).unwrap();
        json["frames"] = labels.into();
        assert!(
            serde_json::from_value::<mtc::TimeCode>(json).is_err(),
            "{rate:?}"
        );
    }
}

/// The four numbers of a position save by name, and read back as written: no rate is stated,
/// so none is checked against them.
#[test]
fn the_labels_of_a_position_read_back_by_name() {
    let labels = mtc::Labels {
        hours: 1,
        minutes: 2,
        seconds: 3,
        frames: 29,
    };
    let json = r#"{"hours":1,"minutes":2,"seconds":3,"frames":29}"#;
    assert_eq!(serde_json::to_string(&labels).unwrap(), json);
    assert_eq!(round_trip(&labels), labels);
    assert!(serde_json::from_str::<mtc::Labels>(r#"{"hours":1}"#).is_err());
}

/// **Who a message is for** saves as every device or one number, and `7F`, which is no device's
/// number, does not read back as one.
///
/// Spec: rp-002/2.2#1
#[test]
fn a_recipient_reads_back_as_every_device_or_one() {
    let one = Recipient::Device(DeviceId::new(0x7E).unwrap());
    for (recipient, json) in [
        (Recipient::AllCall, r#""AllCall""#),
        (one, r#"{"Device":126}"#),
    ] {
        assert_eq!(serde_json::to_string(&recipient).unwrap(), json);
        assert_eq!(round_trip(&recipient), recipient);
    }
    assert!(serde_json::from_str::<Recipient>(r#"{"Device":127}"#).is_err());
}

/// **A key table is exactly 128 words and a change list at most 127 (MTS)**: a
/// document with another count names no message.
///
/// Spec: mts/tuning#1
#[test]
fn a_key_table_and_a_change_list_read_back_only_at_their_wire_counts() {
    let table = KeyTable::equal_temperament();
    assert_eq!(round_trip(&table), table);
    for len in [0usize, 127, 129] {
        let words = vec![tuning::FrequencyData::NO_CHANGE; len];
        let json = serde_json::to_value(&words).unwrap();
        let refused = serde_json::from_value::<KeyTable>(json).unwrap_err();
        assert!(refused.to_string().contains("128"), "{len}: {refused}");
        assert!(
            refused.to_string().contains(&len.to_string()),
            "{len}: {refused}"
        );
    }

    let words = vec![tuning::FrequencyData::NO_CHANGE; 5];
    assert_eq!(
        KeyTable::try_from(words).unwrap_err(),
        tuning::ListError::KeyTable { count: 5 }
    );

    let change = KeyChange {
        key: NoteNumber::new(60).unwrap(),
        frequency: tuning::FrequencyData::from_parts(U7::new(61).unwrap(), U14::new(8192).unwrap()),
    };
    let mut changes = KeyChanges::new();
    assert_eq!(changes.push_within_capacity(change), Ok(()));
    assert_eq!(round_trip(&changes), changes);
    let too_many = serde_json::to_value(vec![change; 128]).unwrap();
    let refused = serde_json::from_value::<KeyChanges>(too_many).unwrap_err();
    assert!(refused.to_string().contains("127"), "{refused}");
    assert_eq!(
        KeyChanges::try_from(vec![change; 128]).unwrap_err(),
        tuning::ListError::KeyChanges { count: 128 }
    );
}

/// A frequency word is 21 bits, and the small tuning values keep their bits.
///
/// Spec: mts/frequency-data#6
#[test]
fn the_tuning_values_read_back_and_a_frequency_above_21_bits_is_refused() {
    let word = tuning::FrequencyData::from_parts(U7::new(69).unwrap(), U14::new(1).unwrap());
    assert_eq!(round_trip(&word), word);
    assert!(serde_json::from_value::<tuning::FrequencyData>(0x1F_FFFFu32.into()).is_ok());
    assert!(serde_json::from_value::<tuning::FrequencyData>(0x20_0000u32.into()).is_err());

    let mask = Set::<MidiChannel>::new(0x8001).unwrap();
    assert_eq!(round_trip(&mask), mask);
    assert_eq!(serde_json::to_string(&mask).unwrap(), "32769");
    let name = tuning::Name::new([U7::new(0x41).unwrap(); 16]);
    assert_eq!(round_trip(&name), name);
    let one = Offsets::<U7>::ZERO;
    assert_eq!(round_trip(&one), one);
    let two = Offsets([U14::new(0x2000).unwrap(); 12]);
    assert_eq!(round_trip(&two), two);
}

/// A tuning store's capacity saves by name as its two counts: a count outside 1 to 128 names no
/// capacity, and a count left out is the default's.
#[test]
fn a_tuning_capacity_reads_back_through_its_counts() {
    let count = |n| tuning::Count::new(n).unwrap();
    let capacity = tuning::Capacity::new(count(3), count(64));
    let json = r#"{"banks":3,"programs":64}"#;
    assert_eq!(serde_json::to_string(&capacity).unwrap(), json);
    assert_eq!(round_trip(&capacity), capacity);
    for (json, expected) in [
        ("{}", tuning::Capacity::DEFAULT),
        (
            r#"{"banks":2}"#,
            tuning::Capacity::new(count(2), count(128)),
        ),
        (
            r#"{"programs":1}"#,
            tuning::Capacity::new(count(1), count(1)),
        ),
    ] {
        let read: tuning::Capacity = serde_json::from_str(json).unwrap();
        assert_eq!(read, expected, "{json}");
    }
    for bad in [r#"{"banks":0}"#, r#"{"banks":129}"#, r#"{"programs":0}"#] {
        let refused = serde_json::from_str::<tuning::Capacity>(bad).unwrap_err();
        assert!(refused.to_string().contains("1..=128"), "{bad}: {refused}");
    }
}
