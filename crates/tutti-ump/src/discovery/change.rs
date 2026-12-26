//! Updating an Endpoint after it is built, and telling peers about it (M2-104 sections 7.1.2 to
//! 7.1.9).

use super::Capabilities;
use super::replies::{Plan, Replies};
use crate::discovery;
use crate::discovery::Endpoint;
use crate::function_block;
use crate::reserved::MaybeReserved;
use crate::stream;
use crate::stream::Protocol;
use crate::{stream::EndpointName, stream::ProductInstanceId};
use tutti_midi1::device_inquiry::IdentityReply;

/// One update to an [`Endpoint`], applied by [`Endpoint::change`].
///
/// An Endpoint tells its peers again when something it reported changes (M2-104 section 7.1.2).
///
/// # Examples
///
/// Renaming a device:
///
/// ```
/// use tutti_ump::discovery::{Capabilities, Change, Endpoint, Protocols};
/// use tutti_ump::stream::{EndpointName, Protocol};
///
/// let mut endpoint = Endpoint::builder(Capabilities::new(Protocols::Midi2), Protocol::Midi2)
///     .build()
///     .unwrap();
/// let name = EndpointName::new("Piano").unwrap();
/// // One packet tells peers the new name.
/// assert_eq!(endpoint.change(Change::Name(name)).unwrap().len(), 1);
/// assert_eq!(endpoint.name(), Some(&name));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Change {
    /// The Endpoint now supports these capabilities.
    ///
    /// What it is using falls back to what is left: a Protocol still supported, and no JR direction
    /// that is not.
    Capabilities(Capabilities),
    /// The Endpoint now uses this Protocol and these JR Timestamp directions (a Stream
    /// Configuration, section 7.1.6.3). A reserved Protocol is refused.
    ///
    /// Use it when something other than a peer's Request chose them. Section 7.1.6 says that "Some
    /// devices, interfaces, APIs, or transports might have additional means for discovering or
    /// selecting Protocols and JR Timestamps".
    Active(stream::Configuration),
    /// A new maker and model.
    Identity(IdentityReply),
    /// A new Endpoint Name.
    Name(EndpointName),
    /// A new Product Instance Id.
    ProductInstanceId(ProductInstanceId),
    /// The Function Block with this number is now this one. The number of blocks cannot change.
    Block(function_block::Number, function_block::Block),
}

/// The error returned by [`Endpoint::change`]. The Endpoint is left as it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum ChangeError {
    /// The Function Blocks were declared static, so they cannot change.
    ///
    /// M2-104 section 7.1.2: the Endpoint "shall not change any of the properties of its Function
    /// Blocks after initial discovery".
    #[error("the Endpoint's Function Blocks are static")]
    StaticBlocks,
    /// There is no Function Block with that number.
    ///
    /// Section 7.1.2: "The number of Function Blocks on a UMP Endpoint shall not change".
    #[error("the Endpoint has no Function Block {0:?}")]
    NoSuchBlock(function_block::Number),
    /// The Protocol is reserved, or not one the Capabilities support.
    #[error("the Protocol {0:?} is not one the Endpoint supports")]
    ProtocolNotSupported(MaybeReserved<Protocol>),
    /// A JR direction is on that the Capabilities do not support.
    #[error(
        "JR Timestamps are on for a direction the Endpoint does not support (receive: {rx}, transmit: {tx})"
    )]
    JrNotSupported {
        /// Receiving JR Timestamps is asked for and not supported.
        rx: bool,
        /// Sending JR Timestamps is asked for and not supported.
        tx: bool,
    },
}

impl Endpoint {
    /// Applies `change` and returns the packets that tell peers about it.
    ///
    /// Send them in the order given. A change to the value already there returns none.
    ///
    /// Which messages you get back depends on the change:
    ///
    /// - **Capabilities**: the Endpoint Info, plus the Stream Configuration if what is in use fell
    ///   back. Section 7.1.2: "should send ... when any property in this message has changed".
    /// - **Active**: the Stream Configuration. Section 7.1.6.3: "shall send ... as a notification
    ///   when any property in this message has changed".
    /// - **Identity, Name, Instance Id**: the matching message, which an Endpoint may send "at any
    ///   time" (sections 7.1.3 to 7.1.5).
    /// - **Block**: the Function Block Info if its properties changed (sections 7.1.8 and 6.1.2),
    ///   and the Function Block Name if the name did (section 7.1.9). A block may become inactive,
    ///   since section 7.1.2 lets an Endpoint "change the number of active Function Blocks".
    ///
    /// # Errors
    ///
    /// Returns [`ChangeError`], with nothing changed, if:
    ///
    /// - a block of a static Endpoint would become different;
    /// - the Endpoint has no block with that number;
    /// - the new configuration is beyond the Capabilities.
    ///
    /// # Examples
    ///
    /// Setting what is already there sends nothing:
    ///
    /// ```
    /// use tutti_ump::stream::Protocol;
    /// use tutti_ump::discovery::{Capabilities, Endpoint, Protocols};
    ///
    /// let mut endpoint = Endpoint::builder(Capabilities::new(Protocols::Both), Protocol::Midi2)
    ///     .build()
    ///     .unwrap();
    /// let same = tutti_ump::discovery::Change::Capabilities(Capabilities::new(Protocols::Both));
    /// assert_eq!(endpoint.change(same).unwrap().len(), 0);
    /// ```
    #[must_use = "the notifications are the change notices to send"]
    pub fn change(&mut self, change: discovery::Change) -> Result<Replies<'_>, ChangeError> {
        let mut plan = Plan::NONE;
        match change {
            discovery::Change::Capabilities(capabilities) => {
                if capabilities != self.capabilities {
                    plan.info = true;
                    let before = self.configuration();
                    self.capabilities = capabilities;
                    self.protocol = capabilities.protocols().remaining(self.protocol);
                    self.rx_jr &= capabilities.can_receive_jr_timestamps();
                    self.tx_jr &= capabilities.can_transmit_jr_timestamps();
                    plan.configuration = self.configuration() != before;
                }
            }
            discovery::Change::Active(active) => {
                let rx = active.rx_jr && !self.capabilities.can_receive_jr_timestamps();
                let tx = active.tx_jr && !self.capabilities.can_transmit_jr_timestamps();
                let protocol = active
                    .protocol
                    .value()
                    .filter(|&protocol| self.capabilities.protocols().contains(protocol))
                    .ok_or(ChangeError::ProtocolNotSupported(active.protocol))?;
                if rx || tx {
                    return Err(ChangeError::JrNotSupported { rx, tx });
                }
                let before = self.configuration();
                self.protocol = protocol;
                self.rx_jr = active.rx_jr;
                self.tx_jr = active.tx_jr;
                plan.configuration = self.configuration() != before;
            }
            discovery::Change::Identity(identity) => {
                plan.identity = self.identity != Some(identity);
                self.identity = Some(identity);
            }
            discovery::Change::Name(name) => {
                plan.name = self.name != Some(name);
                self.name = Some(name);
            }
            discovery::Change::ProductInstanceId(id) => {
                plan.product_instance_id = self.product_instance_id != Some(id);
                self.product_instance_id = Some(id);
            }
            discovery::Change::Block(id, block) => {
                let slot = usize::from(id.get());
                if id.get() >= self.count.get() {
                    return Err(ChangeError::NoSuchBlock(id));
                }
                let kept = self.blocks[slot];
                if kept != block {
                    if self.static_function_blocks {
                        return Err(ChangeError::StaticBlocks);
                    }
                    plan.block_info = function_block::Info::from((id, &kept))
                        != function_block::Info::from((id, &block));
                    plan.block_name = kept.name() != block.name();
                    plan.first = id.get();
                    plan.end = id.get() + 1;
                    self.blocks[slot] = block;
                }
            }
        }
        Ok(Replies::new(self, plan))
    }
}
