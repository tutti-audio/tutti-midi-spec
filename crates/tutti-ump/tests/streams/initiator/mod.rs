//! The initiating side of a UMP link (M2-100 Table 4 steps 2 to 4; M2-104 §7.1.6.1): the
//! steps of a discovery against peers of each kind, a peer that goes quiet, and one that goes
//! on talking after the end.

use core::num::NonZeroU8;
use core::time::Duration;

use tutti_midi1::U7;
use tutti_midi1::identity::{DeviceIdentity, SoftwareRevision};
use tutti_midi1::sysex::ManufacturerId;
use tutti_ump::discovery::{Action, Ending, Initiator, Timing};
use tutti_ump::function_block::CiVersion;
use tutti_ump::reserved::Field;
use tutti_ump::stream::Protocol;
use tutti_ump::stream::{
    BlockName, DiscoveryFilter, EndpointName, ProductInstanceId, Stream, UmpVersion,
};
use tutti_ump::sysex7::Form;
use tutti_ump::sysex8::MaxStreams;
use tutti_ump::{Message, MidiGroup, Ump};
use tutti_ump::{discovery, function_block, stream};
use tutti_units::Losses;

mod blocks;
mod follow;
mod negotiation;
mod retry;

/// The figures the spec does not give: a step waits one second and is sent three times,
/// and the Names have 100 ms after the last Info.
const TIMING: Timing = Timing::new(
    Duration::from_secs(1),
    NonZeroU8::new(3).unwrap(),
    Duration::from_millis(100),
);

/// The configuration the tests ask for unless they say otherwise: MIDI 2.0 with JR Timestamps
/// both ways.
fn wanted() -> stream::Configuration {
    stream::Configuration {
        protocol: Field::Value(Protocol::Midi2),
        rx_jr: true,
        tx_jr: true,
    }
}

/// Function Block number `n`.
fn id(n: u8) -> function_block::Id {
    function_block::Id::new(n).unwrap()
}

fn groups(first: u8, span: u8) -> function_block::GroupRange {
    function_block::GroupRange::new(
        MidiGroup::new(first).unwrap(),
        function_block::GroupSpan::new(span).unwrap(),
    )
    .unwrap()
}

/// An active, bidirectional block over `span` Groups from `first`, named `name`.
fn block(first: u8, span: u8, name: &str) -> function_block::Builder {
    function_block::Builder::new(
        function_block::Direction::Bidirectional,
        groups(first, span),
    )
    .name(BlockName::new(name).unwrap())
}

fn identity() -> DeviceIdentity {
    let u = |n| U7::new(n).unwrap();
    DeviceIdentity {
        manufacturer: ManufacturerId::new([0x00, 0x21, 0x09]).unwrap(),
        family: [u(1), u(2)],
        model: [u(3), u(4)],
        revision: SoftwareRevision::from([u(5), u(6), u(7), u(8)]),
    }
}

/// Both Protocols and JR Timestamps both ways.
fn full() -> discovery::Capabilities {
    discovery::Capabilities::new(discovery::Protocols::Both)
        .rx_jr(true)
        .tx_jr(true)
}

/// A MIDI 2.0 device with every optional part and two static blocks, in MIDI 1.0 with JR off.
fn device() -> discovery::Endpoint {
    discovery::Endpoint::builder(full(), Protocol::Midi1)
        .identity(identity())
        .name(EndpointName::new("A long endpoint name of 40 characters!").unwrap())
        .instance_id(ProductInstanceId::new("SERIAL-0123456789-ABCDEFGHIJ").unwrap())
        .static_blocks()
        .block(block(0, 1, "Keys"))
        .block(
            block(1, 2, "A function block name past thirteen bytes")
                .midi_ci(CiVersion::new(2).unwrap())
                .max_sysex8_streams(MaxStreams::new(2)),
        )
        .build()
        .unwrap()
}

/// A MIDI 1.0 device: no Stream messages exist for it, so it is an Endpoint in the MIDI 1.0
/// Protocol, static, with the one block a MIDI 1.0 port stands for (M2-104 Appendix I).
fn midi1_device(name: Option<EndpointName>) -> discovery::Endpoint {
    let builder = discovery::Endpoint::builder(
        discovery::Capabilities::new(discovery::Protocols::Midi1),
        Protocol::Midi1,
    )
    .static_blocks();
    let builder = match name {
        Some(name) => builder.name(name),
        None => builder,
    };
    builder
        .blocks(function_block::Count::ONE, |_| {
            function_block::Builder::midi1_port(
                function_block::Direction::Bidirectional,
                MidiGroup::new(0).unwrap(),
                function_block::Midi1Bandwidth::Unrestricted,
            )
            .ui_hint(function_block::UiHint::Both)
            .build()
            .unwrap()
        })
        .build()
        .unwrap()
}

/// What `peer` answers to the message `packet`.
fn answers(peer: &mut discovery::Endpoint, packet: Ump) -> Vec<Ump> {
    let Message::Stream(stream) = packet.decode().unwrap() else {
        panic!("a Stream message");
    };
    peer.respond(stream).into_iter().flatten().collect()
}

fn at(base: Duration, ms: u64) -> Duration {
    base + Duration::from_millis(ms)
}

fn msg(u: Ump) -> Message {
    u.decode().unwrap()
}

fn stream(s: Stream) -> Message {
    Message::Stream(s)
}

/// The Endpoint a discovery that has ended learned.
fn learned(discovery: &Initiator) -> &discovery::Endpoint {
    discovery.endpoint().expect("the discovery ended")
}

/// A new discovery and the Endpoint Discovery it says to send.
fn begin(now: Duration) -> (Initiator, Action) {
    let mut out = Vec::new();
    let discovery = Initiator::new(wanted(), TIMING, now, &mut out);
    (discovery, only(out))
}

/// As [`begin`], for a discovery that asks for `wanted`.
fn begin_wanted(wanted: stream::Configuration, now: Duration) -> (Initiator, Action) {
    let mut out = Vec::new();
    let discovery = Initiator::new(wanted, TIMING, now, &mut out);
    (discovery, only(out))
}

fn only(mut out: Vec<Action>) -> Action {
    assert_eq!(out.len(), 1, "one action: {out:?}");
    out.remove(0)
}

/// The one action a discovery takes on a call, or `None` when it takes none.
trait Drive {
    fn heard(&mut self, message: Message, now: Duration) -> Option<Action>;
    fn elapsed(&mut self, now: Duration) -> Option<Action>;
}

impl Drive for Initiator {
    fn heard(&mut self, message: Message, now: Duration) -> Option<Action> {
        let mut out = Vec::new();
        self.on_message(message, now, &mut out);
        assert!(out.len() <= 1, "one action a call, got {out:?}");
        out.pop()
    }

    fn elapsed(&mut self, now: Duration) -> Option<Action> {
        let mut out = Vec::new();
        self.on_timeout(now, &mut out);
        assert!(out.len() <= 1, "one action a call, got {out:?}");
        out.pop()
    }
}

/// The Endpoint Discovery a new connection says to send.
fn discovery_of(first: Action) -> Ump {
    let Action::Send(discovery) = first else {
        panic!("a new connection sends its Discovery first, not {first:?}")
    };
    discovery
}

/// What a connection sent, answered by `peer` until it stops sending.
fn run(
    connection: &mut Initiator,
    peer: &mut discovery::Endpoint,
    first: Ump,
    now: Duration,
) -> (Option<Action>, Vec<Ump>) {
    let mut sent = vec![first];
    let mut packet = first;
    loop {
        let mut next = None;
        for reply in answers(peer, packet) {
            match connection.heard(msg(reply), now) {
                Some(Action::Send(p)) => {
                    sent.push(p);
                    next = Some(p);
                }
                Some(Action::Ended(e)) => return (Some(Action::Ended(e)), sent),
                Some(Action::Changed) | None => {}
            }
        }
        match next {
            Some(p) => packet = p,
            None => return (None, sent),
        }
    }
}

/// What `peer` answers to `stream`.
fn ask(peer: &mut discovery::Endpoint, stream: Stream) -> Vec<Ump> {
    peer.respond(stream).into_iter().flatten().collect()
}

/// An Endpoint Discovery that asks for the Endpoint Info and, as set, the name and the
/// Stream Configuration.
fn discovery_asking(name: bool, configuration: bool) -> Stream {
    Stream::EndpointDiscovery(stream::EndpointDiscovery {
        version: UmpVersion::V1_1,
        filter: DiscoveryFilter {
            endpoint_info: true,
            device_identity: false,
            endpoint_name: name,
            product_instance_id: false,
            stream_configuration: configuration,
        },
    })
}

fn notification(protocol: impl Into<Field<Protocol>>, rx_jr: bool, tx_jr: bool) -> Message {
    stream(Stream::StreamConfigurationNotification(
        stream::Configuration {
            protocol: protocol.into(),
            rx_jr,
            tx_jr,
        },
    ))
}

/// A connection to a MIDI 2.0 capable peer with no blocks, fed its Discovery
/// replies by hand, so it has sent its Stream Configuration Request.
fn requested(t0: Duration) -> Initiator {
    let (mut c, _) = begin(t0);
    let mut peer = discovery::Endpoint::builder(full(), Protocol::Midi1)
        .build()
        .unwrap();
    let replies = ask(&mut peer, discovery_asking(false, true));
    let actions: Vec<Option<Action>> = replies.into_iter().map(|r| c.heard(msg(r), t0)).collect();
    assert_eq!(
        actions[1],
        Some(Action::Send(Ump::masked([0xF005_0203, 0, 0, 0])))
    );
    c
}

/// A connection that wants MIDI 1.0 from a peer that declares `n` blocks and
/// is in MIDI 1.0: it has gone straight to Function Block discovery.
fn in_blocks(t0: Duration, n: u8) -> Initiator {
    in_blocks_declaring(t0, n, true)
}

/// As [`in_blocks`], for a peer that declares its blocks static or not.
fn in_blocks_declaring(t0: Duration, n: u8, is_static: bool) -> Initiator {
    let wanted = stream::Configuration {
        protocol: Field::Value(Protocol::Midi1),
        rx_jr: false,
        tx_jr: false,
    };
    let (mut c, _) = begin_wanted(wanted, t0);
    c.heard(
        stream(Stream::EndpointInfo(tutti_ump::stream::EndpointInfo {
            version: UmpVersion::V1_1,
            static_function_blocks: is_static,
            function_blocks: function_block::Count::new(n).unwrap().into(),
            protocols: Some(discovery::Protocols::Both),
            rx_jr: false,
            tx_jr: false,
        })),
        t0,
    );
    let a = c.heard(notification(Protocol::Midi1, false, false), t0);
    assert_eq!(a, Some(Action::Send(Ump::masked([0xF010_FF03, 0, 0, 0]))));
    c
}

fn info_of(n: u8) -> Message {
    stream(Stream::FunctionBlockInfo(function_block::Info {
        active: true,
        id: id(n).into(),
        direction: Field::Value(function_block::Direction::Input),
        ui_hint: function_block::UiHint::Receiver,
        midi1: None,
        first_group: MidiGroup::new(n).unwrap().into(),
        groups_spanned: function_block::GroupSpan::new(1).unwrap().into(),
        midi_ci_version: None,
        max_sysex8_streams: MaxStreams::new(0),
    }))
}

fn block_name_packet(n: u8, form: Form, text: &[u8]) -> Message {
    let mut bytes = [0u8; 13];
    bytes[..text.len()].copy_from_slice(text);
    stream(Stream::FunctionBlockName(stream::BlockNameChunk {
        block: id(n).into(),
        form,
        bytes,
    }))
}

/// Block 0 of the Endpoint a connection learned when the peer, declaring `n` blocks, sent
/// `info` for it and then its (empty) name.
fn read_block(mut c: Initiator, t0: Duration, info: Message) -> function_block::Block {
    c.heard(info, t0);
    let ended = c.heard(block_name_packet(0, Form::Complete, b""), t0);
    assert_eq!(ended, Some(Action::Ended(Ending::Negotiated)));
    *learned(&c).block(id(0)).unwrap()
}

fn name_packet(form: Form, text: &[u8]) -> Message {
    let mut b = [0u8; 14];
    b[..text.len()].copy_from_slice(text);
    stream(Stream::EndpointName(stream::Chunk { form, bytes: b }))
}
