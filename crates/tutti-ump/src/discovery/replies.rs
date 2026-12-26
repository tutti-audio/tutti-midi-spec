//! The packets of one answer: [`Replies`].

use crate::function_block;
use core::iter::FusedIterator;

use crate::discovery::Endpoint;
use crate::reserved::MaybeReserved;
use crate::stream::{
    BlockFilter, BlockSelect, DiscoveryFilter, FunctionBlockNamePacket, Packet, Stream,
    text_packets,
};
use crate::{Message, Ump};

/// The notifications an answer holds: which kinds, and which Function Blocks the block
/// kinds cover. Everything an Endpoint sends is a plan: a Discovery's filter, the
/// notification of a Stream Configuration Request, and the set a change asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Plan {
    pub(super) info: bool,
    pub(super) identity: bool,
    pub(super) name: bool,
    pub(super) product_instance_id: bool,
    pub(super) configuration: bool,
    pub(super) block_info: bool,
    pub(super) block_name: bool,
    /// The Function Block numbers `first..end` the block kinds cover.
    pub(super) first: u8,
    pub(super) end: u8,
}

impl Plan {
    /// Nothing.
    pub(super) const NONE: Self = Self {
        info: false,
        identity: false,
        name: false,
        product_instance_id: false,
        configuration: false,
        block_info: false,
        block_name: false,
        first: 0,
        end: 0,
    };

    /// What an Endpoint Discovery's Filter bitmap asks for (section 7.1.1).
    pub(super) const fn endpoint(filter: DiscoveryFilter) -> Self {
        Self {
            info: filter.endpoint_info,
            identity: filter.device_identity,
            name: filter.endpoint_name,
            product_instance_id: filter.product_instance_id,
            configuration: filter.stream_configuration,
            ..Self::NONE
        }
    }

    /// What a Function Block Discovery asks for (section 7.1.7): the block `select` names, if the
    /// Endpoint has it, and the kinds of `filter`.
    pub(super) const fn blocks(
        mut self,
        select: BlockSelect,
        filter: BlockFilter,
        count: function_block::Count,
    ) -> Self {
        let (first, end) = match select {
            BlockSelect::One(id) if id.get() < count.get() => (id.get(), id.get() + 1),
            BlockSelect::One(_) => (0, 0),
            BlockSelect::All => (0, count.get()),
        };
        self.block_info = filter.info;
        self.block_name = filter.name;
        self.first = first;
        self.end = end;
        self
    }

    /// The notification of the Endpoint's configuration alone.
    pub(super) const fn configuration() -> Self {
        Self {
            configuration: true,
            ..Self::NONE
        }
    }
}

/// The stages of an answer, in the order they are sent: Endpoint Info, Device Identity,
/// Endpoint Name, Product Instance Id (the order of Figure 12's bitmap), Stream
/// Configuration, then every Function Block Info and every Function Block Name.
const INFO: u8 = 0;
const IDENTITY: u8 = 1;
const NAME: u8 = 2;
const INSTANCE_ID: u8 = 3;
const CONFIGURATION: u8 = 4;
const BLOCK_INFO: u8 = 5;
const BLOCK_NAME: u8 = 6;
const DONE: u8 = 7;

/// The packets to send to a peer, in order.
///
/// An iterator over [`Ump`]s that borrows the [`Endpoint`] and allocates nothing. It is an
/// [`ExactSizeIterator`], so you can check there is room in your queue before you start.
///
/// The order is:
///
/// 1. Endpoint Info, Device Identity, Endpoint Name, Product Instance Id and Stream Configuration,
///    each only if asked for and the Endpoint has it.
/// 2. Each Function Block's description, by number.
/// 3. Each Function Block's name, by number.
///
/// The specification only requires Endpoint Info before Stream Configuration (M2-104
/// section 7.1.6.1).
///
/// # Examples
///
/// A name of 20 bytes takes two packets, known before you take any:
///
/// ```
/// use tutti_ump::discovery::{Capabilities, Endpoint, Protocols};
/// use tutti_ump::stream::{DiscoveryFilter, EndpointName, Protocol};
///
/// let device = Endpoint::builder(Capabilities::new(Protocols::Midi2), Protocol::Midi2)
///     .name(EndpointName::new("Example Grand Piano!").unwrap())
///     .build()
///     .unwrap();
/// let only_name = DiscoveryFilter {
///     endpoint_info: false,
///     device_identity: false,
///     endpoint_name: true,
///     product_instance_id: false,
///     stream_configuration: false,
/// };
/// let replies = device.announce(only_name, None);
/// assert_eq!(replies.len(), 2);
/// assert_eq!(replies.count(), 2);
/// ```
#[derive(Clone, Debug)]
#[must_use = "replies are packets to send"]
pub struct Replies<'a> {
    endpoint: Option<&'a Endpoint>,
    plan: Plan,
    stage: u8,
    /// The Function Block of a block stage.
    block: u8,
    /// The packet of the stage's item that comes next.
    packet: usize,
}

impl Replies<'_> {
    /// The most packets a reply from [`Endpoint::respond`](crate::discovery::Endpoint::respond)
    /// has.
    ///
    /// That is a Function Block Discovery asking for descriptions and names of all 32 blocks, each
    /// with a 91-byte name: 32 descriptions and 32 names of 7 packets (M2-104 section 7.1.9).
    /// [`Endpoint::announce`](crate::discovery::Endpoint::announce) can return more, when you ask
    /// it for the Endpoint's own messages and every block at once.
    pub const MAX: usize = 256;
}

impl<'a> Replies<'a> {
    /// The answer of `plan` from `endpoint`.
    pub(super) fn new(endpoint: &'a Endpoint, plan: Plan) -> Self {
        let mut replies = Self {
            endpoint: Some(endpoint),
            plan,
            stage: INFO,
            block: plan.first,
            packet: 0,
        };
        replies.skip_empty_items();
        replies
    }

    /// No answer.
    pub(super) const fn empty() -> Self {
        Self {
            endpoint: None,
            plan: Plan::NONE,
            stage: DONE,
            block: 0,
            packet: 0,
        }
    }

    /// How many packets the current item holds: none for a kind not planned, a part the
    /// Endpoint does not hold, or a block outside the plan.
    fn item_len(&self) -> usize {
        let Some(endpoint) = self.endpoint else {
            return 0;
        };
        let plan = &self.plan;
        let in_range = (plan.first..plan.end).contains(&self.block);
        match self.stage {
            INFO => usize::from(plan.info),
            IDENTITY => usize::from(plan.identity && endpoint.identity.is_some()),
            NAME => match (plan.name, endpoint.name) {
                (true, Some(name)) => text_packets::<14>(name.as_bytes()).len(),
                _ => 0,
            },
            INSTANCE_ID => match (plan.product_instance_id, endpoint.product_instance_id) {
                (true, Some(id)) => text_packets::<14>(id.as_bytes()).len(),
                _ => 0,
            },
            CONFIGURATION => usize::from(plan.configuration),
            BLOCK_INFO => usize::from(plan.block_info && in_range),
            BLOCK_NAME if plan.block_name && in_range => endpoint
                .blocks()
                .get(usize::from(self.block))
                .map_or(0, |block| text_packets::<13>(block.name().as_bytes()).len()),
            _ => 0,
        }
    }

    /// Moves to the next item: the next Function Block of a block stage, else the next
    /// stage.
    fn step_item(&mut self) {
        self.packet = 0;
        if matches!(self.stage, BLOCK_INFO | BLOCK_NAME) {
            self.block = self.block.saturating_add(1);
            if self.block < self.plan.end {
                return;
            }
            self.block = self.plan.first;
        }
        self.stage += 1;
    }

    /// Moves past the items that hold no packet left.
    fn skip_empty_items(&mut self) {
        while self.stage < DONE && self.packet >= self.item_len() {
            self.step_item();
        }
    }

    /// The Stream message of the packet that comes next.
    fn stream(&self) -> Option<Stream> {
        let endpoint = self.endpoint?;
        let at = self.packet;
        match self.stage {
            INFO => Some(Stream::EndpointInfo(endpoint.endpoint_info())),
            IDENTITY => endpoint.identity.map(Stream::DeviceIdentity),
            NAME => {
                let (form, bytes) = text_packets::<14>(endpoint.name?.as_bytes()).nth(at)?;
                Some(Stream::EndpointName(Packet { form, bytes }))
            }
            INSTANCE_ID => {
                let (form, bytes) =
                    text_packets::<14>(endpoint.product_instance_id?.as_bytes()).nth(at)?;
                Some(Stream::ProductInstanceId(Packet { form, bytes }))
            }
            CONFIGURATION => Some(Stream::ConfigurationNotification(endpoint.configuration())),
            BLOCK_INFO => {
                let id = function_block::Number::new(self.block)?;
                let block = endpoint.block(id)?;
                Some(Stream::FunctionBlockInfo(function_block::Info::from((
                    id, block,
                ))))
            }
            BLOCK_NAME => {
                let id = function_block::Number::new(self.block)?;
                let block = endpoint.block(id)?;
                let (form, bytes) = text_packets::<13>(block.name().as_bytes()).nth(at)?;
                Some(Stream::FunctionBlockName(FunctionBlockNamePacket {
                    block: MaybeReserved::Value(id),
                    form,
                    bytes,
                }))
            }
            _ => None,
        }
    }

    /// The packets still to come.
    fn remaining(&self) -> usize {
        let mut walk = self.clone();
        let mut total = 0;
        while walk.stage < DONE {
            total += walk.item_len().saturating_sub(walk.packet);
            walk.step_item();
        }
        total
    }
}

impl Iterator for Replies<'_> {
    type Item = Ump;

    fn next(&mut self) -> Option<Ump> {
        let stream = self.stream()?;
        self.packet += 1;
        self.skip_empty_items();
        Some(Ump::from(Message::Stream(stream)))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let n = self.remaining();
        (n, Some(n))
    }
}

impl ExactSizeIterator for Replies<'_> {}
impl FusedIterator for Replies<'_> {}
