//! [`Command`]: one Command Packet (M2-124 section 5.4) as a value, with the
//! one writer and the one reader of its bytes.

use tutti_ump::stream::{ENDPOINT_NAME_BYTES, INSTANCE_ID_BYTES, InstanceIdError, NameError};

use tutti_ump::{BoundedText, BoundedTextError, Field, Reserved};

/// The most words an Endpoint Name takes in a command: its bytes padded to words.
const NAME_WORDS_MAX: usize = ENDPOINT_NAME_BYTES.div_ceil(4);
/// The most words a Product Instance Id takes in a command: its bytes padded to words.
const ID_WORDS_MAX: usize = INSTANCE_ID_BYTES.div_ceil(4);
use crate::header::data_of;
use crate::reason::{auth_state_code, user_auth_state_code};
use crate::ump_data::MAX_UMP_DATA_WORDS;
use crate::{
    AuthState, ByeReason, ByeText, CommandCode, Digest, EndpointIdentity, Header, NakReason,
    NakText, Nonce, RetransmitErrorReason, SequenceNumber, UmpData, UmpDataError, UserAuthState,
    Username,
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
    padded(identity.name().as_bytes()).chain(padded(identity.instance_id().as_str().as_bytes()))
}

/// How many words the identity takes, and how many of them are the name.
fn identity_len(identity: &EndpointIdentity) -> (usize, usize) {
    let name = words_of(identity.name().as_bytes().len());
    (name, name + words_of(identity.instance_id().as_str().len()))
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
    let name = std::str::from_utf8(&name).map_err(ParseError::Utf8)?;
    let id = std::str::from_utf8(&id).map_err(ParseError::Utf8)?;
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
fn read_advisory_text<const MAX: usize>(words: &[u32]) -> (BoundedText<0, MAX>, usize) {
    let field = text_bytes(words);
    let valid = match std::str::from_utf8(&field) {
        Ok(text) => text,
        Err(e) => std::str::from_utf8(&field[..e.valid_up_to()]).unwrap_or_default(),
    };
    (
        BoundedText::new(valid).unwrap_or_default(),
        field.len() - valid.len(),
    )
}

impl Command {
    /// The Command Code.
    #[must_use]
    pub const fn code(&self) -> CommandCode {
        match self {
            Self::Invitation(_) => CommandCode::Invitation,
            Self::InvitationWithAuth(_) => CommandCode::InvitationWithAuth,
            Self::InvitationWithUserAuth(_) => CommandCode::InvitationWithUserAuth,
            Self::Accepted(_) => CommandCode::Accepted,
            Self::Pending(_) => CommandCode::Pending,
            Self::AuthRequired(_) => CommandCode::AuthRequired,
            Self::UserAuthRequired(_) => CommandCode::UserAuthRequired,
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
            Self::Invitation(inv) => identity_len(&inv.identity).1,
            Self::Accepted(identity) | Self::Pending(identity) => identity_len(identity).1,
            Self::AuthRequired(c) => 4 + identity_len(&c.identity).1,
            Self::UserAuthRequired(c) => 4 + identity_len(&c.identity).1,
            Self::InvitationWithAuth(_) => 8,
            Self::InvitationWithUserAuth(auth) => 8 + words_of(auth.username.as_str().len()),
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
    pub fn header(&self) -> Header {
        let words = self.payload_words();
        let new = |data| Header::new(self.code(), words, data);
        let name_words =
            |identity: &EndpointIdentity| u8::try_from(identity_len(identity).0).unwrap_or(u8::MAX);
        match self {
            Self::Invitation(inv) => new(data_of(name_words(&inv.identity), inv.methods.bits())),
            Self::Accepted(identity) | Self::Pending(identity) => {
                new(data_of(name_words(identity), 0))
            }
            Self::AuthRequired(c) => {
                new(data_of(name_words(&c.identity), auth_state_code(c.state)))
            }
            Self::UserAuthRequired(c) => new(data_of(
                name_words(&c.identity),
                user_auth_state_code(c.state),
            )),
            Self::RetransmitRequest(req) => new(req.first.get()),
            Self::RetransmitError(err) => new(data_of(err.reason.code(), 0)),
            Self::Nak(nak) => new(data_of(nak.reason.code(), 0)),
            Self::Bye(bye) => new(data_of(bye.reason.code(), 0)),
            Self::UmpData(data) => new(data.sequence().get()),
            Self::InvitationWithAuth(_)
            | Self::InvitationWithUserAuth(_)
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
    pub fn encode(&self, out: &mut impl Extend<u32>) {
        out.extend([self.header().word()]);
        match self {
            Self::Invitation(inv) => out.extend(identity_words(&inv.identity)),
            Self::Accepted(identity) | Self::Pending(identity) => {
                out.extend(identity_words(identity));
            }
            Self::AuthRequired(c) => {
                out.extend(padded(&c.nonce.get()));
                out.extend(identity_words(&c.identity));
            }
            Self::UserAuthRequired(c) => {
                out.extend(padded(&c.nonce.get()));
                out.extend(identity_words(&c.identity));
            }
            Self::InvitationWithAuth(digest) => out.extend(padded(&digest.get())),
            Self::InvitationWithUserAuth(auth) => {
                out.extend(padded(&auth.digest.get()));
                out.extend(padded(auth.username.as_str().as_bytes()));
            }
            Self::Ping(id) | Self::PingReply(id) => out.extend([id.get()]),
            Self::RetransmitRequest(req) => out.extend([u32::from(req.count) << 16]),
            Self::RetransmitError(err) => out.extend([u32::from(err.first.get()) << 16]),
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
    pub fn decode(header: Header, payload: &[u32]) -> Result<Self, ParseError> {
        let code = match header.code() {
            Field::Value(code) => code,
            Field::Reserved(raw) => return Err(ParseError::UnknownCode(raw)),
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
                methods: AuthMethods::from_bits(header.data2()),
                identity: read_identity(name_words, payload, bad_length)?,
            })),
            CommandCode::InvitationWithAuth => {
                let (digest, _) = payload.split_first_chunk::<8>().ok_or_else(bad_length)?;
                Ok(Self::InvitationWithAuth(Digest::new(bytes_of(digest))))
            }
            CommandCode::InvitationWithUserAuth => {
                let (digest, name) = payload.split_first_chunk::<8>().ok_or_else(bad_length)?;
                let name = text_bytes(name);
                let name = std::str::from_utf8(&name).map_err(ParseError::Utf8)?;
                let username = name.parse::<Username>().map_err(ParseError::Text)?;
                Ok(Self::InvitationWithUserAuth(Box::new(UserAuthentication {
                    digest: Digest::new(bytes_of(digest)),
                    username,
                })))
            }
            CommandCode::Accepted => Ok(Self::Accepted(read_identity(
                name_words, payload, bad_length,
            )?)),
            CommandCode::Pending => Ok(Self::Pending(read_identity(
                name_words, payload, bad_length,
            )?)),
            CommandCode::AuthRequired => {
                let (nonce, raw_state, identity) = read_challenge(header, payload, bad_length)?;
                let state = match raw_state {
                    0 => AuthState::First,
                    1 => AuthState::DigestWrong,
                    _ => return Err(ParseError::Reserved),
                };
                Ok(Self::AuthRequired(Box::new(AuthChallenge {
                    state,
                    nonce,
                    identity,
                })))
            }
            CommandCode::UserAuthRequired => {
                let (nonce, raw_state, identity) = read_challenge(header, payload, bad_length)?;
                let state = match raw_state {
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
                    count: (word >> 16) as u16,
                }))
            }
            CommandCode::RetransmitError => {
                let word = *payload.first().ok_or_else(bad_length)?;
                Ok(Self::RetransmitError(RetransmitRefusal {
                    reason: RetransmitErrorReason::from_code(header.data1()),
                    first: SequenceNumber::new((word >> 16) as u16),
                }))
            }
            CommandCode::SessionReset => Ok(Self::SessionReset),
            CommandCode::SessionResetReply => Ok(Self::SessionResetReply),
            CommandCode::Nak => {
                let (refused, text) = payload.split_first().ok_or_else(bad_length)?;
                let (text, text_cut) = read_advisory_text(text);
                Ok(Self::Nak(Box::new(Nak {
                    reason: NakReason::from_code(header.data1()),
                    refused: Header::from_word(*refused),
                    text,
                    text_cut,
                })))
            }
            CommandCode::Bye => {
                let (text, text_cut) = read_advisory_text(payload);
                Ok(Self::Bye(Box::new(Bye {
                    reason: ByeReason::from_code(header.data1()),
                    text,
                    text_cut,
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

/// The nonce, the raw Authentication State and the identity of a challenge.
fn read_challenge(
    header: Header,
    payload: &[u32],
    bad_length: impl Fn() -> ParseError,
) -> Result<(Nonce, u8, EndpointIdentity), ParseError> {
    let (nonce, rest) = payload.split_first_chunk::<4>().ok_or_else(&bad_length)?;
    let identity = read_identity(usize::from(header.data1()), rest, bad_length)?;
    let nonce = Nonce::from_wire(bytes_of(nonce)).ok_or(ParseError::Nonce)?;
    Ok((nonce, header.data2(), identity))
}
