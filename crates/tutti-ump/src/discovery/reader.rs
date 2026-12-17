//! The reading side of M2-104 section 7.1: the notifications of a peer's Endpoint, kept as
//! what it declared.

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

/// The Function Block numbers, one slot each (`0..=31`).
const BLOCKS: usize = 32;

/// Why an [`crate::discovery::Reader`] holds no [`Endpoint`] yet.
///
/// M2-104 sections 7.1.2 and 7.1.6.3 (the Endpoint Info and Stream Configuration notifications an Endpoint answers with).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum NotComplete {
    /// No Endpoint Info Notification was read.
    #[error("no Endpoint Info Notification was read")]
    MissingInfo,
    /// No Stream Configuration Notification was read.
    #[error("no Stream Configuration Notification was read")]
    MissingConfiguration,
    /// The Endpoint Info declares this Function Block and no Function Block Info was read.
    #[error("no Function Block Info Notification was read for Function Block {0:?}")]
    MissingBlock(function_block::Number),
    /// The Endpoint Info declares neither Protocol.
    #[error("the Endpoint Info declares neither the MIDI 1.0 nor the MIDI 2.0 Protocol")]
    NoProtocol,
    /// The Stream Configuration Notification names a reserved Protocol (section 7.1.6.2).
    #[error("the Stream Configuration Notification names a reserved Protocol ({0})")]
    ReservedProtocol(Reserved),
    /// A Function Block Info is not a valid block.
    #[error("Function Block {id:?} is not valid: {source}")]
    InvalidBlock {
        /// The block.
        id: function_block::Number,
        /// Why.
        source: function_block::Error,
    },
    /// What was read is no Endpoint [`Builder`](super::Builder) builds.
    #[error(transparent)]
    Invalid(#[from] discovery::Error),
}

/// Collects what a remote Endpoint says about itself (M2-104 sections 7.1.2 to 7.1.9).
///
/// Feed it the Stream messages you receive ([`push`](Self::push)). It remembers the latest
/// Endpoint Info, Device Identity, names, configuration and Function Block descriptions, and
/// a notification that repeats what it holds changes nothing. The text of the names is
/// joined by a [`crate::stream::TextAssembler`]. Once Endpoint Info, Stream Configuration and
/// every declared Function Block have arrived, [`endpoint`](Self::endpoint) builds an
/// [`Endpoint`] through [`Endpoint::builder`], or says what is missing or invalid.
///
/// A notification that cannot be used is discarded and counted once in
/// [`dropped`](Self::dropped): a text the assembler lost, an Endpoint Info whose Function
/// Block count is reserved (`0x21` to `0x7F`, section 7.1.2), a Function Block Info or Name
/// of a number the Endpoint Info does not declare (section 7.1.2: "from 0 through NFB-1") or
/// a reserved number, and the blocks an Endpoint Info read later leaves outside its count. A
/// Function Block Info that breaks a rule is still kept, so you can inspect it with
/// [`block_info`](Self::block_info); [`endpoint`](Self::endpoint) names it.
///
/// # Examples
///
/// ```
/// use tutti_ump::{Message, Ump};
///
/// let mut reader = tutti_ump::discovery::Reader::new();
/// let Ok(Message::Stream(info)) = Ump::masked([0xF001_0101, 0x0300_0303, 0, 0]).decode() else {
///     unreachable!()
/// };
/// reader.push(info);
/// reader.push(info);
/// assert_eq!(reader.dropped(), tutti_units::Losses::ZERO);
/// ```
#[derive(Clone, Debug)]
pub struct Reader {
    text: stream::TextAssembler,
    info: Option<EndpointInfo>,
    identity: Option<IdentityReply>,
    name: Option<EndpointName>,
    product_instance_id: Option<ProductInstanceId>,
    configuration: Option<stream::Configuration>,
    blocks: [Option<function_block::Info>; BLOCKS],
    names: [Option<FunctionBlockName>; BLOCKS],
    refused: Losses,
}

/// Sets `slot` to `value`; whether that changed what it kept.
fn set<T: PartialEq>(slot: &mut Option<T>, value: T) -> bool {
    let changed = slot.as_ref() != Some(&value);
    *slot = Some(value);
    changed
}

impl discovery::Reader {
    /// A reader that has read nothing.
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
            blocks: [None; BLOCKS],
            names: [None; BLOCKS],
            refused: Losses::ZERO,
        }
    }

    /// Reads one packet, a [`Ump`] or a [`Stream`].
    ///
    /// A repeat of a reading, a packet of a text that is not finished, a refused
    /// notification and anything that is not a notification change nothing. Read the result
    /// with [`endpoint`](Self::endpoint) and the other getters.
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
    fn declared(&self) -> u8 {
        self.info
            .and_then(|info| info.number_of_function_blocks.value())
            .map_or(32, function_block::Count::get)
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
        for slot in usize::from(count.get())..BLOCKS {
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
        let declared = id.filter(|id| id.get() < self.declared());
        if declared.is_none() {
            self.refused += Losses::lost(1);
        }
        declared
    }

    /// Forgets everything read, as when the peer is another. The open texts are lost and
    /// counted; [`dropped`](Self::dropped) is not reset.
    pub fn reset(&mut self) {
        self.text.reset();
        self.info = None;
        self.identity = None;
        self.name = None;
        self.product_instance_id = None;
        self.configuration = None;
        self.blocks = [None; BLOCKS];
        self.names = [None; BLOCKS];
    }

    /// Returns the number of notifications lost since this reader was made, each counted
    /// once: the texts the assembler lost, and what this reader refused (see the type's
    /// documentation). The count is never reset.
    #[must_use]
    pub fn dropped(&self) -> Losses {
        self.text.dropped() + self.refused
    }

    /// The Endpoint Info as read.
    #[must_use]
    pub const fn info(&self) -> Option<&EndpointInfo> {
        self.info.as_ref()
    }

    /// The Device Identity as read.
    #[must_use]
    pub const fn identity(&self) -> Option<&IdentityReply> {
        self.identity.as_ref()
    }

    /// The Endpoint Name as read.
    #[must_use]
    pub const fn name(&self) -> Option<&EndpointName> {
        self.name.as_ref()
    }

    /// The Product Instance Id as read.
    #[must_use]
    pub const fn product_instance_id(&self) -> Option<&ProductInstanceId> {
        self.product_instance_id.as_ref()
    }

    /// The Stream Configuration as read.
    #[must_use]
    pub const fn configuration(&self) -> Option<stream::Configuration> {
        self.configuration
    }

    /// The Function Block Info of block `id` as read.
    #[must_use]
    pub fn block_info(&self, id: function_block::Number) -> Option<&function_block::Info> {
        self.blocks[usize::from(id.get())].as_ref()
    }

    /// The Function Block Name of block `id` as read.
    #[must_use]
    pub fn block_name(&self, id: function_block::Number) -> Option<&FunctionBlockName> {
        self.names[usize::from(id.get())].as_ref()
    }

    /// The Endpoint the peer declared: its Endpoint Info, Stream Configuration, and a valid
    /// Function Block Info for each block it counts, built by [`Endpoint::builder`]. A block
    /// with no name read has an empty one, which is what the peer answered when it has none
    /// (section 7.1.9).
    ///
    /// # Errors
    ///
    /// Returns [`NotComplete`], which names what is missing or invalid.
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
        let protocols = info.protocols.ok_or(NotComplete::NoProtocol)?;
        let protocol = match configuration.protocol {
            MaybeReserved::Value(protocol) => protocol,
            MaybeReserved::Reserved(reserved) => {
                return Err(NotComplete::ReservedProtocol(reserved));
            }
        };
        let capabilities = Capabilities::builder(protocols)
            .receive_jr_timestamps(info.rx_jr)
            .transmit_jr_timestamps(info.tx_jr)
            .build();
        let mut builder = Endpoint::builder(capabilities, protocol)
            .rx_jr(configuration.rx_jr)
            .tx_jr(configuration.tx_jr);
        builder.static_function_blocks = info.static_function_blocks;
        builder.identity = self.identity;
        builder.name = self.name;
        builder.product_instance_id = self.product_instance_id;
        for id in (0..count.get()).filter_map(function_block::Number::new) {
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
