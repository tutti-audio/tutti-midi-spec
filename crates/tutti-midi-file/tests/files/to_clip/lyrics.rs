//! Lyric events as Lyric and Ruby Data: RP-017 (SMF Lyric Meta Event
//! Definition) and RP-026 (SMF Language and Display Extensions) say what the
//! SMF text means, M2-104 sections 7.5.10 and 7.5.12 what the messages hold.

use super::*;
use tutti_midi_file::smf::to_clip::{LyricChange, Output, Reason};
use tutti_ump::flex::{MetadataStatus, PerformanceStatus, Status};

const LYRIC: Status = Status::Performance(PerformanceStatus::Lyrics);
const RUBY: Status = Status::Performance(PerformanceStatus::Ruby);
const TITLE: Status = Status::Metadata(MetadataStatus::CompositionName);
const COMPOSER: Status = Status::Metadata(MetadataStatus::ComposerName);
const LYRICIST: Status = Status::Metadata(MetadataStatus::LyricistName);
const PERFORMER: Status = Status::Metadata(MetadataStatus::PrimaryPerformerName);

/// A file of lyric events at the given ticks, their data the given bytes.
fn convert_at<B: AsRef<[u8]>>(events: impl IntoIterator<Item = (u64, B)>) -> Output {
    let events = events
        .into_iter()
        .map(|(tick, bytes)| {
            let event = meta::Event::Text(smf::meta::TextEvent {
                text_type: TextType::Lyric,
                bytes: bytes.as_ref().to_vec().into(),
            });
            (tick, Event::Meta(event))
        })
        .collect();
    format0(events).to_clip().unwrap()
}

/// As [`convert_at`], an event every 10 ticks.
fn convert<B: AsRef<[u8]>>(events: impl IntoIterator<Item = B>) -> Output {
    convert_at((0u64..).step_by(10).zip(events))
}

/// The text messages of a clip, each put together from its packets: M2-104
/// section 7.5.9 zero-fills the last.
fn messages(clip: &Clip) -> Vec<(u64, Status, String)> {
    let mut open: Vec<u8> = Vec::new();
    let mut out = Vec::new();
    for (tick, ump) in events_of(clip) {
        let Ok(Message::FlexData(_, data)) = ump.decode() else {
            continue;
        };
        let (status, form, bytes) = match data {
            Data::PerformanceText(p) => (Status::Performance(p.status), p.form, p.bytes),
            Data::MetadataText(p) => (Status::Metadata(p.status), p.form, p.bytes),
            _ => continue,
        };
        open.extend(bytes.iter().take_while(|&&b| b != 0));
        if matches!(form, Form::Complete | Form::End) {
            let text = String::from_utf8(core::mem::take(&mut open)).unwrap();
            out.push((tick.get(), status, text));
        }
    }
    out
}

/// The kind and text of each message.
fn texts(done: &Output) -> Vec<(Status, String)> {
    messages(&done.clip)
        .into_iter()
        .map(|(_, status, text)| (status, text))
        .collect()
}

fn of(status: Status, texts: &[&str]) -> Vec<(Status, String)> {
    texts.iter().map(|&t| (status, t.to_owned())).collect()
}

fn lyrics<B: AsRef<[u8]>>(events: impl IntoIterator<Item = B>) -> Vec<(Status, String)> {
    texts(&convert(events))
}

fn dropped(done: &Output) -> Vec<(u64, Reason)> {
    done.dropped
        .iter()
        .map(|d| (d.tick.get(), d.reason))
        .collect()
}

fn altered(done: &Output) -> Vec<(u64, LyricChange)> {
    done.altered
        .iter()
        .map(|a| (a.tick.get(), a.change))
        .collect()
}

/// RP-017 section 6's example, which gives every syllable of "sixty-four" a Lyric
/// event of its own, event by event at its bar and beat: a space ends a word,
/// none leaves it going on, the full stop is before the last space, the
/// hyphen of "sixty-four" is text, and the lone carriage return and line feed
/// end the line and the paragraph of the last syllable.
/// Spec: rp-017/1#1, rp-017/2#1, rp-017/2#2, rp-017/3#1, rp-017/6#1,
/// m2-104/7.5.10#12
#[test]
fn the_example_sentence_of_rp_017_converts_syllable_by_syllable() {
    // 4/4 at 480 ticks a quarter: bar 3 beat 1 is tick 3840.
    let events = [
        "Each ", "syl", "la", "ble ", "in ", "six", "ty-", "four ", "is ", "an ", "in", "di", "vi",
        "dual ", "Ly", "ric ", "Me", "ta ", "E", "vent. ", "\r", "\n",
    ];
    let done = convert_at((3840u64..).step_by(480).zip(events));
    let mut expected: Vec<(u64, Status, String)> = (3840u64..)
        .step_by(480)
        .zip(events.iter().take(20))
        .map(|(tick, text)| (tick, LYRIC, (*text).to_owned()))
        .collect();
    // M2-104 section 7.5.10: the paragraph end is CR LF, on the syllable.
    expected.last_mut().unwrap().2 = "vent.\r\n".to_owned();
    assert_eq!(messages(&done.clip), expected);
    assert!(done.dropped.is_empty());
    assert!(done.altered.is_empty());
}

/// RP-017 section 6: a hyphen in the text is a hyphen of the language, at the
/// end of a syllable too. RP-017's accepted characters include `/`, which
/// marks nothing.
/// Spec: rp-017/6#1, m2-104/7.5.10#12
#[test]
fn hyphens_and_slashes_are_text() {
    assert_eq!(
        lyrics(["sixty-", "four ", "Hel--", "-", "/lo", "a/b "]),
        of(LYRIC, &["sixty-", "four ", "Hel--", "-", "/lo", "a/b "])
    );
}

/// RP-017 sections 4 and 5: a carriage return of its own ends the line and a
/// line feed the paragraph, of the syllable before. With no syllable before,
/// there is nothing to end.
/// Spec: rp-017/4#1, rp-017/5#1
#[test]
fn a_lone_return_or_feed_ends_the_syllable_before() {
    assert_eq!(
        lyrics(["one", "\r", "two ", "\n", "three"]),
        of(LYRIC, &["one\r", "two\r\n", "three"])
    );
    // The same at the end of a syllable's own text.
    assert_eq!(
        lyrics(["one\r", "two\n", "three\r\n"]),
        of(LYRIC, &["one\r", "two\r\n", "three\r\n"])
    );
    let done = convert(["\r", "\n", "la"]);
    assert_eq!(
        dropped(&done),
        [
            (0, Reason::LyricWithoutSyllable),
            (10, Reason::LyricWithoutSyllable)
        ]
    );
}

/// RP-017 section 7: an empty event is a melisma, which M2-104 section
/// 7.5.10.1 writes as a Lyric Data message of zeros. It ends no word.
/// Spec: rp-017/7#1, rp-017/7#2, m2-104/7.5.10.1#1
#[test]
fn an_empty_event_is_a_melisma() {
    let done = convert(["Glo", "", "", "ry "]);
    assert_eq!(texts(&done), of(LYRIC, &["Glo", "", "", "ry "]));
    assert!(done.dropped.is_empty());
    let done = convert(["", "la"]);
    assert_eq!(dropped(&done), [(0, Reason::LyricWithoutSyllable)]);
    assert_eq!(texts(&done), of(LYRIC, &["la"]));
}

/// M2-104 section 7.5.10.1: a melisma that ends a word is followed by a
/// message with the space, and the carriage return and line feed. So the end
/// of the syllable before moves after the melisma, and a break of its own
/// after one is that message.
/// Spec: m2-104/7.5.10.1#2, m2-104/7.5.10.1#3
#[test]
fn a_melisma_takes_the_word_end_after_it() {
    assert_eq!(
        lyrics(["love ", "", "", "me "]),
        of(LYRIC, &["love", "", "", " ", "me "])
    );
    assert_eq!(lyrics(["love ", "", "\r"]), of(LYRIC, &["love", "", " \r"]));
    assert_eq!(
        messages(&convert(["lo", "", " ", "\n"]).clip),
        [
            (0, LYRIC, "lo".to_owned()),
            (10, LYRIC, String::new()),
            (20, LYRIC, " \r\n".to_owned()),
        ]
    );
}

/// RP-017's second recommendation: a player is not to stop at a line of more
/// than 40 characters. All of it converts.
/// Spec: rp-017/rec2#2
#[test]
fn a_line_past_40_characters_converts_whole() {
    let mut events = vec!["word "; 20];
    events.push("\r");
    let done = convert(events);
    let mut expected = of(LYRIC, &["word "; 19]);
    expected.push((LYRIC, "word\r".to_owned()));
    assert_eq!(texts(&done), expected);
}

/// M2-104 section 7.5.10: a message is one syllable, so an event of several
/// words is a message each at its tick, the last keeping its own end.
#[test]
fn a_lyric_of_several_words_is_a_message_each_at_its_tick() {
    let done = convert(["one two three\r\n"]);
    assert_eq!(
        messages(&done.clip),
        ["one ", "two ", "three\r\n"].map(|t| (0, LYRIC, t.to_owned()))
    );
}

/// M2-104 section 7.5.10: a syllable is placed at the time its sung note
/// begins. An SMF lyric is at that time, so the clip's Lyric Data message is
/// at the tick of its source event, however many messages the event becomes.
/// Spec: m2-104/7.5.10#2
#[test]
fn a_lyric_keeps_the_tick_of_its_event() {
    let done = convert_at([(7, "Hel"), (130, "lo "), (480, "big wide"), (481, "\r")]);
    assert_eq!(
        messages(&done.clip),
        [(7, "Hel"), (130, "lo "), (480, "big "), (480, "wide\r"),].map(|(tick, t)| (
            tick,
            LYRIC,
            t.to_owned()
        ))
    );
}

/// A text past the 384 bytes of a message and one with a NUL are reported for
/// what they are.
#[test]
fn a_lyric_that_cannot_be_a_message_is_reported() {
    let done = convert(["x".repeat(383), "a\0b".to_owned()]);
    assert_eq!(
        dropped(&done),
        [
            (
                0,
                Reason::Text(
                    BoundedTextError::TooLong {
                        // A syllable keeps room for the longest end, CR LF.
                        max: flex::TEXT_MAX_LEN - 2
                    }
                    .into()
                )
            ),
            (10, Reason::Text(BoundedTextError::Nul.into())),
        ]
    );
}

/// RP-026 sections 2 and 3: `\r`, `\n` and `\t` are a carriage return, a line
/// feed and a tab, and a backslash before a reserved character shows it. A
/// backslash before anything else is no command code yet and stays.
/// Spec: rp-026/2#1, rp-026/3#1, rp-026/3#2
#[test]
fn command_codes_and_escaped_characters_are_read() {
    assert_eq!(
        lyrics([
            r"one\r", r"two\n", r"a\tb ", r"\\", r"\[x\] ", r"\{#y\} ", r"\q "
        ]),
        of(
            LYRIC,
            &["one\r", "two\r\n", "a\tb ", "\\", "[x] ", "{#y} ", "\\q "]
        )
    );
    // A code of its own ends the syllable before, as the byte does.
    assert_eq!(lyrics(["end", r"\n"]), of(LYRIC, &["end\r\n"]));
}

/// RP-026's note: the extensions are those of Lyric events only. Another text
/// event keeps its characters.
/// Spec: rp-026/note#1
#[test]
fn other_text_events_are_not_read_for_codes() {
    let text = r"\r[a]{#}{@KR}";
    let done = format0(vec![(0, super::text(TextType::Text, text))])
        .to_clip()
        .unwrap();
    assert_eq!(
        texts(&done),
        of(
            Status::Metadata(MetadataStatus::UnknownMetadataTextEvent),
            &[text]
        )
    );
}

/// RP-026 section 4, scope a: the Ruby part annotates the text before its `[`
/// in the event. M2-104 section 7.5.12 carries it as Ruby Data at the time of
/// the sung note, one syllable a message, the last ending as the lyric does. A
/// `[` with no `]` marks nothing.
/// Spec: rp-026/4#1, rp-026/4#2, m2-104/7.5.12#2
#[test]
fn a_ruby_part_annotates_the_text_before_it() {
    let done = convert_at([(5, "\u{FEFF}漢字[かんじ] "), (9, "漢[かん]字[じ]\r")]);
    assert_eq!(
        messages(&done.clip),
        [
            (5, LYRIC, "漢字 "),
            (5, RUBY, "かんじ "),
            (9, LYRIC, "漢字\r"),
            (9, RUBY, "かん"),
            (9, RUBY, "じ\r"),
        ]
        .map(|(tick, status, t)| (tick, status, t.to_owned()))
    );
    assert_eq!(lyrics(["[x ", "a]"]), of(LYRIC, &["[x ", "a]"]));
}

/// RP-026 sections 4 and 5: a `{#` ends the reach of a `[`, so one with no `]` before it marks
/// nothing, and a Ruby part after the song information tag is still one.
#[test]
fn a_ruby_part_after_a_song_tag_is_read_when_an_earlier_one_was_not_closed() {
    assert_eq!(
        lyrics(["[[a{#Title=x}[b]"]),
        [
            (TITLE, "x".to_owned()),
            (LYRIC, "[[a".to_owned()),
            (RUBY, "b".to_owned()),
        ]
    );
}

/// RP-026 section 4, scope b, with its example: with no text before the `[`,
/// the Ruby part annotates the event before, so its messages are at that
/// event's tick. A later line end is of both.
/// Spec: rp-026/4#3
#[test]
fn a_ruby_part_alone_annotates_the_event_before() {
    let done = convert_at([(3, "mi casa"), (8, "[my house]"), (12, "\r")]);
    assert_eq!(
        messages(&done.clip),
        [
            (3, LYRIC, "mi "),
            (3, LYRIC, "casa\r"),
            (3, RUBY, "my "),
            (3, RUBY, "house\r"),
        ]
        .map(|(tick, status, t)| (tick, status, t.to_owned()))
    );
    assert!(done.dropped.is_empty());
}

/// RP-026 section 5: with no tag a file is in the ANSI set, and `{@LATIN}`,
/// however it is capitalised, names it: Windows code page 1252. The tag holds
/// for the events after it. A byte the page leaves undefined is reported.
/// Spec: rp-026/5#1, rp-026/5#3, rp-026/5#4, rp-026/5#5
#[test]
fn latin_and_untagged_lyrics_are_read_as_ansi() {
    for tag in ["", "{@LATIN}", "{@Latin}", "{@latin}"] {
        let first = [tag.as_bytes(), b"caf\xE9 "].concat();
        let done = convert([first.as_slice(), b"\x80\x9F ", b"\x81"]);
        assert_eq!(texts(&done), of(LYRIC, &["café ", "€Ÿ "]), "{tag}");
        assert_eq!(dropped(&done), [(20, Reason::LyricNotInCharacterSet)]);
    }
}

/// UTF-8 bytes with no tag or byte order mark are ANSI by RP-026 section 5,
/// and reported as read so. Under `{@LATIN}` the file has said what they are.
/// Spec: rp-026/5#4
#[test]
fn utf8_with_no_mark_is_read_as_ansi_and_reported() {
    let done = convert(["é "]);
    assert_eq!(texts(&done), of(LYRIC, &["Ã© "]));
    assert_eq!(altered(&done), [(0, LyricChange::Utf8ReadAsAnsi)]);
    let done = convert(["{@LATIN}é "]);
    assert_eq!(texts(&done), of(LYRIC, &["Ã© "]));
    assert!(done.altered.is_empty());
}

fn utf16(text: &str, bytes: fn(u16) -> [u8; 2]) -> Vec<u8> {
    text.encode_utf16().flat_map(bytes).collect()
}

/// RP-026 section 5: a byte order mark makes the set Unicode until another set
/// is named.
/// Spec: rp-026/5#3, rp-026/5#8
#[test]
fn a_byte_order_mark_makes_the_set_unicode() {
    for to_bytes in [u16::to_le_bytes, u16::to_be_bytes] {
        let done = convert([
            utf16("\u{FEFF}ひ", to_bytes),
            utf16("と ", to_bytes),
            utf16("\r", to_bytes),
            // A file may mark every event.
            utf16("\u{FEFF}[x]\n", to_bytes),
            b"{@LATIN}\xE9".to_vec(),
        ]);
        assert_eq!(
            texts(&done),
            [
                (LYRIC, "ひ"),
                (LYRIC, "と\r\n"),
                (RUBY, "x\r\n"),
                (LYRIC, "é")
            ]
            .map(|(s, t)| (s, t.to_owned()))
        );
        assert!(done.dropped.is_empty());
    }
    assert_eq!(lyrics(["\u{FEFF}é ", "è "]), of(LYRIC, &["é ", "è "]));
}

/// RP-026 section 5: after an undefined code set, lyrics are ignored until a
/// defined one.
/// Spec: rp-026/5#7
#[test]
fn an_undefined_code_set_hides_lyrics_until_a_defined_one() {
    let done = convert(["ok {@KR}no ", "no ", "", "{@LATIN}yes "]);
    assert_eq!(texts(&done), of(LYRIC, &["ok ", "yes "]));
    assert_eq!(
        dropped(&done),
        [
            (10, Reason::UndefinedCharacterSet),
            (20, Reason::UndefinedCharacterSet)
        ]
    );
    assert_eq!(
        altered(&done),
        [(0, LyricChange::UndefinedCharacterSetLeftOut)]
    );
}

/// RP-026 section 5: `{@JP}`, however it is capitalised, is MS-Kanji
/// (Shift-JIS). The second byte of a character may be that of `\`, `[`, `{` or
/// `}`, and marks nothing. Bytes that are no character are reported.
/// Spec: rp-026/5#6
#[test]
fn japanese_lyrics_are_read_as_shift_jis() {
    for tag in ["{@JP}", "{@Jp}", "{@jp}"] {
        let done = convert([
            tag.as_bytes(),
            // 表 (95 5C) before `r`, ー (81 5B) before `]`, ボ (83 7B) before
            // `@`, マ (83 7D).
            b"\x95\x5Cr ",
            b"\x81\x5B] ",
            b"\x83\x7B@x} ",
            b"{#Title=\x83\x7D}",
            // あ with the Ruby い.
            b"\x82\xA0[\x82\xA2]",
            b"\x82",
        ]);
        let expected = [
            (LYRIC, "表r "),
            (LYRIC, "ー] "),
            (LYRIC, "ボ@x} "),
            (TITLE, "マ"),
            (LYRIC, "あ"),
            (RUBY, "い"),
        ];
        assert_eq!(
            texts(&done),
            expected.map(|(s, t)| (s, t.to_owned())),
            "{tag}"
        );
        assert_eq!(dropped(&done), [(60, Reason::LyricNotInCharacterSet)]);
    }
}

/// RP-026 section 5's example of song information: each item is the Flex
/// metadata text of its name (M2-104 Table 16), `{#}` is no item, and the
/// spaces between and around the texts are not lyrics.
/// Spec: rp-026/5#9, rp-026/5#10, rp-026/5#11
#[test]
fn song_information_tags_are_metadata_text() {
    let done = convert([
        "{#Title=Beautiful Song} {#Composer= Tom Smith} {#Lyrics= Charles Scott} \
         {#Artist= Eric Wilson } {#}",
        "la ",
    ]);
    let mut expected: Vec<(u64, Status, String)> = [
        (TITLE, "Beautiful Song"),
        (COMPOSER, "Tom Smith"),
        (LYRICIST, "Charles Scott"),
        (PERFORMER, "Eric Wilson"),
    ]
    .map(|(status, t)| (0, status, t.to_owned()))
    .to_vec();
    expected.push((10, LYRIC, "la ".to_owned()));
    assert_eq!(messages(&done.clip), expected);
    assert!(done.dropped.is_empty());
    assert!(done.altered.is_empty());
    for (item, status) in [
        ("TITLE", TITLE),
        ("title", TITLE),
        ("COMPOSER", COMPOSER),
        ("composer", COMPOSER),
        ("LYRICS", LYRICIST),
        ("lyrics", LYRICIST),
        ("ARTIST", PERFORMER),
        ("artist", PERFORMER),
    ] {
        let tag = format!("{{#{item}=x}}");
        assert_eq!(lyrics([tag]), of(status, &["x"]), "{item}");
    }
}

/// RP-026 section 5: a tag ends at its `}`, and at the next `{#` where the `}`
/// is lost. It may go on over events, whose text is then the tag's.
/// Spec: rp-026/5#12, rp-026/5#13
#[test]
fn a_song_information_tag_ends_at_its_brace_or_the_next_tag() {
    let done = convert(["{#Title=A {#Composer=B", "{#}go "]);
    let mut expected = of(TITLE, &["A"]);
    expected.extend(of(COMPOSER, &["B"]));
    expected.extend(of(LYRIC, &["go "]));
    assert_eq!(texts(&done), expected);
    assert!(done.altered.is_empty());

    let done = convert(["{#Title=Beautiful ", "Song}", "la "]);
    let mut expected = of(TITLE, &["Beautiful Song"]);
    expected.extend(of(LYRIC, &["la "]));
    assert_eq!(texts(&done), expected);
    assert_eq!(altered(&done), [(10, LyricChange::SongItemContinued)]);

    let done = convert(["{#Title=Unclosed"]);
    assert_eq!(texts(&done), of(TITLE, &["Unclosed"]));
}

/// An item RP-026 does not list is reported: the event, or where the event has
/// more in it the part.
#[test]
fn an_undefined_song_item_is_reported() {
    let done = convert(["{#Album=x}", "{#Album=x}la "]);
    assert_eq!(texts(&done), of(LYRIC, &["la "]));
    assert_eq!(dropped(&done), [(0, Reason::UndefinedSongItem)]);
    assert_eq!(altered(&done), [(10, LyricChange::SongItemLeftOut)]);
}
