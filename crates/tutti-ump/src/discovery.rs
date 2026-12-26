//! Tells other devices what yours is, and asks them what they are.
//!
//! When you press a key on a keyboard, the computer receives a *packet*: a few 32-bit words saying
//! which note was pressed and how hard. The UMP (Universal MIDI Packet) format of MIDI 2.0 also
//! lets two devices introduce themselves before any note is played. Each one is a *UMP Endpoint*, a
//! device's connection point for these packets. It can say which version of MIDI it speaks, what it
//! is called and what its ports do.
//!
//! Neither side sends, receives or reads a clock. You pass in the packets you receive, and send the
//! packets you get back.
//!
//! # Examples
//!
//! One side describes itself, and the other reads the description:
//!
//! ```
//! use tutti_ump::discovery::{Capabilities, Endpoint, Protocols, Reader};
//! use tutti_ump::stream::{DiscoveryFilter, EndpointName, Protocol};
//!
//! // The device: a keyboard that speaks MIDI 2.0 and calls itself "Piano".
//! let keyboard = Endpoint::builder(Capabilities::new(Protocols::Midi2), Protocol::Midi2)
//!     .name(EndpointName::new("Piano").unwrap())
//!     .build()
//!     .unwrap();
//!
//! // The computer reads every packet the keyboard sends.
//! let mut reader = Reader::new();
//! for packet in keyboard.announce(DiscoveryFilter::ALL, None) {
//!     reader.push(packet);
//! }
//! assert_eq!(reader.endpoint(), Ok(keyboard));
//! ```
//!
//! # Which type do you need?
//!
//! **To describe your own device**, build an [`Endpoint`] with [`Endpoint::builder`].
//! [`Endpoint::respond`] answers the questions a *peer* (the device at the other end) asks about
//! it, [`Endpoint::announce`] sends the same answers unasked, and [`Endpoint::change`] updates it
//! and says what to tell peers.
//!
//! **To ask another device**, use an [`Initiator`]. It sends the questions, waits, asks again, and
//! ends when the peer has answered or stayed silent.
//!
//! **To only listen**, give what arrives to a [`Reader`].
//!
//! **To pass on what an operating system says** about a device, fill an [`EndpointReport`].
//!
//! # Which settings you choose
//!
//! M2-104 does not say which Protocol a device starts in, nor whether it starts with *JR
//! Timestamps* (timing marks sent along with the notes). You choose both, and the capabilities you
//! declare (M2-104 section 7.1). The specification's rules are checked when you
//! build, and the [`Builder`] refuses a combination it forbids.

pub mod capabilities;
mod change;
mod initiator;
mod reader;
mod replies;
mod report;
mod respond;

pub use capabilities::{Capabilities, Protocols};
pub use change::{Change, ChangeError};
pub use initiator::{Event, ExitStatus, Initiator, Timing};
pub use reader::{NotComplete, Reader};
pub use replies::Replies;
pub use report::EndpointReport;
pub use respond::{Notification, Response};

use crate::Group;
use crate::function_block::{self, GroupRange, GroupsSpanned, UserInterfaceHintError};
use crate::reserved::MaybeReserved;
use crate::stream;
use crate::stream::Protocol;
use crate::{stream::EndpointName, stream::ProductInstanceId, stream::UmpVersion};
use core::fmt;
use tutti_midi1::device_inquiry::IdentityReply;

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

/// A description of a UMP Endpoint: what it supports, what it is called and what its ports do.
///
/// This is what your device tells a peer about itself (M2-104 section 7.1). It has
/// [`Capabilities`], the configuration it is in now, an optional identity, name and instance id,
/// and 0 to 32 [Function Blocks](crate::function_block) (its ports). Build one with
/// [`Endpoint::builder`].
///
/// An `Endpoint` always satisfies the specification's rules:
///
/// - It has at most 32 Function Blocks, and their number never changes (section 7.1.2: "The number
///   of Function Blocks on a UMP Endpoint shall not change"). A block's number is its position.
/// - Its Protocol (MIDI 1.0 or 2.0) and its JR Timestamp settings (timing marks sent along with the
///   notes) are within its [`Capabilities`].
/// - If its blocks are *static* (declared unchanging, the `S` bit of section 7.1.2), none is
///   inactive and none changes.
///
/// With the `serde` feature it is serialized as the arguments of its builder. Deserializing it runs
/// the same checks.
///
/// # Examples
///
/// A device that speaks both versions of MIDI, starting in MIDI 1.0, with no ports described:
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
    blocks: [function_block::Block; function_block::Count::MOST],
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
    /// The UMP version an Endpoint reports: 1.1.
    ///
    /// M2-104 section 7.1.2: "For this revision of the specification, set UMP Version Major to 0x01
    /// and UMP Minor to 0x01".
    pub const VERSION: UmpVersion = UmpVersion::V1_1;

    /// Creates a builder for an Endpoint with `capabilities` that starts out speaking `protocol`.
    ///
    /// JR Timestamps start off. Call [`Builder::build`] to finish; its example shows the whole
    /// chain.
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
            blocks: [VACANT_BUILDER; function_block::Count::MOST],
            count: 0,
            too_many: false,
        }
    }

    /// Returns what this Endpoint supports.
    #[must_use]
    pub const fn capabilities(&self) -> Capabilities {
        self.capabilities
    }

    /// Returns what this Endpoint is using now: its Protocol and which way JR Timestamps go.
    ///
    /// It is what a Stream Configuration Notification reports (M2-104 section 7.1.6.3), and is
    /// always within [`capabilities`](Self::capabilities).
    #[must_use]
    pub const fn configuration(&self) -> stream::Configuration {
        stream::Configuration {
            protocol: MaybeReserved::Value(self.protocol),
            rx_jr: self.rx_jr,
            tx_jr: self.tx_jr,
        }
    }

    /// Returns the version of MIDI this Endpoint speaks now.
    ///
    /// It is the Protocol of [`configuration`](Self::configuration), and never a reserved value.
    #[must_use]
    pub const fn protocol(&self) -> Protocol {
        self.protocol
    }

    /// Returns the message that sums up this Endpoint: the Endpoint Info Notification (M2-104
    /// section 7.1.2).
    #[must_use]
    pub const fn endpoint_info(&self) -> stream::EndpointInfo {
        stream::EndpointInfo {
            version: Self::VERSION,
            static_function_blocks: self.static_function_blocks,
            number_of_function_blocks: MaybeReserved::Value(self.count),
            protocols: Some(self.capabilities.protocols()),
            rx_jr: self.capabilities.can_receive_jr_timestamps(),
            tx_jr: self.capabilities.can_transmit_jr_timestamps(),
        }
    }

    /// Returns what this Endpoint reports of each Function Block, block 0 first.
    pub fn function_block_infos(
        &self,
    ) -> impl Iterator<Item = function_block::FunctionBlockInfo> + '_ {
        self.count.ids().zip(self.blocks()).map(Into::into)
    }

    /// Returns the maker and model, if set (the Device Identity, section 7.1.3).
    #[must_use]
    pub const fn identity(&self) -> Option<&IdentityReply> {
        self.identity.as_ref()
    }

    /// Returns the name, if set (the Endpoint Name, section 7.1.4).
    #[must_use]
    pub const fn name(&self) -> Option<&EndpointName> {
        self.name.as_ref()
    }

    /// Returns the id of this one unit, if set (the Product Instance Id, section 7.1.5).
    #[must_use]
    pub const fn product_instance_id(&self) -> Option<&ProductInstanceId> {
        self.product_instance_id.as_ref()
    }

    /// Returns `true` if the Function Blocks never change (the `S` bit of section 7.1.2).
    #[must_use]
    pub const fn has_static_function_blocks(&self) -> bool {
        self.static_function_blocks
    }

    /// Returns how many Function Blocks there are, a number fixed for the Endpoint's life.
    #[must_use]
    pub const fn number_of_function_blocks(&self) -> function_block::Count {
        self.count
    }

    /// Returns the Function Blocks, block 0 first.
    #[must_use]
    pub fn blocks(&self) -> &[function_block::Block] {
        self.blocks.split_at(usize::from(self.count.get())).0
    }

    /// Returns how many Groups there are from the first to the last one any Function Block
    /// covers, or `None` if there is no block.
    ///
    /// A system that gives each Group a port of its own makes this many. Groups below the first
    /// block count, and so do those of blocks that are not active.
    ///
    /// # Examples
    ///
    /// A block on the third and fourth Groups:
    ///
    /// ```
    /// use tutti_ump::discovery::{Capabilities, Endpoint, Protocols};
    /// use tutti_ump::function_block::{Block, Direction, GroupRange, GroupsSpanned};
    /// use tutti_ump::stream::Protocol;
    /// use tutti_ump::Group;
    ///
    /// let groups = GroupRange::new(Group::new(2).unwrap(), GroupsSpanned::new(2).unwrap());
    /// let endpoint = Endpoint::builder(Capabilities::new(Protocols::Midi2), Protocol::Midi2)
    ///     .block(Block::new(Direction::Input, groups.unwrap()))
    ///     .build()
    ///     .unwrap();
    /// assert_eq!(endpoint.groups_spanned(), GroupsSpanned::new(4));
    /// ```
    #[must_use]
    pub fn groups_spanned(&self) -> Option<GroupsSpanned> {
        self.blocks()
            .iter()
            .map(|block| block.groups().first().get() + block.groups().span().get())
            .max()
            // A `GroupRange` ends at the sixteenth Group at most.
            .and_then(GroupsSpanned::new)
    }

    /// Returns the Function Block numbered `id`, or `None` if there is none.
    ///
    /// # Examples
    ///
    /// Asking a device with one port for its blocks 0 and 1:
    ///
    /// ```
    /// use tutti_ump::discovery::{Capabilities, Endpoint, Protocols};
    /// use tutti_ump::function_block::{Block, Direction, GroupRange, Number};
    /// use tutti_ump::stream::Protocol;
    /// use tutti_ump::Group;
    ///
    /// let port = Block::new(Direction::Input, GroupRange::single(Group::MIN));
    /// let endpoint = Endpoint::builder(Capabilities::new(Protocols::Midi2), Protocol::Midi2)
    ///     .block(port)
    ///     .build()
    ///     .unwrap();
    /// assert_eq!(endpoint.block(Number::new(0).unwrap()), Some(&port));
    /// assert_eq!(endpoint.block(Number::new(1).unwrap()), None);
    /// ```
    #[must_use]
    pub fn block(&self, id: function_block::Number) -> Option<&function_block::Block> {
        self.blocks().get(usize::from(id.get()))
    }
}

/// A builder for an [`Endpoint`], made by [`Endpoint::builder`].
///
/// It sets the properties of M2-104 sections 7.1.2 to 7.1.9. Nothing is checked until
/// [`build`](Self::build).
///
/// # Examples
///
/// A piano with one port that both sends and receives, on the first Group (one of 16 separate
/// streams of notes on the same connection). Every setting is shown:
///
/// ```
/// use tutti_ump::discovery::{Capabilities, Endpoint, Protocols};
/// use tutti_ump::function_block::{Block, Direction, GroupRange};
/// use tutti_ump::midi1::U14;
/// use tutti_ump::midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
/// use tutti_ump::midi1::sysex::ManufacturerId;
/// use tutti_ump::midi1::U7;
/// use tutti_ump::stream::{EndpointName, ProductInstanceId, Protocol};
/// use tutti_ump::Group;
///
/// let port = Block::new(Direction::Bidirectional, GroupRange::single(Group::MIN));
///
/// // Who makes it and which model. `7D` is the id set aside for examples and schools.
/// let u7 = |byte| U7::new(byte).unwrap();
/// let identity = IdentityReply {
///     manufacturer: ManufacturerId::try_from([u7(0x7D), u7(0), u7(0)]).unwrap(),
///     family_code: U14::new(1).unwrap(),
///     family_member_code: U14::new(2).unwrap(),
///     software_revision_level: SoftwareRevisionLevel::from([u7(1), u7(0), u7(0), u7(0)]),
/// };
///
/// // It can do JR Timestamps both ways, so it may start with them on.
/// let capabilities = Capabilities::builder(Protocols::Both)
///     .receive_jr_timestamps(true)
///     .transmit_jr_timestamps(true)
///     .build();
/// let endpoint = Endpoint::builder(capabilities, Protocol::Midi2)
///     .rx_jr(true)
///     .tx_jr(true)
///     .identity(identity)
///     .name(EndpointName::new("Piano").unwrap())
///     .product_instance_id(ProductInstanceId::new("SN1234").unwrap())
///     .static_function_blocks()
///     .block(port)
///     .build()
///     .unwrap();
///
/// assert_eq!(endpoint.blocks(), [port]);
/// assert_eq!(endpoint.identity(), Some(&identity));
/// assert!(endpoint.has_static_function_blocks());
/// assert!(endpoint.configuration().tx_jr);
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
    blocks: [function_block::Builder; function_block::Count::MOST],
    count: u8,
    /// A block was added past the 32nd: [`build`](Self::build) refuses it.
    too_many: bool,
}

impl Builder {
    /// Sets whether the Endpoint starts out receiving Jitter Reduction (JR) Timestamps.
    ///
    /// JR Timestamps are timing marks that let a receiver even out delays. The default is off.
    ///
    /// See the example on [`Builder`].
    pub const fn rx_jr(mut self, on: bool) -> Self {
        self.rx_jr = on;
        self
    }

    /// Sets whether the Endpoint starts out sending JR Timestamps. The default is off.
    ///
    /// See the example on [`Builder`].
    pub const fn tx_jr(mut self, on: bool) -> Self {
        self.tx_jr = on;
        self
    }

    /// Sets the maker and model (the Device Identity, M2-104 section 7.1.3).
    ///
    /// There is none by default. An Endpoint without one does not answer a Device Identity request,
    /// since it has no manufacturer or serial number to invent.
    ///
    /// See the example on [`Builder`].
    pub const fn identity(mut self, identity: IdentityReply) -> Self {
        self.identity = Some(identity);
        self
    }

    /// Sets the Endpoint Name (section 7.1.4).
    ///
    /// There is none by default. An empty name counts as a name.
    ///
    /// See the example on [`Builder`].
    pub const fn name(mut self, name: EndpointName) -> Self {
        self.name = Some(name);
        self
    }

    /// Sets the id of this one unit (the Product Instance Id, section 7.1.5).
    ///
    /// The specification says "Devices should declare a Product Instance Id". There is no default,
    /// since only you can supply a unique one.
    ///
    /// See the example on [`Builder`].
    pub const fn product_instance_id(mut self, id: ProductInstanceId) -> Self {
        self.product_instance_id = Some(id);
        self
    }

    /// Marks the Function Blocks as never changing after discovery (the `S` bit of section 7.1.2).
    ///
    /// A static Endpoint cannot have an inactive block.
    ///
    /// See the example on [`Builder`].
    pub const fn static_function_blocks(mut self) -> Self {
        self.static_function_blocks = true;
        self
    }

    /// Adds a Function Block. Its number is its position, so the first is 0.
    ///
    /// [`build`](Self::build) refuses a 33rd block (M2-104 section 6.1.1: "up to 32"), and a block
    /// whose User Interface Hint contradicts its Direction.
    ///
    /// See the example on [`Builder`].
    pub fn block(mut self, block: impl Into<function_block::Builder>) -> Self {
        match function_block::Number::new(self.count) {
            Some(id) => self = self.block_at(id, block.into()),
            None => self.too_many = true,
        }
        self
    }

    /// Sets exactly `count` Function Blocks, where block `id` is `block(id)`.
    ///
    /// It replaces any added before. A [`Count`](crate::function_block::Count) is at most 32, so
    /// there cannot be too many.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::discovery::{Capabilities, Endpoint, Protocols};
    /// use tutti_ump::function_block::{Block, Count, Direction, GroupRange};
    /// use tutti_ump::stream::Protocol;
    /// use tutti_ump::Group;
    ///
    /// // Two output ports, each on the group with its own number.
    /// let endpoint = Endpoint::builder(Capabilities::new(Protocols::Midi2), Protocol::Midi2)
    ///     .blocks(Count::new(2).unwrap(), |id| {
    ///         let group = Group::new(id.get()).unwrap();
    ///         Block::new(Direction::Output, GroupRange::single(group))
    ///     })
    ///     .build()
    ///     .unwrap();
    /// assert_eq!(endpoint.blocks().len(), 2);
    /// ```
    pub fn blocks<B: Into<function_block::Builder>>(
        mut self,
        count: function_block::Count,
        mut block: impl FnMut(function_block::Number) -> B,
    ) -> Self {
        self.blocks = [VACANT_BUILDER; function_block::Count::MOST];
        self.count = 0;
        self.too_many = false;
        for id in count.ids() {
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

    /// Checks the settings and creates the Endpoint.
    ///
    /// # Errors
    ///
    /// Returns [`Error`] if:
    ///
    /// - the starting Protocol is not one of the Capabilities;
    /// - a JR direction starts on and is not one of the Capabilities;
    /// - a 33rd block was added;
    /// - a block's User Interface Hint contradicts its Direction;
    /// - the blocks are static and one is inactive.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::discovery::{Capabilities, Endpoint, Error, Protocols};
    /// use tutti_ump::stream::Protocol;
    ///
    /// // A MIDI 1.0 device cannot start out speaking MIDI 2.0.
    /// let built = Endpoint::builder(Capabilities::new(Protocols::Midi1), Protocol::Midi2).build();
    /// assert_eq!(built, Err(Error::ProtocolNotSupported(Protocol::Midi2)));
    /// ```
    pub fn build(self) -> Result<Endpoint, Error> {
        if !self.capabilities.protocols().contains(self.protocol) {
            return Err(Error::ProtocolNotSupported(self.protocol));
        }
        let rx = self.rx_jr && !self.capabilities.can_receive_jr_timestamps();
        let tx = self.tx_jr && !self.capabilities.can_transmit_jr_timestamps();
        if rx || tx {
            return Err(Error::JrNotSupported { rx, tx });
        }
        if self.too_many {
            return Err(Error::TooManyBlocks);
        }
        let count = function_block::Count::new(self.count).unwrap_or(function_block::Count::MAX);
        let mut blocks = [VACANT; function_block::Count::MOST];
        for (id, (slot, wanted)) in (0..self.count).zip(blocks.iter_mut().zip(&self.blocks)) {
            let block = wanted.build().map_err(|source| Error::UserInterfaceHint {
                block: function_block::Number::new(id).unwrap_or(function_block::Number::MAX),
                source,
            })?;
            if self.static_function_blocks && !block.is_active() {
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

/// The error returned by [`Builder::build`] when the settings break a rule of the specification.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The starting Protocol is not one the Capabilities support.
    #[error("the starting Protocol {0:?} is not one the Endpoint supports")]
    ProtocolNotSupported(Protocol),
    /// A JR Timestamp direction starts on that the Capabilities do not support (the `RXJR` and
    /// `TXJR` bits of section 7.1.2).
    #[error(
        "JR Timestamps start on for a direction the Endpoint does not support (receive: {rx}, transmit: {tx})"
    )]
    JrNotSupported {
        /// Receiving JR Timestamps starts on and is not supported.
        rx: bool,
        /// Sending JR Timestamps starts on and is not supported.
        tx: bool,
    },
    /// A 33rd Function Block was added.
    ///
    /// M2-104 section 6.1.1: "A UMP Endpoint may declare up to 32 Function Blocks".
    #[error("an Endpoint has at most 32 Function Blocks")]
    TooManyBlocks,
    /// A block's User Interface Hint contradicts its Direction.
    #[error("Function Block {block:?}: {source}")]
    UserInterfaceHint {
        /// The block.
        block: function_block::Number,
        /// What conflicts.
        source: UserInterfaceHintError,
    },
    /// A block is inactive although the blocks are static.
    ///
    /// Section 7.1.8: such an Endpoint "shall not have any inactive Function Blocks".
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
