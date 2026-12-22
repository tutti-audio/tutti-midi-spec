//! Describing a UMP Endpoint and discovering a peer's.
//!
//! A UMP Endpoint is a device's connection point for UMP traffic. This module has two
//! sides: an [`Endpoint`] describes yours and answers discovery requests about it
//! ([`Endpoint::respond`]), and an [`Initiator`] asks a remote Endpoint what it is
//! (M2-100 Table 4 steps 2 to 4). Neither sends or receives anything itself: you pass in
//! the packets you receive and send the packets they return, and neither reads a clock.
//! Build an [`Endpoint`] with [`Endpoint::builder`]; the [`Builder`] rejects combinations
//! the specification forbids.
//!
//! - [`Endpoint::respond`] turns one Discovery or Stream Configuration Request into
//!   [`Replies`].
//! - [`Endpoint::announce`] writes what a Discovery would ask for, without one.
//! - [`Endpoint::change`] applies a change and returns the notifications the specification
//!   asks for or allows.
//!
//! There are no default values: M2-104 names no initial Protocol or JR state, so you choose
//! the Protocol the Endpoint starts in and the capabilities it declares (M2-104
//! section 7.1).

pub mod capabilities;
mod change;
mod initiator;
mod reader;
mod replies;
mod respond;

pub use capabilities::{Capabilities, Protocols};
pub use change::{Change, ChangeError};
pub use initiator::{Event, ExitStatus, Initiator, Timing};
pub use reader::{NotComplete, Reader};
pub use replies::Replies;
pub use respond::{Notification, Response};

use crate::Group;
use crate::function_block::{self, GroupRange, UserInterfaceHintError};
use crate::reserved::MaybeReserved;
use crate::stream;
use crate::stream::Protocol;
use crate::{stream::EndpointName, stream::ProductInstanceId, stream::UmpVersion};
use core::fmt;
use tutti_midi1::device_inquiry::IdentityReply;

/// The most Function Blocks an Endpoint declares (M2-104 section 6.1.1: "up to 32").
const MAX_BLOCKS: usize = 32;

/// A Function Block that fills an unused slot of an Endpoint's table. It is never read: the
/// Endpoint's count bounds every access.
const VACANT: function_block::Block = function_block::Block::new(
    function_block::Direction::Input,
    GroupRange::single(Group::MIN),
);

/// What fills an unused slot of a [`Builder`]'s table.
const VACANT_BUILDER: function_block::Builder = function_block::Builder::new(
    function_block::Direction::Input,
    GroupRange::single(Group::MIN),
);

/// A UMP Endpoint as it declares itself (M2-104 section 7.1): Capabilities, the configuration it
/// is in, an optional identity, name and instance id, and 0 to 32 Function Blocks.
///
/// An `Endpoint` always satisfies the specification's rules. It has at most 32 Function
/// Blocks, and their number never changes after it is built (M2-104 section 7.1.2: "The
/// number of Function Blocks on a UMP Endpoint shall not change"). A Function Block's number
/// is its position. Its active Protocol and JR Timestamp settings are within its
/// [`Capabilities`]. If its blocks are *static* (declared unchanging, the `S` bit of
/// section 7.1.2), none is inactive and none changes.
///
/// With the `serde` feature it is serialized as the arguments of its builder, so
/// deserializing it validates it.
///
/// # Examples
///
/// ```
/// use tutti_ump::stream::Protocol;
/// use tutti_ump::discovery::{Capabilities, Endpoint, Protocols};
///
/// let endpoint = Endpoint::builder(Capabilities::new(Protocols::Both), Protocol::Midi1)
///     .build()
///     .unwrap();
/// assert_eq!(endpoint.number_of_function_blocks().get(), 0);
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
    identity: Option<IdentityReply>,
    name: Option<EndpointName>,
    product_instance_id: Option<ProductInstanceId>,
    static_function_blocks: bool,
    /// The blocks by number; those from `count` on are `VACANT`.
    blocks: [function_block::Block; MAX_BLOCKS],
    count: function_block::Count,
}

impl fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Endpoint")
            .field("capabilities", &self.capabilities)
            .field("configuration", &self.configuration())
            .field("identity", &self.identity)
            .field("name", &self.name)
            .field("product_instance_id", &self.product_instance_id)
            .field("static_function_blocks", &self.static_function_blocks)
            .field("blocks", &self.blocks())
            .finish()
    }
}

impl Endpoint {
    /// The UMP version an Endpoint declares: 1.1 (M2-104 section 7.1.2: "For this revision of the
    /// specification, set UMP Version Major to 0x01 and UMP Minor to 0x01").
    pub const VERSION: UmpVersion = UmpVersion::V1_1;

    /// Starts building an Endpoint with the given `capabilities`, active in `protocol`.
    /// JR Timestamps start off. Call [`Builder::build`] to finish.
    pub const fn builder(capabilities: Capabilities, protocol: Protocol) -> Builder {
        Builder {
            capabilities,
            protocol,
            rx_jr: false,
            tx_jr: false,
            identity: None,
            name: None,
            product_instance_id: None,
            static_function_blocks: false,
            blocks: [VACANT_BUILDER; MAX_BLOCKS],
            count: 0,
            too_many: false,
        }
    }

    /// Returns the Capabilities this Endpoint declares.
    #[must_use]
    pub const fn capabilities(&self) -> Capabilities {
        self.capabilities
    }

    /// Returns the configuration this Endpoint is in: the Protocol and the JR Timestamp
    /// directions a Stream Configuration Notification reports (M2-104 section 7.1.6.3).
    /// It is always within [`capabilities`](Self::capabilities).
    #[must_use]
    pub const fn configuration(&self) -> stream::Configuration {
        stream::Configuration {
            protocol: MaybeReserved::Value(self.protocol),
            rx_jr: self.rx_jr,
            tx_jr: self.tx_jr,
        }
    }

    /// Returns the Protocol this Endpoint is in: the one of [`configuration`](Self::configuration),
    /// which is never a reserved value.
    #[must_use]
    pub const fn protocol(&self) -> Protocol {
        self.protocol
    }

    /// Returns the Endpoint Info Notification this Endpoint sends (M2-104 section 7.1.2).
    #[must_use]
    pub const fn endpoint_info(&self) -> stream::EndpointInfo {
        stream::EndpointInfo {
            version: Self::VERSION,
            static_function_blocks: self.static_function_blocks,
            number_of_function_blocks: MaybeReserved::Value(self.count),
            protocols: Some(self.capabilities.protocols()),
            rx_jr: self.capabilities.receive_jr_timestamps(),
            tx_jr: self.capabilities.transmit_jr_timestamps(),
        }
    }

    /// Returns what this Endpoint reports of each Function Block, block 0 first.
    pub fn function_block_infos(
        &self,
    ) -> impl Iterator<Item = function_block::FunctionBlockInfo> + '_ {
        self.count.ids().zip(self.blocks()).map(Into::into)
    }

    /// Returns this Endpoint's Device Identity, if it declares one (section 7.1.3).
    #[must_use]
    pub const fn identity(&self) -> Option<&IdentityReply> {
        self.identity.as_ref()
    }

    /// Returns this Endpoint's name, if it declares one (section 7.1.4).
    #[must_use]
    pub const fn name(&self) -> Option<&EndpointName> {
        self.name.as_ref()
    }

    /// Returns this Endpoint's Product Instance Id, if it declares one (section 7.1.5).
    #[must_use]
    pub const fn product_instance_id(&self) -> Option<&ProductInstanceId> {
        self.product_instance_id.as_ref()
    }

    /// Returns `true` if this Endpoint's Function Blocks are static (the `S` bit of
    /// section 7.1.2).
    #[must_use]
    pub const fn static_function_blocks(&self) -> bool {
        self.static_function_blocks
    }

    /// Returns how many Function Blocks this Endpoint has. The number is fixed for its life.
    #[must_use]
    pub const fn number_of_function_blocks(&self) -> function_block::Count {
        self.count
    }

    /// Returns this Endpoint's Function Blocks, block 0 first.
    #[must_use]
    pub fn blocks(&self) -> &[function_block::Block] {
        self.blocks.split_at(usize::from(self.count.get())).0
    }

    /// Returns the Function Block numbered `id`, if this Endpoint has one.
    #[must_use]
    pub fn block(&self, id: function_block::Number) -> Option<&function_block::Block> {
        self.blocks().get(usize::from(id.get()))
    }
}

/// An [`Endpoint`] under construction: see [`Endpoint::builder`].
///
/// M2-104 sections 7.1.2 to 7.1.9 (the properties an Endpoint declares).
///
/// ```
/// use tutti_ump::{Group};
/// use tutti_ump::stream::Protocol;
/// use tutti_ump::discovery::{Capabilities, Endpoint, Protocols};
/// use tutti_ump::stream::EndpointName;
/// use tutti_ump::function_block::GroupRange;
///
/// let block = tutti_ump::function_block::Block::new(
///     tutti_ump::function_block::Direction::Bidirectional,
///     GroupRange::single(Group::MIN),
/// );
/// let endpoint = Endpoint::builder(Capabilities::new(Protocols::Both), Protocol::Midi2)
///     .name(EndpointName::new("Piano").unwrap())
///     .block(block)
///     .build()
///     .unwrap();
/// assert_eq!(endpoint.blocks(), [block]);
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[must_use = "a Builder does nothing until `build`"]
pub struct Builder {
    capabilities: Capabilities,
    protocol: Protocol,
    rx_jr: bool,
    tx_jr: bool,
    identity: Option<IdentityReply>,
    name: Option<EndpointName>,
    product_instance_id: Option<ProductInstanceId>,
    static_function_blocks: bool,
    blocks: [function_block::Builder; MAX_BLOCKS],
    count: u8,
    /// A block was added past the 32nd: [`build`](Self::build) refuses it.
    too_many: bool,
}

impl Builder {
    /// Sets whether the Endpoint starts out receiving Jitter Reduction (JR) Timestamps.
    /// The default is off.
    pub const fn rx_jr(mut self, on: bool) -> Self {
        self.rx_jr = on;
        self
    }

    /// Sets whether the Endpoint starts out sending Jitter Reduction (JR) Timestamps.
    /// The default is off.
    pub const fn tx_jr(mut self, on: bool) -> Self {
        self.tx_jr = on;
        self
    }

    /// Sets the Device Identity the Endpoint declares (M2-104 section 7.1.3). There is none by
    /// default, and an Endpoint without one answers no Device Identity request, since it
    /// has no manufacturer or serial number to invent.
    pub const fn identity(mut self, identity: IdentityReply) -> Self {
        self.identity = Some(identity);
        self
    }

    /// Sets the Endpoint Name (section 7.1.4). There is none by default, and an empty name
    /// is a name.
    pub const fn name(mut self, name: EndpointName) -> Self {
        self.name = Some(name);
        self
    }

    /// Sets the Product Instance Id (section 7.1.5: "Devices should declare a Product
    /// Instance Id"). There is no default: only you can supply a unique id.
    pub const fn product_instance_id(mut self, id: ProductInstanceId) -> Self {
        self.product_instance_id = Some(id);
        self
    }

    /// Declares that the Function Blocks never change after discovery (the `S` bit of
    /// section 7.1.2). A static Endpoint cannot have an inactive block.
    pub const fn static_function_blocks(mut self) -> Self {
        self.static_function_blocks = true;
        self
    }

    /// Appends a Function Block: its number is its position, so the first is 0. A 33rd block
    /// (M2-104 section 6.1.1: "up to 32") is refused by [`build`](Self::build), and so is a block
    /// whose User Interface Hint conflicts with its Direction.
    pub fn block(mut self, block: impl Into<function_block::Builder>) -> Self {
        match function_block::Number::new(self.count) {
            Some(id) => self = self.block_at(id, block.into()),
            None => self.too_many = true,
        }
        self
    }

    /// Declares exactly `count` Function Blocks, number `id` being `block(id)`, in place of
    /// any appended before. A [`crate::function_block::Count`] is at most 32, so this cannot overflow.
    pub fn blocks<B: Into<function_block::Builder>>(
        mut self,
        count: function_block::Count,
        mut block: impl FnMut(function_block::Number) -> B,
    ) -> Self {
        self.blocks = [VACANT_BUILDER; MAX_BLOCKS];
        self.count = 0;
        self.too_many = false;
        for id in (0..count.get()).filter_map(function_block::Number::new) {
            self = self.block_at(id, block(id).into());
        }
        self
    }

    /// Sets block `id`, which is the next one: the blocks before it are kept.
    fn block_at(mut self, id: function_block::Number, block: function_block::Builder) -> Self {
        self.blocks[usize::from(id.get())] = block;
        self.count = id.get() + 1;
        self
    }

    /// Builds the Endpoint.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] when the starting Protocol or a JR direction is not one of the
    /// Capabilities, a 33rd block was added, a block's User Interface Hint conflicts with its
    /// Direction, or a static Endpoint holds an inactive block.
    pub fn build(self) -> Result<Endpoint, Error> {
        if !self.capabilities.protocols().contains(self.protocol) {
            return Err(Error::ProtocolNotSupported(self.protocol));
        }
        let rx = self.rx_jr && !self.capabilities.receive_jr_timestamps();
        let tx = self.tx_jr && !self.capabilities.transmit_jr_timestamps();
        if rx || tx {
            return Err(Error::JrNotSupported { rx, tx });
        }
        if self.too_many {
            return Err(Error::TooManyBlocks);
        }
        let count = function_block::Count::new(self.count).unwrap_or(function_block::Count::MAX);
        let mut blocks = [VACANT; MAX_BLOCKS];
        for (id, (slot, wanted)) in (0..self.count).zip(blocks.iter_mut().zip(&self.blocks)) {
            let block = wanted.build().map_err(|source| Error::UserInterfaceHint {
                block: function_block::Number::new(id).unwrap_or(function_block::Number::MAX),
                source,
            })?;
            if self.static_function_blocks && !block.active() {
                return Err(Error::InactiveBlock(
                    function_block::Number::new(id).unwrap_or(function_block::Number::MAX),
                ));
            }
            *slot = block;
        }
        Ok(Endpoint {
            capabilities: self.capabilities,
            protocol: self.protocol,
            rx_jr: self.rx_jr,
            tx_jr: self.tx_jr,
            identity: self.identity,
            name: self.name,
            product_instance_id: self.product_instance_id,
            static_function_blocks: self.static_function_blocks,
            blocks,
            count,
        })
    }
}

/// The error returned by [`Builder::build`]: the configuration breaks a rule of the
/// specification.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The starting Protocol is not one the Capabilities support.
    #[error("the starting Protocol {0:?} is not one the Endpoint supports")]
    ProtocolNotSupported(Protocol),
    /// A JR Timestamp direction starts on that the Capabilities do not support (section 7.1.2's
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
    /// A 33rd Function Block was added (M2-104 section 6.1.1: "A UMP Endpoint may declare up to 32
    /// Function Blocks").
    #[error("an Endpoint has at most 32 Function Blocks")]
    TooManyBlocks,
    /// A block's User Interface Hint conflicts with its Direction.
    #[error("Function Block {block:?}: {source}")]
    UserInterfaceHint {
        /// The block.
        block: function_block::Number,
        /// What conflicts.
        source: UserInterfaceHintError,
    },
    /// A static Endpoint holds an inactive block (section 7.1.8: "shall not have any inactive
    /// Function Blocks").
    #[error("Function Block {0:?} is inactive in an Endpoint of static Function Blocks")]
    InactiveBlock(function_block::Number),
}

/// The serde document of an [`Endpoint`]: the builder's arguments.
#[cfg(feature = "serde")]
#[derive(serde::Serialize, serde::Deserialize)]
struct EndpointRepr {
    capabilities: Capabilities,
    protocol: Protocol,
    rx_jr: bool,
    tx_jr: bool,
    identity: Option<IdentityReply>,
    name: Option<EndpointName>,
    product_instance_id: Option<ProductInstanceId>,
    static_function_blocks: bool,
    blocks: alloc::vec::Vec<function_block::Block>,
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
            product_instance_id: endpoint.product_instance_id,
            static_function_blocks: endpoint.static_function_blocks,
            blocks: endpoint.blocks().to_vec(),
        }
    }
}

/// Why a stored Endpoint is refused.
#[cfg(feature = "serde")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
enum ReprError {
    #[error(transparent)]
    Endpoint(#[from] Error),
}

#[cfg(feature = "serde")]
impl TryFrom<EndpointRepr> for Endpoint {
    type Error = ReprError;

    fn try_from(repr: EndpointRepr) -> Result<Self, ReprError> {
        let mut builder = Self::builder(repr.capabilities, repr.protocol)
            .rx_jr(repr.rx_jr)
            .tx_jr(repr.tx_jr);
        builder.identity = repr.identity;
        builder.name = repr.name;
        builder.product_instance_id = repr.product_instance_id;
        builder.static_function_blocks = repr.static_function_blocks;
        for block in repr.blocks {
            builder = builder.block(block);
        }
        Ok(builder.build()?)
    }
}
