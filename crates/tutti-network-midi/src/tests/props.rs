//! Properties over arbitrary input: the readers never panic, a command written
//! is a command read, and an endpoint fed any UDP packets answers only with
//! UDP packets a peer can read.

use std::net::SocketAddr;
use std::time::Duration;
use tutti_ump::Instant;

use proptest::prelude::*;
use std::num::NonZeroU16;

use crate::authentication::{
    Admission, Credentials, CryptoNonce, Digest, SecretState, UserState, Username,
};
use crate::invitation::Capabilities;
use crate::udp_payload::{Commands, SIGNATURE, SequenceNumber, UdpPayloadBuilder};
use crate::ump_data::{RetransmitErrorReason, UmpData};
use crate::{
    AuthChallenge, Bye, ByeText, Client, Command, EndpointIdentity, Header, Invitation, Nak,
    NakText, ParseError, PingId, RetransmitError, RetransmitRequest, Transmit, UserAuthChallenge,
    UserAuthentication, bye, nak,
};
use tutti_ump::Ump;
use tutti_ump::reserved::MaybeReserved;

use crate::tests::sim::{
    host_config_admitting, host_with_fixed_nonce, identity, max_queued_events, session_config,
};

fn identity_strategy() -> impl Strategy<Value = EndpointIdentity> {
    ("[A-Za-z0-9 ]{1,40}", "[A-Za-z0-9-]{1,40}").prop_map(|(name, id)| identity(&name, &id))
}

fn nonce_strategy() -> impl Strategy<Value = CryptoNonce> {
    proptest::array::uniform16(32u8..=126).prop_map(|bytes| CryptoNonce::new(bytes).unwrap())
}

fn digest_strategy() -> impl Strategy<Value = Digest> {
    proptest::array::uniform32(any::<u8>()).prop_map(Digest::new)
}

fn sequence() -> impl Strategy<Value = SequenceNumber> {
    any::<u16>().prop_map(SequenceNumber::new)
}

/// Whole UMPs: note-ons of the 64-bit message type.
fn packets() -> impl Strategy<Value = Vec<Ump>> {
    proptest::collection::vec(any::<u8>(), 0..=32).prop_map(|notes| {
        notes
            .into_iter()
            .map(|n| Ump::masked([0x4090_0000 | (u32::from(n & 0x7F) << 8), 0x8000_0000, 0, 0]))
            .collect()
    })
}

/// Any raw of a field of the enum `T`: the values its table defines and the
/// reserved ones, as the reader keeps them.
fn field<T: Copy + TryFrom<u8> + std::fmt::Debug>() -> impl Strategy<Value = MaybeReserved<T>> {
    any::<u8>().prop_map(MaybeReserved::from_raw)
}

fn command() -> impl Strategy<Value = Command> {
    let invitation = (identity_strategy(), 0u8..4).prop_map(|(identity, methods)| {
        Command::Invitation(Invitation {
            capabilities: Capabilities::from_bits_truncate(methods),
            identity,
        })
    });
    let auth_required = (
        field::<SecretState>(),
        nonce_strategy(),
        identity_strategy(),
    )
        .prop_map(|(state, nonce, identity)| {
            Command::InvitationReplyAuthenticationRequired(Box::new(AuthChallenge {
                state,
                nonce,
                identity,
            }))
        });
    let user_auth_required = (field::<UserState>(), nonce_strategy(), identity_strategy())
        .prop_map(|(state, nonce, identity)| {
            Command::InvitationReplyUserAuthenticationRequired(Box::new(UserAuthChallenge {
                state,
                nonce,
                identity,
            }))
        });
    let user_auth = (digest_strategy(), "[a-z]{1,40}").prop_map(|(digest, name)| {
        Command::InvitationWithUserAuthentication(Box::new(UserAuthentication {
            digest,
            username: Username::new(&name).unwrap(),
        }))
    });
    let nak = (field::<nak::Reason>(), any::<u32>(), "[a-z ]{0,60}").prop_map(
        |(reason, refused, text)| {
            Command::Nak(Box::new(Nak {
                reason,
                refused: Header::from_word(refused),
                text: NakText::new(&text).unwrap(),
            }))
        },
    );
    let bye = (field::<bye::Reason>(), "[a-z ]{0,60}").prop_map(|(reason, text)| {
        Command::Bye(Box::new(Bye {
            reason,
            text: ByeText::new(&text).unwrap(),
        }))
    });
    let data = (sequence(), packets()).prop_map(|(seq, packets)| {
        Command::UmpData(UmpData::new(seq, packets.iter().copied()).unwrap())
    });
    prop_oneof![
        invitation,
        digest_strategy().prop_map(Command::InvitationWithAuthentication),
        user_auth,
        identity_strategy().prop_map(Command::InvitationReplyAccepted),
        identity_strategy().prop_map(Command::InvitationReplyPending),
        auth_required,
        user_auth_required,
        any::<u32>().prop_map(|id| Command::Ping(PingId::new(id))),
        any::<u32>().prop_map(|id| Command::PingReply(PingId::new(id))),
        (sequence(), any::<u16>()).prop_map(|(first, count)| {
            Command::RetransmitRequest(RetransmitRequest {
                first,
                count: NonZeroU16::new(count),
            })
        }),
        (field::<RetransmitErrorReason>(), sequence()).prop_map(|(reason, first)| {
            Command::RetransmitError(RetransmitError { reason, first })
        }),
        Just(Command::SessionReset),
        Just(Command::SessionResetReply),
        nak,
        bye,
        Just(Command::ByeReply),
        data,
    ]
}

/// The padding of the string field of `len` bytes at `start`: the bytes that
/// complete its last word, and where the next field begins. An empty string
/// takes one word when the field is required and none when it is optional.
fn padding(start: usize, len: usize, required: bool) -> (std::ops::Range<usize>, usize) {
    let words = if required {
        len.div_ceil(4).max(1)
    } else {
        len.div_ceil(4)
    };
    (start + len..start + words * 4, start + words * 4)
}

/// One reserved range.
fn one_range(range: std::ops::Range<usize>) -> Vec<std::ops::Range<usize>> {
    vec![range]
}

/// The padding of a name field and the Product Instance Id field after it.
fn identity_padding(start: usize, identity: &EndpointIdentity) -> Vec<std::ops::Range<usize>> {
    let (name, next) = padding(start, identity.endpoint_name().as_bytes().len(), true);
    let (id, _) = padding(next, identity.product_instance_id().as_str().len(), true);
    vec![name, id]
}

/// The bytes of `command` as written that M2-124 Tables 8 to 34 leave reserved
/// or unused, and so section 5.3 and 5.4 require to be zero. A Command
/// Specific Data byte that carries a value is not listed.
fn reserved_bytes(command: &Command) -> Vec<std::ops::Range<usize>> {
    match command {
        // Table 10: the name and Product Instance Id fields are padded.
        Command::Invitation(invitation) => identity_padding(4, &invitation.identity),
        // Tables 18, 20, 21, 22, 23 and 28: Command Specific Data 1 and 2
        // are reserved.
        Command::InvitationWithAuthentication(_)
        | Command::Ping(_)
        | Command::PingReply(_)
        | Command::SessionReset
        | Command::SessionResetReply
        | Command::ByeReply => one_range(2..4),
        // Table 19: Command Specific Data 1 and 2, and the user name padding.
        Command::InvitationWithUserAuthentication(auth) => {
            let mut ranges = one_range(2..4);
            ranges.push(padding(4 + 32, auth.username.as_str().len(), true).0);
            ranges
        }
        // Tables 12 and 13: Command Specific Data 2, and the field padding.
        Command::InvitationReplyAccepted(identity) | Command::InvitationReplyPending(identity) => {
            let mut ranges = one_range(3..4);
            ranges.extend(identity_padding(4, identity));
            ranges
        }
        // Tables 14 and 16: the field padding after the 16-byte nonce.
        Command::InvitationReplyAuthenticationRequired(c) => identity_padding(4 + 16, &c.identity),
        Command::InvitationReplyUserAuthenticationRequired(c) => {
            identity_padding(4 + 16, &c.identity)
        }
        // Table 30: the payload word is the count and 16 reserved bits.
        Command::RetransmitRequest(_) => one_range(6..8),
        // Table 31: Command Specific Data 2, and the low half of the payload word.
        Command::RetransmitError(_) => vec![3..4, 6..8],
        // Table 24: Command Specific Data 2, and the text padding.
        Command::Nak(nak) => vec![3..4, padding(8, nak.text.as_str().len(), false).0],
        // Table 26: Command Specific Data 2, and the text padding.
        Command::Bye(bye) => vec![3..4, padding(4, bye.text.as_str().len(), false).0],
        // Table 29: no reserved byte.
        Command::UmpData(_) => vec![],
    }
}

fn signed(bytes: &[u8]) -> Vec<u8> {
    let mut all = SIGNATURE.to_be_bytes().to_vec();
    all.extend_from_slice(bytes);
    all
}

/// `command` as it reads back from its own UDP packet: the text a peer sent cut
/// is written whole, so its count of cut bytes reads none.
fn written_whole(mut command: Command) -> Command {
    match &mut command {
        Command::Nak(nak) => nak.text = NakText::new(nak.text.as_str()).unwrap(),
        Command::Bye(bye) => bye.text = ByeText::new(bye.text.as_str()).unwrap(),
        _ => {}
    }
    command
}

proptest! {
    /// Any bytes, with and without the signature in front, are read or refused
    /// by name, never a panic; a command that is read writes back to a UDP packet
    /// that reads as the same command.
    #[test]
    fn arbitrary_bytes_through_the_udp_packet_reader_never_panic(
        bytes in proptest::collection::vec(any::<u8>(), 0..400),
    ) {
        for udp_packet in [bytes.clone(), signed(&bytes)] {
            let Ok(commands) = Commands::new(&udp_packet) else { continue };
            for command in commands.flatten() {
                let mut builder = UdpPayloadBuilder::new();
                builder.push(&command);
                let again: Vec<_> = Commands::new(&builder.finish()).unwrap().collect();
                prop_assert_eq!(again, vec![Ok(written_whole(command))]);
            }
        }
    }

    /// A header with any payload, of any length, is read or refused by name.
    #[test]
    fn an_arbitrary_header_and_payload_never_panic_the_command_reader(
        word in any::<u32>(),
        payload in proptest::collection::vec(any::<u32>(), 0..280),
    ) {
        let header = Header::from_word(word);
        let result = Command::decode(header, &payload);
        if payload.len() != usize::from(header.payload_words()) {
            prop_assert_eq!(
                result,
                Err(match header.code() {
                    MaybeReserved::Value(code) => ParseError::Length {
                        code,
                        words: header.payload_words(),
                    },
                    MaybeReserved::Reserved(raw) => ParseError::UnknownCode(raw),
                })
            );
        }
        // The same header over a payload of exactly its length.
        let exact = vec![0xA5A5_A5A5; usize::from(header.payload_words())];
        let _ = Command::decode(header, &exact);
    }

    /// Every reserved or unused byte of a command written is zero, and so is
    /// every reserved bit of an Invitation's Authentication Methods byte.
    /// Spec: m2-124/5.3#5, m2-124/5.4#1
    #[test]
    fn every_reserved_field_and_unused_byte_of_a_written_command_is_zero(command in command()) {
        let mut words: Vec<u32> = Vec::new();
        command.encode(&mut words);
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_be_bytes()).collect();
        for range in reserved_bytes(&command) {
            prop_assert!(
                bytes[range.clone()].iter().all(|&b| b == 0),
                "{command:?} wrote {:?} in {range:?}",
                &bytes[range.clone()]
            );
        }
        if matches!(command, Command::Invitation(_)) {
            prop_assert_eq!(bytes[3] & !0b11, 0, "reserved method bits");
        }
    }

    /// A command written is the command read back, from its own UDP packet.
    #[test]
    fn a_command_written_is_the_command_parsed(commands in proptest::collection::vec(command(), 1..6)) {
        let mut builder = UdpPayloadBuilder::new();
        for command in &commands {
            builder.push(command);
        }
        let bytes = builder.finish();
        let read: Vec<_> = Commands::new(&bytes)
            .unwrap()
            .map(|c| c.unwrap())
            .collect();
        prop_assert_eq!(read, commands);
    }
}

/// A UDP packet a peer might send: arbitrary bytes after the signature, or
/// commands that were written whole.
fn udp_packet() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        proptest::collection::vec(any::<u8>(), 0..200).prop_map(|bytes| signed(&bytes)),
        proptest::collection::vec(command(), 1..4).prop_map(|commands| {
            let mut builder = UdpPayloadBuilder::new();
            for command in &commands {
                builder.push(command);
            }
            builder.finish()
        }),
    ]
}

fn peer(index: u8) -> SocketAddr {
    SocketAddr::from(([10, 0, 0, index + 1], 50_000))
}

/// What an endpoint sent is a UDP packet a peer reads whole.
fn assert_readable(transmits: impl Iterator<Item = Transmit>) -> Result<(), TestCaseError> {
    for transmit in transmits {
        let commands = Commands::new(&transmit.udp_packet);
        prop_assert!(commands.is_ok(), "sent without the signature");
        for command in commands.unwrap() {
            prop_assert!(
                command.is_ok(),
                "sent a command a peer refuses: {command:?}"
            );
        }
    }
    Ok(())
}

proptest! {
    /// A Host fed any UDP packets from a few peers, with the clock moving between
    /// them, never panics and answers only in UDP packets a peer can read.
    #[test]
    fn any_udp_packets_into_a_host_never_panic_and_the_answers_are_readable(
        steps in proptest::collection::vec((0u8..3, udp_packet(), 0u64..3_000), 1..40),
        admission in 0u8..4,
    ) {
        let identity = identity("Studio", "HOST-1");
        let config = host_config_admitting(identity, match admission {
            0 => Admission::Open,
            1 => Admission::Invitation,
            2 => Admission::SharedSecret("1234".into()),
            _ => Admission::Users(vec![(Username::new("Rosa").unwrap(), "pw".to_owned())].into()),
        });
        let mut host = host_with_fixed_nonce(config);
        let mut now = Instant::from_micros(0);
        for (from, bytes, advance_ms) in steps {
            host.on_udp_packet(peer(from), &bytes, now);
            now += Duration::from_millis(advance_ms);
            host.on_timeout(now);
            assert_readable(std::iter::from_fn(|| host.next_transmit()))?;
            while host.next_event().is_some() {}
        }
    }

    /// A Client fed any UDP packets from its Host never panics and answers only
    /// in UDP packets a peer can read.
    #[test]
    fn any_udp_packets_into_a_client_never_panic_and_the_answers_are_readable(
        steps in proptest::collection::vec((udp_packet(), 0u64..3_000), 1..40),
        secret in any::<bool>(),
    ) {
        let identity = identity("Laptop", "CLIENT-1");
        let credentials = if secret {
            Credentials::default().secret("1234")
        } else {
            Credentials::default()
        };
        let mut now = Instant::from_micros(0);
        let mut client = Client::new(identity, credentials, session_config(), peer(0), max_queued_events(), now);
        client.connect(now);
        for (bytes, advance_ms) in steps {
            client.on_udp_packet(peer(0), &bytes, now);
            now += Duration::from_millis(advance_ms);
            client.on_timeout(now);
            assert_readable(std::iter::from_fn(|| client.next_transmit()))?;
            while client.next_event().is_some() {}
        }
    }
}
