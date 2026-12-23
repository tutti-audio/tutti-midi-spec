//! [`Command`]: one Command Packet (M2-124 section 5.4) as a value, with the
//! one writer and the one reader of its bytes.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::num::NonZeroU16;

use tutti_ump::stream::{
    ENDPOINT_NAME_BYTES, InstanceIdError, NameError, PRODUCT_INSTANCE_ID_BYTES,
};

use tutti_ump::reserved::MaybeReserved;
use tutti_ump::reserved::Reserved;
use tutti_ump::unicode::BoundedText;
use tutti_ump::unicode::BoundedTextError;

/// The most words an Endpoint Name takes in a command: its bytes padded to words.
const NAME_WORDS_MAX: usize = ENDPOINT_NAME_BYTES.div_ceil(4);
/// The most words a Product Instance Id takes in a command: its bytes padded to words.
const ID_WORDS_MAX: usize = PRODUCT_INSTANCE_ID_BYTES.div_ceil(4);
use crate::authentication::{CryptoNonce, Digest, SecretState, UserState, Username};
use crate::header::{data_of, high_half_of, word_of_high_half};
use crate::invitation::Capabilities;
use crate::udp_payload::{CommandCode, SequenceNumber};
use crate::ump_data::MAX_UMP_DATA_WORDS;
use crate::ump_data::{RetransmitErrorReason, UmpData, UmpDataError};
use crate::{AdvisoryText, ByeText, EndpointIdentity, Header, IdentityError, NakText, bye, nak};

/// An Invitation (M2-124 section 6.4): a Client asks a Host for a Session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Invitation {
    /// The authenticated Invitations the Client can send.
    pub capabilities: Capabilities,
    /// Who the Client is.
    pub identity: EndpointIdentity,
}

/// An Invitation Reply: Authentication Required (M2-124 section 6.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct AuthChallenge {
    /// Why the Host asks.
    pub state: MaybeReserved<SecretState>,
    /// The nonce the Client hashes with the shared secret.
    pub nonce: CryptoNonce,
    /// Who the Host is.
    pub identity: EndpointIdentity,
}

/// An Invitation Reply: User Authentication Required (M2-124 section 6.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct UserAuthChallenge {
    /// Why the Host asks.
    pub state: MaybeReserved<UserState>,
    /// The nonce the Client hashes with the user name and password.
    pub nonce: CryptoNonce,
    /// Who the Host is.
    pub identity: EndpointIdentity,
}

/// An Invitation with User Authentication (M2-124 section 6.10).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct UserAuthentication {
    /// The digest of the nonce, the user name and the password.
    pub digest: Digest,
    /// The user name.
    pub username: Username,
}

/// A Ping's identifier (M2-124 section 6.13): the sender's own, matched
/// against the Ping Reply and used for nothing else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct PingId(u32);

impl PingId {
    /// The Ping with identifier `id`.
    #[must_use]
    pub(crate) const fn new(id: u32) -> Self {
        Self(id)
    }

    /// The identifier.
    #[must_use]
    pub(crate) const fn get(self) -> u32 {
        self.0
    }

    /// The identifier after this one, wrapping from `u32::MAX` to 0.
    #[must_use]
    pub(crate) const fn next(self) -> Self {
        Self(self.0.wrapping_add(1))
    }
}

/// A Retransmit Request (M2-124 section 7.2.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct RetransmitRequest {
    /// The first UMP Data Command asked for.
    pub first: SequenceNumber,
    /// How many commands are asked for: `None` for every one sent since the
    /// first (M2-124 Table 30 says `0x0000`).
    pub count: Option<NonZeroU16>,
}

/// A Retransmit Error (M2-124 section 7.2.4): the sender cannot resend what
/// was asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct RetransmitError {
    /// Why.
    pub reason: MaybeReserved<RetransmitErrorReason>,
    /// The oldest UMP Data Command the sender still holds: every earlier
    /// number asked for is lost.
    pub first: SequenceNumber,
}

/// A NAK (M2-124 section 6.15): a report that a received command could not be
/// acted on. It ends no Session.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Nak {
    /// Why.
    pub reason: MaybeReserved<nak::Reason>,
    /// The header of the command that is refused.
    pub refused: Header,
    /// Words for the user; may be empty. Text a peer sent that is not UTF-8 is
    /// read up to the last whole character before the bad byte, and the NAK is
    /// still read.
    pub text: NakText,
}

/// A Bye (M2-124 section 6.16): the sender ends the Session, or an Invitation
/// that is pending.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Bye {
    /// Why.
    pub reason: MaybeReserved<bye::Reason>,
    /// Words for the user; may be empty. Text a peer sent that is not UTF-8 is
    /// read up to the last whole character before the bad byte, and the Bye
    /// still ends the Session.
    pub text: ByeText,
}

impl Nak {
    /// A NAK of the command whose header is `refused`, with no text.
    #[must_use]
    pub(crate) fn new(reason: nak::Reason, refused: Header) -> Self {
        Self {
            reason: MaybeReserved::Value(reason),
            refused,
            text: NakText::default(),
        }
    }
}

impl Bye {
    /// A Bye with no text.
    #[must_use]
    pub(crate) fn new(reason: bye::Reason) -> Self {
        Self {
            reason: MaybeReserved::Value(reason),
            text: ByeText::default(),
        }
    }
}

/// One Command Packet.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Command {
    /// Invitation, `0x01` (Client to Host).
    Invitation(Invitation),
    /// Invitation with Authentication, `0x02` (Client to Host).
    InvitationWithAuthentication(Digest),
    /// Invitation with User Authentication, `0x03` (Client to Host).
    InvitationWithUserAuthentication(Box<UserAuthentication>),
    /// Invitation Reply: Accepted, `0x10` (Host to Client).
    InvitationReplyAccepted(EndpointIdentity),
    /// Invitation Reply: Pending, `0x11` (Host to Client).
    InvitationReplyPending(EndpointIdentity),
    /// Invitation Reply: Authentication Required, `0x12` (Host to Client).
    InvitationReplyAuthenticationRequired(Box<AuthChallenge>),
    /// Invitation Reply: User Authentication Required, `0x13` (Host to
    /// Client).
    InvitationReplyUserAuthenticationRequired(Box<UserAuthChallenge>),
    /// Ping, `0x20`.
    Ping(PingId),
    /// Ping Reply, `0x21`.
    PingReply(PingId),
    /// Retransmit Request, `0x80`.
    RetransmitRequest(RetransmitRequest),
    /// Retransmit Error, `0x81`.
    RetransmitError(RetransmitError),
    /// Session Reset, `0x82`.
    SessionReset,
    /// Session Reset Reply, `0x83`.
    SessionResetReply,
    /// NAK, `0x8F`.
    Nak(Box<Nak>),
    /// Bye, `0xF0`.
    Bye(Box<Bye>),
    /// Bye Reply, `0xF1`.
    ByeReply,
    /// UMP Data, `0xFF`.
    UmpData(UmpData),
}

/// Why a Command Packet is refused.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum ParseError {
    /// The command runs past the end of the UDP packet. The UDP packet cannot be
    /// read further: the next command's start is not known.
    #[error("the command runs past the end of the UDP packet")]
    Truncated,
    /// The Command Code is not one this crate knows.
    #[error("unknown command code {}", .0.get())]
    UnknownCode(Reserved),
    /// The payload length is outside what the command allows.
    #[error("payload of {words} words is not valid for command {code:?}")]
    Length {
        /// The Command Code.
        code: CommandCode,
        /// The payload length in words.
        words: u8,
    },
    /// The name or the Product Instance Id is empty where the command requires one.
    #[error(transparent)]
    Identity(#[from] IdentityError),
    /// A text is not UTF-8.
    #[error("a text is not UTF-8")]
    Utf8(#[source] core::str::Utf8Error),
    /// The Endpoint Name is not a valid name.
    #[error("the Endpoint Name is invalid")]
    Name(#[source] NameError),
    /// The Product Instance Id is not a valid Id.
    #[error("the Product Instance Id is invalid")]
    InstanceId(#[source] InstanceIdError),
    /// A text is empty or too long for its field, or holds a NUL.
    #[error("a text is not valid for its field")]
    Text(#[source] BoundedTextError),
    /// A received nonce is not ASCII.
    #[error("a received nonce is not ASCII")]
    NonceNotAscii,
    /// A UMP Data Command does not hold whole UMPs, or holds too many words.
    #[error(transparent)]
    UmpData(#[from] UmpDataError),
}

/// The words of `bytes`, the last padded with zero.
fn padded(bytes: &[u8]) -> impl Iterator<Item = u32> + '_ {
    bytes.chunks(4).map(|chunk| {
        let mut word = [0u8; 4];
        word[..chunk.len()].copy_from_slice(chunk);
        u32::from_be_bytes(word)
    })
}

/// The words a text of `len` bytes takes, padded to a word boundary.
const fn words_of(len: usize) -> usize {
    len.div_ceil(4)
}

/// The words of an identity: the name, then the Product Instance Id, each
/// padded.
fn identity_words(identity: &EndpointIdentity) -> impl Iterator<Item = u32> + '_ {
    padded(identity.endpoint_name().as_bytes())
        .chain(padded(identity.product_instance_id().as_str().as_bytes()))
}

/// How many words the identity takes, and how many of them are the name.
fn identity_len(identity: &EndpointIdentity) -> (usize, usize) {
    let name = words_of(identity.endpoint_name().as_bytes().len());
    (
        name,
        name + words_of(identity.product_instance_id().as_str().len()),
    )
}

/// The bytes of `words` up to the first NUL: the text of a field.
fn text_bytes(words: &[u32]) -> Vec<u8> {
    words
        .iter()
        .flat_map(|w| w.to_be_bytes())
        .take_while(|&b| b != 0)
        .collect()
}

/// The first `N` bytes the `words` hold; `words` hold at least `N` bytes.
fn bytes_of<const N: usize>(words: &[u32]) -> [u8; N] {
    let mut out = [0u8; N];
    for (slot, byte) in out
        .iter_mut()
        .zip(words.iter().flat_map(|w| w.to_be_bytes()))
    {
        *slot = byte;
    }
    out
}

/// The name and Product Instance Id fields of a payload: the name is
/// `name_words` words long, the Id the words after it. `None` when the
/// lengths are outside what M2-124 Tables 10 to 17 allow.
fn split_identity(name_words: usize, payload: &[u32]) -> Option<(&[u32], &[u32])> {
    let id_words = payload.len().checked_sub(name_words)?;
    let in_range =
        (1..=NAME_WORDS_MAX).contains(&name_words) && (1..=ID_WORDS_MAX).contains(&id_words);
    in_range.then(|| payload.split_at(name_words))
}

fn read_identity(
    name_words: usize,
    payload: &[u32],
    bad_length: impl Fn() -> ParseError,
) -> Result<EndpointIdentity, ParseError> {
    let (name, id) = split_identity(name_words, payload).ok_or_else(bad_length)?;
    let (name, id) = (text_bytes(name), text_bytes(id));
    let name = core::str::from_utf8(&name).map_err(ParseError::Utf8)?;
    let id = core::str::from_utf8(&id).map_err(ParseError::Utf8)?;
    let name = name.parse().map_err(ParseError::Name)?;
    let id = id.parse().map_err(ParseError::InstanceId)?;
    Ok(EndpointIdentity::from_parts(name, id)?)
}

/// The advisory text of a Bye or a NAK. The text is for the user and changes
/// nothing the session does, so a receiver keeps what it can read: a field that
/// is not UTF-8 is cut at the last whole character before the bad byte, and an
/// over-long one cannot occur (the field is the payload, which `MAX` covers).
/// Constructors of the text types stay strict; only this wire reader is lenient.
/// The bytes after the cut are counted, so a receiver knows the text is partial.
fn read_advisory_text<const MAX: usize>(words: &[u32]) -> AdvisoryText<MAX> {
    let field = text_bytes(words);
    let valid = match core::str::from_utf8(&field) {
        Ok(text) => text,
        Err(e) => core::str::from_utf8(&field[..e.valid_up_to()]).unwrap_or_default(),
    };
    AdvisoryText::from_wire(
        BoundedText::new(valid).unwrap_or_default(),
        field.len() - valid.len(),
    )
}

impl Command {
    /// The Command Code.
    #[must_use]
    pub(crate) const fn code(&self) -> CommandCode {
        match self {
            Self::Invitation(_) => CommandCode::Invitation,
            Self::InvitationWithAuthentication(_) => CommandCode::InvitationWithAuthentication,
            Self::InvitationWithUserAuthentication(_) => {
                CommandCode::InvitationWithUserAuthentication
            }
            Self::InvitationReplyAccepted(_) => CommandCode::InvitationReplyAccepted,
            Self::InvitationReplyPending(_) => CommandCode::InvitationReplyPending,
            Self::InvitationReplyAuthenticationRequired(_) => {
                CommandCode::InvitationReplyAuthenticationRequired
            }
            Self::InvitationReplyUserAuthenticationRequired(_) => {
                CommandCode::InvitationReplyUserAuthenticationRequired
            }
            Self::Ping(_) => CommandCode::Ping,
            Self::PingReply(_) => CommandCode::PingReply,
            Self::RetransmitRequest(_) => CommandCode::RetransmitRequest,
            Self::RetransmitError(_) => CommandCode::RetransmitError,
            Self::SessionReset => CommandCode::SessionReset,
            Self::SessionResetReply => CommandCode::SessionResetReply,
            Self::Nak(_) => CommandCode::Nak,
            Self::Bye(_) => CommandCode::Bye,
            Self::ByeReply => CommandCode::ByeReply,
            Self::UmpData(_) => CommandCode::UmpData,
        }
    }

    /// The payload length in words. Every field is bounded so that the longest
    /// command is 255 words: a NAK, a Bye or an Invitation with User
    /// Authentication whose text fills its field.
    fn payload_words(&self) -> u8 {
        let words = match self {
            Self::Invitation(invitation) => identity_len(&invitation.identity).1,
            Self::InvitationReplyAccepted(identity) | Self::InvitationReplyPending(identity) => {
                identity_len(identity).1
            }
            Self::InvitationReplyAuthenticationRequired(c) => 4 + identity_len(&c.identity).1,
            Self::InvitationReplyUserAuthenticationRequired(c) => 4 + identity_len(&c.identity).1,
            Self::InvitationWithAuthentication(_) => 8,
            Self::InvitationWithUserAuthentication(auth) => {
                8 + words_of(auth.username.as_str().len())
            }
            Self::Ping(_)
            | Self::PingReply(_)
            | Self::RetransmitRequest(_)
            | Self::RetransmitError(_) => 1,
            Self::SessionReset | Self::SessionResetReply | Self::ByeReply => 0,
            Self::Nak(nak) => 1 + words_of(nak.text.as_str().len()),
            Self::Bye(bye) => words_of(bye.text.as_str().len()),
            Self::UmpData(data) => data.word_count(),
        };
        u8::try_from(words).unwrap_or(u8::MAX)
    }

    /// The header this command is written with.
    #[must_use]
    pub(crate) fn header(&self) -> Header {
        let words = self.payload_words();
        let new = |data| Header::new(self.code(), words, data);
        let name_words =
            |identity: &EndpointIdentity| u8::try_from(identity_len(identity).0).unwrap_or(u8::MAX);
        match self {
            Self::Invitation(invitation) => new(data_of(
                name_words(&invitation.identity),
                invitation.capabilities.bits(),
            )),
            Self::InvitationReplyAccepted(identity) | Self::InvitationReplyPending(identity) => {
                new(data_of(name_words(identity), 0))
            }
            Self::InvitationReplyAuthenticationRequired(c) => {
                new(data_of(name_words(&c.identity), c.state.to_raw()))
            }
            Self::InvitationReplyUserAuthenticationRequired(c) => {
                new(data_of(name_words(&c.identity), c.state.to_raw()))
            }
            Self::RetransmitRequest(request) => new(request.first.get()),
            Self::RetransmitError(err) => new(data_of(err.reason.to_raw(), 0)),
            Self::Nak(nak) => new(data_of(nak.reason.to_raw(), 0)),
            Self::Bye(bye) => new(data_of(bye.reason.to_raw(), 0)),
            Self::UmpData(data) => new(data.sequence().get()),
            Self::InvitationWithAuthentication(_)
            | Self::InvitationWithUserAuthentication(_)
            | Self::Ping(_)
            | Self::PingReply(_)
            | Self::SessionReset
            | Self::SessionResetReply
            | Self::ByeReply => new(0),
        }
    }

    /// Appends the Command Packet to `out` as 32-bit words: the header and the
    /// payload, with every reserved byte zero and every string padded with zero
    /// to a word.
    pub(crate) fn encode(&self, out: &mut impl Extend<u32>) {
        out.extend([self.header().word()]);
        match self {
            Self::Invitation(invitation) => out.extend(identity_words(&invitation.identity)),
            Self::InvitationReplyAccepted(identity) | Self::InvitationReplyPending(identity) => {
                out.extend(identity_words(identity));
            }
            Self::InvitationReplyAuthenticationRequired(c) => {
                out.extend(padded(&c.nonce.get()));
                out.extend(identity_words(&c.identity));
            }
            Self::InvitationReplyUserAuthenticationRequired(c) => {
                out.extend(padded(&c.nonce.get()));
                out.extend(identity_words(&c.identity));
            }
            Self::InvitationWithAuthentication(digest) => out.extend(padded(&digest.get())),
            Self::InvitationWithUserAuthentication(auth) => {
                out.extend(padded(&auth.digest.get()));
                out.extend(padded(auth.username.as_str().as_bytes()));
            }
            Self::Ping(id) | Self::PingReply(id) => out.extend([id.get()]),
            Self::RetransmitRequest(request) => {
                out.extend([word_of_high_half(request.count.map_or(0, NonZeroU16::get))])
            }
            Self::RetransmitError(err) => out.extend([word_of_high_half(err.first.get())]),
            Self::SessionReset | Self::SessionResetReply | Self::ByeReply => {}
            Self::Nak(nak) => {
                out.extend([nak.refused.word()]);
                out.extend(padded(nak.text.as_str().as_bytes()));
            }
            Self::Bye(bye) => out.extend(padded(bye.text.as_str().as_bytes())),
            Self::UmpData(data) => out.extend(data.words()),
        }
    }

    /// The command a header and its payload make. `payload` is the words that
    /// follow the header, as many as its payload length counts.
    /// The text of a Bye or NAK is read leniently (see [`Bye::text`]).
    ///
    /// # Errors
    ///
    /// A [`ParseError`] naming what is wrong: [`ParseError::Length`] when
    /// `payload` is not the header's payload length in words. Reserved bytes
    /// and bits are not read, and payload words past the defined fields are
    /// ignored (M2-124 section 5.3).
    pub(crate) fn decode(header: Header, payload: &[u32]) -> Result<Self, ParseError> {
        let code = match header.code() {
            MaybeReserved::Value(code) => code,
            MaybeReserved::Reserved(raw) => return Err(ParseError::UnknownCode(raw)),
        };
        let bad_length = || ParseError::Length {
            code,
            words: header.payload_words(),
        };
        if payload.len() != usize::from(header.payload_words()) {
            return Err(bad_length());
        }
        let name_words = usize::from(header.data1());
        match code {
            CommandCode::Invitation => Ok(Self::Invitation(Invitation {
                capabilities: Capabilities::from_bits_truncate(header.data2()),
                identity: read_identity(name_words, payload, bad_length)?,
            })),
            CommandCode::InvitationWithAuthentication => {
                let (digest, _) = payload.split_first_chunk::<8>().ok_or_else(bad_length)?;
                Ok(Self::InvitationWithAuthentication(Digest::new(bytes_of(
                    digest,
                ))))
            }
            CommandCode::InvitationWithUserAuthentication => {
                let (digest, name) = payload.split_first_chunk::<8>().ok_or_else(bad_length)?;
                let name = text_bytes(name);
                let name = core::str::from_utf8(&name).map_err(ParseError::Utf8)?;
                let username = name.parse::<Username>().map_err(ParseError::Text)?;
                Ok(Self::InvitationWithUserAuthentication(Box::new(
                    UserAuthentication {
                        digest: Digest::new(bytes_of(digest)),
                        username,
                    },
                )))
            }
            CommandCode::InvitationReplyAccepted => Ok(Self::InvitationReplyAccepted(
                read_identity(name_words, payload, bad_length)?,
            )),
            CommandCode::InvitationReplyPending => Ok(Self::InvitationReplyPending(read_identity(
                name_words, payload, bad_length,
            )?)),
            CommandCode::InvitationReplyAuthenticationRequired => {
                let (nonce, identity) = read_challenge(header, payload, bad_length)?;
                let state = MaybeReserved::from_raw(header.data2());
                Ok(Self::InvitationReplyAuthenticationRequired(Box::new(
                    AuthChallenge {
                        state,
                        nonce,
                        identity,
                    },
                )))
            }
            CommandCode::InvitationReplyUserAuthenticationRequired => {
                let (nonce, identity) = read_challenge(header, payload, bad_length)?;
                let state = MaybeReserved::from_raw(header.data2());
                Ok(Self::InvitationReplyUserAuthenticationRequired(Box::new(
                    UserAuthChallenge {
                        state,
                        nonce,
                        identity,
                    },
                )))
            }
            CommandCode::Ping | CommandCode::PingReply => {
                let id = PingId::new(*payload.first().ok_or_else(bad_length)?);
                Ok(if code == CommandCode::Ping {
                    Self::Ping(id)
                } else {
                    Self::PingReply(id)
                })
            }
            CommandCode::RetransmitRequest => {
                let word = *payload.first().ok_or_else(bad_length)?;
                Ok(Self::RetransmitRequest(RetransmitRequest {
                    first: SequenceNumber::new(header.data()),
                    count: NonZeroU16::new(high_half_of(word)),
                }))
            }
            CommandCode::RetransmitError => {
                let word = *payload.first().ok_or_else(bad_length)?;
                Ok(Self::RetransmitError(RetransmitError {
                    reason: MaybeReserved::from_raw(header.data1()),
                    first: SequenceNumber::new(high_half_of(word)),
                }))
            }
            CommandCode::SessionReset => Ok(Self::SessionReset),
            CommandCode::SessionResetReply => Ok(Self::SessionResetReply),
            CommandCode::Nak => {
                let (refused, text) = payload.split_first().ok_or_else(bad_length)?;
                let text = read_advisory_text(text);
                Ok(Self::Nak(Box::new(Nak {
                    reason: MaybeReserved::from_raw(header.data1()),
                    refused: Header::from_word(*refused),
                    text,
                })))
            }
            CommandCode::Bye => {
                let text = read_advisory_text(payload);
                Ok(Self::Bye(Box::new(Bye {
                    reason: MaybeReserved::from_raw(header.data1()),
                    text,
                })))
            }
            CommandCode::ByeReply => Ok(Self::ByeReply),
            CommandCode::UmpData => {
                if payload.len() > MAX_UMP_DATA_WORDS {
                    return Err(bad_length());
                }
                UmpData::from_words(SequenceNumber::new(header.data()), payload)
                    .map(Self::UmpData)
                    .map_err(ParseError::UmpData)
            }
        }
    }
}

/// The nonce and the identity of a challenge.
fn read_challenge(
    header: Header,
    payload: &[u32],
    bad_length: impl Fn() -> ParseError,
) -> Result<(CryptoNonce, EndpointIdentity), ParseError> {
    let (nonce, rest) = payload.split_first_chunk::<4>().ok_or_else(&bad_length)?;
    let identity = read_identity(usize::from(header.data1()), rest, bad_length)?;
    let nonce = CryptoNonce::from_wire(bytes_of(nonce)).ok_or(ParseError::NonceNotAscii)?;
    Ok((nonce, identity))
}
