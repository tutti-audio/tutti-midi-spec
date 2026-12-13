//! A peer's Endpoint as the initiator reads it: what the reader heard, repaired into an
//! [`Endpoint`] the model accepts, and the Endpoint of a peer taken as MIDI 1.0. M2-104
//! §7.1 says what a peer declares; what to make of a declaration that does not hold
//! together is not stated, and the repairs here are this crate's reading.

use crate::MidiGroup;
use crate::function_block;
use crate::reserved::Field;
use crate::stream::{self, BlockName, Protocol};

use crate::discovery::{Builder, Capabilities, Endpoint, Protocols, Reader};

/// The capabilities a peer's Endpoint Info declares. A peer that declares neither Protocol
/// is read as a MIDI 1.0 one: the spec gives such an Endpoint none to be in.
pub(super) fn declared_capabilities(info: &stream::EndpointInfo) -> Capabilities {
    Capabilities::declared(info).unwrap_or_else(|| {
        Capabilities::new(Protocols::Midi1)
            .rx_jr(info.rx_jr)
            .tx_jr(info.tx_jr)
    })
}

/// A Notification's configuration as the initiator keeps it: a reserved Protocol is one it
/// cannot use, so it is MIDI 1.0 (M2-104 §7.1.6.3 calls every other value reserved).
pub(super) const fn settle_protocol(config: stream::Configuration) -> stream::Configuration {
    match config.protocol {
        Field::Reserved(_) => stream::Configuration {
            protocol: Field::Value(Protocol::Midi1),
            ..config
        },
        Field::Value(_) => config,
    }
}

/// The repair of a peer's capabilities: the configuration in use is the truth on the link, so
/// the Protocols widen to `protocol` (to both, when it is not among them) and each JR
/// direction in use is supported.
fn widened(
    declared: Capabilities,
    active: stream::Configuration,
    protocol: Protocol,
) -> Capabilities {
    let protocols = if declared.protocols().contains(protocol) {
        declared.protocols()
    } else {
        Protocols::Both
    };
    Capabilities::new(protocols)
        .rx_jr(declared.receives_jr() || active.rx_jr)
        .tx_jr(declared.sends_jr() || active.tx_jr)
}

/// The Endpoint `builder` builds, for a builder whose capabilities include its Protocol and
/// the JR in use (the peer's are [`widened`]) and whose static blocks are all active.
fn built(builder: Builder) -> Endpoint {
    builder
        .build()
        .expect("the capabilities include the Protocol and JR in use, and no block of a static Endpoint is inactive")
}

/// The Endpoint a peer declared, as `reader` heard it, in the configuration `active`
/// (settled by [`settle_protocol`]).
///
/// What the Endpoint model refuses is repaired, as a receiver reads a peer: a Function
/// Block as [`read_block`] says, with a static peer's inactive block read active;
/// capabilities that do not include what is in use are widened to it (the link is the
/// truth); and a block that is missing or cannot be read is an inactive placeholder, which
/// leaves the Endpoint no longer static, since a hole in a static set is not one.
///
/// `None` until Endpoint Info is heard.
pub(super) fn peer_endpoint(reader: &Reader, active: stream::Configuration) -> Option<Endpoint> {
    let info = reader.info()?;
    let count = info.function_blocks.value()?;
    // A reserved Protocol is one the link cannot use: MIDI 1.0, as `settle_protocol` reads it.
    let protocol = active.protocol.value().unwrap_or(Protocol::Midi1);
    let mut builder = Endpoint::builder(
        widened(declared_capabilities(info), active, protocol),
        protocol,
    )
    .rx_jr(active.rx_jr)
    .tx_jr(active.tx_jr);
    if let Some(identity) = reader.identity() {
        builder = builder.identity(*identity);
    }
    if let Some(name) = reader.name() {
        builder = builder.name(*name);
    }
    if let Some(id) = reader.instance_id() {
        builder = builder.instance_id(*id);
    }
    let peer_static = info.static_function_blocks;
    let mut holes = false;
    builder = builder.blocks(count, |id| {
        let read = reader
            .block_info(id)
            .and_then(|held| read_block(held, reader.block_name(id).copied(), peer_static));
        holes |= read.is_none();
        read.unwrap_or_else(placeholder)
    });
    if peer_static && !holes {
        builder = builder.static_blocks();
    }
    Some(built(builder))
}

/// The block that stands for one a peer declared and did not send or sent unreadably: it
/// is inactive, so nothing is sent to it.
fn placeholder() -> function_block::Block {
    function_block::Builder::new(
        function_block::Direction::Input,
        function_block::GroupRange::single(MidiGroup::MIN),
    )
    .active(false)
    .build()
    .expect("an input block has the unknown UI hint")
}

/// The Function Block `info` describes, read as a receiver reads what a device reports
/// (§7.1.8), not as a caller who builds one: `None` when a field the wire kept is out of
/// range (a number above 31, a Group span off the end) or the direction is reserved. A UI
/// hint the direction rules out is read as unknown, a reserved MIDI 1.0 value, or a port
/// over several Groups, as not a port: the block is still usable as MIDI 2.0. A block of a
/// peer that declared its blocks static is read active whatever it says: §7.1.8 gives such
/// an Endpoint no inactive Function Block.
fn read_block(
    info: &function_block::Info,
    name: Option<BlockName>,
    peer_static: bool,
) -> Option<function_block::Block> {
    let mut info = function_block::Info {
        active: info.active || peer_static,
        ..*info
    };
    // Each repair removes the refusal it answers, so each happens at most once.
    let (_, block) = loop {
        match <(function_block::Id, function_block::Block)>::try_from(info) {
            Ok(read) => break read,
            Err(function_block::Error::UiHint(_)) => info.ui_hint = function_block::UiHint::Unknown,
            Err(
                function_block::Error::PortSpansGroups(_) | function_block::Error::ReservedMidi1(_),
            ) => {
                info.midi1 = None;
            }
            Err(_) => return None,
        }
    };
    Some(name.map_or(block, |name| {
        function_block::Builder::from(block)
            .name(name)
            .build()
            .expect("the block was read with its hint")
    }))
}

/// The one Function Block a MIDI 1.0 device is inferred to have: number 0, active,
/// bidirectional, Group 1 alone, a MIDI 1.0 port of unrestricted bandwidth, with a UI hint
/// of both. MIDI 1.0 has no Function Block to declare (M2-104 Appendix I).
fn inferred_block() -> function_block::Block {
    let port = function_block::Builder::midi1_port(
        function_block::Direction::Bidirectional,
        MidiGroup::MIN,
        function_block::Midi1Bandwidth::Unrestricted,
    )
    .ui_hint(function_block::UiHint::Both);
    match port.build() {
        Ok(block) => block,
        Err(_) => unreachable!("a bidirectional block has every UI hint"),
    }
}

/// The Endpoint of a peer that is taken as a MIDI 1.0 device whatever it said: what the
/// reader heard of it (capabilities, identity and names) in the MIDI 1.0 Protocol with no
/// JR Timestamps, and the one [`inferred_block`].
pub(super) fn midi1_fallback(reader: &Reader) -> Endpoint {
    let heard = reader.info().map(declared_capabilities);
    let protocols = match heard {
        Some(heard) if heard.protocols().contains(Protocol::Midi2) => Protocols::Both,
        _ => Protocols::Midi1,
    };
    let capabilities = heard.map_or(Capabilities::new(protocols), |heard| {
        Capabilities::new(protocols)
            .rx_jr(heard.receives_jr())
            .tx_jr(heard.sends_jr())
    });
    let mut builder = Endpoint::builder(capabilities, Protocol::Midi1).static_blocks();
    if let Some(identity) = reader.identity() {
        builder = builder.identity(*identity);
    }
    if let Some(name) = reader.name() {
        builder = builder.name(*name);
    }
    if let Some(id) = reader.instance_id() {
        builder = builder.instance_id(*id);
    }
    built(builder.blocks(function_block::Count::ONE, |_| inferred_block()))
}
