//! The UDP payload (M2-124 section 5): a signature and Command Packets.

use crate::{Command, Header, ParseError};

/// The word every UDP payload starts with: `MIDI` in ASCII.
pub(crate) const SIGNATURE: u32 = 0x4D49_4449;

/// The most payload words a Command Packet holds: its length is one byte.
const MAX_PAYLOAD_WORDS: usize = 255;

/// The Maximum UDP Packet Size, in bytes (M2-124 section 5.1.1): "In order to avoid packet
/// fragmentation on the underlying transports, UDP packets should not exceed 1400 bytes."
/// Every datagram this crate builds is at most this long.
pub const MAX_UDP_PACKET_SIZE: usize = 1400;

/// Why a UDP payload is not read at all.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub(crate) enum SignatureError {
    /// The payload is shorter than the signature.
    #[error("the payload is shorter than the 4-byte signature")]
    TooShort,
    /// The payload starts with another word, so the rest is ignored.
    #[error("the payload starts with {found:#010x}, not the signature")]
    Mismatch {
        /// The first word.
        found: u32,
    },
}

/// A command that is refused: its header, and why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Refused {
    /// The header of the refused command (the words that were present, for a
    /// command cut short by the end of the datagram).
    pub header: Header,
    /// What is wrong with it.
    pub error: ParseError,
}

/// The Command Packets of one UDP payload, in order, after its signature is
/// checked ([`Commands::new`]).
///
/// A command that is refused ends only itself, since its length is known; a
/// command cut short by the end of the payload ends the iteration.
#[derive(Clone, Debug)]
pub(crate) struct Commands<'a> {
    rest: &'a [u8],
}

impl<'a> Commands<'a> {
    /// The commands of a UDP payload, after its signature is checked.
    ///
    /// # Errors
    ///
    /// [`SignatureError`] when the payload does not start with the signature: the
    /// whole payload is to be ignored.
    pub(crate) fn new(datagram: &'a [u8]) -> Result<Self, SignatureError> {
        let (word, rest) = datagram
            .split_first_chunk::<4>()
            .ok_or(SignatureError::TooShort)?;
        let found = u32::from_be_bytes(*word);
        if found != SIGNATURE {
            return Err(SignatureError::Mismatch { found });
        }
        Ok(Self { rest })
    }
}

impl Commands<'_> {
    /// The next command with the header it arrived under, which a NAK of the
    /// command quotes as received.
    pub(crate) fn next_received(&mut self) -> Option<Result<(Header, Command), Refused>> {
        if self.rest.is_empty() {
            return None;
        }
        let Some((word, after)) = self.rest.split_first_chunk::<4>() else {
            let header = Header::from_prefix(self.rest);
            self.rest = &[];
            return Some(Err(Refused {
                header,
                error: ParseError::Truncated,
            }));
        };
        let header = Header::from_word(u32::from_be_bytes(*word));
        let words = usize::from(header.payload_words());
        let Some((bytes, after)) = after.split_at_checked(words * 4) else {
            self.rest = &[];
            return Some(Err(Refused {
                header,
                error: ParseError::Truncated,
            }));
        };
        self.rest = after;
        let mut payload = [0u32; MAX_PAYLOAD_WORDS];
        for (slot, chunk) in payload.iter_mut().zip(bytes.as_chunks::<4>().0) {
            *slot = u32::from_be_bytes(*chunk);
        }
        Some(
            Command::decode(header, &payload[..words])
                .map(|command| (header, command))
                .map_err(|error| Refused { header, error }),
        )
    }
}

impl Iterator for Commands<'_> {
    type Item = Result<Command, Refused>;

    fn next(&mut self) -> Option<Self::Item> {
        self.next_received()
            .map(|received| received.map(|(_, command)| command))
    }
}

/// A UDP payload under construction: the signature, then commands.
#[derive(Clone, Debug)]
pub(crate) struct DatagramBuilder {
    words: Vec<u32>,
}

impl Default for DatagramBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl DatagramBuilder {
    /// A payload holding the signature alone.
    #[must_use]
    pub(crate) fn new() -> Self {
        Self {
            words: vec![SIGNATURE],
        }
    }

    /// Appends a command.
    #[cfg(test)]
    pub(crate) fn push(&mut self, command: &Command) {
        command.encode(&mut self.words);
    }

    /// The payload's size so far, in bytes.
    #[must_use]
    pub(crate) fn len(&self) -> usize {
        self.words.len() * 4
    }

    /// Whether no command has been appended.
    #[must_use]
    pub(crate) fn is_empty(&self) -> bool {
        self.words.len() == 1
    }

    /// The payload.
    #[must_use]
    pub(crate) fn finish(self) -> Vec<u8> {
        self.words.iter().flat_map(|w| w.to_be_bytes()).collect()
    }
}

/// Packs `commands` into UDP payloads of at most [`MAX_UDP_PACKET_SIZE`], in
/// order: a command goes in the payload being filled, or in a new one when it
/// does not fit. A command larger than the limit has a payload to itself.
pub(crate) fn pack(commands: &[Command]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut current = DatagramBuilder::new();
    let mut scratch: Vec<u32> = Vec::new();
    for command in commands {
        scratch.clear();
        command.encode(&mut scratch);
        if !current.is_empty() && current.len() + scratch.len() * 4 > MAX_UDP_PACKET_SIZE {
            out.push(std::mem::take(&mut current).finish());
        }
        current.words.extend_from_slice(&scratch);
    }
    if !current.is_empty() {
        out.push(current.finish());
    }
    out
}
