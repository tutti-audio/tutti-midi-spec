use super::*;
use tutti_midi_file::smf;
use tutti_ump::flex;

fn tempo_event(micros: u32) -> Event {
    meta(meta::Event::SetTempo(smf::meta::SetTempo {
        microseconds_per_quarter_note: MicrosecondsPerQuarterNote::new(micros).unwrap(),
        extra: Box::default(),
    }))
}

fn signature_meta(numerator: u8, power: u8) -> Event {
    meta(meta::Event::TimeSignature(smf::meta::TimeSignature {
        numerator,
        denominator_power: power,
        midi_clocks_per_metronome_click: 24,
        thirty_second_notes_per_midi_quarter_note: 8,
        extra: Box::default(),
    }))
}

fn at_ticks(clip: &Clip, wanted: fn(&Ump) -> bool) -> Vec<u64> {
    events_of(clip)
        .iter()
        .filter(|(_, e)| wanted(e))
        .map(|(t, _)| t.get())
        .collect()
}

fn is_tempo(e: &Ump) -> bool {
    matches!(
        message(e),
        Some(Message::FlexData(_, Data::Setup(Setup::SetTempo(_))))
    )
}

fn is_signature(e: &Ump) -> bool {
    matches!(
        message(e),
        Some(Message::FlexData(
            _,
            Data::Setup(Setup::SetTimeSignature(_))
        ))
    )
}

/// M2-104 section 7.5.3: in a file a Set Tempo sits on a 1/24-quarter-note
/// position. At 480 ticks per quarter that is every 20 ticks; 29 is nearer 20
/// than 40, 30 is the tie (taken later), and 40 is on the grid already.
/// Spec: m2-104/7.5.3#4, m2-116/7.1.1#4, m2-116/6.1.1#5
#[test]
fn a_tempo_off_the_clock_grid_moves_to_the_nearest_position() {
    let smf = format0(vec![
        (29, tempo_event(400_000)),
        (30, tempo_event(300_000)),
        (60, tempo_event(200_000)),
        (70, note(0, 60)),
    ]);
    let done = smf.to_clip().unwrap();
    assert_eq!(at_ticks(&done.clip, is_tempo), [0, 20, 40, 60]);
    let moves: Vec<_> = done
        .moved
        .iter()
        .map(|m| (m.from.get(), m.moved_to.get()))
        .collect();
    assert_eq!(moves, [(29, 20), (30, 40)]);
}

/// The same rule at a division where 1/24 quarter is not a whole tick: at 100
/// ticks per quarter the whole-tick clock positions are every 25 ticks.
/// Spec: m2-104/7.5.3#4
#[test]
fn the_clock_grid_of_an_odd_division_is_its_whole_tick_positions() {
    let smf = crate::common::format0(
        smf::header::Division::per_quarter_note(100),
        track(vec![(30, tempo_event(400_000)), (60, note(0, 60))]),
    )
    .unwrap();
    let clip = smf.to_clip().unwrap().clip;
    assert_eq!(at_ticks(&clip, is_tempo), [0, 25]);
}

/// A tempo whose nearest grid position is past the end of the clip goes to
/// the one before it, so the clip keeps its length: 96 ticks per quarter has
/// a grid of 4 ticks, 90 rounds to 92, past an end of 90, so 88.
/// Spec: m2-104/7.5.3#4
#[test]
fn a_tempo_does_not_move_past_the_end_of_the_clip() {
    let smf = crate::common::format0(
        smf::header::Division::per_quarter_note(96),
        Track::new()
            .push(Tick::new(90), tempo_event(400_000))
            .unwrap(),
    )
    .unwrap();
    let clip = smf.to_clip().unwrap().clip;
    assert_eq!(at_ticks(&clip, is_tempo), [0, 88]);
}

/// M2-104 section 7.5.4: in a file a Set Time Signature sits at a bar
/// boundary. 3/4 at 480 ticks per quarter is 1440 ticks a bar, so a signature
/// at 1500 goes to 1440; 6/8 is 1440 ticks a bar too (six eighths), counted
/// from that moved signature at 1440, so a signature at 4160 goes to 4320, the
/// bar line nearer than 2880.
/// Spec: m2-104/7.5.4#3, m2-116/6.1.2#5, m2-116/7.1.2#3, m2-116/6.1.2#4
#[test]
fn a_time_signature_off_a_bar_line_moves_to_the_nearest_bar_boundary() {
    let smf = format0(vec![
        (0, signature_meta(3, 2)),
        (1500, signature_meta(6, 3)),
        (4160, signature_meta(2, 2)),
        (4400, note(0, 60)),
    ]);
    let done = smf.to_clip().unwrap();
    assert_eq!(at_ticks(&done.clip, is_signature), [0, 1440, 4320]);
    let moves: Vec<_> = done
        .moved
        .iter()
        .map(|m| (m.from.get(), m.moved_to.get()))
        .collect();
    assert_eq!(moves, [(1500, 1440), (4160, 4320)]);
}

/// Before any signature the bars are 4/4, 1920 ticks at 480 per quarter, so a
/// first signature at 1000 goes to 1920.
/// Spec: m2-104/7.5.4#3
#[test]
fn bars_before_the_first_time_signature_are_four_four() {
    let smf = format0(vec![(1000, signature_meta(3, 2)), (2000, note(0, 60))]);
    let done = smf.to_clip().unwrap();
    // The default 4/4 at tick 0 leads, then the file's own at the next bar.
    assert_eq!(at_ticks(&done.clip, is_signature), [0, 1920]);
}

/// An event already on its grid is not moved, and nothing is reported.
/// Spec: m2-104/7.5.3#4, m2-104/7.5.4#3
#[test]
fn events_on_their_grids_are_not_moved() {
    let smf = format0(vec![
        (960, tempo_event(250_000)),
        (1920, signature_meta(3, 2)),
        (1920 + 1440, tempo_event(300_000)),
    ]);
    let done = smf.to_clip().unwrap();
    assert!(done.moved.is_empty());
    assert_eq!(at_ticks(&done.clip, is_tempo), [0, 960, 3360]);
}

fn smf_at(tpq: u16, events: Vec<(u64, Event)>) -> Smf {
    crate::common::format0(smf::header::Division::per_quarter_note(tpq), track(events)).unwrap()
}

fn flex_events(clip: &Clip, wanted: fn(&Ump) -> bool) -> Vec<(u64, Ump)> {
    events_of(clip)
        .iter()
        .filter(|(_, e)| wanted(e))
        .map(|(t, e)| (t.get(), *e))
        .collect()
}

/// A clip holds one Set Time Signature at a position (M2-104 section 7.5.4,
/// M2-116 section 6.1.2). At 96 ticks per quarter a 4/4 bar is 384 ticks:
/// signatures at 200 and 300 both round to the bar line at 384, the later
/// (2/4) wins, the earlier (3/4) is reported superseded, and nothing panics
/// counting a bar from a position past the second one's own tick.
/// Spec: m2-104/7.5.4#3, m2-116/6.1.2#3
#[test]
fn two_time_signatures_that_snap_to_one_bar_line_leave_the_later() {
    let smf = smf_at(
        96,
        vec![
            (200, signature_meta(3, 2)),
            (300, signature_meta(2, 2)),
            (400, note(0, 60)),
        ],
    );
    let done = smf.to_clip().unwrap();
    let [sig, metronome] = signature_events(2, 2, 8, 24);
    // The default 4/4 at tick 0, then the later signature at 384.
    let got = flex_events(&done.clip, |e| {
        is_signature(e)
            || matches!(
                message(e),
                Some(Message::FlexData(_, Data::Setup(Setup::SetMetronome(_))))
            )
    });
    let [default_sig, default_metronome] = signature_events(4, 2, 8, 24);
    assert_eq!(
        got,
        [
            (0, default_sig),
            (0, default_metronome),
            (384, sig),
            (384, metronome)
        ]
    );
    let dropped: Vec<_> = done
        .dropped
        .iter()
        .map(|d| (d.tick.get(), d.reason))
        .collect();
    assert_eq!(dropped, [(Tick::new(200).get(), to_clip::Reason::Replaced)]);
    let moves: Vec<_> = done
        .moved
        .iter()
        .map(|m| (m.from.get(), m.moved_to.get()))
        .collect();
    assert_eq!(moves, [(300, 384)]);
}

/// Two tempos that snap to one 1/24-quarter position (every 20 ticks at 480
/// per quarter; 22 and 28 both go to 20) leave the later; the earlier is
/// reported superseded. M2-104 section 7.5.3 gives a tempo a position, one
/// message there.
/// Spec: m2-104/7.5.3#4, m2-116/6.1.1#3
#[test]
fn two_tempos_that_snap_to_one_position_leave_the_later() {
    let smf = format0(vec![
        (22, tempo_event(400_000)),
        (28, tempo_event(300_000)),
        (60, note(0, 60)),
    ]);
    let done = smf.to_clip().unwrap();
    assert_eq!(
        flex_events(&done.clip, is_tempo),
        [
            (0, flex(Data::Setup(Setup::SetTempo(DEFAULT_TEMPO)))),
            (
                20,
                flex(Data::Setup(Setup::SetTempo(SetTempo::new(30_000_000))))
            )
        ]
    );
    let dropped: Vec<_> = done
        .dropped
        .iter()
        .map(|d| (d.tick.get(), d.reason))
        .collect();
    assert_eq!(dropped, [(22, to_clip::Reason::Replaced)]);
}

/// A Set Tempo of 0 us has no Flex form (the field 0 is none, M2-104 section
/// 7.5.3): it is dropped as `ZeroTempo`, it is not the clip's first tempo (the
/// default 120 BPM stands at tick 0, M2-116 section 7.1.1) and it does not
/// supersede the real tempo it lands on.
/// Spec: m2-104/7.5.3#4, m2-116/7.1.1#1
#[test]
fn a_zero_tempo_is_dropped_and_is_not_the_first_tempo() {
    let smf = format0(vec![
        (0, tempo_event(0)),
        (480, tempo_event(250_000)),
        (480, tempo_event(0)),
        (960, note(0, 60)),
    ]);
    let done = smf.to_clip().unwrap();
    assert_eq!(
        flex_events(&done.clip, is_tempo),
        [
            (0, flex(Data::Setup(Setup::SetTempo(DEFAULT_TEMPO)))),
            (
                480,
                flex(Data::Setup(Setup::SetTempo(SetTempo::new(25_000_000))))
            ),
        ]
    );
    let dropped: Vec<_> = done
        .dropped
        .iter()
        .map(|d| (d.tick.get(), d.reason))
        .collect();
    assert_eq!(
        dropped,
        [
            (0, to_clip::Reason::ZeroTempo),
            (480, to_clip::Reason::ZeroTempo)
        ]
    );
}

/// A tempo at tick 5 of 480 per quarter snaps to tick 0, where the clip
/// already has the file's own tempo: no default joins it, so the header holds
/// one tempo (M2-116 section 6.1.1) and the clip survives its bytes.
/// Spec: m2-116/6.1.1#3, m2-116/7.1.1#1
#[test]
fn a_tempo_that_snaps_to_tick_zero_is_the_only_one_there() {
    let smf = format0(vec![(5, tempo_event(1_000_000)), (50, note(0, 60))]);
    let clip = smf.to_clip().unwrap().clip;
    let again = read_clip(encoded_clip(&clip)).unwrap();
    assert_eq!(again, clip);
    assert_eq!(
        flex_events(&again, is_tempo),
        [(
            0,
            flex(Data::Setup(Setup::SetTempo(SetTempo::new(100_000_000))))
        )]
    );
}

/// The same for a Time Signature at tick 5, snapped to the bar line at 0.
/// Spec: m2-116/6.1.2#3, m2-116/7.1.2#1
#[test]
fn a_signature_that_snaps_to_tick_zero_is_the_only_one_there() {
    let smf = format0(vec![(5, signature_meta(3, 2)), (50, note(0, 60))]);
    let clip = smf.to_clip().unwrap().clip;
    let again = read_clip(encoded_clip(&clip)).unwrap();
    assert_eq!(again, clip);
    let [sig, _] = signature_events(3, 2, 8, 24);
    assert_eq!(flex_events(&again, is_signature), [(0, sig)]);
}

/// A tempo and a Time Signature at the last tick a file can reach in one
/// gap (0x0FFF_FFFF, the SMF delta limit) land on a grid position at or before
/// the clip's end and within a step of where they were. (The arithmetic at
/// the top of `u64` is pinned in `src/file/to_clip/tests.rs`.)
/// Spec: m2-104/7.5.3#4, m2-104/7.5.4#3
#[test]
fn ticks_at_the_largest_gap_stay_on_their_grids() {
    let at = 0x0FFF_FFFF - 3;
    let smf = format0(vec![(at, tempo_event(400_000)), (at, signature_meta(3, 2))]);
    let clip = smf.to_clip().unwrap().clip;
    let tempo = flex_events(&clip, is_tempo).pop().unwrap().0;
    let signature = flex_events(&clip, is_signature).pop().unwrap().0;
    // 480 per quarter: tempo grid every 20 ticks, and bar lines of the
    // default 4/4 (1920 ticks) before the file's first signature.
    assert!(tempo <= at && at - tempo < 20 && tempo.is_multiple_of(20));
    assert!(signature <= at && at - signature < 1920 && signature.is_multiple_of(1920));
}

/// A Time Signature that replaces another counts its bars from the signature
/// before the replaced one. At 96 ticks per quarter, 1/4 from tick 0 has a bar
/// of 96 ticks, so 4/4 at 200 sits at 192 (the bar line nearest) and has bars
/// of 384. 3/4 at 250 is within half of those bars of 192, which would put it
/// there, replacing the 4/4; counted on the 1/4 bars of 96 it is nearest 288.
/// The 4/4 is reported superseded and the 3/4 sits at 288.
/// Spec: m2-104/7.5.4#3, m2-116/6.1.2#3
#[test]
fn a_replacing_signature_counts_its_bars_from_the_one_before_the_replaced() {
    let smf = smf_at(
        96,
        vec![
            (0, signature_meta(1, 2)),
            (200, signature_meta(4, 2)),
            (250, signature_meta(3, 2)),
            (400, note(0, 60)),
        ],
    );
    let done = smf.to_clip().unwrap();
    let ticks = at_ticks(&done.clip, is_signature);
    assert_eq!(ticks, [0, 288]);
    let [three_four, _] = signature_events(3, 2, 8, 24);
    assert_eq!(
        flex_events(&done.clip, is_signature).pop(),
        Some((288, three_four))
    );
    let dropped: Vec<_> = done
        .dropped
        .iter()
        .map(|d| (d.tick.get(), d.reason))
        .collect();
    assert_eq!(dropped, [(200, to_clip::Reason::Replaced)]);
    let moves: Vec<_> = done
        .moved
        .iter()
        .map(|m| (m.from.get(), m.moved_to.get()))
        .collect();
    assert_eq!(moves, [(250, 288)]);
}

/// The Lyric Data texts of a clip, one string a message: M2-104 section
/// 7.5.10 puts a syllable in one message, so the short ones here are one
/// Complete packet each.
fn lyrics_of(file: &Clip) -> Vec<(u64, String)> {
    events_of(file)
        .iter()
        .filter_map(|(tick, e)| match message(e) {
            Some(Message::FlexData(
                _,
                Data::PerformanceText(flex::Packet {
                    status: flex::PerformanceStatus::Lyrics,
                    bytes,
                    ..
                }),
            )) => {
                let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
                Some((
                    tick.get(),
                    String::from_utf8(bytes[..end].to_vec()).unwrap(),
                ))
            }
            _ => None,
        })
        .collect()
}

fn lyrics_of_smf(lyrics: &[&str]) -> Vec<(u64, String)> {
    let events = lyrics
        .iter()
        .zip(0u64..)
        .map(|(l, i)| (i * 10, text(TextType::Lyric, l)))
        .collect();
    lyrics_of(&format0(events).to_clip().unwrap().clip)
}

fn lyric_texts(lyrics: &[&str]) -> Vec<String> {
    lyrics_of_smf(lyrics).into_iter().map(|l| l.1).collect()
}

/// M2-104 section 7.5.10: a hyphen is only for a hyphenated word, and a
/// syllable with no space, CR or LF at its end is followed by the rest of its
/// word, so the karaoke hyphen that says the same is not carried. A hyphen
/// inside a word stays.
/// Spec: m2-104/7.5.10#12
#[test]
fn a_karaoke_hyphen_ends_no_syllable_in_the_clip() {
    assert_eq!(lyric_texts(&["Hel-", "lo "]), ["Hel", "lo "]);
    assert_eq!(lyric_texts(&["sixty-four "]), ["sixty-four "]);
    assert_eq!(lyric_texts(&["Hel- "]), ["Hel "]);
    // Every trailing hyphen is the mark, so a genuine hyphen there is lost.
    assert_eq!(lyric_texts(&["Hel--", "lo"]), ["Hel", "lo"]);
    assert_eq!(lyric_texts(&["a-- "]), ["a "]);
    assert_eq!(lyric_texts(&["sixty-", "four"]), ["sixty", "four"]);
}

/// A lyric of only hyphens has no syllable and is reported, never dropped
/// silently; a text past the 384 bytes of a message and one with a NUL are
/// reported for what they are.
#[test]
fn a_lyric_that_cannot_be_a_message_is_reported() {
    let smf = format0_lead(
        FirstTrack::new(track(vec![
            (1, text(TextType::Lyric, "-")),
            (2, text(TextType::Lyric, "--")),
            (3, text(TextType::Lyric, &"x".repeat(383))),
            (4, text(TextType::Lyric, "a\0b")),
        ]))
        .copyright_notice(&"x".repeat(385)),
    );
    let reasons: Vec<to_clip::Reason> = smf
        .to_clip()
        .unwrap()
        .dropped
        .iter()
        .map(|d| d.reason)
        .collect();
    assert_eq!(
        reasons,
        [
            to_clip::Reason::Text(
                BoundedTextError::TooLong {
                    max: flex::TEXT_MAX_LEN
                }
                .into()
            ),
            to_clip::Reason::LyricWithoutSyllable,
            to_clip::Reason::LyricWithoutSyllable,
            to_clip::Reason::Text(
                BoundedTextError::TooLong {
                    // A syllable keeps room for the longest end, CR LF.
                    max: flex::TEXT_MAX_LEN - 2
                }
                .into()
            ),
            to_clip::Reason::Text(BoundedTextError::Nul.into()),
        ]
    );
}

/// M2-104 section 7.5.10: a space at the end of the text ends a word, a CR
/// a line, a CR LF a paragraph. In SMF karaoke the break is at the start of
/// the next event (`/` a line, `\` a paragraph, a space a word); the clip
/// puts it on the syllable it ends.
#[test]
fn karaoke_breaks_end_the_syllable_before_them() {
    assert_eq!(
        lyric_texts(&["Hel", "lo", "/world", "\\Next", " word"]),
        ["Hel", "lo\r", "world\r\n", "Next ", "word"]
    );
    // A break event of its own, and a space at the start of a syllable.
    assert_eq!(
        lyric_texts(&["Hel", "lo", "/", "Go"]),
        ["Hel", "lo\r", "Go"]
    );
    assert_eq!(lyric_texts(&["Hel", " lo"]), ["Hel ", "lo"]);
}

/// What reading a lyric as karaoke changes of its text is reported by event: a
/// leading `/` or `\` that became a syllable end, and hyphens taken off a
/// syllable. Text that is carried as it is, spaces and breaks the spec names
/// included, is not.
#[test]
fn a_lyric_whose_text_changes_is_listed_as_altered() {
    let smf = format0(vec![
        (0, text(TextType::Lyric, "Hel-")),
        (10, text(TextType::Lyric, "lo")),
        (20, text(TextType::Lyric, "/\\world-")),
        (30, text(TextType::Lyric, "plain ")),
        (40, text(TextType::Lyric, "-")),
    ]);
    let done = smf.to_clip().unwrap();
    let altered: Vec<(u64, LyricChange)> = done
        .altered
        .iter()
        .map(|a| (a.tick.get(), a.change))
        .collect();
    assert_eq!(
        altered,
        [
            (0, LyricChange::HyphenStripped),
            (20, LyricChange::BreakMark),
            (20, LyricChange::HyphenStripped),
        ]
    );
    assert_eq!(done.altered[1].event, text(TextType::Lyric, "/\\world-"));
    // The lyric of only a hyphen is dropped, not altered.
    assert_eq!(done.dropped.len(), 1);
}

/// M2-104 section 7.5.10: a message is one syllable, so an event of several
/// words is a message each at its tick, the last keeping its own end.
#[test]
fn a_lyric_of_several_words_is_a_message_each_at_its_tick() {
    assert_eq!(
        lyrics_of_smf(&["one two three\r\n"]),
        [
            (0, "one ".to_owned()),
            (0, "two ".to_owned()),
            (0, "three\r\n".to_owned())
        ]
    );
}

/// A lyric with nothing to say that has nothing before it to end is reported.
#[test]
fn a_lyric_of_only_a_break_with_no_syllable_before_is_reported() {
    let smf = format0(vec![
        (0, text(TextType::Lyric, "/")),
        (5, text(TextType::Lyric, "-")),
    ]);
    let converted = smf.to_clip().unwrap();
    let reasons: Vec<to_clip::Reason> = converted.dropped.iter().map(|d| d.reason).collect();
    assert_eq!(
        reasons,
        [
            to_clip::Reason::LyricWithoutSyllable,
            to_clip::Reason::LyricWithoutSyllable
        ]
    );
}

/// M2-104 section 7.5.10: a syllable is placed at the time its sung note
/// begins. An SMF lyric is at that time, so the clip's Lyric Data message is
/// at the tick of its source event, however many messages the event becomes.
/// Spec: m2-104/7.5.10#2
#[test]
fn a_lyric_keeps_the_tick_of_its_event() {
    let smf = format0(vec![
        (7, text(TextType::Lyric, "Hel-")),
        (130, text(TextType::Lyric, "lo ")),
        (480, text(TextType::Lyric, "big wide")),
        (481, text(TextType::Lyric, "/world")),
    ]);
    assert_eq!(
        lyrics_of(&smf.to_clip().unwrap().clip),
        [
            (7, "Hel".to_owned()),
            (130, "lo ".to_owned()),
            (480, "big ".to_owned()),
            (480, "wide\r".to_owned()),
            (481, "world".to_owned()),
        ]
    );
}

/// M2-116 section 7.1.3: a pickup bar has a Set Time Signature that gives its
/// true length, and the bar after it starts with a new Set Time Signature. A
/// quarter-note pickup (1/4, 480 ticks) then 4/4: the first bar starts at the
/// start of the clip, at tick 0 (section 7.1), the second at tick 480 where its
/// signature is, on the pickup's own bar line, so nothing moves.
/// Spec: m2-116/7.1.3#1, m2-116/7.1.3#2, m2-116/7.1#2
#[test]
fn a_pickup_bar_has_its_own_signature_and_the_next_bar_a_new_one() {
    let smf = format0(vec![
        (0, signature_meta(1, 2)),
        (0, note(0, 60)),
        (480, signature_meta(4, 2)),
        (480, note(0, 62)),
    ]);
    let done = smf.to_clip().unwrap();
    assert!(done.moved.is_empty());
    assert_eq!(at_ticks(&done.clip, is_signature), [0, 480]);
    let [pickup, _] = signature_events(1, 2, 8, 24);
    let [bar, _] = signature_events(4, 2, 8, 24);
    let signatures: Vec<_> = flex_events(&done.clip, is_signature)
        .into_iter()
        .map(|(_, e)| e)
        .collect();
    assert_eq!(signatures, [pickup, bar]);
    // The pickup is one beat: the second bar begins a quarter note in.
    assert_eq!(Tick::new(480).to_beats(done.clip.dctpq()), Beat::new(1.0));
}

/// Without a signature for the pickup, a 4/4 bar is counted from the start of
/// the clip, and a signature a quarter in is off its bar line: it moves to the
/// nearest one, the clip's start, and is listed.
#[test]
fn a_signature_that_does_not_declare_the_pickup_is_off_the_bar_line() {
    let smf = format0(vec![(480, signature_meta(3, 2)), (480, note(0, 60))]);
    let done = smf.to_clip().unwrap();
    let moves: Vec<_> = done
        .moved
        .iter()
        .map(|m| (m.from.get(), m.moved_to.get()))
        .collect();
    assert_eq!(moves, [(480, 0)]);
}
