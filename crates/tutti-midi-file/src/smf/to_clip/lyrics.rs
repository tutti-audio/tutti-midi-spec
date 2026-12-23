//! SMF lyric text as M2-104 Flex Data messages.
//!
//! An SMF Lyric meta event (`FF 05`) is defined by two Recommended Practices:
//! RP-017 (SMF Lyric Meta Event Definition) and RP-026 (SMF Language and
//! Display Extensions). M2-104 sections 7.5.10 and 7.5.12 state the same things
//! in their own terms for Lyric Data and Ruby Data.
//!
//! - One event is one syllable (RP-017 section 1). A space ends a word, and a
//!   syllable with none goes on in the next (section 2). Punctuation and hyphens
//!   are text (sections 3 and 6). An event of several words is several messages
//!   at its tick.
//! - A carriage return ends a line (section 4) and a line feed a paragraph
//!   (section 5), which M2-104 writes as a carriage return and a line feed. In
//!   an event of their own they end the syllable before.
//! - An empty event is a melisma (section 7). Where the syllable before it ended
//!   its word, the end follows the melisma (M2-104 section 7.5.10.1).
//! - `\` command codes, `[..]` Ruby parts, `{@..}` character code sets and
//!   `{#..}` song information are RP-026's; [`markup`] and [`charset`] read them.

mod charset;
mod markup;

use alloc::string::String;
use alloc::vec::Vec;
use tutti_ump::flex;
use tutti_ump::flex::{
    Lyric, MetadataText, PerformanceText, Syllable, SyllableBody, SyllableEnd, WordEnd,
};
use tutti_ump::unicode::BoundedText;
use tutti_ump::{Group, Ump};
use unicode_normalization::UnicodeNormalization;

use charset::{CodeSet, Decoded};
use markup::Token;

use super::{LyricChange, Reason};

/// A message a lyric event becomes.
#[derive(Debug)]
enum Out {
    Lyric(Lyric),
    Ruby(Lyric),
    Item(MetadataText),
    /// Where a message was, or will be once its tag closes.
    Nothing,
}

/// What one lyric event has become so far.
#[derive(Debug)]
struct Entry {
    /// The event's index.
    index: usize,
    out: Vec<Out>,
    /// Why the event is not in the clip, whatever else it holds.
    refused: Option<Reason>,
    /// Why part of the event is not in the clip: the event's reason if that
    /// part was all of it.
    left_out: Option<Reason>,
    changes: Vec<LyricChange>,
}

impl Entry {
    fn change(&mut self, change: LyricChange) {
        if !self.changes.contains(&change) {
            self.changes.push(change);
        }
    }
}

/// Where a message is: the entry and the position in it.
type At = (usize, usize);

/// A song information tag that has not closed, which may go on over several
/// events.
#[derive(Debug)]
struct Item {
    /// Where its message goes.
    at: At,
    /// The entries whose text it holds.
    entries: Vec<usize>,
    /// `Item=text`.
    content: String,
}

/// The lyric events of a file, read in order: what each becomes, and what of
/// one reaches back to the ones before.
#[derive(Debug, Default)]
pub(super) struct Lyrics {
    entries: Vec<Entry>,
    set: CodeSet,
    item: Option<Item>,
    /// The last Lyric Data message that can end a word, line or paragraph: a
    /// syllable, or the word end after a melisma.
    last: Option<At>,
    /// The last Ruby Data message of the last syllable.
    last_ruby: Option<At>,
    /// The entry of the last syllable.
    base: Option<usize>,
    /// A melisma follows the last syllable, with no word end after it.
    melisma: bool,
}

/// The syllables of a text, and the end its leading spaces and breaks give the
/// syllable before.
struct Split {
    before: SyllableEnd,
    syllables: Vec<Syllable>,
}

/// What an event's text holds.
#[derive(Default)]
struct Parts {
    /// The lyric text, its Ruby parts and tags taken out.
    base: String,
    /// `base` holds more than spaces and line ends. Kept as it grows, so that no Ruby part
    /// looks through `base` again.
    has_text: bool,
    /// The Ruby parts with no text before them in the event: they belong to the
    /// event before (RP-026 section 4, scope b).
    ruby_before: Vec<String>,
    /// The Ruby parts of the event's own text (scope a).
    ruby: Vec<String>,
}

impl Parts {
    /// Adds a character of the lyric text.
    fn push(&mut self, c: char) {
        self.has_text |= !matches!(c, ' ' | '\r' | '\n');
        self.base.push(c);
    }
}

impl Lyrics {
    /// Takes the bytes of the lyric event at `index`.
    pub(super) fn push(&mut self, index: usize, bytes: &[u8]) {
        let at = self.entries.len();
        self.entries.push(Entry {
            index,
            out: Vec::new(),
            refused: None,
            left_out: None,
            changes: Vec::new(),
        });
        if bytes.is_empty() {
            self.melisma_event(at);
            return;
        }
        let Decoded {
            text,
            tagged,
            undefined,
            utf8_as_ansi,
            invalid,
        } = charset::decode(bytes, &mut self.set);
        let entry = &mut self.entries[at];
        if invalid {
            entry.refused = Some(Reason::LyricNotInCharacterSet);
            return;
        }
        if utf8_as_ansi {
            entry.change(LyricChange::Utf8ReadAsAnsi);
        }
        if undefined {
            entry.left_out = Some(Reason::UndefinedCharacterSet);
        }
        let tokens = markup::tokens(&text);
        let tagged = tagged || tokens.contains(&Token::ItemStart) || self.item.is_some();
        let parts = self.parts(at, &tokens);
        if let Err(reason) = self.place(at, parts, tagged) {
            self.entries[at].refused = Some(reason);
        }
    }

    /// Sorts the tokens of the entry at `at` into lyric text, Ruby parts and
    /// song information.
    fn parts(&mut self, at: usize, tokens: &[Token]) -> Parts {
        let mut parts = Parts::default();
        let mut next = 0;
        // No `[` before this token has a `]`, so none of them is looked for again.
        let mut unclosed = 0;
        while let Some(&token) = tokens.get(next) {
            next += 1;
            match (token, &mut self.item) {
                (Token::ItemStart, _) => {
                    // A new item ends the one before it (RP-026 section 5).
                    self.close_item();
                    let out = &mut self.entries[at].out;
                    out.push(Out::Nothing);
                    self.item = Some(Item {
                        at: (at, out.len() - 1),
                        entries: Vec::from([at]),
                        content: String::new(),
                    });
                }
                (Token::TagEnd, Some(_)) => self.close_item(),
                (token, Some(item)) => {
                    if item.entries.last() != Some(&at) {
                        item.entries.push(at);
                        self.entries[at].change(LyricChange::SongItemContinued);
                    }
                    let (first, second) = token.text();
                    item.content.push(first);
                    item.content.extend(second);
                }
                (Token::RubyStart, None) if next < unclosed => parts.push('['),
                (Token::RubyStart, None) => match markup::ruby(&tokens[next..]) {
                    Ok((text, len)) => {
                        next += len;
                        if !parts.has_text {
                            parts.ruby_before.push(text);
                        } else {
                            parts.ruby.push(text);
                        }
                    }
                    Err(scanned) => {
                        unclosed = next + scanned;
                        parts.push('[');
                    }
                },
                (token, None) => {
                    let (first, second) = token.text();
                    parts.push(first);
                    if let Some(second) = second {
                        parts.push(second);
                    }
                }
            }
        }
        parts
    }

    /// Makes the messages of the lyric text and Ruby parts of the entry at
    /// `at`, or none of them if one cannot be a message.
    fn place(&mut self, at: usize, parts: Parts, tagged: bool) -> Result<(), Reason> {
        let Split { before, syllables } = split(&parts.base)?;
        let rubies = |texts: &[String]| -> Result<Vec<Syllable>, Reason> {
            let mut out = Vec::new();
            for text in texts {
                out.extend(split(text)?.syllables);
            }
            Ok(out)
        };
        let (ruby_before, ruby) = (rubies(&parts.ruby_before)?, rubies(&parts.ruby)?);
        let annotates = !ruby_before.is_empty();
        self.annotate(self.base.unwrap_or(at), ruby_before);
        // The spaces between the tags of an event that is only tags end nothing.
        let marks_only = syllables.is_empty() && tagged && before == SyllableEnd::Word;
        if before != SyllableEnd::None
            && !marks_only
            && !self.end_before(at, before)
            && syllables.is_empty()
            && !annotates
        {
            self.entries[at]
                .left_out
                .get_or_insert(Reason::LyricWithoutSyllable);
        }
        for syllable in syllables {
            let out = &mut self.entries[at].out;
            out.push(Out::Lyric(Lyric::Syllable(syllable)));
            self.last = Some((at, out.len() - 1));
            (self.base, self.last_ruby, self.melisma) = (Some(at), None, false);
        }
        self.annotate(at, ruby);
        Ok(())
    }

    /// Adds the Ruby Data of the last syllable to the entry at `to`. The last of
    /// it ends as the syllable does.
    fn annotate(&mut self, to: usize, mut rubies: Vec<Syllable>) {
        let end = self.last.map_or(SyllableEnd::None, |at| self.end_at(at));
        if let Some(last) = rubies.last_mut() {
            last.end = last.end.max(end);
        }
        for ruby in rubies {
            let out = &mut self.entries[to].out;
            out.push(Out::Ruby(Lyric::Syllable(ruby)));
            self.last_ruby = Some((to, out.len() - 1));
        }
    }

    /// The end of the message at `at`.
    fn end_at(&self, (entry, position): At) -> SyllableEnd {
        match &self.entries[entry].out[position] {
            Out::Lyric(Lyric::Syllable(syllable)) => syllable.end,
            Out::Lyric(Lyric::WordEnd(end)) => match end {
                WordEnd::Word => SyllableEnd::Word,
                WordEnd::Line => SyllableEnd::Line,
                WordEnd::Paragraph => SyllableEnd::Paragraph,
            },
            _ => SyllableEnd::None,
        }
    }

    /// Ends what came before the entry at `at` at least as `end`: whether there
    /// was a syllable to end.
    fn end_before(&mut self, at: usize, end: SyllableEnd) -> bool {
        let Some(last) = self.last else {
            return false;
        };
        if let Some((entry, position)) = self.last_ruby
            && let Out::Ruby(Lyric::Syllable(ruby)) = &mut self.entries[entry].out[position]
        {
            ruby.end = ruby.end.max(end);
        }
        if self.melisma {
            self.word_end(at, end);
            return true;
        }
        let end = end.max(self.end_at(last));
        match &mut self.entries[last.0].out[last.1] {
            Out::Lyric(Lyric::Syllable(syllable)) => syllable.end = end,
            Out::Lyric(Lyric::WordEnd(word)) => *word = word_end(end),
            _ => {}
        }
        true
    }

    /// Adds to the entry at `at` the message that ends a word after a melisma.
    fn word_end(&mut self, at: usize, end: SyllableEnd) {
        let out = &mut self.entries[at].out;
        out.push(Out::Lyric(Lyric::WordEnd(word_end(end))));
        self.last = Some((at, out.len() - 1));
        self.melisma = false;
    }

    /// An event of no characters: the syllable before goes on (RP-017 section
    /// 7). An end that syllable had moves after the melisma (M2-104 section
    /// 7.5.10.1).
    fn melisma_event(&mut self, at: usize) {
        if self.set == CodeSet::Undefined {
            self.entries[at].left_out = Some(Reason::UndefinedCharacterSet);
            return;
        }
        let Some(last) = self.last else {
            self.entries[at].left_out = Some(Reason::LyricWithoutSyllable);
            return;
        };
        let end = self.end_at(last);
        match &mut self.entries[last.0].out[last.1] {
            Out::Lyric(Lyric::Syllable(syllable)) => syllable.end = SyllableEnd::None,
            word => *word = Out::Nothing,
        }
        self.entries[at].out.push(Out::Lyric(Lyric::Melisma));
        if end == SyllableEnd::None {
            self.melisma = true;
        } else {
            self.word_end(at, end);
        }
    }

    /// Makes the message of the open song information tag, if there is one.
    fn close_item(&mut self) {
        let Some(Item {
            at,
            entries,
            content,
        }) = self.item.take()
        else {
            return;
        };
        match song_item(&content) {
            Ok(Some(message)) => self.entries[at.0].out[at.1] = Out::Item(message),
            Ok(None) => {}
            Err(reason) => {
                for entry in entries {
                    self.entries[entry].left_out = Some(reason);
                }
            }
        }
    }

    /// The clip events of each lyric event, with the event's index and what
    /// reading its text changed.
    pub(super) fn into_events(
        mut self,
    ) -> impl Iterator<Item = (usize, Result<Vec<Ump>, Reason>, Vec<LyricChange>)> {
        // A tag the file never closes ends with it.
        self.close_item();
        self.entries.into_iter().map(|mut entry| {
            let packets: Vec<Ump> = entry
                .out
                .iter()
                .filter_map(|out| {
                    let (group, address) = (Group::MIN, flex::Address::Group);
                    Some(match out {
                        Out::Lyric(l) => PerformanceText::Lyrics(*l).packets(group, address),
                        Out::Ruby(r) => PerformanceText::Ruby(*r).packets(group, address),
                        Out::Item(item) => item.packets(group, address),
                        Out::Nothing => return None,
                    })
                })
                .flatten()
                .collect();
            let events = match (entry.refused, entry.left_out) {
                (Some(reason), _) => Err(reason),
                (None, Some(reason)) if packets.is_empty() => Err(reason),
                (None, left_out) => {
                    match left_out {
                        Some(Reason::UndefinedCharacterSet) => {
                            entry.change(LyricChange::UndefinedCharacterSetLeftOut);
                        }
                        Some(_) => entry.change(LyricChange::SongItemLeftOut),
                        None => {}
                    }
                    Ok(packets)
                }
            };
            (entry.index, events, entry.changes)
        })
    }
}

fn word_end(end: SyllableEnd) -> WordEnd {
    match end {
        SyllableEnd::None | SyllableEnd::Word => WordEnd::Word,
        SyllableEnd::Line => WordEnd::Line,
        SyllableEnd::Paragraph => WordEnd::Paragraph,
    }
}

/// The syllables of `text`, a space ending a word, a carriage return a line
/// and a line feed a paragraph.
fn split(text: &str) -> Result<Split, Reason> {
    let mut before = SyllableEnd::None;
    let mut syllables = Vec::new();
    let (mut body, mut end) = (String::new(), SyllableEnd::None);
    let syllable = |body: &str, end| -> Result<Syllable, Reason> {
        let body: String = body.nfc().collect();
        let body = body.parse::<SyllableBody>().map_err(Reason::Text)?;
        Ok(Syllable { body, end })
    };
    for c in text.chars() {
        let separator = match c {
            ' ' => Some(SyllableEnd::Word),
            '\r' => Some(SyllableEnd::Line),
            '\n' => Some(SyllableEnd::Paragraph),
            _ => None,
        };
        match separator {
            Some(separator) if body.is_empty() => before = before.max(separator),
            Some(separator) => end = end.max(separator),
            None => {
                if end != SyllableEnd::None {
                    syllables.push(syllable(&body, end)?);
                    body.clear();
                    end = SyllableEnd::None;
                }
                body.push(c);
            }
        }
    }
    if !body.is_empty() {
        syllables.push(syllable(&body, end)?);
    }
    Ok(Split { before, syllables })
}

/// The metadata message of a song information tag's `Item=text` (RP-026 section
/// 5): none for the null tag or an empty text.
fn song_item(content: &str) -> Result<Option<MetadataText>, Reason> {
    if content.is_empty() {
        return Ok(None);
    }
    let (item, value) = content.split_once('=').ok_or(Reason::UndefinedSongItem)?;
    let message: fn(BoundedText<0, { flex::TEXT_MAX_LEN }>) -> MetadataText = match item {
        "TITLE" | "Title" | "title" => MetadataText::CompositionName,
        "COMPOSER" | "Composer" | "composer" => MetadataText::ComposerName,
        "LYRICS" | "Lyrics" | "lyrics" => MetadataText::LyricistName,
        "ARTIST" | "Artist" | "artist" => MetadataText::PrimaryPerformerName,
        _ => return Err(Reason::UndefinedSongItem),
    };
    let value: String = value.trim_matches(' ').nfc().collect();
    if value.is_empty() {
        return Ok(None);
    }
    let value = value
        .parse()
        .map_err(|e: tutti_ump::unicode::BoundedTextError| Reason::Text(e.into()))?;
    Ok(Some(message(value)))
}
