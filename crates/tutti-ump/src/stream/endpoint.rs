//! The UMP Endpoint a device declares and answers for (M2-104 section 7.1): what it
//! supports, its Function Blocks, its names, and the configuration it is in.
//!
//! An [`Endpoint`] is built by an [`EndpointBuilder`], which refuses what the spec
//! forbids, and then answers the Stream messages it receives: [`Endpoint::respond`] turns
//! one Discovery or Stream Configuration Request into [`Replies`], [`Endpoint::announce`]
//! writes what a Discovery would ask for without one, and [`Endpoint::change`] applies a
//! change and returns the notifications the spec asks for or allows. None of them sends,
//! reads a clock or allocates: the caller sends the packets.
//!
//! The model holds no default. M2-104 names no initial Protocol or JR state, so the builder
//! takes the Protocol the Endpoint starts in; which Capabilities an app declares and how it
//! repairs what a peer declares are the caller's.

mod block;
mod capabilities;
mod change;
mod reader;
mod replies;
mod respond;

pub use block::{BlockError, FunctionBlock, GroupRange, Midi1Bandwidth, UiHintError};
pub use capabilities::{Capabilities, Protocols};
pub use change::{ChangeError, EndpointChange};
pub use reader::{EndpointReader, Heard, NotComplete};
pub use replies::Replies;
pub use respond::{Configuration, Response};

use crate::stream::{
    DeviceIdentity, EndpointName, FunctionBlockCount, FunctionBlockId, ProductInstanceId,
    StreamConfig, UmpVersion,
};
use crate::{Field, MidiGroup, Protocol};
use core::fmt;

/// The most Function Blocks an Endpoint declares (M2-104 §6.1.1: "up to 32").
const MAX_BLOCKS: usize = 32;

/// A Function Block that fills an unused slot of an Endpoint's table. It is never read: the
/// Endpoint's count bounds every access.
const VACANT: FunctionBlock = FunctionBlock::new(
    crate::stream::BlockDirection::Input,
    GroupRange::single(MidiGroup::MIN),
);

/// A UMP Endpoint as it declares itself (M2-104 §7.1): Capabilities, the configuration it
/// is in, an optional identity, name and instance id, and 0 to 32 Function Blocks.
///
/// What the spec forbids is not a value of this type. The number of Function Blocks is
/// fixed when the Endpoint is built (§7.1.2: "The number of Function Blocks on a UMP
/// Endpoint shall not change"); a Function Block's number is its position (§7.1.2: "from 0
/// through NFB-1"); the active Protocol and JR directions are within the Capabilities; and
/// a static Endpoint (§7.1.2's `S` bit) has only active blocks and never changes one.
///
/// With the `serde` feature it is a document of the builder's arguments, read back
/// through the builder, so a stored Endpoint cannot hold what the builder refuses.
///
/// ```
/// use tutti_ump::Protocol;
/// use tutti_ump::stream::{Capabilities, Endpoint, Protocols};
///
/// let endpoint = Endpoint::builder(Capabilities::new(Protocols::Both), Protocol::Midi1)
///     .build()
///     .unwrap();
/// assert_eq!(endpoint.block_count().get(), 0);
/// ```
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(try_from = "EndpointRepr", into = "EndpointRepr")
)]
pub struct Endpoint {
    capabilities: Capabilities,
    protocol: Protocol,
    rx_jr: bool,
    tx_jr: bool,
    identity: Option<DeviceIdentity>,
    name: Option<EndpointName>,
    instance_id: Option<ProductInstanceId>,
    static_blocks: bool,
    /// The blocks by number; those from `count` on are `VACANT`.
    blocks: [FunctionBlock; MAX_BLOCKS],
    count: FunctionBlockCount,
}

impl fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Endpoint")
            .field("capabilities", &self.capabilities)
            .field("active", &self.active())
            .field("identity", &self.identity)
            .field("name", &self.name)
            .field("instance_id", &self.instance_id)
            .field("static_blocks", &self.static_blocks)
            .field("blocks", &self.blocks())
            .finish()
    }
}

impl Endpoint {
    /// The UMP version an Endpoint declares: 1.1 (M2-104 §7.1.2: "For this revision of the
    /// specification, set UMP Version Major to 0x01 and UMP Minor to 0x01").
    pub const VERSION: UmpVersion = UmpVersion::V1_1;

    /// A builder of an Endpoint that supports `capabilities` and starts in `protocol`, JR
    /// Timestamps off.
    pub const fn builder(capabilities: Capabilities, protocol: Protocol) -> EndpointBuilder {
        EndpointBuilder {
            capabilities,
            protocol,
            rx_jr: false,
            tx_jr: false,
            identity: None,
            name: None,
            instance_id: None,
            static_blocks: false,
            blocks: [VACANT; MAX_BLOCKS],
            count: 0,
        }
    }

    /// The Capabilities it declares.
    #[must_use]
    pub const fn capabilities(&self) -> Capabilities {
        self.capabilities
    }

    /// The Protocol it is in: always one of [`capabilities`](Self::capabilities), never a
    /// reserved value ([`active`](Self::active) reports it as a Notification does).
    #[must_use]
    pub const fn protocol(&self) -> Protocol {
        self.protocol
    }

    /// The configuration it is in: the Protocol and the JR Timestamp directions a Stream
    /// Configuration Notification reports (§7.1.6.3). Always within
    /// [`capabilities`](Self::capabilities).
    #[must_use]
    pub const fn active(&self) -> StreamConfig {
        StreamConfig {
            protocol: Field::Value(self.protocol),
            rx_jr: self.rx_jr,
            tx_jr: self.tx_jr,
        }
    }

    /// Its Device Identity, if it declares one (§7.1.3).
    #[must_use]
    pub const fn identity(&self) -> Option<&DeviceIdentity> {
        self.identity.as_ref()
    }

    /// Its Endpoint Name, if it declares one (§7.1.4).
    #[must_use]
    pub const fn name(&self) -> Option<&EndpointName> {
        self.name.as_ref()
    }

    /// Its Product Instance Id, if it declares one (§7.1.5).
    #[must_use]
    pub const fn instance_id(&self) -> Option<&ProductInstanceId> {
        self.instance_id.as_ref()
    }

    /// Whether its Function Blocks are static (§7.1.2's `S` bit).
    #[must_use]
    pub const fn is_static(&self) -> bool {
        self.static_blocks
    }

    /// How many Function Blocks it has: fixed for its life.
    #[must_use]
    pub const fn block_count(&self) -> FunctionBlockCount {
        self.count
    }

    /// Its Function Blocks, block 0 first.
    #[must_use]
    pub fn blocks(&self) -> &[FunctionBlock] {
        self.blocks.split_at(usize::from(self.count.get())).0
    }

    /// The Function Block numbered `id`, if it has one.
    #[must_use]
    pub fn block(&self, id: FunctionBlockId) -> Option<&FunctionBlock> {
        self.blocks().get(usize::from(id.get()))
    }
}

/// An [`Endpoint`] under construction: see [`Endpoint::builder`].
///
/// ```
/// use tutti_ump::{MidiGroup, Protocol};
/// use tutti_ump::stream::{
///     BlockDirection, Capabilities, Endpoint, EndpointName, FunctionBlock, GroupRange, Protocols,
/// };
///
/// let block = FunctionBlock::new(
///     BlockDirection::Bidirectional,
///     GroupRange::single(MidiGroup::MIN),
/// );
/// let endpoint = Endpoint::builder(Capabilities::new(Protocols::Both), Protocol::Midi2)
///     .name(EndpointName::new("Piano").unwrap())
///     .block(block)
///     .unwrap()
///     .build()
///     .unwrap();
/// assert_eq!(endpoint.blocks(), [block]);
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use = "an EndpointBuilder does nothing until `build`"]
pub struct EndpointBuilder {
    capabilities: Capabilities,
    protocol: Protocol,
    rx_jr: bool,
    tx_jr: bool,
    identity: Option<DeviceIdentity>,
    name: Option<EndpointName>,
    instance_id: Option<ProductInstanceId>,
    static_blocks: bool,
    blocks: [FunctionBlock; MAX_BLOCKS],
    count: u8,
}

impl EndpointBuilder {
    /// Whether the Endpoint starts receiving JR Timestamps. Off by default.
    pub const fn receiving_jr(mut self, on: bool) -> Self {
        self.rx_jr = on;
        self
    }

    /// Whether the Endpoint starts sending JR Timestamps. Off by default.
    pub const fn sending_jr(mut self, on: bool) -> Self {
        self.tx_jr = on;
        self
    }

    /// The Device Identity the Endpoint declares (§7.1.3). None by default: the
    /// Endpoint then answers no `d` bit, since it has no manufacturer or serial to invent.
    pub const fn identity(mut self, identity: DeviceIdentity) -> Self {
        self.identity = Some(identity);
        self
    }

    /// The Endpoint Name (§7.1.4). None by default, and an empty name is a name.
    pub const fn name(mut self, name: EndpointName) -> Self {
        self.name = Some(name);
        self
    }

    /// The Product Instance Id (§7.1.5: "Devices should declare a Product Instance Id").
    /// A unique id cannot be defaulted, so declaring one is the caller's.
    pub const fn instance_id(mut self, id: ProductInstanceId) -> Self {
        self.instance_id = Some(id);
        self
    }

    /// Declares the Function Blocks static (§7.1.2's `S` bit): none is inactive, and none
    /// changes after the Endpoint is built.
    pub const fn static_blocks(mut self) -> Self {
        self.static_blocks = true;
        self
    }

    /// Appends a Function Block: its number is its position, so the first is 0.
    ///
    /// # Errors
    ///
    /// [`TooManyBlocks`] for a 33rd block (M2-104 §6.1.1: "up to 32").
    pub fn block(self, block: FunctionBlock) -> Result<Self, TooManyBlocks> {
        let id = FunctionBlockId::new(self.count).ok_or(TooManyBlocks)?;
        Ok(self.block_at(id, block))
    }

    /// Declares exactly `count` Function Blocks, number `id` being `block(id)`, in place of
    /// any appended before. A [`FunctionBlockCount`] is at most 32, so this cannot refuse.
    pub fn blocks(
        mut self,
        count: FunctionBlockCount,
        mut block: impl FnMut(FunctionBlockId) -> FunctionBlock,
    ) -> Self {
        self.blocks = [VACANT; MAX_BLOCKS];
        self.count = 0;
        for id in (0..count.get()).filter_map(FunctionBlockId::new) {
            self = self.block_at(id, block(id));
        }
        self
    }

    /// Sets block `id`, which is the next one: the blocks before it are held.
    fn block_at(mut self, id: FunctionBlockId, block: FunctionBlock) -> Self {
        self.blocks[usize::from(id.get())] = block;
        self.count = id.get() + 1;
        self
    }

    /// The Endpoint, for a caller that takes the configuration as the truth: the
    /// Capabilities are widened to the starting Protocol and the JR directions that start on
    /// (the Protocols to [`Protocols::Both`] when the Protocol is not among them), and the
    /// blocks are static only when none is inactive, since §7.1.2's `S` bit says there is
    /// none. It cannot refuse.
    pub fn build_widening(mut self) -> Endpoint {
        if !self.capabilities.protocols().contains(self.protocol) {
            self.capabilities = Capabilities::new(Protocols::Both)
                .receiving_jr(self.capabilities.receives_jr())
                .sending_jr(self.capabilities.sends_jr());
        }
        self.capabilities = self
            .capabilities
            .receiving_jr(self.capabilities.receives_jr() || self.rx_jr)
            .sending_jr(self.capabilities.sends_jr() || self.tx_jr);
        let held = usize::from(self.count);
        if self
            .blocks
            .iter()
            .take(held)
            .any(|block| !block.is_active())
        {
            self.static_blocks = false;
        }
        match self.build() {
            Ok(endpoint) => endpoint,
            // Every refusal `build` has was removed above.
            Err(_) => unreachable!("widened capabilities hold the Protocol and JR in use"),
        }
    }

    /// The Endpoint.
    ///
    /// # Errors
    ///
    /// An [`EndpointError`] when the starting Protocol or a JR direction is not one of the
    /// Capabilities, or a static Endpoint holds an inactive block.
    pub fn build(self) -> Result<Endpoint, EndpointError> {
        if !self.capabilities.protocols().contains(self.protocol) {
            return Err(EndpointError::ProtocolNotSupported(self.protocol));
        }
        let rx = self.rx_jr && !self.capabilities.receives_jr();
        let tx = self.tx_jr && !self.capabilities.sends_jr();
        if rx || tx {
            return Err(EndpointError::JrNotSupported { rx, tx });
        }
        let count = FunctionBlockCount::new(self.count).unwrap_or(FunctionBlockCount::MAX);
        if self.static_blocks {
            let inactive = (0..self.count)
                .zip(&self.blocks)
                .find(|(_, block)| !block.is_active())
                .and_then(|(id, _)| FunctionBlockId::new(id));
            if let Some(id) = inactive {
                return Err(EndpointError::InactiveInStatic(id));
            }
        }
        Ok(Endpoint {
            capabilities: self.capabilities,
            protocol: self.protocol,
            rx_jr: self.rx_jr,
            tx_jr: self.tx_jr,
            identity: self.identity,
            name: self.name,
            instance_id: self.instance_id,
            static_blocks: self.static_blocks,
            blocks: self.blocks,
            count,
        })
    }
}

/// An [`EndpointBuilder`] was given a 33rd Function Block (M2-104 §6.1.1: "A UMP Endpoint
/// may declare up to 32 Function Blocks").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("an Endpoint has at most 32 Function Blocks")]
pub struct TooManyBlocks;

/// Why an [`EndpointBuilder`] builds no Endpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum EndpointError {
    /// The starting Protocol is not one the Capabilities support.
    #[error("the starting Protocol {0:?} is not one the Endpoint supports")]
    ProtocolNotSupported(Protocol),
    /// A JR Timestamp direction starts on that the Capabilities do not support (§7.1.2's
    /// `RXJR` and `TXJR`).
    #[error(
        "JR Timestamps start on for a direction the Endpoint does not support (receive: {rx}, transmit: {tx})"
    )]
    JrNotSupported {
        /// Receiving JR Timestamps starts on and is not supported.
        rx: bool,
        /// Sending JR Timestamps starts on and is not supported.
        tx: bool,
    },
    /// A static Endpoint holds an inactive block (§7.1.8: "shall not have any inactive
    /// Function Blocks").
    #[error("Function Block {0:?} is inactive in an Endpoint of static Function Blocks")]
    InactiveInStatic(FunctionBlockId),
}

/// The serde document of an [`Endpoint`]: the builder's arguments.
#[cfg(feature = "serde")]
#[derive(serde::Serialize, serde::Deserialize)]
struct EndpointRepr {
    capabilities: Capabilities,
    protocol: Protocol,
    rx_jr: bool,
    tx_jr: bool,
    identity: Option<DeviceIdentity>,
    name: Option<EndpointName>,
    instance_id: Option<ProductInstanceId>,
    static_blocks: bool,
    blocks: alloc::vec::Vec<FunctionBlock>,
}

#[cfg(feature = "serde")]
impl From<Endpoint> for EndpointRepr {
    fn from(endpoint: Endpoint) -> Self {
        Self {
            capabilities: endpoint.capabilities,
            protocol: endpoint.protocol,
            rx_jr: endpoint.rx_jr,
            tx_jr: endpoint.tx_jr,
            identity: endpoint.identity,
            name: endpoint.name,
            instance_id: endpoint.instance_id,
            static_blocks: endpoint.static_blocks,
            blocks: endpoint.blocks().to_vec(),
        }
    }
}

/// Why a stored Endpoint is refused.
#[cfg(feature = "serde")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
enum ReprError {
    #[error(transparent)]
    TooMany(#[from] TooManyBlocks),
    #[error(transparent)]
    Endpoint(#[from] EndpointError),
}

#[cfg(feature = "serde")]
impl TryFrom<EndpointRepr> for Endpoint {
    type Error = ReprError;

    fn try_from(repr: EndpointRepr) -> Result<Self, ReprError> {
        let mut builder = Self::builder(repr.capabilities, repr.protocol)
            .receiving_jr(repr.rx_jr)
            .sending_jr(repr.tx_jr);
        builder.identity = repr.identity;
        builder.name = repr.name;
        builder.instance_id = repr.instance_id;
        builder.static_blocks = repr.static_blocks;
        for block in repr.blocks {
            builder = builder.block(block)?;
        }
        Ok(builder.build()?)
    }
}
