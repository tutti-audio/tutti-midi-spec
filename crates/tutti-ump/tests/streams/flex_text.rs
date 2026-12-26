//! The Flex text writers (M2-104 section 7.5.9: Complete for up to 12 bytes,
//! else Start, Continue, End, the last padded with zeros), and what each
//! entry point holds a message to.

use core::str::FromStr;
use tutti_midi1::MidiChannel;
use tutti_ump::Form;
use tutti_ump::assembler::Step;
use tutti_ump::flex;
use tutti_ump::flex::{
    Data, EntryError, Iso8601Date, Language, ListEntry, Lyric, MetadataStatus, MetadataText,
    PerformanceStatus, PerformanceText, Status, Syllable, SyllableBody, SyllableEnd, TextAssembler,
};
use tutti_ump::unicode::BoundedText;
use tutti_ump::unicode::BoundedTextError;
use tutti_ump::{Group, Message, Ump};

type Text = BoundedText<0, { flex::TEXT_MAX_LEN }>;

fn text(s: &str) -> Text {
    Text::from_str(s).unwrap()
}

fn packets(s: &str) -> Vec<(Form, [u8; 12])> {
    MetadataText::ComposerName(text(s))
        .packets(Group::new(3).unwrap(), flex::Address::Group)
        .map(|ump| {
            let Ok(Message::FlexData(group, Data::MetadataText(packet))) = ump.decode() else {
                panic!("not Metadata Text");
            };
            assert_eq!(group, Group::new(3).unwrap());
            assert_eq!(packet.address, flex::Address::Group);
            assert_eq!(packet.status, MetadataStatus::ComposerName);
            (packet.form, packet.bytes)
        })
        .collect()
}

/// Spec: m2-104/7.5.1#2
#[test]
fn twelve_bytes_are_one_complete_packet() {
    assert_eq!(
        packets("twelve bytes"),
        [(Form::Complete, *b"twelve bytes")]
    );
}

#[test]
fn an_empty_text_is_one_complete_packet_of_zeros() {
    assert_eq!(packets(""), [(Form::Complete, [0; 12])]);
}

/// Spec: m2-104/7.5.1#2, m2-104/7.5.1#3
#[test]
fn a_long_text_is_start_continue_end() {
    let got = packets("0123456789ab0123456789abXYZ");
    assert_eq!(got.len(), 3);
    assert_eq!(got[0], (Form::Start, *b"0123456789ab"));
    assert_eq!(got[1], (Form::Continue, *b"0123456789ab"));
    assert_eq!(got[2].0, Form::End);
}

/// Spec: m2-104/7.5.9#2
#[test]
fn the_last_packet_is_padded_with_zeros() {
    let got = packets("0123456789abXYZ");
    assert_eq!(got[1], (Form::End, *b"XYZ\0\0\0\0\0\0\0\0\0"));
}

#[test]
fn the_length_is_exact() {
    for (s, n) in [
        ("", 1),
        ("a", 1),
        ("0123456789ab", 1),
        ("0123456789abc", 2),
        ("0123456789ab0123456789ab", 2),
    ] {
        let name = text(s);
        let it =
            MetadataText::ProjectName(name).packets(Group::new(0).unwrap(), flex::Address::Group);
        assert_eq!(it.len(), n, "{s}");
        assert_eq!(it.count(), n, "{s}");
    }
}

/// Zero is the padding, so a text holding one is refused.
#[test]
fn a_nul_is_refused() {
    assert_eq!(Text::from_str("a\0b").err(), Some(BoundedTextError::Nul));
}

/// A writer never starts a Flex text with a byte order mark; U+FEFF inside a
/// text is kept, and an entry or a list that starts with one is refused too.
/// Spec: m2-104/7.5.9#1
#[test]
fn a_leading_byte_order_mark_is_refused_on_the_write_side() {
    assert_eq!(
        Text::from_str("\u{FEFF}a").err(),
        Some(BoundedTextError::Bom)
    );
    assert!(Text::from_str("a\u{FEFF}b").is_ok());
    assert!(ListEntry::from_str("\u{FEFF}a").is_err());
}

/// A Flex Data message has at most 32 packets: a Start, 30 Continue and an
/// End carry the longest text, and one byte more is refused.
/// Spec: m2-104/7.5.1#4
#[test]
fn a_message_has_at_most_32_packets() {
    let longest = "x".repeat(flex::TEXT_MAX_LEN);
    let name = text(&longest);
    let umps =
        MetadataText::ProjectName(name).packets(Group::new(0).unwrap(), flex::Address::Group);
    assert_eq!(umps.len(), 32);
    assert_eq!(
        Text::from_str(&format!("{longest}x")).err(),
        Some(BoundedTextError::TooLong {
            max: flex::TEXT_MAX_LEN
        })
    );
}

type Seen = Vec<(Group, flex::Address, Status, Form)>;

fn seen(packets: impl Iterator<Item = Ump>) -> Seen {
    packets
        .map(|ump| match ump.decode() {
            Ok(Message::FlexData(group, data)) => {
                let packet = data.text().expect("Flex text");
                (group, packet.address, packet.status, packet.form)
            }
            other => panic!("not Flex text: {other:?}"),
        })
        .collect()
}

/// Section 7.5 and 7.5.1: a Flex Data message spans several packets and is
/// addressed to a Channel or to the Group, and the Start, Continue and End
/// framing is the one every message of type 0xD uses: each text kind of both
/// status banks, at either address, is a Start, a Continue and an End, and its
/// packets say the kind and the address they were written with.
/// Spec: m2-104/7.5#1, m2-104/7.5.1#1
#[test]
fn every_text_kind_is_framed_alike_at_a_channel_or_the_group() {
    use MetadataStatus as M;
    use MetadataText as T;
    // 25 bytes (twelve, twelve and one): a date, a syllable and a name at once.
    let s = "2026-11-15T10:30:00+09:00";
    let language = "abcdefgh-abcdefgh-abcdefg";
    let group = Group::new(5).unwrap();
    let syllable = Lyric::Syllable(Syllable {
        body: SyllableBody::from_str(s).unwrap(),
        end: SyllableEnd::None,
    });
    let date = s.parse::<Iso8601Date>().unwrap();
    let language = language.parse::<Language>().unwrap();
    for address in [
        flex::Address::Group,
        flex::Address::Channel(MidiChannel::new(9).unwrap()),
    ] {
        let metadata = |status, value: MetadataText| {
            (
                Status::Metadata(status),
                value.packets(group, address).collect::<Vec<_>>(),
            )
        };
        let performance = |status, value: PerformanceText| {
            (
                Status::Performance(status),
                value.packets(group, address).collect::<Vec<_>>(),
            )
        };
        let mut all = vec![
            metadata(
                M::UnknownMetadataTextEvent,
                T::UnknownMetadataTextEvent(text(s)),
            ),
            metadata(M::CompositionName, T::CompositionName(text(s))),
            metadata(M::CopyrightNotice, T::CopyrightNotice(text(s))),
            metadata(M::ComposerName, T::ComposerName(text(s))),
            metadata(M::LyricistName, T::LyricistName(text(s))),
            metadata(M::ArrangerName, T::ArrangerName(text(s))),
            metadata(M::PublisherName, T::PublisherName(text(s))),
            metadata(M::PrimaryPerformerName, T::PrimaryPerformerName(text(s))),
            metadata(
                M::AccompanyingPerformerName,
                T::AccompanyingPerformerName(text(s)),
            ),
            metadata(
                M::RecordingConcertLocation,
                T::RecordingConcertLocation(text(s)),
            ),
            metadata(M::RecordingConcertDate, T::RecordingConcertDate(date)),
            performance(
                PerformanceStatus::UnknownPerformanceTextEvents,
                PerformanceText::UnknownPerformanceTextEvents(text(s)),
            ),
            performance(
                PerformanceStatus::LyricsLanguage,
                PerformanceText::LyricsLanguage(language),
            ),
            performance(
                PerformanceStatus::RubyLanguage,
                PerformanceText::RubyLanguage(language),
            ),
            performance(PerformanceStatus::Lyrics, PerformanceText::Lyrics(syllable)),
            performance(PerformanceStatus::Ruby, PerformanceText::Ruby(syllable)),
        ];
        if address == flex::Address::Group {
            all.push(metadata(M::ProjectName, T::ProjectName(text(s))));
            all.push(metadata(M::MidiClipName, T::MidiClipName(text(s))));
        }
        for (kind, packets) in all {
            let want: Seen = [Form::Start, Form::Continue, Form::End]
                .into_iter()
                .map(|form| (group, address, kind, form))
                .collect();
            assert_eq!(seen(packets.into_iter()), want, "{kind:?} at {address:?}");
        }
    }
}

/// Table 16: the Project Name and the MIDI Clip Name have their Address field
/// set to 1 (Group): they are addressed to the Group whatever address they are given.
/// Spec: m2-104/7.5.9.1#1, m2-104/7.5.9.1#2
#[test]
fn project_and_clip_names_are_addressed_to_the_group() {
    let group = Group::new(2).unwrap();
    let name = text("Demo");
    assert_eq!(
        seen(
            MetadataText::ProjectName(name)
                .packets(group, flex::Address::Channel(MidiChannel::new(9).unwrap()))
        ),
        [(
            group,
            flex::Address::Group,
            Status::Metadata(MetadataStatus::ProjectName),
            Form::Complete
        )]
    );
    assert_eq!(
        seen(MetadataText::MidiClipName(name).packets(group, flex::Address::Group)),
        [(
            group,
            flex::Address::Group,
            Status::Metadata(MetadataStatus::MidiClipName),
            Form::Complete
        )]
    );
}

/// M2-104 section 7.5.9.1, Multiple Entities/Names: entries in one message
/// are separated by a comma, as in the specification's own example "John
/// Lennon, Paul McCartney"; an entry holding a comma would read as two.
/// Spec: m2-104/7.5.9.1#5, m2-104/7.5.9.1#4
#[test]
fn several_entities_in_one_text_are_separated_by_commas() {
    let list = |entries: &[&str]| {
        let entries: Vec<ListEntry> = entries
            .iter()
            .map(|e| ListEntry::from_str(e).unwrap())
            .collect();
        ListEntry::join(&entries)
    };
    assert_eq!(
        list(&["John Lennon", "Paul McCartney"]).unwrap().as_str(),
        "John Lennon, Paul McCartney"
    );
    assert_eq!(list(&["Solo"]).unwrap().as_str(), "Solo");
    assert_eq!(list(&[]).unwrap().as_str(), "");
    assert_eq!(
        ListEntry::from_str("Lennon, John").err(),
        Some(EntryError::Comma)
    );
    // An empty entry would leave two separators in a row.
    assert_eq!(ListEntry::from_str("").err(), Some(EntryError::Empty));
    // A list past the longest text is refused.
    let long = "x".repeat(200);
    assert_eq!(
        list(&[&long, &long]).err(),
        Some(BoundedTextError::TooLong {
            max: flex::TEXT_MAX_LEN
        })
    );
}

/// M2-104 section 7.5.9.2: the date text is ISO 8601, a date with an optional
/// time: a year, a month, a calendar, ordinal or week date, the last three
/// with a time, a fraction, `24:00` for the end of the day and an offset, in
/// the basic form or the extended one and never both.
/// Spec: m2-104/7.5.9.2#2
#[test]
fn a_recording_date_is_an_iso_8601_date_with_an_optional_time() {
    for good in [
        "2026",
        "2026-11",
        "2026-11-15",
        "20261115",
        "2024-02-29",
        "2026-319",
        "2026319",
        "2024-366",
        "2026-W46",
        "2026W46",
        "2026-W46-7",
        "2026W467",
        "2026-W53",
        "2020-W53",
        "2000-02-29",
        "2026-11-15T10",
        "2026-11-15T10:30",
        "2026-11-15T10:30:00",
        "2026-11-15T10:30:00.25Z",
        "2026-11-15T10,5Z",
        "2026-11-15T10:30:00+09:00",
        "2026-11-15T10:30:00-05:30",
        "2026-11-15T10:30:00+09",
        "20261115T103000Z",
        "20261115T103000+0900",
        "2026-11-15T23:59:60Z",
        "2026-11-15T24:00",
        "2026-11-15T24:00:00.000Z",
        "2026-319T10:30:00+09:00",
        "2026-W46-7T10:30Z",
        "2026W467T1030Z",
    ] {
        assert!(good.parse::<Iso8601Date>().is_ok(), "{good}");
        assert_eq!(good.parse::<Iso8601Date>().unwrap().as_str(), good);
    }
    for bad in [
        "",
        "202",
        "20260",
        "11/15/2026",
        "15 Nov 2026",
        "2026-13",
        "2026-00",
        "2026-00-10",
        "2026-13-01",
        "2026-11-31",
        "2025-02-29",
        "2100-02-29",
        "2026-1115",
        "2026-11-5",
        "2026-000",
        "2026-366",
        "2026-W00",
        "2026-W54",
        "2025-W53",
        "2026-W46-0",
        "2026-W46-8",
        "2026W46-7",
        "2026-W467",
        "2026-11T10",
        "2026T10",
        "2026-W46T10",
        "2026-11-15 10:30",
        "2026-11-15T",
        "2026-11-15T25",
        "2026-11-15T24:01",
        "2026-11-15T24:00:00.5",
        "2026-11-15T10:60",
        "2026-11-15T10:30:61",
        "2026-11-15T10:30:00+9",
        "2026-11-15T10:30:00Zulu",
        "2026-11-15T10:30:00.",
        "2026-11-15T1030",
        "20261115T10:30",
        "2026-11-15T10:30:00+0900",
        "20261115T103000+09:00",
        "2026-11-15+09:00",
    ] {
        assert!(bad.parse::<Iso8601Date>().is_err(), "{bad:?}");
    }
}

/// A parsed date reads back, over the wire, as the text it was parsed from.
#[test]
fn a_recording_date_keeps_its_text() {
    let written = "2026-11-15T10:30:00+09:00";
    let date = written.parse::<Iso8601Date>().unwrap();
    let mut assembler = TextAssembler::<_, 64>::new(vec![0; 64], 1).unwrap();
    let mut read = None;
    for ump in MetadataText::RecordingConcertDate(date)
        .packets(Group::new(0).unwrap(), flex::Address::Group)
    {
        if let Step::Complete(t) = assembler.push(ump) {
            read = Some(t.text.to_owned());
        }
    }
    assert_eq!(read.as_deref(), Some(written));
}

/// A Recording/Concert Date is text in the common format (M2-104 section
/// 7.5.9.2): status bank 1, status 0x0B, Complete for up to 12 bytes, else
/// Start, Continue and End with the bytes after the end zero.
/// Spec: m2-104/7.5.9.2#1
#[test]
fn a_recording_date_is_common_format_text() {
    let words = |date: &str| -> Vec<[u32; 4]> {
        let date = date.parse::<Iso8601Date>().unwrap();
        MetadataText::RecordingConcertDate(date)
            .packets(Group::new(0).unwrap(), flex::Address::Group)
            .map(<[u32; 4]>::from)
            .collect()
    };
    assert_eq!(
        words("2026-11-15"),
        [[0xD010_010B, 0x3230_3236, 0x2D31_312D, 0x3135_0000]]
    );
    assert_eq!(
        words("2026-11-15T10:30:00+09:00"),
        [
            [0xD050_010B, 0x3230_3236, 0x2D31_312D, 0x3135_5431],
            [0xD090_010B, 0x303A_3330, 0x3A30_302B, 0x3039_3A30],
            [0xD0D0_010B, 0x3000_0000, 0, 0],
        ]
    );
}

/// A text newtype shows and borrows the text it holds.
#[test]
fn the_text_newtypes_display_and_borrow_their_text() {
    let entry = ListEntry::from_str("John Lennon").unwrap();
    assert_eq!(
        (entry.to_string(), entry.as_ref()),
        ("John Lennon".into(), "John Lennon")
    );
    let date = "2026-11-15".parse::<Iso8601Date>().unwrap();
    assert_eq!(
        (date.to_string(), date.as_ref()),
        ("2026-11-15".into(), "2026-11-15")
    );
    let body = SyllableBody::from_str("la").unwrap();
    assert_eq!((body.to_string(), body.as_ref()), ("la".into(), "la"));
}

/// M2-104 7.5.9.1: an entry is text with no comma and is not empty; 7.5.10: a syllable holds no
/// space, carriage return or line feed (and may be empty); 7.5.9.2: a date is ISO 8601. Each
/// `new` answers a good text with the value and a bad one with `None`.
#[test]
fn the_flex_text_types_build_from_a_str_with_new() {
    assert_eq!(
        ListEntry::new("John Lennon").unwrap().as_ref() as &str,
        "John Lennon"
    );
    for bad in ["", "a, b", "a\0"] {
        assert!(ListEntry::new(bad).is_err(), "{bad:?}");
    }
    assert_eq!(SyllableBody::new("la").unwrap().as_str(), "la");
    assert_eq!(SyllableBody::new("").unwrap().as_str(), "");
    for bad in ["a b", "a\r", "a\n", "a\0"] {
        assert!(SyllableBody::new(bad).is_err(), "{bad:?}");
    }
    assert_eq!(
        Iso8601Date::new("2026-11-15").unwrap().as_str(),
        "2026-11-15"
    );
    for bad in ["11/15/2026", "2026-13", ""] {
        assert!(Iso8601Date::new(bad).is_err(), "{bad:?}");
    }
}

/// M2-104 section 7.5.11: a language message holds a BCP 47 identifier, which
/// is ASCII: subtags of one to eight letters or digits joined by hyphens.
/// Spec: m2-104/7.5.11#1
#[test]
fn a_language_is_a_bcp_47_shape() {
    for good in ["en", "ja-JP", "zh-Hant-TW", "x-private", "de-1996"] {
        assert!(good.parse::<Language>().is_ok(), "{good}");
    }
    for bad in [
        "",
        "-",
        "en-",
        "-en",
        "en_US",
        "日本語",
        "abcdefghi",
        "en US",
    ] {
        assert!(bad.parse::<Language>().is_err(), "{bad:?}");
    }
}
