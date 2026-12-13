//! The reading side of M2-104 section 7.1: the notifications of a peer's Endpoint, held as
//! what it declared.

use tutti_units::Losses;

use super::{
    BlockError, Capabilities, Endpoint, EndpointError, FunctionBlock, FunctionBlockBuilder,
    Protocols,
};
use crate::stream::{
    BlockName, DeviceIdentity, EndpointInfoNotification, EndpointName, FunctionBlockCount,
    FunctionBlockId, FunctionBlockInfo, ProductInstanceId, Stream, StreamConfig, StreamText,
    StreamTextAssembler,
};
use crate::{Field, Reserved};

/// The Function Block numbers, one slot each (`0..=31`).
const BLOCKS: usize = 32;

/// What a [`Stream`] message changed in an [`EndpointReader`]: the reading it replaced.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Heard {
    /// An Endpoint Info Notification (§7.1.2).
    Info,
    /// A Device Identity Notification (§7.1.3).
    Identity,
    /// An Endpoint Name (§7.1.4), once all its packets were read.
    Name,
    /// A Product Instance Id (§7.1.5), once all its packets were read.
    InstanceId,
    /// A Stream Configuration Notification (§7.1.6.3).
    Configuration,
    /// The Function Block Info Notification of this block (§7.1.8).
    Block(FunctionBlockId),
    /// The Function Block Name of this block (§7.1.9), once all its packets were read.
    BlockName(FunctionBlockId),
}

/// Why an [`EndpointReader`] holds no [`Endpoint`] yet.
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
    MissingBlock(FunctionBlockId),
    /// The Endpoint Info declares neither Protocol.
    #[error("the Endpoint Info declares neither the MIDI 1.0 nor the MIDI 2.0 Protocol")]
    NoProtocol,
    /// The Stream Configuration Notification names a reserved Protocol (§7.1.6.2).
    #[error("the Stream Configuration Notification names a reserved Protocol ({0})")]
    ReservedProtocol(Reserved),
    /// A Function Block Info is not a valid block.
    #[error("Function Block {id:?} is not valid: {source}")]
    InvalidBlock {
        /// The block.
        id: FunctionBlockId,
        /// Why.
        source: BlockError,
    },
    /// What was read is no Endpoint [`EndpointBuilder`](super::EndpointBuilder) builds.
    #[error(transparent)]
    Invalid(#[from] EndpointError),
}

/// Reads the notifications of a peer's Endpoint (M2-104 §7.1.2 to §7.1.9) into what it
/// declared, one reading per fact: a notification that repeats a reading changes nothing.
///
/// It is the discoverer's half of an [`Endpoint`], beside the five assemblers: the text of
/// the names is read by a [`StreamTextAssembler`], and the rest of the Stream messages are
/// held as received. [`push`](Self::push) answers what it changed, and
/// [`endpoint`](Self::endpoint) builds the [`Endpoint`] once Endpoint Info, Stream
/// Configuration and every declared Function Block were read, through
/// [`Endpoint::builder`], so the checks of an Endpoint an app builds are the same.
///
/// What a peer sends that this crate refuses is counted in [`dropped`](Self::dropped), once:
/// a text the assembler lost, an Endpoint Info whose Function Block count is reserved
/// (`0x21` to `0x7F`, §7.1.2), a Function Block Info or Name of a number the Endpoint Info
/// does not declare (§7.1.2: "from 0 through NFB-1") or a reserved number, and the blocks
/// an Endpoint Info read later leaves outside its count. A Function Block Info whose fields
/// disagree is kept as read: [`block_info`](Self::block_info) holds it, for a caller that
/// repairs a peer, and [`endpoint`](Self::endpoint) names it.
///
/// ```
/// use tutti_ump::{Message, Ump};
/// use tutti_ump::stream::{EndpointReader, Heard};
///
/// let mut reader = EndpointReader::new();
/// let Ok(Message::Stream(info)) = Ump::masked([0xF001_0101, 0x0300_0303, 0, 0]).decode() else {
///     unreachable!()
/// };
/// assert_eq!(reader.push(info), Some(Heard::Info));
/// assert_eq!(reader.push(info), None);
/// ```
#[derive(Clone, Debug)]
pub struct EndpointReader {
    text: StreamTextAssembler,
    info: Option<EndpointInfoNotification>,
    identity: Option<DeviceIdentity>,
    name: Option<EndpointName>,
    instance_id: Option<ProductInstanceId>,
    configuration: Option<StreamConfig>,
    blocks: [Option<FunctionBlockInfo>; BLOCKS],
    names: [Option<BlockName>; BLOCKS],
    refused: Losses,
}

impl Default for EndpointReader {
    fn default() -> Self {
        Self::new()
    }
}

/// Sets `slot` to `value`; whether that changed what it held.
fn set<T: PartialEq>(slot: &mut Option<T>, value: T) -> bool {
    let changed = slot.as_ref() != Some(&value);
    *slot = Some(value);
    changed
}

impl EndpointReader {
    /// A reader that has read nothing.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            text: StreamTextAssembler::new(),
            info: None,
            identity: None,
            name: None,
            instance_id: None,
            configuration: None,
            blocks: [None; BLOCKS],
            names: [None; BLOCKS],
            refused: Losses::ZERO,
        }
    }

    /// Reads one Stream message and answers what it changed: `None` for a message that
    /// changes nothing (a repeat of a reading, a packet of a text that is not finished, a
    /// refused notification, and anything that is no notification).
    pub fn push(&mut self, stream: Stream) -> Option<Heard> {
        match stream {
            Stream::EndpointInfo(info) => self.hear_info(info),
            Stream::DeviceIdentity(identity) => {
                set(&mut self.identity, identity).then_some(Heard::Identity)
            }
            Stream::StreamConfigurationNotification(configuration) => {
                set(&mut self.configuration, configuration).then_some(Heard::Configuration)
            }
            Stream::FunctionBlockInfo(info) => self.hear_block(info),
            Stream::EndpointName(..)
            | Stream::ProductInstanceId(..)
            | Stream::FunctionBlockName { .. } => match self.text.push(stream)? {
                StreamText::EndpointName(name) => set(&mut self.name, name).then_some(Heard::Name),
                StreamText::ProductInstanceId(id) => {
                    set(&mut self.instance_id, id).then_some(Heard::InstanceId)
                }
                StreamText::BlockName {
                    block: Field::Value(id),
                    name,
                } => self.hear_name(id, name),
                StreamText::BlockName { .. } => None,
            },
            _ => None,
        }
    }

    /// How many Function Blocks the Endpoint Info declares, 32 while none was read.
    fn declared(&self) -> u8 {
        self.info
            .and_then(|info| info.function_blocks.value())
            .map_or(32, FunctionBlockCount::get)
    }

    fn hear_info(&mut self, info: EndpointInfoNotification) -> Option<Heard> {
        let Field::Value(count) = info.function_blocks else {
            self.refused += Losses::lost(1);
            return None;
        };
        if !set(&mut self.info, info) {
            return None;
        }
        // The blocks heard before the count that lie past it are lost, one each.
        for slot in usize::from(count.get())..BLOCKS {
            let held = self.blocks[slot].take().is_some();
            let named = self.names[slot].take().is_some();
            if held || named {
                self.refused += Losses::lost(1);
            }
        }
        Some(Heard::Info)
    }

    fn hear_block(&mut self, info: FunctionBlockInfo) -> Option<Heard> {
        let id = self.declared_block(info.id.value())?;
        set(&mut self.blocks[usize::from(id.get())], info).then_some(Heard::Block(id))
    }

    fn hear_name(&mut self, id: FunctionBlockId, name: BlockName) -> Option<Heard> {
        let id = self.declared_block(Some(id))?;
        set(&mut self.names[usize::from(id.get())], name).then_some(Heard::BlockName(id))
    }

    /// The block, when it is a number the Endpoint Info declares; else the loss is counted.
    fn declared_block(&mut self, id: Option<FunctionBlockId>) -> Option<FunctionBlockId> {
        let declared = id.filter(|id| id.get() < self.declared());
        if declared.is_none() {
            self.refused += Losses::lost(1);
        }
        declared
    }

    /// Forgets everything read, as when the peer is another: the open texts are lost, counted
    /// ([`dropped`](Self::dropped) is not zeroed).
    pub fn reset(&mut self) {
        self.text.reset();
        self.info = None;
        self.identity = None;
        self.name = None;
        self.instance_id = None;
        self.configuration = None;
        self.blocks = [None; BLOCKS];
        self.names = [None; BLOCKS];
    }

    /// Notifications lost since this reader was made, each counted once: the texts the
    /// assembler lost, and what this reader refused (see the type's documentation).
    #[must_use]
    pub fn dropped(&self) -> Losses {
        self.text.dropped() + self.refused
    }

    /// The Endpoint Info as read.
    #[must_use]
    pub const fn info(&self) -> Option<&EndpointInfoNotification> {
        self.info.as_ref()
    }

    /// The Device Identity as read.
    #[must_use]
    pub const fn identity(&self) -> Option<&DeviceIdentity> {
        self.identity.as_ref()
    }

    /// The Endpoint Name as read.
    #[must_use]
    pub const fn name(&self) -> Option<&EndpointName> {
        self.name.as_ref()
    }

    /// The Product Instance Id as read.
    #[must_use]
    pub const fn instance_id(&self) -> Option<&ProductInstanceId> {
        self.instance_id.as_ref()
    }

    /// The Stream Configuration as read.
    #[must_use]
    pub const fn configuration(&self) -> Option<StreamConfig> {
        self.configuration
    }

    /// The Function Block Info of block `id` as read.
    #[must_use]
    pub fn block_info(&self, id: FunctionBlockId) -> Option<&FunctionBlockInfo> {
        self.blocks[usize::from(id.get())].as_ref()
    }

    /// The Function Block Name of block `id` as read.
    #[must_use]
    pub fn block_name(&self, id: FunctionBlockId) -> Option<&BlockName> {
        self.names[usize::from(id.get())].as_ref()
    }

    /// The Endpoint the peer declared: its Endpoint Info, Stream Configuration, and a valid
    /// Function Block Info for each block it counts, built by [`Endpoint::builder`]. A block
    /// with no name read has an empty one, which is what the peer answered when it has none
    /// (§7.1.9).
    ///
    /// # Errors
    ///
    /// [`NotComplete`] names what is missing or invalid.
    pub fn endpoint(&self) -> Result<Endpoint, NotComplete> {
        let info = self.info.ok_or(NotComplete::MissingInfo)?;
        // A reserved count is refused when read, so a held Endpoint Info has a count.
        let count = info
            .function_blocks
            .value()
            .ok_or(NotComplete::MissingInfo)?;
        let configuration = self
            .configuration
            .ok_or(NotComplete::MissingConfiguration)?;
        let protocols =
            Protocols::from_bits(info.midi1, info.midi2).ok_or(NotComplete::NoProtocol)?;
        let protocol = match configuration.protocol {
            Field::Value(protocol) => protocol,
            Field::Reserved(reserved) => return Err(NotComplete::ReservedProtocol(reserved)),
        };
        let capabilities = Capabilities::new(protocols)
            .receiving_jr(info.rx_jr)
            .sending_jr(info.tx_jr);
        let mut builder = Endpoint::builder(capabilities, protocol)
            .rx_jr(configuration.rx_jr)
            .tx_jr(configuration.tx_jr);
        builder.static_blocks = info.static_function_blocks;
        builder.identity = self.identity;
        builder.name = self.name;
        builder.instance_id = self.instance_id;
        for id in (0..count.get()).filter_map(FunctionBlockId::new) {
            let slot = usize::from(id.get());
            let held = self.blocks[slot].ok_or(NotComplete::MissingBlock(id))?;
            let (_, block) = FunctionBlock::from_info(&held)
                .map_err(|source| NotComplete::InvalidBlock { id, source })?;
            let name = self.names[slot].unwrap_or(BlockName::EMPTY);
            builder = builder.block_at(id, FunctionBlockBuilder::from(block).name(name));
        }
        Ok(builder.build()?)
    }
}
