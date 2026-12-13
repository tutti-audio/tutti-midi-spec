//! [`Command`]: one Command Packet (M2-124 section 5.4) as a value, with the
//! one writer and the one reader of its bytes.

use tutti_ump::stream::{ENDPOINT_NAME_BYTES, INSTANCE_ID_BYTES, InstanceIdError, NameError};

use tutti_ump::{BoundedText, BoundedTextError};

/// The most words an Endpoint Name takes in a command: its bytes padded to words.
const NAME_WORDS_MAX: usize = ENDPOINT_NAME_BYTES.div_ceil(4);
/// The most words a Product Instance Id takes in a command: its bytes padded to words.
const ID_WORDS_MAX: usize = INSTANCE_ID_BYTES.div_ceil(4);
use crate::header::code;
use crate::reason::{auth_state_code, user_auth_state_code};
use crate::ump_data::MAX_UMP_DATA_WORDS;
use crate::{
    AuthState, ByeReason, ByeText, Digest, EndpointIdentity, Header, NakReason, NakText, Nonce,
    RetransmitErrorReason, SequenceNumber, UmpData, UmpDataError, UserAuthState, Username,
};

/// The authentication methods a Client can answer (M2-124 Table 11): a set of
/// [`SHARED_SECRET`](Self::SHARED_SECRET) and [`USER`](Self::USER).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct AuthMethods(u8);

impl AuthMethods {
    /// None: the Client can answer no challenge.
    pub const NONE: Self = Self(0);
    /// An Invitation with Authentication: a shared secret.
    pub const SHARED_SECRET: Self = Self(0b01);
    /// An Invitation with User Authentication: a user name and password.
    pub const USER: Self = Self(0b10);

    /// The set both sets hold.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Whether every method of `other` is in this set.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// The Capabilities byte. The reserved bits are zero.
    #[must_use]
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// The set a Capabilities byte names: the reserved bits are ignored.
    #[must_use]
    pub const fn from_bits(bits: u8) -> Self {
        Self(bits & 0b11)
    }
}

/// An Invitation (M2-124 section 6.4): a Client asks a Host for a Session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Invitation {
    /// The authentication methods the Client can answer.
    pub methods: AuthMethods,
    /// Who the Client is.
    pub identity: EndpointIdentity,
}

/// An Invitation Reply: Authentication Required (M2-124 section 6.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AuthChallenge {
    /// Why the Host asks.
    pub state: AuthState,
    /// The nonce the Client hashes with the shared secret.
    pub nonce: Nonce,
    /// Who the Host is.
    pub identity: EndpointIdentity,
}

/// An Invitation Reply: User Authentication Required (M2-124 section 6.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UserAuthChallenge {
    /// Why the Host asks.
    pub state: UserAuthState,
    /// The nonce the Client hashes with the user name and password.
    pub nonce: Nonce,
    /// Who the Host is.
    pub identity: EndpointIdentity,
}

/// An Invitation with User Authentication (M2-124 section 6.10).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct UserAuthentication {
    /// The digest of the nonce, the user name and the password.
    pub digest: Digest,
    /// The user name.
    pub username: Username,
}

/// A Ping's identifier (M2-124 section 6.13): the sender's own, matched
/// against the Ping Reply and used for nothing else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PingId(u32);

impl PingId {
    /// The Ping with identifier `id`.
    #[must_use]
    pub const fn new(id: u32) -> Self {
        Self(id)
    }

    /// The identifier.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }

    /// The identifier after this one, wrapping from `u32::MAX` to 0.
    #[must_use]
    pub const fn next(self) -> Self {
        Self(self.0.wrapping_add(1))
    }
}

/// A Retransmit Request (M2-124 section 7.2.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RetransmitRequest {
    /// The first UMP Data Command asked for.
    pub first: SequenceNumber,
    /// How many commands are asked for; `0` asks for every one sent since
    /// `first`.
    pub count: u16,
}

/// A Retransmit Error (M2-124 section 7.2.4): the sender cannot resend what
/// was asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RetransmitRefusal {
    /// Why.
    pub reason: RetransmitErrorReason,
    /// The oldest UMP Data Command the sender still holds: every earlier
    /// number asked for is lost.
    pub first: SequenceNumber,
}

/// A NAK (M2-124 section 6.15): a report that a received command could not be
/// acted on. It ends no Session.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Nak {
    /// Why.
    pub reason: NakReason,
    /// The header of the command that is refused.
    pub refused: Header,
    /// Words for the user; may be empty. Text a peer sent that is not UTF-8 is
    /// read up to the last whole character before the bad byte, and the NAK is
    /// still read.
    pub text: NakText,
    /// How many bytes of the text a peer sent were not read (0 for a NAK built
    /// here, and for text that is whole). A receiver counts a NAK whose text
    /// was cut as [lost](tutti_units::Losses::lost).
    pub text_cut: usize,
}

/// A Bye (M2-124 section 6.16): the sender ends the Session, or an Invitation
/// that is pending.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Bye {
    /// Why.
    pub reason: ByeReason,
    /// Words for the user; may be empty. Text a peer sent that is not UTF-8 is
    /// read up to the last whole character before the bad byte, and the Bye
    /// still ends the Session.
    pub text: ByeText,
    /// How many bytes of the text a peer sent were not read (0 for a Bye built
    /// here, and for text that is whole). A receiver counts a Bye whose text
    /// was cut as [lost](tutti_units::Losses::lost).
    pub text_cut: usize,
}

impl Bye {
    /// A Bye with no text.
    #[must_use]
    pub fn new(reason: ByeReason) -> Self {
        Self {
            reason,
            text: ByeText::default(),
            text_cut: 0,
        }
    }
}

/// One Command Packet.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    /// Invitation, `0x01` (Client to Host).
    Invitation(Invitation),
    /// Invitation with Authentication, `0x02` (Client to Host).
    InvitationWithAuth(Digest),
    /// Invitation with User Authentication, `0x03` (Client to Host).
    InvitationWithUserAuth(Box<UserAuthentication>),
    /// Invitation Reply: Accepted, `0x10` (Host to Client).
    Accepted(EndpointIdentity),
    /// Invitation Reply: Pending, `0x11` (Host to Client).
    Pending(EndpointIdentity),
    /// Invitation Reply: Authentication Required, `0x12` (Host to Client).
    AuthRequired(Box<AuthChallenge>),
    /// Invitation Reply: User Authentication Required, `0x13` (Host to
    /// Client).
    UserAuthRequired(Box<UserAuthChallenge>),
    /// Ping, `0x20`.
    Ping(PingId),
    /// Ping Reply, `0x21`.
    PingReply(PingId),
    /// Retransmit Request, `0x80`.
    RetransmitRequest(RetransmitRequest),
    /// Retransmit Error, `0x81`.
    RetransmitError(RetransmitRefusal),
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    /// The command runs past the end of the datagram. The datagram cannot be
    /// read further: the next command's start is not known.
    #[error("the command runs past the end of the datagram")]
    Truncated,
    /// The Command Code is not one this crate knows.
    #[error("unknown command code {0:#04x}")]
    UnknownCode(u8),
    /// The payload length is outside what the command allows.
    #[error("payload of {words} words is not valid for command {code:#04x}")]
    Length {
        /// The Command Code.
        code: u8,
        /// The payload length in words.
        words: u8,
    },
    /// A name or a text is empty where the command requires one.
    #[error("a required text is empty")]
    EmptyText,
    /// A text is not UTF-8.
    #[error("a text is not UTF-8")]
    Utf8(#[source] std::str::Utf8Error),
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
    Nonce,
    /// An enumerated field holds a reserved value that has no meaning to act
    /// on.
    #[error("a reserved value in an enumerated field")]
    Reserved,
    /// A UMP Data Command does not hold whole UMPs, or holds too many words.
    #[error(transparent)]
    UmpData(#[from] UmpDataError),
}

fn push_word(out: &mut Vec<u8>, word: u32) {
    out.extend_from_slice(&word.to_be_bytes());
}

/// Appends `bytes` padded with zero to a word boundary (at least one word, as
/// a name takes) and returns the words written.
fn push_padded(out: &mut Vec<u8>, bytes: &[u8]) -> usize {
    let words = bytes.len().div_ceil(4).max(1);
    out.extend_from_slice(bytes);
    out.resize(out.len() + words * 4 - bytes.len(), 0);
    words
}

/// Appends `bytes` padded to a word boundary, and no word at all when empty.
fn push_text(out: &mut Vec<u8>, bytes: &[u8]) -> usize {
    if bytes.is_empty() {
        return 0;
    }
    push_padded(out, bytes)
}

fn byte(words: usize) -> u8 {
    u8::try_from(words).unwrap_or(u8::MAX)
}

/// Starts a command packet: the header word, with the payload length patched
/// in by [`finish`]. Returns the header's offset.
fn begin(out: &mut Vec<u8>, code: u8, data1: u8, data2: u8) -> usize {
    let at = out.len();
    out.extend_from_slice(&[code, 0, data1, data2]);
    at
}

fn finish(out: &mut [u8], at: usize) {
    let payload_words = (out.len() - at - 4) / 4;
    out[at + 1] = byte(payload_words);
}

/// The text of a field: bytes up to the first NUL.
fn trimmed(field: &[u8]) -> &[u8] {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    &field[..end]
}

fn read_identity(name: &[u8], id: &[u8]) -> Result<EndpointIdentity, ParseError> {
    let (name, id) = (trimmed(name), trimmed(id));
    let name = std::str::from_utf8(name).map_err(ParseError::Utf8)?;
    let id = std::str::from_utf8(id).map_err(ParseError::Utf8)?;
    let name = name.parse().map_err(ParseError::Name)?;
    let id = id.parse().map_err(ParseError::InstanceId)?;
    EndpointIdentity::new(name, id).ok_or(ParseError::EmptyText)
}

/// The advisory text of a Bye or a NAK. The text is for the user and changes
/// nothing the session does, so a receiver keeps what it can read: a field that
/// is not UTF-8 is cut at the last whole character before the bad byte, and an
/// over-long one cannot occur (the field is the payload, which `MAX` covers).
/// Constructors of the text types stay strict; only this wire reader is lenient.
/// The bytes after the cut are counted, so a receiver knows the text is partial.
fn read_advisory_text<const MAX: usize>(field: &[u8]) -> (BoundedText<0, MAX>, usize) {
    let field = trimmed(field);
    let valid = match std::str::from_utf8(field) {
        Ok(text) => text,
        Err(e) => std::str::from_utf8(&field[..e.valid_up_to()]).unwrap_or_default(),
    };
    (
        BoundedText::new(valid).unwrap_or_default(),
        field.len() - valid.len(),
    )
}

fn be16(bytes: &[u8]) -> u16 {
    u16::from_be_bytes([bytes[0], bytes[1]])
}

impl Command {
    /// The Command Code.
    #[must_use]
    pub const fn code(&self) -> u8 {
        match self {
            Self::Invitation(_) => code::INVITATION,
            Self::InvitationWithAuth(_) => code::INVITATION_AUTH,
            Self::InvitationWithUserAuth(_) => code::INVITATION_USER_AUTH,
            Self::Accepted(_) => code::ACCEPTED,
            Self::Pending(_) => code::PENDING,
            Self::AuthRequired(_) => code::AUTH_REQUIRED,
            Self::UserAuthRequired(_) => code::USER_AUTH_REQUIRED,
            Self::Ping(_) => code::PING,
            Self::PingReply(_) => code::PING_REPLY,
            Self::RetransmitRequest(_) => code::RETRANSMIT_REQUEST,
            Self::RetransmitError(_) => code::RETRANSMIT_ERROR,
            Self::SessionReset => code::SESSION_RESET,
            Self::SessionResetReply => code::SESSION_RESET_REPLY,
            Self::Nak(_) => code::NAK,
            Self::Bye(_) => code::BYE,
            Self::ByeReply => code::BYE_REPLY,
            Self::UmpData(_) => code::UMP_DATA,
        }
    }

    /// The header this command is written with.
    #[must_use]
    pub fn header(&self) -> Header {
        let mut bytes = Vec::new();
        self.write(&mut bytes);
        Header::from_word(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    /// Appends the Command Packet to `out`: the header and the payload, with
    /// every reserved byte zero and every string padded with zero to a word.
    pub fn write(&self, out: &mut Vec<u8>) {
        let code = self.code();
        let at = match self {
            Self::Invitation(inv) => {
                let at = begin(out, code, 0, inv.methods.bits());
                let words = write_identity(out, &inv.identity);
                out[at + 2] = byte(words.0);
                at
            }
            Self::InvitationWithAuth(digest) => {
                let at = begin(out, code, 0, 0);
                out.extend_from_slice(&digest.get());
                at
            }
            Self::InvitationWithUserAuth(auth) => {
                let at = begin(out, code, 0, 0);
                out.extend_from_slice(&auth.digest.get());
                push_padded(out, auth.username.as_str().as_bytes());
                at
            }
            Self::Accepted(identity) | Self::Pending(identity) => {
                let at = begin(out, code, 0, 0);
                let words = write_identity(out, identity);
                out[at + 2] = byte(words.0);
                at
            }
            Self::AuthRequired(c) => {
                let at = begin(out, code, 0, auth_state_code(c.state));
                out.extend_from_slice(&c.nonce.get());
                let words = write_identity(out, &c.identity);
                out[at + 2] = byte(words.0);
                at
            }
            Self::UserAuthRequired(c) => {
                let at = begin(out, code, 0, user_auth_state_code(c.state));
                out.extend_from_slice(&c.nonce.get());
                let words = write_identity(out, &c.identity);
                out[at + 2] = byte(words.0);
                at
            }
            Self::Ping(id) | Self::PingReply(id) => {
                let at = begin(out, code, 0, 0);
                push_word(out, id.get());
                at
            }
            Self::RetransmitRequest(req) => {
                let at = begin(out, code, 0, 0);
                out[at + 2..at + 4].copy_from_slice(&req.first.get().to_be_bytes());
                push_word(out, u32::from(req.count) << 16);
                at
            }
            Self::RetransmitError(err) => {
                let at = begin(out, code, err.reason.code(), 0);
                push_word(out, u32::from(err.first.get()) << 16);
                at
            }
            Self::SessionReset | Self::SessionResetReply | Self::ByeReply => begin(out, code, 0, 0),
            Self::Nak(nak) => {
                let at = begin(out, code, nak.reason.code(), 0);
                push_word(out, nak.refused.word());
                push_text(out, nak.text.as_str().as_bytes());
                at
            }
            Self::Bye(bye) => {
                let at = begin(out, code, bye.reason.code(), 0);
                push_text(out, bye.text.as_str().as_bytes());
                at
            }
            Self::UmpData(data) => {
                let at = begin(out, code, 0, 0);
                out[at + 2..at + 4].copy_from_slice(&data.sequence().get().to_be_bytes());
                for word in data.words() {
                    push_word(out, word);
                }
                at
            }
        };
        finish(out, at);
    }

    /// The command a header and its payload make. `payload` is the bytes that
    /// follow the header, as many as its payload length counts in words.
    /// The text of a Bye or NAK is read leniently (see [`Bye::text`]).
    ///
    /// # Errors
    ///
    /// A [`ParseError`] naming what is wrong: [`ParseError::Length`] when
    /// `payload` is not the header's payload length in bytes. Reserved bytes
    /// and bits are not read, and payload words past the defined fields are
    /// ignored (M2-124 section 5.3).
    pub fn parse(header: Header, payload: &[u8]) -> Result<Self, ParseError> {
        let words = usize::from(header.payload_words());
        let bad_length = || ParseError::Length {
            code: header.code(),
            words: header.payload_words(),
        };
        if payload.len() != words * 4 {
            return Err(bad_length());
        }
        match header.code() {
            code::INVITATION => {
                let (name, id) =
                    split_identity(usize::from(header.data1()), payload).ok_or_else(bad_length)?;
                Ok(Self::Invitation(Invitation {
                    methods: AuthMethods::from_bits(header.data2()),
                    identity: read_identity(name, id)?,
                }))
            }
            code::INVITATION_AUTH => {
                let digest = payload.get(..32).ok_or_else(bad_length)?;
                Ok(Self::InvitationWithAuth(read_digest(digest)))
            }
            code::INVITATION_USER_AUTH => {
                let digest = payload.get(..32).ok_or_else(bad_length)?;
                let name =
                    std::str::from_utf8(trimmed(&payload[32..])).map_err(ParseError::Utf8)?;
                let username = name.parse::<Username>().map_err(ParseError::Text)?;
                Ok(Self::InvitationWithUserAuth(Box::new(UserAuthentication {
                    digest: read_digest(digest),
                    username,
                })))
            }
            code::ACCEPTED | code::PENDING => {
                let (name, id) =
                    split_identity(usize::from(header.data1()), payload).ok_or_else(bad_length)?;
                let identity = read_identity(name, id)?;
                Ok(if header.code() == code::ACCEPTED {
                    Self::Accepted(identity)
                } else {
                    Self::Pending(identity)
                })
            }
            code::AUTH_REQUIRED | code::USER_AUTH_REQUIRED => {
                let (nonce, rest) = payload.split_first_chunk::<16>().ok_or_else(bad_length)?;
                let (name, id) =
                    split_identity(usize::from(header.data1()), rest).ok_or_else(bad_length)?;
                let nonce = Nonce::from_wire(*nonce).ok_or(ParseError::Nonce)?;
                let identity = read_identity(name, id)?;
                if header.code() == code::AUTH_REQUIRED {
                    let state = match header.data2() {
                        0 => AuthState::First,
                        1 => AuthState::DigestWrong,
                        _ => return Err(ParseError::Reserved),
                    };
                    Ok(Self::AuthRequired(Box::new(AuthChallenge {
                        state,
                        nonce,
                        identity,
                    })))
                } else {
                    let state = match header.data2() {
                        0 => UserAuthState::First,
                        1 => UserAuthState::DigestWrong,
                        2 => UserAuthState::UserNotFound,
                        _ => return Err(ParseError::Reserved),
                    };
                    Ok(Self::UserAuthRequired(Box::new(UserAuthChallenge {
                        state,
                        nonce,
                        identity,
                    })))
                }
            }
            code::PING | code::PING_REPLY => {
                let id = PingId::new(u32::from_be_bytes(
                    *payload.first_chunk::<4>().ok_or_else(bad_length)?,
                ));
                Ok(if header.code() == code::PING {
                    Self::Ping(id)
                } else {
                    Self::PingReply(id)
                })
            }
            code::RETRANSMIT_REQUEST => {
                let count = payload.get(..2).ok_or_else(bad_length)?;
                Ok(Self::RetransmitRequest(RetransmitRequest {
                    first: SequenceNumber::new(header.data()),
                    count: be16(count),
                }))
            }
            code::RETRANSMIT_ERROR => {
                let first = payload.get(..2).ok_or_else(bad_length)?;
                Ok(Self::RetransmitError(RetransmitRefusal {
                    reason: RetransmitErrorReason::from_code(header.data1()),
                    first: SequenceNumber::new(be16(first)),
                }))
            }
            code::SESSION_RESET => Ok(Self::SessionReset),
            code::SESSION_RESET_REPLY => Ok(Self::SessionResetReply),
            code::NAK => {
                let (refused, text) = payload.split_at_checked(4).ok_or_else(bad_length)?;
                let (text, text_cut) = read_advisory_text(text);
                Ok(Self::Nak(Box::new(Nak {
                    reason: NakReason::from_code(header.data1()),
                    refused: Header::from_word(u32::from_be_bytes([
                        refused[0], refused[1], refused[2], refused[3],
                    ])),
                    text,
                    text_cut,
                })))
            }
            code::BYE => {
                let (text, text_cut) = read_advisory_text(payload);
                Ok(Self::Bye(Box::new(Bye {
                    reason: ByeReason::from_code(header.data1()),
                    text,
                    text_cut,
                })))
            }
            code::BYE_REPLY => Ok(Self::ByeReply),
            code::UMP_DATA => {
                if words > MAX_UMP_DATA_WORDS {
                    return Err(bad_length());
                }
                let words: Vec<u32> = payload
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|w| u32::from_be_bytes(*w))
                    .collect();
                UmpData::from_words(SequenceNumber::new(header.data()), &words)
                    .map(Self::UmpData)
                    .map_err(ParseError::UmpData)
            }
            code => Err(ParseError::UnknownCode(code)),
        }
    }
}

/// Writes the name, then the Product Instance Id, each padded; returns the
/// words of each.
fn write_identity(out: &mut Vec<u8>, identity: &EndpointIdentity) -> (usize, usize) {
    let name = push_padded(out, identity.name().as_bytes());
    let id = push_padded(out, identity.instance_id().as_str().as_bytes());
    (name, id)
}

/// The name and Product Instance Id fields of a payload: the name is
/// `name_words` words long, the Id the words after it. `None` when the
/// lengths are outside what M2-124 Tables 10 to 17 allow.
fn split_identity(name_words: usize, payload: &[u8]) -> Option<(&[u8], &[u8])> {
    let total = payload.len() / 4;
    let id_words = total.checked_sub(name_words)?;
    let in_range =
        (1..=NAME_WORDS_MAX).contains(&name_words) && (1..=ID_WORDS_MAX).contains(&id_words);
    in_range.then(|| payload.split_at(name_words * 4))
}

fn read_digest(bytes: &[u8]) -> Digest {
    let mut digest = [0u8; 32];
    digest.copy_from_slice(&bytes[..32]);
    Digest::new(digest)
}
