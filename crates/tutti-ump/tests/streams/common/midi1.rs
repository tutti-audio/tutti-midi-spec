//! A MIDI 1.0 byte-stream reader on a Group: `tutti_midi1`'s parser, whose messages
//! `Message::from_midi1` puts on the port's Group.

use tutti_ump::{Message, MidiGroup};

/// The reader of one port.
#[derive(Clone, Debug)]
pub(crate) struct Parser {
    group: MidiGroup,
    inner: tutti_midi1::wire::Parser,
}

impl Parser {
    pub(crate) fn new(group: MidiGroup) -> Self {
        Self {
            group,
            inner: tutti_midi1::wire::Parser::new(),
        }
    }

    pub(crate) fn push(&mut self, byte: u8) -> Option<Message> {
        self.inner
            .push(byte)
            .map(|message| Message::from_midi1(self.group, message))
    }

    pub(crate) fn push_all<'a>(
        &'a mut self,
        bytes: &'a [u8],
    ) -> impl Iterator<Item = Message> + 'a {
        bytes.iter().filter_map(|&byte| self.push(byte))
    }

    pub(crate) fn end_of_message(&mut self) {
        self.inner.end_of_message();
    }
}

/// The one message at the start of `bytes`, on `group`.
pub(crate) fn parse_exact(group: MidiGroup, bytes: &[u8]) -> Option<Message> {
    tutti_midi1::wire::parse_exact(bytes).map(|message| Message::from_midi1(group, message))
}
