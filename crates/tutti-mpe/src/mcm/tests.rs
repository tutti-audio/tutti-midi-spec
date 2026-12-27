use super::*;
use crate::testing::*;
use tutti_midi1::{channel_voice, control_change::ControllerNumber};
use tutti_ump::Message as UmpMessage;
use tutti_ump::translation::{self, Translation};
use tutti_ump::{Address, Group, Ump};

/// The Ump of a MIDI 1.0 Control Change `[status, controller, value]` as the spec writes the bytes.
fn midi1(bytes: [u8; 3]) -> Ump {
    let [status, controller, value] = bytes;
    assert_eq!(status & 0xF0, 0xB0, "a Control Change");
    UmpMessage::Midi1ChannelVoice(
        Address {
            group: Group::MIN,
            channel: MidiChannel::masked(status & 0x0F),
        },
        channel_voice::Message::ControlChange {
            controller: ControllerNumber::new(controller).unwrap(),
            value: U7::new(value).unwrap(),
        },
    )
    .into()
}

/// The MCM a sequence of MIDI 1.0 Control Changes ends in, through ump's Default Translation to
/// the Registered Controller and its triple. The spec's sequence has no CC 38 (the LSB means
/// nothing here), so the translator is flushed, which sends the Registered Controller at LSB 0.
fn read_midi1(messages: &[[u8; 3]]) -> Result<Message, Error> {
    let mut translator = translation::Translator::new();
    let mut translated: Vec<Ump> = messages
        .iter()
        .filter_map(|&bytes| translator.push(midi1(bytes)).packet())
        .collect();
    translator.flush(&mut translated);
    assert_eq!(translated.len(), 1, "the run is one Registered Controller");
    Message::try_from(triple_of(&translated[0]).expect("a Registered Controller"))
}

/// The MIDI 1.0 bytes of `mcm`, as the Control Changes ump writes it as.
fn write_midi1(mcm: Message) -> Vec<[u8; 3]> {
    ump_of(mcm)
        .decode()
        .unwrap()
        .to_midi1(Translation::Default)
        .unwrap()
        .map(|bytes| bytes.as_slice().try_into().unwrap())
        .collect()
}

fn configure(kind: Kind, members: u8) -> Message {
    Message::Configure(configuration(kind, members))
}

fn read_ump(ump: &Ump) -> Result<Message, Error> {
    Message::try_from(triple_of(ump).expect("a Registered Controller"))
}

/// M1-100 section 2.2.1 and Appendix B.1 to B.4: the messages the examples send, byte for byte,
/// read as the zone each configures; and what we send is those Control Changes, then the LSB of
/// Data Entry, which means nothing here and is zero.
/// Spec: m1-100/2.2.1, m1-100/b.1, m1-100/b.2, m1-100/b.3, m1-100/b.4, m2-104/rx/mpe-configuration
#[test]
fn the_examples_of_appendix_b_are_the_bytes_of_their_messages() {
    let examples = [
        // B.1: the Lower Zone with 15 Member Channels.
        ([0xB0, 0x65, 0x00], [0xB0, 0x64, 0x06], [0xB0, 0x06, 0x0F]),
        // B.2: the Lower Zone with 7, and the Upper Zone off.
        ([0xB0, 0x65, 0x00], [0xB0, 0x64, 0x06], [0xB0, 0x06, 0x07]),
        ([0xBF, 0x65, 0x00], [0xBF, 0x64, 0x06], [0xBF, 0x06, 0x00]),
        // B.3: the Upper Zone with 7.
        ([0xBF, 0x65, 0x00], [0xBF, 0x64, 0x06], [0xBF, 0x06, 0x07]),
        // B.4: the Upper Zone with 15.
        ([0xBF, 0x65, 0x00], [0xBF, 0x64, 0x06], [0xBF, 0x06, 0x0F]),
    ];
    let expected = [
        configure(Kind::Lower, 15),
        configure(Kind::Lower, 7),
        Message::Deactivate(Kind::Upper),
        configure(Kind::Upper, 7),
        configure(Kind::Upper, 15),
    ];
    for ((msb, lsb, data), mcm) in examples.into_iter().zip(expected) {
        assert_eq!(read_midi1(&[msb, lsb, data]), Ok(mcm), "{data:02X?}");
        let [status, ..] = msb;
        assert_eq!(
            write_midi1(mcm),
            [msb, lsb, data, [status, 0x26, 0x00]],
            "{mcm:?}"
        );
    }
}

/// Every other value is invalid, to be ignored: the same message on any channel but Channel 1 and
/// 16 is no MCM.
/// Spec: m1-100/2.2.1, m1-100/rx/configuration-message
#[test]
fn a_message_on_another_channel_than_a_manager_is_refused() {
    for c in 1..15 {
        let messages = [[0xB0 | c, 0x65, 0], [0xB0 | c, 0x64, 6], [0xB0 | c, 6, 3]];
        assert_eq!(
            read_midi1(&messages),
            Err(Error::NotManagerChannel(channel(c))),
            "channel {c}"
        );
    }
}

/// Each way a triple is no MCM is its own error, the parameter's check before the channel's.
#[test]
fn a_triple_that_is_no_mcm_is_refused_by_name() {
    let data = DataEntry::new(U7::new(3).unwrap(), U7::MIN);
    // An RPN with a different address is not an MCM.
    assert_eq!(
        Message::try_from((channel(0), Rpn::PITCH_BEND_SENSITIVITY, data)),
        Err(Error::NotMpeConfigurationRpn(Rpn::PITCH_BEND_SENSITIVITY))
    );
    // The check of the address comes before the channel's.
    assert_eq!(
        Message::try_from((channel(4), Rpn::PITCH_BEND_SENSITIVITY, data)),
        Err(Error::NotMpeConfigurationRpn(Rpn::PITCH_BEND_SENSITIVITY))
    );
    assert_eq!(
        Message::try_from((channel(4), Rpn::MPE_CONFIGURATION_MESSAGE, data)),
        Err(Error::NotManagerChannel(channel(4)))
    );
}

/// A zone has at most 15 members: a larger count is refused, not clamped, so a bogus count leaves
/// the zone a receiver has alone.
/// Spec: m1-100/2.2.1
#[test]
fn a_count_of_more_than_fifteen_is_refused_not_clamped() {
    for count in [16, 100, 127] {
        let too_many = registered(
            channel(0),
            Rpn::MPE_CONFIGURATION_MESSAGE,
            u32::from(count) << 25,
        );
        assert_eq!(
            read_ump(&too_many),
            Err(Error::TooManyMemberChannels(U7::new(count).unwrap()))
        );
    }
}

/// An MPE Configuration Message declares its member count in the top 7 bits of the data; the 25
/// bits below are undefined and ignored (M2-104 section 7.4.7.1).
/// Spec: m2-104/7.4.7.1#5, m1-100/2.2.1#lsb
#[test]
fn an_mcm_ignores_the_low_25_bits_of_its_data() {
    for below in [0, 1, 0x00FF_FFFF, 0x01FF_FFFF] {
        let mcm = registered(channel(0), Rpn::MPE_CONFIGURATION_MESSAGE, 7 << 25 | below);
        assert_eq!(read_ump(&mcm), Ok(configure(Kind::Lower, 7)));
        let upper = registered(channel(15), Rpn::MPE_CONFIGURATION_MESSAGE, 4 << 25 | below);
        assert_eq!(read_ump(&upper), Ok(configure(Kind::Upper, 4)));
    }
}

/// A message round-trips through its triple and its UMP, its words are the Registered Controller of
/// RPN 0/6 with the count in the top 7 bits, and a count of 0 deactivates the zone.
#[test]
fn an_mcm_round_trips_and_zero_deactivates() {
    for kind in [Kind::Lower, Kind::Upper] {
        for n in 1..=15 {
            let mcm = configure(kind, n);
            assert_eq!(Message::try_from(<(_, _, _)>::from(mcm)), Ok(mcm));
            assert_eq!(read_ump(&mcm_of(zone(kind, n))), Ok(mcm));
        }
    }
    assert_eq!(
        mcm_of(zone(Kind::Lower, 7)),
        Ump::masked([0x4020_0006, 7 << 25, 0, 0])
    );
    assert_eq!(
        mcm_of(zone(Kind::Upper, 4)),
        Ump::masked([0x402F_0006, 4 << 25, 0, 0])
    );
    assert_eq!(
        ump_of(Message::Deactivate(Kind::Upper)),
        Ump::masked([0x402F_0006, 0, 0, 0])
    );
    let off = registered(channel(0), Rpn::MPE_CONFIGURATION_MESSAGE, 0);
    assert_eq!(read_ump(&off), Ok(Message::Deactivate(Kind::Lower)));
    assert_eq!(Message::Deactivate(Kind::Upper).kind(), Kind::Upper);
    assert_eq!(configure(Kind::Lower, 3).kind(), Kind::Lower);
}
