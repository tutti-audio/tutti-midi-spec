//! The wire format: byte layouts from the specification's tables and
//! examples, the refusals, and sequence numbers.

use crate::authentication::{CryptoNonce, Digest, SecretState, UserState, Username};
use crate::invitation::Capabilities;
use crate::udp_payload::{
    CommandCode, Commands, SIGNATURE, SequenceNumber, SignatureError, UdpPayloadBuilder,
};
use crate::ump_data::{RetransmitErrorReason, UmpData, UmpDataError};
use crate::{
    AuthChallenge, Bye, ByeText, Command, EndpointIdentity, Header, IdentityError, Invitation, Nak,
    NakText, ParseError, PingId, RetransmitError, RetransmitRequest, UserAuthChallenge,
    UserAuthentication, bye, nak,
};
use std::num::{NonZeroU16, NonZeroUsize};

use tutti_ump::Ump;
use tutti_ump::reserved::MaybeReserved;
use tutti_ump::reserved::Reserved;

use crate::tests::sim::identity;

const SIGNATURE_BYTES: [u8; 4] = *b"MIDI";

/// The reserved raw a Command Code that is not in Table 8 reads as.
fn reserved_code(raw: u8) -> Reserved {
    match MaybeReserved::<CommandCode>::from_raw(raw) {
        MaybeReserved::Reserved(reserved) => reserved,
        MaybeReserved::Value(code) => panic!("{raw:#04x} is {code:?}, no reserved code"),
    }
}

fn udp_packet(commands: &[Command]) -> Vec<u8> {
    let mut b = UdpPayloadBuilder::new();
    for c in commands {
        b.push(c);
    }
    b.finish()
}

fn single_command(bytes: &[u8]) -> Result<Command, crate::udp_payload::Refused> {
    let mut all: Vec<u8> = SIGNATURE_BYTES.to_vec();
    all.extend_from_slice(bytes);
    let mut it = Commands::new(&all).unwrap();
    let first = it.next().unwrap();
    assert!(it.next().is_none(), "one command only");
    first
}

fn command_bytes(command: &Command) -> Vec<u8> {
    let mut words: Vec<u32> = Vec::new();
    command.encode(&mut words);
    words.iter().flat_map(|w| w.to_be_bytes()).collect()
}

/// Spec: m2-124/5.2#1
#[test]
fn signature_is_midi_in_ascii() {
    assert_eq!(SIGNATURE, 0x4D49_4449);
    assert_eq!(&udp_packet(&[])[..], b"MIDI");
}

/// Spec: m2-124/6.4#14, m2-124/6.4#17
#[test]
fn invitation_matches_the_specification_example_byte_for_byte() {
    // M2-124 A.1.1: capabilities 0, name "MyDev" (padded with zero), id "8shYe3h5".
    let invitation = Command::Invitation(Invitation {
        capabilities: Capabilities::empty(),
        identity: identity("MyDev", "8shYe3h5"),
    });
    let expected: Vec<u8> = [
        &[0x4D, 0x49, 0x44, 0x49][..],
        &[0x01, 0x04, 0x02, 0x00],
        b"MyDev\0\0\0",
        b"8shYe3h5",
    ]
    .concat();
    assert_eq!(udp_packet(std::slice::from_ref(&invitation)), expected);
    assert_eq!(single_command(&expected[4..]).unwrap(), invitation);
}

/// Spec: m2-124/A.1.2
#[test]
fn ump_data_matches_the_timing_clock_example() {
    // M2-124 A.1.2: sequence 0x0010, one Timing Clock word on group 0.
    let data = UmpData::new(
        SequenceNumber::new(0x10),
        [Ump::masked([0x10F8_0000, 0, 0, 0])],
    )
    .unwrap();
    let expected = [
        0x4D, 0x49, 0x44, 0x49, 0xFF, 0x01, 0x00, 0x10, 0x10, 0xF8, 0x00, 0x00,
    ];
    assert_eq!(udp_packet(&[Command::UmpData(data)]), expected);
}

/// Spec: m2-124/7.1#7
#[test]
fn one_command_holds_two_umps_in_order() {
    // M2-124 A.1.3: Note On and Note Off on group 6 channel 1 under sequence 0x0011.
    let on = Ump::masked([0x4590_4000, 0x1234_0000, 0, 0]);
    let off = Ump::masked([0x4580_4000, 0x0100_0000, 0, 0]);
    let data = UmpData::new(SequenceNumber::new(0x11), [on, off]).unwrap();
    let expected = [
        0x4D, 0x49, 0x44, 0x49, 0xFF, 0x04, 0x00, 0x11, 0x45, 0x90, 0x40, 0x00, 0x12, 0x34, 0x00,
        0x00, 0x45, 0x80, 0x40, 0x00, 0x01, 0x00, 0x00, 0x00,
    ];
    assert_eq!(udp_packet(&[Command::UmpData(data.clone())]), expected);
    assert_eq!(data.packets(), [on, off]);
}

/// Spec: m2-124/7.1#10
#[test]
fn a_udp_packet_carries_several_ump_data_commands() {
    // M2-124 A.1.4: sequences 0x3456 and 0x3457, one UMP each.
    let on = Ump::masked([0x4590_4000, 0x1234_0000, 0, 0]);
    let off = Ump::masked([0x4580_4000, 0x0100_0000, 0, 0]);
    let a = Command::UmpData(UmpData::new(SequenceNumber::new(0x3456), [on]).unwrap());
    let b = Command::UmpData(UmpData::new(SequenceNumber::new(0x3457), [off]).unwrap());
    let expected = [
        0x4D, 0x49, 0x44, 0x49, 0xFF, 0x02, 0x34, 0x56, 0x45, 0x90, 0x40, 0x00, 0x12, 0x34, 0x00,
        0x00, 0xFF, 0x02, 0x34, 0x57, 0x45, 0x80, 0x40, 0x00, 0x01, 0x00, 0x00, 0x00,
    ];
    let bytes = udp_packet(&[a.clone(), b.clone()]);
    assert_eq!(bytes, expected);
    let parsed: Vec<_> = Commands::new(&bytes).unwrap().map(Result::unwrap).collect();
    assert_eq!(parsed, vec![a, b]);
}

/// Spec: m2-124/7.2.1#1
#[test]
fn zero_length_ump_data_is_a_header_alone() {
    let idle = Command::UmpData(UmpData::idle(SequenceNumber::new(7)));
    assert_eq!(command_bytes(&idle), [0xFF, 0x00, 0x00, 0x07]);
    let Command::UmpData(d) = single_command(&command_bytes(&idle)).unwrap() else {
        panic!()
    };
    assert_eq!(d.word_count(), 0);
}

/// Spec: m2-124/6.11#8, m2-124/6.12#1, m2-124/6.17#1
#[test]
fn session_commands_without_payload_are_a_zero_length_header() {
    assert_eq!(command_bytes(&Command::SessionReset), [0x82, 0, 0, 0]);
    assert_eq!(command_bytes(&Command::SessionResetReply), [0x83, 0, 0, 0]);
    assert_eq!(command_bytes(&Command::ByeReply), [0xF1, 0, 0, 0]);
}

/// Spec: m2-124/6.13#4, m2-124/6.14#4
#[test]
fn ping_and_ping_reply_carry_the_id_in_one_payload_word() {
    assert_eq!(
        command_bytes(&Command::Ping(PingId::new(0x0102_0304))),
        [0x20, 0x01, 0, 0, 1, 2, 3, 4]
    );
    assert_eq!(
        command_bytes(&Command::PingReply(PingId::new(0xDEAD_BEEF))),
        [0x21, 0x01, 0, 0, 0xDE, 0xAD, 0xBE, 0xEF]
    );
}

/// Spec: m2-124/7.2.3#1, m2-124/7.2.3#4
#[test]
fn retransmit_request_puts_the_sequence_in_the_header_and_the_count_in_the_payload() {
    let request = Command::RetransmitRequest(RetransmitRequest {
        first: SequenceNumber::new(0xFFFE),
        count: Some(NonZeroU16::new(3).unwrap()),
    });
    assert_eq!(
        command_bytes(&request),
        [0x80, 0x01, 0xFF, 0xFE, 0x00, 0x03, 0, 0]
    );
    assert_eq!(single_command(&command_bytes(&request)).unwrap(), request);
}

/// Spec: m2-124/7.2.3#5, m2-124/7.2.4#1
#[test]
fn retransmit_error_puts_the_reason_in_the_header_and_the_sequence_in_the_payload() {
    let err = Command::RetransmitError(RetransmitError {
        reason: MaybeReserved::Value(RetransmitErrorReason::TransmitBufferDoesNotContainCommand),
        first: SequenceNumber::new(0x1234),
    });
    assert_eq!(
        command_bytes(&err),
        [0x81, 0x01, 0x01, 0x00, 0x12, 0x34, 0, 0]
    );
    assert_eq!(single_command(&command_bytes(&err)).unwrap(), err);
}

/// Spec: m2-124/5.3#2, m2-124/6.15#3
#[test]
fn nak_carries_the_refused_header_then_padded_text() {
    let nak = Command::Nak(Box::new(Nak {
        reason: MaybeReserved::Value(nak::Reason::CommandNotSupported),
        refused: Header::from_word(0xAB00_0000),
        text: NakText::new("hello").unwrap(),
    }));
    assert_eq!(
        command_bytes(&nak),
        [
            0x8F, 0x03, 0x01, 0x00, 0xAB, 0, 0, 0, b'h', b'e', b'l', b'l', b'o', 0, 0, 0
        ]
    );
    assert_eq!(single_command(&command_bytes(&nak)).unwrap(), nak);
    let bare = Command::Nak(Box::new(Nak {
        reason: MaybeReserved::Value(nak::Reason::CommandMalformed),
        refused: Header::from_word(0x2001_0000),
        text: NakText::default(),
    }));
    assert_eq!(
        command_bytes(&bare)[1],
        1,
        "a NAK with no text has a one-word payload"
    );
}

/// Spec: m2-124/5.3#4, m2-124/6.16#6
#[test]
fn bye_carries_the_reason_in_the_header_and_optional_text() {
    let plain = Command::Bye(Box::new(Bye::new(bye::Reason::Timeout)));
    assert_eq!(command_bytes(&plain), [0xF0, 0x00, 0x04, 0x00]);
    let worded = Command::Bye(Box::new(Bye {
        reason: MaybeReserved::Value(bye::Reason::UserTerminatedSession),
        text: ByeText::new("bye").unwrap(),
    }));
    assert_eq!(
        command_bytes(&worded),
        [0xF0, 0x01, 0x01, 0x00, b'b', b'y', b'e', 0]
    );
    assert_eq!(single_command(&command_bytes(&worded)).unwrap(), worded);
}

/// M2-124 §6.16 Table 27 names these codes; every other is reserved, and each reads back.
///
/// Spec: m2-124/6.16#9
#[test]
fn bye_reasons_round_trip_every_code_including_reserved() {
    for code in 0..=255u8 {
        assert_eq!(MaybeReserved::<bye::Reason>::from_raw(code).to_raw(), code);
    }
    use bye::Reason as R;
    let named = [
        (0x00, R::UnknownOrUndefined),
        (0x01, R::UserTerminatedSession),
        (0x02, R::PowerDown),
        (0x03, R::TooManyMissingUmpPackets),
        (0x04, R::Timeout),
        (0x05, R::SessionNotEstablished),
        (0x06, R::NoPendingSession),
        (0x07, R::ProtocolError),
        (0x40, R::TooManyOpenedSessions),
        (0x41, R::MissingPriorInvitation),
        (0x42, R::UserDidNotAccept),
        (0x43, R::AuthenticationFailed),
        (0x44, R::UsernameNotFound),
        (0x45, R::NoMatchingAuthenticationMethod),
        (0x80, R::InvitationCanceled),
    ];
    for code in 0..=255u8 {
        let read = MaybeReserved::<R>::from_raw(code);
        match named.iter().find(|(raw, _)| *raw == code) {
            Some(&(_, reason)) => assert_eq!(read, MaybeReserved::Value(reason)),
            None => assert!(matches!(read, MaybeReserved::Reserved(_)), "{code:#04x}"),
        }
    }
}

/// The values of Tables 15, 17, 25, 27 and 32.
#[test]
fn the_reason_and_state_values_are_those_of_the_tables() {
    let auth = [
        (SecretState::FirstAuthenticationRequest, 0),
        (SecretState::DigestNotCorrect, 1),
    ];
    for (state, raw) in auth {
        assert_eq!(state.get(), raw);
    }
    let user = [
        (UserState::FirstAuthenticationRequest, 0),
        (UserState::DigestNotCorrect, 1),
        (UserState::UsernameNotFound, 2),
    ];
    for (state, raw) in user {
        assert_eq!(state.get(), raw);
    }
    let retransmit = [
        (RetransmitErrorReason::Unknown, 0),
        (
            RetransmitErrorReason::TransmitBufferDoesNotContainCommand,
            1,
        ),
    ];
    for (reason, raw) in retransmit {
        assert_eq!(reason.get(), raw);
    }
    let nak = [
        (nak::Reason::Other, 0x00),
        (nak::Reason::CommandNotSupported, 0x01),
        (nak::Reason::CommandNotExpected, 0x02),
        (nak::Reason::CommandMalformed, 0x03),
        (nak::Reason::BadPingReply, 0x20),
    ];
    for (reason, raw) in nak {
        assert_eq!(reason.get(), raw);
    }
    let bye = [
        (bye::Reason::UnknownOrUndefined, 0x00),
        (bye::Reason::UserTerminatedSession, 0x01),
        (bye::Reason::PowerDown, 0x02),
        (bye::Reason::TooManyMissingUmpPackets, 0x03),
        (bye::Reason::Timeout, 0x04),
        (bye::Reason::SessionNotEstablished, 0x05),
        (bye::Reason::NoPendingSession, 0x06),
        (bye::Reason::ProtocolError, 0x07),
        (bye::Reason::TooManyOpenedSessions, 0x40),
        (bye::Reason::MissingPriorInvitation, 0x41),
        (bye::Reason::UserDidNotAccept, 0x42),
        (bye::Reason::AuthenticationFailed, 0x43),
        (bye::Reason::UsernameNotFound, 0x44),
        (bye::Reason::NoMatchingAuthenticationMethod, 0x45),
        (bye::Reason::InvitationCanceled, 0x80),
    ];
    assert_eq!(bye.len(), bye::Reason::ALL.len());
    for (reason, raw) in bye {
        assert_eq!(reason.get(), raw);
    }
}

/// Spec: m2-124/6.5#5, m2-124/6.5#8, m2-124/6.6#1
#[test]
fn accepted_and_pending_carry_the_host_identity_like_an_invitation() {
    let id = identity("Studio", "HOST-1");
    let accepted = Command::InvitationReplyAccepted(id);
    // Name "Studio" is 2 words, id "HOST-1" 2 words.
    assert_eq!(
        command_bytes(&accepted),
        [
            0x10, 0x04, 0x02, 0x00, b'S', b't', b'u', b'd', b'i', b'o', 0, 0, b'H', b'O', b'S',
            b'T', b'-', b'1', 0, 0
        ]
    );
    assert_eq!(command_bytes(&Command::InvitationReplyPending(id))[0], 0x11);
    assert_eq!(single_command(&command_bytes(&accepted)).unwrap(), accepted);
}

/// Spec: m2-124/6.7#1, m2-124/6.7#12, m2-124/6.7#14
#[test]
fn authentication_required_puts_the_state_in_data_two_and_the_nonce_before_the_name() {
    let nonce = CryptoNonce::new(*b"nUWrn*@#$hjfwnkL").unwrap();
    let c = Command::InvitationReplyAuthenticationRequired(Box::new(AuthChallenge {
        state: MaybeReserved::Value(SecretState::DigestNotCorrect),
        nonce,
        identity: identity("Studio", "HOST-1"),
    }));
    let bytes = command_bytes(&c);
    // payload: 4 nonce + 2 name + 2 id words; csd1 is the name's 2 words.
    assert_eq!(&bytes[..4], [0x12, 0x08, 0x02, 0x01]);
    assert_eq!(&bytes[4..20], b"nUWrn*@#$hjfwnkL");
    assert_eq!(&bytes[20..28], b"Studio\0\0");
    assert_eq!(single_command(&bytes).unwrap(), c);
}

/// Spec: m2-124/6.8#1, m2-124/6.8#10
#[test]
fn user_authentication_required_has_three_states() {
    for (state, byte) in [
        (UserState::FirstAuthenticationRequest, 0),
        (UserState::DigestNotCorrect, 1),
        (UserState::UsernameNotFound, 2),
    ] {
        let c = Command::InvitationReplyUserAuthenticationRequired(Box::new(UserAuthChallenge {
            state: MaybeReserved::Value(state),
            nonce: CryptoNonce::new(*b"XI|~=NNRVaD;XCPL").unwrap(),
            identity: identity("A", "B"),
        }));
        let bytes = command_bytes(&c);
        assert_eq!(bytes[0], 0x13);
        assert_eq!(bytes[3], byte);
        assert_eq!(single_command(&bytes).unwrap(), c);
    }
}

/// Spec: m2-124/6.9#1, m2-124/6.9#8
#[test]
fn invitation_with_authentication_is_the_digest_alone_in_eight_words() {
    let digest = Digest::new([7; 32]);
    let bytes = command_bytes(&Command::InvitationWithAuthentication(digest));
    assert_eq!(&bytes[..4], [0x02, 0x08, 0x00, 0x00]);
    assert_eq!(&bytes[4..], [7; 32]);
}

/// Spec: m2-124/6.10#1, m2-124/6.10#10, m2-124/5.3#2
#[test]
fn invitation_with_user_authentication_appends_the_padded_username() {
    let auth = Command::InvitationWithUserAuthentication(Box::new(UserAuthentication {
        digest: Digest::new([1; 32]),
        username: Username::new("Rosa").unwrap(),
    }));
    let bytes = command_bytes(&auth);
    assert_eq!(&bytes[..4], [0x03, 0x09, 0x00, 0x00]);
    assert_eq!(&bytes[36..], b"Rosa");
    assert_eq!(single_command(&bytes).unwrap(), auth);
}

/// Spec: m2-124/6.4#10, m2-124/6.4#11, m2-124/5.3#6
#[test]
fn invitation_capabilities_are_data_two_and_reserved_bits_are_ignored() {
    let both = Command::Invitation(Invitation {
        capabilities: Capabilities::AUTHENTICATION | Capabilities::USER_AUTHENTICATION,
        identity: identity("MyDev", "8shYe3h5"),
    });
    assert_eq!(command_bytes(&both)[3], 0b11);
    let mut bytes = command_bytes(&both);
    bytes[3] = 0xFF;
    let Command::Invitation(invitation) = single_command(&bytes).unwrap() else {
        panic!()
    };
    assert_eq!(invitation.capabilities.bits(), 0b11);
}

/// Spec: m2-124/4.4#6, m2-124/4.4#11, m2-124/6.4#14
#[test]
fn the_longest_invitation_is_thirty_six_words_with_a_twenty_five_word_name() {
    let name = "n".repeat(98);
    let id = "i".repeat(42);
    let invitation = Command::Invitation(Invitation {
        capabilities: Capabilities::empty(),
        identity: identity(&name, &id),
    });
    let bytes = command_bytes(&invitation);
    assert_eq!((bytes[1], bytes[2]), (36, 25));
    assert_eq!(single_command(&bytes).unwrap(), invitation);
}

#[test]
fn every_command_round_trips() {
    let id = identity("Studio", "HOST-1");
    let nonce = CryptoNonce::new(*b"0123456789abcdef").unwrap();
    let packets = [
        Ump::masked([0x4090_3C00, 0x8000_0000, 0, 0]),
        Ump::masked([0x10F8_0000, 0, 0, 0]),
    ];
    let commands = vec![
        Command::Invitation(Invitation {
            capabilities: Capabilities::USER_AUTHENTICATION,
            identity: id,
        }),
        Command::InvitationWithAuthentication(Digest::new([9; 32])),
        Command::InvitationWithUserAuthentication(Box::new(UserAuthentication {
            digest: Digest::new([3; 32]),
            username: Username::new("Ünïcode").unwrap(),
        })),
        Command::InvitationReplyAccepted(id),
        Command::InvitationReplyPending(id),
        Command::InvitationReplyAuthenticationRequired(Box::new(AuthChallenge {
            state: MaybeReserved::Value(SecretState::FirstAuthenticationRequest),
            nonce,
            identity: id,
        })),
        Command::InvitationReplyUserAuthenticationRequired(Box::new(UserAuthChallenge {
            state: MaybeReserved::Value(UserState::UsernameNotFound),
            nonce,
            identity: id,
        })),
        Command::Ping(PingId::new(1)),
        Command::PingReply(PingId::new(u32::MAX)),
        Command::RetransmitRequest(RetransmitRequest {
            first: SequenceNumber::new(65535),
            count: None,
        }),
        Command::RetransmitError(RetransmitError {
            reason: MaybeReserved::from_raw(9),
            first: SequenceNumber::new(2),
        }),
        Command::SessionReset,
        Command::SessionResetReply,
        Command::Nak(Box::new(Nak {
            reason: MaybeReserved::from_raw(0x55),
            refused: Header::from_word(0x0102_0304),
            text: NakText::new("why").unwrap(),
        })),
        Command::Bye(Box::new(Bye {
            reason: MaybeReserved::from_raw(0x99),
            text: ByeText::new("é").unwrap(),
        })),
        Command::ByeReply,
        Command::UmpData(UmpData::new(SequenceNumber::new(5), packets.iter().copied()).unwrap()),
        Command::UmpData(UmpData::idle(SequenceNumber::new(6))),
    ];
    let bytes = udp_packet(&commands);
    let parsed: Vec<_> = Commands::new(&bytes).unwrap().map(Result::unwrap).collect();
    assert_eq!(parsed, commands);
    for c in &commands {
        assert_eq!(c.header().code(), MaybeReserved::Value(c.code()));
        assert_eq!(
            usize::from(c.header().payload_words()) * 4 + 4,
            command_bytes(c).len()
        );
    }
}

// ---- Refusals ----

/// Spec: m2-124/5.2#2, m2-124/5.2#3
#[test]
fn a_udp_packet_without_the_signature_is_ignored_whole() {
    assert_eq!(
        Commands::new(b"MIDX\xFF\x00\x00\x00").unwrap_err(),
        SignatureError::Mismatch { found: 0x4D49_4458 }
    );
    assert_eq!(Commands::new(b"MID").unwrap_err(), SignatureError::TooShort);
    assert_eq!(Commands::new(b"").unwrap_err(), SignatureError::TooShort);
}

#[test]
fn a_command_longer_than_the_udp_packet_ends_the_udp_packet() {
    // Header claims a 2-word payload; one word is present.
    let mut all = SIGNATURE_BYTES.to_vec();
    all.extend_from_slice(&[0x20, 0x02, 0, 0, 0, 0, 0, 1]);
    let mut it = Commands::new(&all).unwrap();
    assert_eq!(it.next().unwrap().unwrap_err().error, ParseError::Truncated);
    assert!(it.next().is_none());
}

#[test]
fn trailing_bytes_short_of_a_header_are_truncated() {
    let mut all = udp_packet(&[Command::ByeReply]);
    all.extend_from_slice(&[0xF1, 0]);
    let results: Vec<_> = Commands::new(&all).unwrap().collect();
    assert_eq!(results.len(), 2);
    assert!(results[0].is_ok());
    assert_eq!(
        results[1].as_ref().unwrap_err().error,
        ParseError::Truncated
    );
}

/// Spec: m2-124/5.5#1
#[test]
fn an_unknown_command_code_is_refused_and_the_next_command_still_reads() {
    let mut all = SIGNATURE_BYTES.to_vec();
    all.extend_from_slice(&[0x55, 0x01, 0x00, 0x00, 1, 2, 3, 4]);
    all.extend_from_slice(&command_bytes(&Command::ByeReply));
    let results: Vec<_> = Commands::new(&all).unwrap().collect();
    let refused = results[0].as_ref().unwrap_err();
    assert_eq!(refused.error, ParseError::UnknownCode(reserved_code(0x55)));
    assert_eq!(refused.header, Header::from_word(0x5501_0000));
    assert_eq!(results[1], Ok(Command::ByeReply));
}

#[test]
fn a_ping_without_its_payload_word_is_refused_for_length() {
    assert_eq!(
        single_command(&[0x20, 0x00, 0, 0]).unwrap_err().error,
        ParseError::Length {
            code: CommandCode::Ping,
            words: 0
        }
    );
}

/// Spec: m2-124/5.3#7
#[test]
fn payload_words_past_the_defined_fields_are_ignored() {
    let c = single_command(&[0x20, 0x02, 0xAB, 0xCD, 0, 0, 0, 5, 9, 9, 9, 9]).unwrap();
    assert_eq!(
        c,
        Command::Ping(PingId::new(5)),
        "the header's reserved data and the extra word are not read"
    );
}

/// Spec: m2-124/6.4#17, m2-124/6.4#18
#[test]
fn an_invitation_with_no_product_instance_id_is_refused() {
    // Name 1 word, id none: payload length 1.
    let e = single_command(&[0x01, 0x01, 0x01, 0x00, b'a', 0, 0, 0]).unwrap_err();
    assert_eq!(
        e.error,
        ParseError::Length {
            code: CommandCode::Invitation,
            words: 1
        }
    );
}

/// An Invitation's UMP Endpoint Name is never empty.
/// Spec: m2-124/6.4#16
#[test]
fn an_invitation_with_an_all_zero_name_is_refused_as_empty() {
    let e = single_command(&[0x01, 0x02, 0x01, 0x00, 0, 0, 0, 0, b'i', 0, 0, 0]).unwrap_err();
    assert_eq!(
        e.error,
        ParseError::Identity(IdentityError::EmptyEndpointName)
    );
}

/// An Invitation's Product Instance Id is never empty, and no Client builds one
/// with an empty Id.
/// Spec: m2-124/6.4#18
#[test]
fn an_invitation_with_an_all_zero_instance_id_is_refused_as_empty() {
    let e = single_command(&[0x01, 0x02, 0x01, 0x00, b'n', 0, 0, 0, 0, 0, 0, 0]).unwrap_err();
    assert_eq!(
        e.error,
        ParseError::Identity(IdentityError::EmptyProductInstanceId)
    );
    assert_eq!(
        EndpointIdentity::new("Laptop", ""),
        Err(IdentityError::EmptyProductInstanceId)
    );
    assert_eq!(
        EndpointIdentity::new("", "CLIENT-1"),
        Err(IdentityError::EmptyEndpointName)
    );
}

/// An Endpoint Name holds at most 98 bytes (M2-104 section 7.1.4).
/// Spec: m2-124/6.4#18
#[test]
fn an_endpoint_name_one_byte_over_its_limit_is_refused() {
    assert!(EndpointIdentity::new(&"n".repeat(98), "id").is_ok());
    let error = EndpointIdentity::new(&"n".repeat(99), "id").unwrap_err();
    assert!(matches!(
        error,
        IdentityError::EndpointNameTooLong { max: 98, .. }
    ));
    assert!(std::error::Error::source(&error).is_some());
}

/// A Product Instance Id holds at most 42 bytes (M2-104 section 7.1.5).
/// Spec: m2-124/6.4#18
#[test]
fn a_product_instance_id_one_byte_over_its_limit_is_refused() {
    assert!(EndpointIdentity::new("name", &"i".repeat(42)).is_ok());
    let error = EndpointIdentity::new("name", &"i".repeat(43)).unwrap_err();
    assert!(matches!(
        error,
        IdentityError::ProductInstanceIdTooLong { max: 42, .. }
    ));
    assert!(std::error::Error::source(&error).is_some());
}

/// A NUL ends a name on the wire, and an Id is printable ASCII.
/// Spec: m2-124/6.4#18
#[test]
fn an_identity_with_an_invalid_character_is_refused_naming_its_half() {
    assert!(matches!(
        EndpointIdentity::new("a\0b", "id"),
        Err(IdentityError::InvalidEndpointName(_))
    ));
    assert!(matches!(
        EndpointIdentity::new("name", "caf\u{e9}"),
        Err(IdentityError::InvalidProductInstanceId(_))
    ));
}

/// Spec: m2-124/5.3#1, m2-124/6.4#14
#[test]
fn an_invitation_name_that_is_not_utf8_is_refused() {
    let e = single_command(&[0x01, 0x02, 0x01, 0x00, 0xFF, 0xFE, 0, 0, b'i', 0, 0, 0]).unwrap_err();
    assert!(matches!(e.error, ParseError::Utf8(_)));
}

/// The Endpoint Name field is 98 bytes at most (M2-104): 25 words hold 100.
///
/// Spec: m2-124/4.4#6, m2-124/6.4#14
#[test]
fn an_invitation_name_over_98_bytes_in_its_25_words_is_refused_as_a_name() {
    let mut bytes = vec![0x01, 26, 25, 0x00];
    bytes.extend(std::iter::repeat_n(b'n', 100));
    bytes.extend_from_slice(b"id\0\0");
    assert!(matches!(
        single_command(&bytes).unwrap_err().error,
        ParseError::Name(_)
    ));
}

/// A user name that is empty is no user name.
///
/// Spec: m2-124/6.10#11
#[test]
fn a_user_authentication_with_an_empty_user_name_is_refused_as_text() {
    let auth = Command::InvitationWithUserAuthentication(Box::new(UserAuthentication {
        username: Username::new("Rosa").unwrap(),
        digest: Digest::new([7; 32]),
    }));
    let mut bytes = command_bytes(&auth);
    let at = bytes.windows(4).position(|w| w == b"Rosa").unwrap();
    bytes[at..at + 4].fill(0);
    assert!(matches!(
        single_command(&bytes).unwrap_err().error,
        ParseError::Text(_)
    ));
}

/// Spec: m2-124/4.4#8
#[test]
fn a_product_instance_id_outside_printable_ascii_is_refused() {
    let e = single_command(&[0x01, 0x02, 0x01, 0x00, b'n', 0, 0, 0, 0x07, 0, 0, 0]).unwrap_err();
    assert!(matches!(e.error, ParseError::InstanceId(_)));
}

/// Spec: m2-124/4.4#6
#[test]
fn an_invitation_name_over_twenty_five_words_is_refused() {
    let mut bytes = vec![0x01, 27, 26, 0x00];
    bytes.extend(std::iter::repeat_n(b'n', 26 * 4));
    bytes.extend_from_slice(b"id\0\0");
    assert_eq!(
        single_command(&bytes).unwrap_err().error,
        ParseError::Length {
            code: CommandCode::Invitation,
            words: 27
        }
    );
}

/// Table 15 reserves 0x02 to 0xFF and Table 17 0x03 to 0xFF: a challenge that
/// carries one is read, and writes back the raw it came with.
/// Spec: m2-124/6.7#13, m2-124/6.8#12
#[test]
fn a_reserved_authentication_state_is_kept_as_read() {
    let nonce = CryptoNonce::new(*b"0123456789abcdef").unwrap();
    let auth = Command::InvitationReplyAuthenticationRequired(Box::new(AuthChallenge {
        state: MaybeReserved::Value(SecretState::FirstAuthenticationRequest),
        nonce,
        identity: identity("A", "B"),
    }));
    let mut bytes = command_bytes(&auth);
    bytes[3] = 2;
    let read = single_command(&bytes).unwrap();
    let Command::InvitationReplyAuthenticationRequired(challenge) = &read else {
        panic!("{read:?}")
    };
    assert!(matches!(challenge.state, MaybeReserved::Reserved(r) if r.get() == 2));
    assert_eq!(command_bytes(&read), bytes);

    let user = Command::InvitationReplyUserAuthenticationRequired(Box::new(UserAuthChallenge {
        state: MaybeReserved::Value(UserState::FirstAuthenticationRequest),
        nonce,
        identity: identity("A", "B"),
    }));
    let mut bytes = command_bytes(&user);
    bytes[3] = 3;
    let read = single_command(&bytes).unwrap();
    let Command::InvitationReplyUserAuthenticationRequired(challenge) = &read else {
        panic!("{read:?}")
    };
    assert!(matches!(challenge.state, MaybeReserved::Reserved(r) if r.get() == 3));
    assert_eq!(command_bytes(&read), bytes);
}

/// A nonce is 16 bytes of ASCII 32-126, so a non-ASCII byte is refused.
/// Spec: m2-124/6.7#14
#[test]
fn a_non_ascii_nonce_is_refused() {
    let c = Command::InvitationReplyAuthenticationRequired(Box::new(AuthChallenge {
        state: MaybeReserved::Value(SecretState::FirstAuthenticationRequest),
        nonce: CryptoNonce::new(*b"0123456789abcdef").unwrap(),
        identity: identity("A", "B"),
    }));
    let mut bytes = command_bytes(&c);
    bytes[4] = 0xC3;
    assert_eq!(
        single_command(&bytes).unwrap_err().error,
        ParseError::NonceNotAscii
    );
}

/// The sender's nonce is ASCII 32-126; a received one is only hashed, so any ASCII is read.
/// Spec: m2-124/6.7#14
#[test]
fn a_received_nonce_outside_the_senders_range_is_read_but_never_issued() {
    let mut bytes = command_bytes(&Command::InvitationReplyAuthenticationRequired(Box::new(
        AuthChallenge {
            state: MaybeReserved::Value(SecretState::FirstAuthenticationRequest),
            nonce: CryptoNonce::new(*b"0123456789abcdef").unwrap(),
            identity: identity("A", "B"),
        },
    )));
    bytes[4] = 0x01;
    let Ok(Command::InvitationReplyAuthenticationRequired(challenge)) = single_command(&bytes)
    else {
        panic!("a nonce holding 0x01 is read")
    };
    assert_eq!(challenge.nonce.get()[0], 0x01);
    let mut raw = *b"0123456789abcdef";
    raw[0] = 0x01;
    assert!(
        CryptoNonce::new(raw).is_none(),
        "this crate issues only 32..=126"
    );
}

#[test]
fn a_payload_of_the_wrong_length_is_a_length_error_from_command_decode() {
    // A Ping's header counts one payload word.
    let header = Header::from_word(0x2001_0000);
    let length = ParseError::Length {
        code: CommandCode::Ping,
        words: 1,
    };
    assert_eq!(
        Command::decode(header, &[7]),
        Ok(Command::Ping(PingId::new(7)))
    );
    assert_eq!(Command::decode(header, &[0, 7]), Err(length));
    assert_eq!(Command::decode(header, &[]), Err(length));
}

/// Spec: m2-124/7.1#3
#[test]
fn ump_data_over_sixty_four_words_is_refused() {
    let mut bytes = vec![0xFF, 65, 0, 0];
    bytes.extend(std::iter::repeat_n(0u8, 65 * 4));
    assert_eq!(
        single_command(&bytes).unwrap_err().error,
        ParseError::Length {
            code: CommandCode::UmpData,
            words: 65
        }
    );
}

/// Spec: m2-124/7.1#9
#[test]
fn ump_data_that_ends_inside_a_packet_is_refused() {
    // A MIDI 2.0 channel voice packet is two words; one is present.
    let e = single_command(&[0xFF, 0x01, 0, 0, 0x40, 0x90, 0x3C, 0x00]).unwrap_err();
    assert_eq!(e.error, ParseError::UmpData(UmpDataError::EndsInsidePacket));
}

/// Spec: m2-124/7.1#3
#[test]
fn building_ump_data_over_sixty_four_words_is_refused() {
    let seventeen = [Ump::masked([0x5000_0000, 0, 0, 0]); 17];
    assert_eq!(
        UmpData::new(SequenceNumber::ZERO, seventeen.iter().copied()).unwrap_err(),
        UmpDataError::TooLong { words: 68 }
    );
}

/// Spec: m2-124/7.1#9
#[test]
fn chunks_split_at_sixty_four_words_without_splitting_a_packet_and_number_on() {
    // 17 four-word packets are 68 words: 16 packets fill a command.
    let packets = [Ump::masked([0x5000_0000, 0, 0, 0]); 17];
    let chunks = UmpData::chunks(SequenceNumber::new(0xFFFF), packets.iter().copied());
    assert_eq!(chunks.len(), 2);
    assert_eq!(chunks[0].word_count(), 64);
    assert_eq!(chunks[1].word_count(), 4);
    assert_eq!(chunks[0].sequence(), SequenceNumber::new(0xFFFF));
    assert_eq!(chunks[1].sequence(), SequenceNumber::ZERO);
}

/// A username is never empty.
/// Spec: m2-124/6.10#11
#[test]
fn texts_refuse_a_nul_and_overlong_input() {
    assert!(ByeText::new("a\0b").is_none());
    assert!(ByeText::new(&"x".repeat(1021)).is_none());
    assert!(ByeText::new(&"x".repeat(1020)).is_some());
    assert!(NakText::new(&"x".repeat(1017)).is_none());
    assert!(NakText::new(&"x".repeat(1016)).is_some());
    assert!(Username::new("").is_err());
    assert!(Username::new(&"u".repeat(989)).is_err());
    assert!(Username::new(&"u".repeat(988)).is_ok());
}

/// Advisory text: what is UTF-8 is kept.
/// Spec: m2-124/6.15#2, m2-124/6.16#5
#[test]
fn advisory_text_that_is_not_utf8_is_cut_before_the_bad_byte() {
    let Ok(Command::Bye(bye)) = single_command(&[
        0xF0, 0x02, 0x01, 0x00, b'o', b'k', 0xFF, 0xFE, b't', b'a', b'i', b'l',
    ]) else {
        panic!("a Bye")
    };
    assert_eq!(
        bye.reason,
        MaybeReserved::Value(bye::Reason::UserTerminatedSession)
    );
    assert_eq!(
        (bye.text.as_str(), bye.text.cut()),
        ("ok", NonZeroUsize::new(6))
    );
    // A multi-byte character cut in half is dropped whole.
    let Ok(Command::Nak(nak)) =
        single_command(&[0x8F, 0x02, 0x03, 0x00, 0x20, 1, 0, 0, b'a', 0xC3, 0, 0])
    else {
        panic!("a NAK")
    };
    assert_eq!(nak.refused, Header::from_word(0x2001_0000));
    assert_eq!(
        (nak.text.as_str(), nak.text.cut()),
        ("a", NonZeroUsize::new(1))
    );
    // Text built here and text read whole have no cut.
    assert_eq!(NakText::new("a").unwrap().cut(), None);
}

// ---- Sequence numbers ----

/// Spec: m2-124/7.1#4, m2-124/7.2.3#8
#[test]
fn sequence_numbers_wrap_to_zero_after_ffff() {
    assert_eq!(SequenceNumber::new(0xFFFF).next(), SequenceNumber::ZERO);
}

/// Spec: m2-124/7.1#5, m2-124/7.2.3#8
#[test]
fn distance_reads_a_number_just_past_the_wrap_as_ahead() {
    let before = SequenceNumber::new(0xFFFE);
    let after = SequenceNumber::new(2);
    assert_eq!(after.distance_from(before), 4);
    assert_eq!(before.distance_from(after), -4);
    assert_eq!(before.distance_from(before), 0);
}

mod props {
    use crate::udp_payload::SequenceNumber;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn a_number_step_on_wrapping_measures_the_step(start in any::<u16>(), step in 0u16..0x7FFF) {
            let a = SequenceNumber::new(start);
            let later = SequenceNumber::new(start.wrapping_add(step));
            prop_assert_eq!(later.distance_from(a), i16::try_from(step).unwrap());
        }
    }
}

/// A `Command` is built, queued and copied per UDP packet on the UMP data path,
/// so it stays at or below 160 bytes, its size before the texts were inline
/// (the largest variant then was a User Authentication Required at 159 bytes
/// plus the tag). A variant that holds a text, a user name or a challenge is boxed to stay
/// under it.
#[test]
fn a_command_stays_small() {
    let size = std::mem::size_of::<Command>();
    assert!(size <= 160, "{size}");
}

/// A string with no NUL ends where its Command ends: a Bye and a NAK whose text
/// fills the longest payload to the last byte are read whole.
/// Spec: m2-124/5.3#3
#[test]
fn a_string_that_fills_its_command_to_the_last_byte_is_read_whole() {
    let mut bye = vec![0xF0, 255, 0x01, 0x00];
    bye.extend_from_slice(&[b'x'; 1020]);
    let Ok(Command::Bye(bye)) = single_command(&bye) else {
        panic!("a Bye of 255 words")
    };
    assert_eq!(bye.text.as_str(), "x".repeat(1020));

    let mut nak = vec![0x8F, 255, 0x00, 0x00, 0xF1, 0x00, 0x00, 0x00];
    nak.extend_from_slice(&[b'y'; 1016]);
    let Ok(Command::Nak(nak)) = single_command(&nak) else {
        panic!("a NAK of 255 words")
    };
    assert_eq!(nak.text.as_str(), "y".repeat(1016));
}

/// Spec: m2-124/5.3#1
#[test]
fn a_leading_byte_order_mark_is_refused_in_every_wire_string() {
    assert!(ByeText::new("\u{FEFF}Keys").is_none());
    assert!(NakText::new("\u{FEFF}Keys").is_none());
    assert!(Username::new("\u{FEFF}Keys").is_err());
    // U+FEFF inside a string is a zero-width no-break space, not a BOM.
    assert!(Username::new("Ke\u{FEFF}ys").is_ok());
}

fn words(command: &Command) -> Vec<u32> {
    let mut words = Vec::new();
    command.encode(&mut words);
    words
}

/// Spec: m2-124/5.5#1
#[test]
fn the_command_codes_are_the_values_of_table_8() {
    let table: [(CommandCode, u8); 17] = [
        (CommandCode::UmpData, 0xFF),
        (CommandCode::Invitation, 0x01),
        (CommandCode::InvitationWithAuthentication, 0x02),
        (CommandCode::InvitationWithUserAuthentication, 0x03),
        (CommandCode::InvitationReplyAccepted, 0x10),
        (CommandCode::InvitationReplyPending, 0x11),
        (CommandCode::InvitationReplyAuthenticationRequired, 0x12),
        (CommandCode::InvitationReplyUserAuthenticationRequired, 0x13),
        (CommandCode::Ping, 0x20),
        (CommandCode::PingReply, 0x21),
        (CommandCode::RetransmitRequest, 0x80),
        (CommandCode::RetransmitError, 0x81),
        (CommandCode::SessionReset, 0x82),
        (CommandCode::SessionResetReply, 0x83),
        (CommandCode::Nak, 0x8F),
        (CommandCode::Bye, 0xF0),
        (CommandCode::ByeReply, 0xF1),
    ];
    assert_eq!(table.len(), CommandCode::ALL.len());
    for (code, raw) in table {
        assert_eq!(code.get(), raw);
        assert_eq!(Header::new(code, 0, 0).code(), MaybeReserved::Value(code));
    }
}

/// Spec: m2-124/5.4#1
#[test]
fn a_header_is_the_code_the_payload_length_and_the_16_bit_data() {
    let header = Header::new(CommandCode::UmpData, 3, 0x1234);
    assert_eq!(header.word(), 0xFF03_1234);
    assert_eq!(
        (header.payload_words(), header.data()),
        (3, 0x1234),
        "Table 7: one byte of length, two of data"
    );
}

/// Spec: m2-124/A.1.1
#[test]
fn the_invitation_example_is_these_words() {
    let invitation = Command::Invitation(Invitation {
        capabilities: Capabilities::empty(),
        identity: identity("MyDev", "8shYe3h5"),
    });
    assert_eq!(
        words(&invitation),
        [
            0x0104_0200,
            0x4D79_4465,
            0x7600_0000,
            0x3873_6859,
            0x6533_6835
        ]
    );
}

/// Spec: m2-124/A.1.2, m2-124/A.1.3
#[test]
fn the_ump_data_examples_are_these_words() {
    let clock = UmpData::new(
        SequenceNumber::new(0x10),
        [Ump::masked([0x10F8_0000, 0, 0, 0])],
    )
    .unwrap();
    assert_eq!(words(&Command::UmpData(clock)), [0xFF01_0010, 0x10F8_0000]);
    let on = Ump::masked([0x4590_4000, 0x1234_0000, 0, 0]);
    let off = Ump::masked([0x4580_4000, 0x0100_0000, 0, 0]);
    let both = UmpData::new(SequenceNumber::new(0x11), [on, off]).unwrap();
    assert_eq!(
        words(&Command::UmpData(both)),
        [
            0xFF04_0011,
            0x4590_4000,
            0x1234_0000,
            0x4580_4000,
            0x0100_0000
        ]
    );
}

/// Spec: m2-124/6.15#1, m2-124/6.16#1, m2-124/6.10#1
#[test]
fn the_longest_text_commands_fill_the_255_words_a_length_byte_counts() {
    let nak = Command::Nak(Box::new(Nak {
        reason: MaybeReserved::Value(nak::Reason::Other),
        refused: Header::from_word(0),
        text: NakText::new(&"n".repeat(1016)).unwrap(),
    }));
    let bye = Command::Bye(Box::new(Bye {
        reason: MaybeReserved::Value(bye::Reason::UnknownOrUndefined),
        text: ByeText::new(&"b".repeat(1020)).unwrap(),
    }));
    let user = Command::InvitationWithUserAuthentication(Box::new(UserAuthentication {
        digest: Digest::new([7; 32]),
        username: Username::new(&"u".repeat(988)).unwrap(),
    }));
    for command in [nak, bye, user] {
        let encoded = words(&command);
        assert_eq!(encoded.len(), 256, "{:?}", command.code());
        assert_eq!(command.header().payload_words(), 255);
        assert_eq!(
            Command::decode(command.header(), &encoded[1..]).unwrap(),
            command
        );
    }
}

#[test]
fn a_command_cut_inside_its_header_keeps_the_bytes_it_has_as_the_high_ones() {
    let mut all = udp_packet(&[]);
    all.extend_from_slice(&[0xF1, 0x00]);
    let refused = Commands::new(&all).unwrap().next().unwrap().unwrap_err();
    assert_eq!(refused.header, Header::from_word(0xF100_0000));
    assert_eq!(refused.error, ParseError::Truncated);
}
