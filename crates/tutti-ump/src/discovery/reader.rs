//! Reading what a peer Endpoint says about itself (M2-104 section 7.1).

use crate::discovery;
use crate::function_block;
use crate::stream;
use crate::stream::FunctionBlockNamePacket;
use tutti_units::Losses;

use super::{Capabilities, Endpoint};
use crate::reserved::MaybeReserved;
use crate::reserved::Reserved;
use crate::{Message, Ump};
use crate::{
    stream::EndpointInfo, stream::EndpointName, stream::FunctionBlockName,
    stream::ProductInstanceId, stream::Stream,
};
use tutti_midi1::device_inquiry::IdentityReply;

/// The reason a [`Reader`](crate::discovery::Reader) cannot yet build an [`Endpoint`].
///
/// An Endpoint Info and a Stream Configuration message are the least it needs (M2-104
/// sections 7.1.2 and 7.1.6.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum NotComplete {
    /// No Endpoint Info Notification was read.
    #[error("no Endpoint Info Notification was read")]
    MissingInfo,
    /// No Stream Configuration Notification was read.
    #[error("no Stream Configuration Notification was read")]
    MissingConfiguration,
    /// The Endpoint Info counts this Function Block and no description of it was read.
    #[error("no Function Block Info Notification was read for Function Block {0:?}")]
    MissingBlock(function_block::Number),
    /// The Endpoint Info reports neither MIDI 1.0 nor MIDI 2.0.
    #[error("the Endpoint Info declares neither the MIDI 1.0 nor the MIDI 2.0 Protocol")]
    NoProtocol,
    /// The Stream Configuration names a reserved Protocol (section 7.1.6.2).
    #[error("the Stream Configuration Notification names a reserved Protocol ({0})")]
    ReservedProtocol(Reserved),
    /// A Function Block description does not make a valid block.
    #[error("Function Block {id:?} is not valid: {source}")]
    InvalidBlock {
        /// The block.
        id: function_block::Number,
        /// Why.
        source: function_block::Error,
    },
    /// What was read is not something a [`Builder`](super::Builder) accepts.
    #[error(transparent)]
    Invalid(#[from] discovery::Error),
}

/// Collects what another device says about itself, one packet at a time.
///
/// Give it the packets you receive with [`push`](Self::push). It keeps the latest Endpoint Info,
/// Device Identity, names, configuration and Function Block descriptions (M2-104 sections 7.1.2 to
/// 7.1.9). A message that repeats what it has changes nothing. A name sent over several packets is
/// joined up. Once enough has arrived, [`endpoint`](Self::endpoint) builds an [`Endpoint`].
///
/// To ask the questions as well, use an [`Initiator`](super::Initiator).
///
/// # Examples
///
/// An Endpoint Info message alone is not enough. Reading it again changes nothing:
///
/// ```
/// use tutti_ump::{Message, Ump};
///
/// let mut reader = tutti_ump::discovery::Reader::new();
/// // An Endpoint Info message, as received.
/// let Ok(Message::Stream(info)) = Ump::masked([0xF001_0101, 0x0300_0303, 0, 0]).decode() else {
///     unreachable!()
/// };
/// reader.push(info);
/// reader.push(info);
/// assert_eq!(reader.losses(), tutti_units::Losses::ZERO);
/// assert_eq!(
///     reader.endpoint(),
///     Err(tutti_ump::discovery::NotComplete::MissingConfiguration)
/// );
/// ```
///
/// # What is thrown away
///
/// A message that cannot be used is discarded and counted once in [`losses`](Self::losses):
///
/// - a name that lost a packet;
/// - an Endpoint Info whose number of Function Blocks is reserved (`0x21` to `0x7F`,
///   section 7.1.2);
/// - a Function Block description or name for a reserved number, or one the Endpoint Info does
///   not count (section 7.1.2: "from 0 through NFB-1");
/// - blocks that a later Endpoint Info leaves outside its count.
///
/// A description that breaks another rule is kept, so [`block_info`](Self::block_info) can show it
/// and [`endpoint`](Self::endpoint) can name it.
#[derive(Clone, Debug)]
pub struct Reader {
    text: stream::TextAssembler,
    info: Option<EndpointInfo>,
    identity: Option<IdentityReply>,
    name: Option<EndpointName>,
    product_instance_id: Option<ProductInstanceId>,
    configuration: Option<stream::Configuration>,
    blocks: [Option<function_block::Info>; function_block::Count::MOST],
    names: [Option<FunctionBlockName>; function_block::Count::MOST],
    refused: Losses,
}

/// Sets `slot` to `value`; whether that changed what it kept.
fn set<T: PartialEq>(slot: &mut Option<T>, value: T) -> bool {
    let changed = slot.as_ref() != Some(&value);
    *slot = Some(value);
    changed
}

impl discovery::Reader {
    /// Creates a reader that has read nothing.
    #[must_use]
    #[expect(
        clippy::new_without_default,
        reason = "an empty state is no value of the spec, so there is no Default"
    )]
    pub const fn new() -> Self {
        Self {
            text: stream::TextAssembler::new(),
            info: None,
            identity: None,
            name: None,
            product_instance_id: None,
            configuration: None,
            blocks: [None; function_block::Count::MOST],
            names: [None; function_block::Count::MOST],
            refused: Losses::ZERO,
        }
    }

    /// Reads one packet, a [`Ump`] or a [`Stream`].
    ///
    /// Nothing changes for a repeat, part of an unfinished name, a refused message or a packet that
    /// is not a description. See [the type's example](Self#examples).
    pub fn push(&mut self, packet: impl Into<Ump>) {
        let Ok(Message::Stream(stream)) = packet.into().decode() else {
            return;
        };
        match stream {
            Stream::EndpointInfo(info) => self.hear_info(info),
            Stream::DeviceIdentity(identity) => {
                set(&mut self.identity, identity);
            }
            Stream::ConfigurationNotification(configuration) => {
                set(&mut self.configuration, configuration);
            }
            Stream::FunctionBlockInfo(info) => self.hear_block(info),
            Stream::EndpointName(..)
            | Stream::ProductInstanceId(..)
            | Stream::FunctionBlockName(FunctionBlockNamePacket { .. }) => {
                match self.text.push(stream) {
                    Some(stream::Text::EndpointName(name)) => {
                        set(&mut self.name, name);
                    }
                    Some(stream::Text::ProductInstanceId(id)) => {
                        set(&mut self.product_instance_id, id);
                    }
                    Some(stream::Text::FunctionBlockName {
                        block: MaybeReserved::Value(id),
                        name,
                    }) => self.hear_name(id, name),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    /// How many Function Blocks the Endpoint Info declares, 32 while none was read.
    fn declared_block_count(&self) -> u8 {
        self.info
            .and_then(|info| info.number_of_function_blocks.value())
            .unwrap_or(function_block::Count::MAX)
            .get()
    }

    fn hear_info(&mut self, info: EndpointInfo) {
        let MaybeReserved::Value(count) = info.number_of_function_blocks else {
            self.refused += Losses::lost(1);
            return;
        };
        if !set(&mut self.info, info) {
            return;
        }
        // The blocks heard before the count that lie past it are lost, one each.
        for slot in usize::from(count.get())..function_block::Count::MOST {
            let kept = self.blocks[slot].take().is_some();
            let named = self.names[slot].take().is_some();
            if kept || named {
                self.refused += Losses::lost(1);
            }
        }
    }

    fn hear_block(&mut self, info: function_block::Info) {
        if let Some(id) = self.declared_block(info.number.value()) {
            set(&mut self.blocks[usize::from(id.get())], info);
        }
    }

    fn hear_name(&mut self, id: function_block::Number, name: FunctionBlockName) {
        if let Some(id) = self.declared_block(Some(id)) {
            set(&mut self.names[usize::from(id.get())], name);
        }
    }

    /// The block, when it is a number the Endpoint Info declares; else the loss is counted.
    fn declared_block(
        &mut self,
        id: Option<function_block::Number>,
    ) -> Option<function_block::Number> {
        let in_range = id.filter(|id| id.get() < self.declared_block_count());
        if in_range.is_none() {
            self.refused += Losses::lost(1);
        }
        in_range
    }

    /// Forgets everything read, for when the peer is a different device.
    ///
    /// A name half received is lost and counted. [`losses`](Self::losses) is not reset.
    ///
    /// # Examples
    ///
    /// Forgetting a device that was unplugged:
    ///
    /// ```
    /// use tutti_ump::discovery::Reader;
    /// use tutti_ump::{Message, Ump};
    ///
    /// let Ok(Message::Stream(info)) = Ump::masked([0xF001_0101, 0x0300_0303, 0, 0]).decode() else {
    ///     unreachable!()
    /// };
    /// let mut reader = Reader::new();
    /// reader.push(info);
    /// reader.reset();
    /// assert_eq!(reader.info(), None);
    /// ```
    pub fn reset(&mut self) {
        self.text.reset();
        self.info = None;
        self.identity = None;
        self.name = None;
        self.product_instance_id = None;
        self.configuration = None;
        self.blocks = [None; function_block::Count::MOST];
        self.names = [None; function_block::Count::MOST];
    }

    /// Returns how many messages were lost since this reader was made, each counted once.
    ///
    /// The [type's page](Self#what-is-thrown-away) lists what counts.
    #[must_use]
    pub fn losses(&self) -> Losses {
        self.text.losses() + self.refused
    }

    /// Returns the Endpoint Info as read.
    #[must_use]
    pub const fn info(&self) -> Option<&EndpointInfo> {
        self.info.as_ref()
    }

    /// Returns the Device Identity as read.
    #[must_use]
    pub const fn identity(&self) -> Option<&IdentityReply> {
        self.identity.as_ref()
    }

    /// Returns the Endpoint Name as read.
    #[must_use]
    pub const fn name(&self) -> Option<&EndpointName> {
        self.name.as_ref()
    }

    /// Returns the Product Instance Id as read.
    #[must_use]
    pub const fn product_instance_id(&self) -> Option<&ProductInstanceId> {
        self.product_instance_id.as_ref()
    }

    /// Returns the Stream Configuration as read.
    #[must_use]
    pub const fn configuration(&self) -> Option<stream::Configuration> {
        self.configuration
    }

    /// Returns the Function Block Info of block `id` as read.
    ///
    /// # Examples
    ///
    /// Reading the only port of a device:
    ///
    /// ```
    /// use tutti_ump::discovery::{Capabilities, Endpoint, Protocols, Reader};
    /// use tutti_ump::function_block::{Builder, Direction, GroupRange, Number};
    /// use tutti_ump::stream::{DiscoveryFilter, BlockFilter, BlockSelect, FunctionBlockName, Protocol};
    /// use tutti_ump::Group;
    ///
    /// let port = Builder::new(Direction::Output, GroupRange::single(Group::MIN))
    ///     .name(FunctionBlockName::new("Synth").unwrap())
    ///     .build()
    ///     .unwrap();
    /// let device = Endpoint::builder(Capabilities::new(Protocols::Midi2), Protocol::Midi2)
    ///     .block(port)
    ///     .build()
    ///     .unwrap();
    ///
    /// let mut reader = Reader::new();
    /// for packet in device.announce(DiscoveryFilter::ALL, Some((BlockSelect::All, BlockFilter::ALL))) {
    ///     reader.push(packet);
    /// }
    /// let first = Number::new(0).unwrap();
    /// assert_eq!(reader.block_info(first).map(|info| info.direction), Some(Direction::Output.into()));
    /// assert_eq!(reader.block_name(first).map(|name| name.as_str()), Some("Synth"));
    /// ```
    #[must_use]
    pub fn block_info(&self, id: function_block::Number) -> Option<&function_block::Info> {
        self.blocks[usize::from(id.get())].as_ref()
    }

    /// Returns the Function Block Name of block `id` as read.
    ///
    /// See the example on [`block_info`](Self::block_info).
    #[must_use]
    pub fn block_name(&self, id: function_block::Number) -> Option<&FunctionBlockName> {
        self.names[usize::from(id.get())].as_ref()
    }

    /// Builds the [`Endpoint`] the peer described.
    ///
    /// It needs the Endpoint Info, the Stream Configuration and a valid description of each
    /// Function Block the Info counts. A block whose name never came gets an empty one, which is
    /// what a peer with no name sends (M2-104 section 7.1.9).
    ///
    /// # Errors
    ///
    /// Returns [`NotComplete`], which says what is missing or invalid.
    ///
    /// # Examples
    ///
    /// Nothing has been read yet:
    ///
    /// ```
    /// use tutti_ump::discovery::{NotComplete, Reader};
    ///
    /// assert_eq!(Reader::new().endpoint(), Err(NotComplete::MissingInfo));
    /// ```
    ///
    /// The [module's example](crate::discovery#examples) reads a whole Endpoint.
    pub fn endpoint(&self) -> Result<Endpoint, NotComplete> {
        let info = self.info.ok_or(NotComplete::MissingInfo)?;
        // A reserved count is refused when read, so a kept Endpoint Info has a count.
        let count = info
            .number_of_function_blocks
            .value()
            .ok_or(NotComplete::MissingInfo)?;
        let configuration = self
            .configuration
            .ok_or(NotComplete::MissingConfiguration)?;
        let capabilities =
            Capabilities::from_endpoint_info(&info).ok_or(NotComplete::NoProtocol)?;
        let protocol = match configuration.protocol {
            MaybeReserved::Value(protocol) => protocol,
            MaybeReserved::Reserved(reserved) => {
                return Err(NotComplete::ReservedProtocol(reserved));
            }
        };
        let mut builder = Endpoint::builder(capabilities, protocol)
            .rx_jr(configuration.rx_jr)
            .tx_jr(configuration.tx_jr);
        builder.static_function_blocks = info.static_function_blocks;
        builder.identity = self.identity;
        builder.name = self.name;
        builder.product_instance_id = self.product_instance_id;
        for id in count.ids() {
            let slot = usize::from(id.get());
            let kept = self.blocks[slot].ok_or(NotComplete::MissingBlock(id))?;
            let (_, block) = <(function_block::Number, function_block::Block)>::try_from(kept)
                .map_err(|source| NotComplete::InvalidBlock { id, source })?;
            let name = self.names[slot].unwrap_or(FunctionBlockName::EMPTY);
            builder = builder.block_at(id, function_block::Builder::from(block).name(name));
        }
        Ok(builder.build()?)
    }
}
