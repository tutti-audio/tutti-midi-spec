//! Every table of M2-104 v1.1.2 that maps a number to a named value and that
//! `spec_words.rs` leaves partly open, pinned by literal numbers copied from
//! the table, in both directions. A wrong number used consistently by
//! `decode` and `encode` passes every round trip, so these are the only tests
//! that see it. None of them reads another implementation.
//!
//! Beyond the tables, the last tests pin fields whose values `spec_words.rs`
//! leaves equal or only set together (the UMP version, the Endpoint Info and
//! Discovery flags, the SetMetronome bytes), where a swap would not show.
//!
//! Tables here: 16 (Flex text, all 18 statuses), 22 (the Registered Per-Note Controller numbers),
//! 13 and 15 (the accidental), and the Function Block Info fields of §7.1.8 (User Interface Hint,
//! tutti_ump::function_block::Direction, MIDI 1.0) and the Protocol field of §7.1.6 (Figures 18 and
//! 19). Tables pinned elsewhere: the MIDI 1.0 controller roster (`controller_number.rs`). Every
//! other number-to-name table is kept by `spec_words.rs`.

use core::num::NonZeroU8;
use tutti_ump::discovery::Protocols;
use tutti_ump::flex;
use tutti_ump::flex::{
    Alteration, AlterationType, BarAccents, ChordBass, ChordPitch, ChordType, Data, Note,
    SetChordName, SetMetronome, Setup, SharpsFlats,
};
use tutti_ump::function_block;
use tutti_ump::function_block::{GroupsSpanned, Midi1Bandwidth, UserInterfaceHint};
use tutti_ump::stream;
use tutti_ump::stream::{DiscoveryFilter, EndpointDiscovery, EndpointInfo, Stream, UmpVersion};
use tutti_ump::sysex8;

use tutti_midi1::data_types::U4;
use tutti_ump::Form;
use tutti_ump::midi2::RegisteredPerNoteController;
use tutti_ump::reserved::MaybeReserved;
use tutti_ump::stream::Protocol;
use tutti_ump::{Group, Message, Ump};

/// Decode gives the message, and encode gives the words back.
fn pin(words: [u32; 4], message: Message) {
    assert_eq!(
        Ump::masked(words).decode(),
        Ok(message),
        "decode {words:08x?}"
    );
    assert_eq!(Ump::from(message), Ump::masked(words), "encode {message:?}");
}

// Table 16, as (Status Bank, Status, Message). Complete (Format 0), Address 1
// (Group), group 0, no text: word 1 is `0xD010_bbss` for bank `bb`, status `ss`.
/// Spec: m2-104/msg/d/01.00, m2-104/msg/d/01.01, m2-104/msg/d/01.02, m2-104/msg/d/01.03,
/// m2-104/msg/d/01.04, m2-104/msg/d/01.05, m2-104/msg/d/01.06, m2-104/msg/d/01.07,
/// m2-104/msg/d/01.08, m2-104/msg/d/01.09, m2-104/msg/d/01.0a, m2-104/msg/d/01.0b,
/// m2-104/msg/d/01.0c, m2-104/msg/d/02.00, m2-104/msg/d/02.01, m2-104/msg/d/02.02,
/// m2-104/msg/d/02.03, m2-104/msg/d/02.04
#[test]
fn flex_text_statuses_are_table_16() {
    use tutti_ump::flex::{MetadataStatus as M, PerformanceStatus as P, Status};
    let table: [(u32, Status); 18] = [
        (0x0100, Status::Metadata(M::UnknownMetadataTextEvent)),
        (0x0101, Status::Metadata(M::ProjectName)),
        (0x0102, Status::Metadata(M::CompositionName)),
        (0x0103, Status::Metadata(M::MidiClipName)),
        (0x0104, Status::Metadata(M::CopyrightNotice)),
        (0x0105, Status::Metadata(M::ComposerName)),
        (0x0106, Status::Metadata(M::LyricistName)),
        (0x0107, Status::Metadata(M::ArrangerName)),
        (0x0108, Status::Metadata(M::PublisherName)),
        (0x0109, Status::Metadata(M::PrimaryPerformerName)),
        (0x010A, Status::Metadata(M::AccompanyingPerformerName)),
        (0x010B, Status::Metadata(M::RecordingConcertDate)),
        (0x010C, Status::Metadata(M::RecordingConcertLocation)),
        (0x0200, Status::Performance(P::UnknownPerformanceTextEvents)),
        (0x0201, Status::Performance(P::Lyrics)),
        (0x0202, Status::Performance(P::LyricsLanguage)),
        (0x0203, Status::Performance(P::Ruby)),
        (0x0204, Status::Performance(P::RubyLanguage)),
    ];
    for (bank_status, kind) in table {
        pin(
            [0xD010_0000 | bank_status, 0, 0, 0],
            Message::FlexData(
                Group::MIN,
                Data::from(flex::Packet {
                    address: flex::Address::Group,
                    status: kind,
                    form: Form::Complete,
                    bytes: [0; 12],
                }),
            ),
        );
    }
    // Banks 0x03 to 0xFF are reserved.
    for reserved in [0xD010_0301, 0xD010_FF01] {
        assert!(
            Ump::masked([reserved, 0, 0, 0]).decode().is_err(),
            "{reserved:08x}"
        );
    }
    // Statuses past the last defined one in each text bank are reserved.
    for undefined in [0xD010_010D, 0xD010_0205, 0xD010_01FF, 0xD010_02FF] {
        assert!(
            Ump::masked([undefined, 0, 0, 0]).decode().is_err(),
            "{undefined:08x}"
        );
    }
}

// Tables 13 (tonic) and 15 (bass): the 4-bit two's complement values. Word 2
// holds the tonic: accidental in 31-28, note C (3) in 27-24, type 0x01 in
// 23-16. Word 4 holds the bass the same way.
#[test]
fn accidentals_are_tables_13_and_15() {
    let table: [(u32, SharpsFlats); 5] = [
        (0x0, SharpsFlats::Natural),
        (0x1, SharpsFlats::Sharp),
        (0x2, SharpsFlats::DoubleSharp),
        (0xF, SharpsFlats::Flat),
        (0xE, SharpsFlats::DoubleFlat),
    ];
    let no_alteration = Alteration {
        alteration_type: AlterationType::None.into(),
        degree: U4::new(0).unwrap(),
    };
    let major = ChordType::new(0x01).unwrap();
    let clear = ChordType::new(0x00).unwrap();
    let chord = |tonic_sharps_flats: SharpsFlats, pitch| {
        Message::FlexData(
            Group::MIN,
            Data::Setup(Setup::SetChordName(
                flex::Address::Group,
                SetChordName {
                    tonic_sharps_flats: tonic_sharps_flats.into(),
                    chord_tonic_note: Some(Note::C.into()),
                    chord_type: major.into(),
                    alterations: [no_alteration; 4],
                    bass: ChordBass {
                        pitch,
                        chord_type: clear.into(),
                        alterations: [no_alteration; 2],
                    },
                },
            )),
        )
    };
    for (nibble, accidental) in table {
        // Tonic, with the bass the tonic itself (sharps/flats -8, note 0).
        pin(
            [0xD010_0006, nibble << 28 | 0x0301_0000, 0, 0x8000_0000],
            chord(accidental, None),
        );
        // Bass: C with this accidental over a natural C chord.
        pin(
            [0xD010_0006, 0x0301_0000, 0, nibble << 28 | 0x0300_0000],
            chord(
                SharpsFlats::Natural,
                Some(ChordPitch {
                    sharps_flats: accidental.into(),
                    note: Note::C.into(),
                }),
            ),
        );
    }
}

// §7.1.8, Figure 22. Block 0, inactive; word 2 first group 0, one group.
// Word 1 is `0xF011_0000 | user_interface_hint << 4 | midi1 << 2 | direction`.
#[test]
fn function_block_info_fields_sit_at_their_bits() {
    let info = |direction: function_block::Direction,
                user_interface_hint,
                midi1: Option<Midi1Bandwidth>| {
        Message::Stream(Stream::FunctionBlockInfo(function_block::Info {
            active: false,
            number: function_block::Number::new(0).unwrap().into(),
            direction: direction.into(),
            user_interface_hint,
            midi1: midi1.map(Into::into),
            first_group: Group::new(0).unwrap().into(),
            groups_spanned: GroupsSpanned::new(1).unwrap().into(),
            midi_ci_version: None,
            max_sysex8_streams: sysex8::MaxStreams::new(0),
        }))
    };
    let word2 = 0x0001_0000;
    // User Interface Hint: 0b00 unknown, 0b01 receiver, 0b10 sender, 0b11 both.
    for (bits, hint) in [
        (0b00, UserInterfaceHint::Unknown),
        (0b01, UserInterfaceHint::Receiver),
        (0b10, UserInterfaceHint::Sender),
        (0b11, UserInterfaceHint::Both),
    ] {
        pin(
            [0xF011_0001 | bits << 4, word2, 0, 0],
            info(function_block::Direction::Input, hint, None),
        );
    }
    // tutti_ump::function_block::Direction: 0b01 input, 0b10 output, 0b11 bidirectional (0b00 reserved).
    for (bits, direction) in [
        (0b01, function_block::Direction::Input),
        (0b10, function_block::Direction::Output),
        (0b11, function_block::Direction::Bidirectional),
    ] {
        pin(
            [0xF011_0000 | bits, word2, 0, 0],
            info(direction, UserInterfaceHint::Unknown, None),
        );
    }
    // The reserved 0b00 is read, and re-encodes to the same bits.
    let Ok(Message::Stream(Stream::FunctionBlockInfo(zero))) =
        Ump::masked([0xF011_0000, word2, 0, 0]).decode()
    else {
        panic!()
    };
    assert!(matches!(zero.direction, MaybeReserved::Reserved(r) if r.get() == 0));
    // MIDI 1.0: 0x00 not, 0x01 yes unrestricted, 0x02 yes restricted to
    // 31.25 kbps, 0x03 reserved.
    for (bits, port) in [
        (0x00, None),
        (0x01, Some(Midi1Bandwidth::Unrestricted)),
        (0x02, Some(Midi1Bandwidth::Restricted)),
    ] {
        pin(
            [0xF011_0001 | bits << 2, word2, 0, 0],
            info(
                function_block::Direction::Input,
                UserInterfaceHint::Unknown,
                port,
            ),
        );
    }
    let Ok(Message::Stream(Stream::FunctionBlockInfo(three))) =
        Ump::masked([0xF011_000D, word2, 0, 0]).decode()
    else {
        panic!()
    };
    assert!(matches!(three.midi1, Some(MaybeReserved::Reserved(r)) if r.get() == 3));
}

// §7.1.8, Figure 22: the User Interface Hint is the two bits 5-4 of the first word (0 unknown,
// 1 receiver, 2 sender, 3 both), whatever the bits around the field hold.
#[test]
fn the_ui_hint_is_bits_5_to_4_of_the_first_word() {
    let hints = [
        UserInterfaceHint::Unknown,
        UserInterfaceHint::Receiver,
        UserInterfaceHint::Sender,
        UserInterfaceHint::Both,
    ];
    for (bits, hint) in (0..4u32).zip(hints) {
        // The neighbours (bits 7-6 and 3-2) clear, then set.
        for neighbours in [0x00, 0xCC] {
            let Ok(Message::Stream(Stream::FunctionBlockInfo(info))) =
                Ump::masked([0xF011_0000 | neighbours | bits << 4, 0x0001_0000, 0, 0]).decode()
            else {
                panic!()
            };
            assert_eq!(info.user_interface_hint, hint);
        }
    }
}

// §7.1.6, Figures 18 and 19: the protocol is the byte in bits 15-8, 0x01 for
// MIDI 1.0 and 0x02 for MIDI 2.0.
#[test]
fn protocols_are_figures_18_and_19() {
    for (shift, protocol) in [(0x01, Protocol::Midi1), (0x02, Protocol::Midi2)] {
        let config = stream::Configuration {
            protocol: protocol.into(),
            rx_jr: false,
            tx_jr: false,
        };
        // Status 0x05 is the request, 0x06 the notification.
        pin(
            [0xF005_0000 | shift << 8, 0, 0, 0],
            Message::Stream(Stream::ConfigurationRequest(config)),
        );
        pin(
            [0xF006_0000 | shift << 8, 0, 0, 0],
            Message::Stream(Stream::ConfigurationNotification(config)),
        );
    }
}

// §7.1.1 and §7.1.2, Figures 10 and 11: the version is major in bits 15-8 and
// minor in bits 7-0. `spec_words.rs` uses 1.1 throughout, which hides a swap.
#[test]
fn the_version_is_major_then_minor() {
    let version = UmpVersion { major: 1, minor: 2 };
    pin(
        [0xF000_0102, 0, 0, 0],
        Message::Stream(Stream::EndpointDiscovery(EndpointDiscovery {
            version,
            filter: DiscoveryFilter {
                endpoint_info: false,
                device_identity: false,
                endpoint_name: false,
                product_instance_id: false,
                stream_configuration: false,
            },
        })),
    );
    pin(
        [0xF001_0102, 0, 0, 0],
        Message::Stream(Stream::EndpointInfo(EndpointInfo {
            version,
            static_function_blocks: false,
            number_of_function_blocks: function_block::Count::new(0).unwrap().into(),
            protocols: None,
            rx_jr: false,
            tx_jr: false,
        })),
    );
}

// Figure 11: S bit 31, function blocks 30-24, M2 bit 9, M1 bit 8, RXJR bit 1,
// TXJR bit 0. Each alone, so that no two flags can trade places unseen.
#[test]
fn each_endpoint_info_flag_sets_its_own_bit() {
    let none = EndpointInfo {
        version: UmpVersion { major: 1, minor: 1 },
        static_function_blocks: false,
        number_of_function_blocks: function_block::Count::new(0).unwrap().into(),
        protocols: None,
        rx_jr: false,
        tx_jr: false,
    };
    let case = |word: u32, info: EndpointInfo| {
        pin(
            [0xF001_0101, word, 0, 0],
            Message::Stream(Stream::EndpointInfo(info)),
        );
    };
    case(
        0x8000_0000,
        EndpointInfo {
            static_function_blocks: true,
            ..none
        },
    );
    case(
        0x0500_0000,
        EndpointInfo {
            number_of_function_blocks: function_block::Count::new(5).unwrap().into(),
            ..none
        },
    );
    case(
        0x0000_0200,
        EndpointInfo {
            protocols: Some(Protocols::Midi2),
            ..none
        },
    );
    case(
        0x0000_0100,
        EndpointInfo {
            protocols: Some(Protocols::Midi1),
            ..none
        },
    );
    case(
        0x0000_0002,
        EndpointInfo {
            rx_jr: true,
            ..none
        },
    );
    case(
        0x0000_0001,
        EndpointInfo {
            tx_jr: true,
            ..none
        },
    );
}

// Figure 10: the filter is bit 0 endpoint info, 1 device identity, 2 endpoint
// name, 3 product instance id, 4 stream configuration.
#[test]
fn each_discovery_filter_flag_sets_its_own_bit() {
    let none = DiscoveryFilter {
        endpoint_info: false,
        device_identity: false,
        endpoint_name: false,
        product_instance_id: false,
        stream_configuration: false,
    };
    let case = |word: u32, filter: DiscoveryFilter| {
        pin(
            [0xF000_0101, word, 0, 0],
            Message::Stream(Stream::EndpointDiscovery(EndpointDiscovery {
                version: UmpVersion { major: 1, minor: 1 },
                filter,
            })),
        );
    };
    case(
        0x01,
        DiscoveryFilter {
            endpoint_info: true,
            ..none
        },
    );
    case(
        0x02,
        DiscoveryFilter {
            device_identity: true,
            ..none
        },
    );
    case(
        0x04,
        DiscoveryFilter {
            endpoint_name: true,
            ..none
        },
    );
    case(
        0x08,
        DiscoveryFilter {
            product_instance_id: true,
            ..none
        },
    );
    case(
        0x10,
        DiscoveryFilter {
            stream_configuration: true,
            ..none
        },
    );
}

// Figures 18 and 19: RXJR is bit 1 and TXJR bit 0, each alone.
#[test]
fn each_jitter_reduction_flag_sets_its_own_bit() {
    for (bits, rx_jr, tx_jr) in [(0b10, true, false), (0b01, false, true)] {
        pin(
            [0xF005_0200 | bits, 0, 0, 0],
            Message::Stream(Stream::ConfigurationRequest(stream::Configuration {
                protocol: Protocol::Midi2.into(),
                rx_jr,
                tx_jr,
            })),
        );
    }
}

// Figure 73 has accent 2 equal to subdivision 1 and accent 3 equal to
// subdivision 2, which hides those swaps. Six different values: word 2 is
// clocks, accent 1, 2, 3; word 3 is subdivision 1 and 2 (§7.5.3).
#[test]
fn metronome_fields_go_out_in_order() {
    pin(
        [0xD010_0002, 0x1803_0405, 0x0607_0000, 0],
        Message::FlexData(
            Group::MIN,
            Data::Setup(Setup::SetMetronome(SetMetronome {
                clocks_per_click: 24,
                accents: BarAccents::Three(
                    NonZeroU8::new(3).unwrap(),
                    NonZeroU8::new(4).unwrap(),
                    NonZeroU8::new(5).unwrap(),
                ),
                subdivision_clicks_1: 6,
                subdivision_clicks_2: 7,
            })),
        ),
    );
}

/// M2-104 Appendix A, Table 22: the number of each defined controller. The
/// exhaustive match makes a new variant fail to compile until it has a
/// number here.
const fn table_22(controller: RegisteredPerNoteController) -> u8 {
    use RegisteredPerNoteController as C;
    match controller {
        C::Modulation => 1,
        C::Breath => 2,
        C::Pitch7_25 => 3,
        C::Volume => 7,
        C::Balance => 8,
        C::Pan => 10,
        C::Expression => 11,
        C::SoundController1 => 70,
        C::SoundController2 => 71,
        C::SoundController3 => 72,
        C::SoundController4 => 73,
        C::SoundController5 => 74,
        C::SoundController6 => 75,
        C::SoundController7 => 76,
        C::SoundController8 => 77,
        C::SoundController9 => 78,
        C::SoundController10 => 79,
        C::Effects1Depth => 91,
        C::Effects2Depth => 92,
        C::Effects3Depth => 93,
        C::Effects4Depth => 94,
        C::Effects5Depth => 95,
    }
}

// `number` stays usable in a constant.
const _: () = assert!(RegisteredPerNoteController::Pan.number() == 10);

/// Every number that names a controller is the number Table 22 gives it, and the
/// table's 22 rows are all of them.
#[test]
fn every_named_controller_has_its_table_22_number_and_reads_back() {
    let mut named = 0;
    for number in 0..=u8::MAX {
        let Ok(controller) = RegisteredPerNoteController::try_from(number) else {
            continue;
        };
        named += 1;
        assert_eq!(table_22(controller), number, "{controller:?}");
        assert_eq!(controller.number(), number, "{controller:?}");
        assert_eq!(u8::from(controller), number, "{controller:?}");
    }
    assert_eq!(named, 22);
}
