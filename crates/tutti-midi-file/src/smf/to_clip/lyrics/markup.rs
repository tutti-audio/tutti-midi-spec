//! The reserved characters of lyric text (RP-026 sections 2 to 5): the `\`
//! command codes, the `[..]` Ruby parts and the `{#..}` song information tags.

use alloc::string::String;
use alloc::vec::Vec;

/// One character of lyric text, or one of its marks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Token {
    /// A character to display, or a carriage return, line feed or tab.
    Char(char),
    /// `[`, the start of a Ruby part.
    RubyStart,
    /// `]`, the end of a Ruby part.
    RubyEnd,
    /// `{#`, the start of a song information tag.
    ItemStart,
    /// `}`, the end of a tag.
    TagEnd,
}

impl Token {
    /// The token as the characters that spelled it, for where it marks nothing.
    pub(super) const fn text(self) -> (char, Option<char>) {
        match self {
            Self::Char(c) => (c, None),
            Self::RubyStart => ('[', None),
            Self::RubyEnd => (']', None),
            Self::ItemStart => ('{', Some('#')),
            Self::TagEnd => ('}', None),
        }
    }
}

/// The tokens of `text`. `\r`, `\n` and `\t` are a carriage return, a line feed
/// and a tab, and a backslash before `\`, `[`, `]`, `{` or `}` leaves that
/// character to display (RP-026 section 3). A backslash before anything else
/// is no command code yet, and both stay.
pub(super) fn tokens(text: &str) -> Vec<Token> {
    let mut chars = text.chars().peekable();
    let mut tokens = Vec::new();
    while let Some(c) = chars.next() {
        tokens.push(match c {
            '\\' => {
                let escaped = chars.peek().and_then(|&next| match next {
                    'r' => Some('\r'),
                    'n' => Some('\n'),
                    't' => Some('\t'),
                    '\\' | '[' | ']' | '{' | '}' => Some(next),
                    _ => None,
                });
                if escaped.is_some() {
                    chars.next();
                }
                Token::Char(escaped.unwrap_or('\\'))
            }
            '[' => Token::RubyStart,
            ']' => Token::RubyEnd,
            '{' if chars.next_if_eq(&'#').is_some() => Token::ItemStart,
            '}' => Token::TagEnd,
            c => Token::Char(c),
        });
    }
    tokens
}

/// The text of a Ruby part that starts after a `[` at the head of `tokens`, and
/// how many tokens it and its `]` take.
///
/// # Errors
///
/// Where the event has no `]` before the next `{#` or its end, so the `[` marks
/// nothing: how many tokens come before that `{#` or end. A `[` among them has
/// no `]` either.
pub(super) fn ruby(tokens: &[Token]) -> Result<(String, usize), usize> {
    let end = tokens
        .iter()
        .position(|&t| matches!(t, Token::RubyEnd | Token::ItemStart))
        .unwrap_or(tokens.len());
    if tokens.get(end) != Some(&Token::RubyEnd) {
        return Err(end);
    }
    let mut text = String::new();
    for token in &tokens[..end] {
        let (first, second) = token.text();
        text.push(first);
        text.extend(second);
    }
    Ok((text, end + 1))
}
