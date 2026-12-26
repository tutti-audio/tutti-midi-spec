//! Answering the questions a peer asks about an Endpoint (M2-104 sections 7.1.1 and 7.1.6 to
//! 7.1.9).

use super::replies::{Plan, Replies};
use crate::discovery::Endpoint;
use crate::reserved::MaybeReserved;
use crate::stream;
use crate::stream::{
    BlockFilter, BlockSelect, DiscoveryFilter, EndpointDiscovery, FunctionBlockDiscovery, Stream,
    UmpVersion,
};
use crate::{Message, Ump};

/// The result of a peer asking to change the Protocol or JR Timestamps (M2-104 section 7.1.6.1
/// step 3).
///
/// The Endpoint takes each part its [`Capabilities`](super::Capabilities) allow: a Protocol it
/// speaks, a JR direction it supports, or any JR direction turned off. A part it cannot take keeps
/// its value.
///
/// # After sending the reply
///
/// Switch your connection to the new settings, for example start or stop sending JR Timestamps.
/// Section 7.1.6.2 has an Endpoint that was asked to send JR Timestamps "prefix all messages with
/// JR Timestamps". The Endpoint that asked to receive them is to send none "until after a Stream
/// Configuration Notification" arrives.
///
/// # Examples
///
/// A MIDI 1.0 device asked for MIDI 2.0 stays as it was:
///
/// ```
/// use tutti_ump::discovery::{Capabilities, Endpoint, Notification, Protocols, Response};
/// use tutti_ump::reserved::MaybeReserved;
/// use tutti_ump::stream::{Configuration, Protocol, Stream};
///
/// let mut endpoint = Endpoint::builder(Capabilities::new(Protocols::Midi1), Protocol::Midi1)
///     .build()
///     .unwrap();
/// let asked = Configuration { protocol: MaybeReserved::Value(Protocol::Midi2), rx_jr: false, tx_jr: false };
/// let Some(Response::Configuration { notification, .. }) =
///     endpoint.respond(Stream::ConfigurationRequest(asked))
/// else {
///     unreachable!()
/// };
/// assert_eq!(notification, Notification::Current { requested: asked, current: endpoint.configuration() });
/// assert_eq!(endpoint.protocol(), Protocol::Midi1);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Notification {
    /// Every part asked for is now in use.
    Confirmed(stream::Configuration),
    /// Some or all of it could not be changed. The reply reports what is in use.
    Current {
        /// What the peer asked for.
        requested: stream::Configuration,
        /// What is in use.
        current: stream::Configuration,
    },
}

impl Notification {
    /// Returns the configuration in use after the request.
    ///
    /// See the example on [`Notification`](Self#examples).
    #[must_use]
    pub const fn configuration(self) -> stream::Configuration {
        match self {
            Self::Confirmed(current) | Self::Current { current, .. } => current,
        }
    }
}

/// An [`Endpoint`]'s answer to one message, returned by [`Endpoint::respond`].
///
/// Both variants are iterators over the reply packets (see [`Replies`]). To send them all, write
/// `queue.extend(endpoint.respond(packet).into_iter().flatten())`. M2-104 sections 7.1.1 and 7.1.7
/// define the questions.
#[derive(Clone, Debug)]
#[must_use = "the replies are the answer"]
pub enum Response<'a> {
    /// The answer to a question about the Endpoint or its blocks, which may have no packets.
    Discovery(Replies<'a>),
    /// The answer to a request to change the Protocol or JR Timestamps.
    ///
    /// Section 7.1.6.3: an Endpoint "shall send a Stream Configuration Notification ... as a reply
    /// to a Stream Configuration Request message".
    Configuration {
        /// What the request changed.
        notification: Notification,
        /// The packets to send.
        replies: Replies<'a>,
    },
}

impl<'a> IntoIterator for Response<'a> {
    type Item = crate::Ump;
    type IntoIter = Replies<'a>;

    fn into_iter(self) -> Replies<'a> {
        match self {
            Self::Discovery(replies) | Self::Configuration { replies, .. } => replies,
        }
    }
}

impl Endpoint {
    /// Handles one received packet and returns the reply, if any.
    ///
    /// It returns `None` for a message an Endpoint does not answer, including a packet that is not
    /// a UMP Stream message. A request to change the Protocol or JR Timestamps also changes this
    /// Endpoint's [`configuration`](Self::configuration). The `packet` is a [`Ump`] or a
    /// [`Stream`].
    ///
    /// # Which messages are answered
    ///
    /// - **Endpoint Discovery** (M2-104 section 7.1.1): one message for each Filter bit set:
    ///   Endpoint Info (section 7.1.2), Device Identity (7.1.3), Endpoint Name (7.1.4), Product
    ///   Instance Id (7.1.5) and Stream Configuration (7.1.6.3). Identity and the names come only
    ///   if set. A Discovery of a version below 1.1 gets `None`, since UMP 1.0 defines no Stream
    ///   message. A higher version gets the 1.1 fields.
    /// - **Function Block Discovery** (sections 7.1.7 to 7.1.9): the description and name of the
    ///   block asked for, where `0xFF` asks for every block. A number the Endpoint does not have,
    ///   or a reserved one, gets a reply with no packets. The specification has no negative reply.
    /// - **Stream Configuration Request** (section 7.1.6.1): always a Stream Configuration
    ///   Notification. See [`Notification`].
    ///
    /// The version reported in an Endpoint Info is always [`Endpoint::VERSION`].
    ///
    /// # Examples
    ///
    /// A peer asks only for the Endpoint Info:
    ///
    /// ```
    /// use tutti_ump::{Ump};
    /// use tutti_ump::stream::Protocol;
    /// use tutti_ump::discovery::{Capabilities, Endpoint, Protocols};
    /// use tutti_ump::stream::{DiscoveryFilter, EndpointDiscovery, Stream, UmpVersion};
    ///
    /// let mut endpoint = Endpoint::builder(Capabilities::new(Protocols::Midi1), Protocol::Midi1)
    ///     .build()
    ///     .unwrap();
    /// let ask = Stream::EndpointDiscovery(EndpointDiscovery {
    ///     version: UmpVersion::V1_1,
    ///     filter: DiscoveryFilter {
    ///         endpoint_info: true,
    ///         device_identity: false,
    ///         endpoint_name: false,
    ///         product_instance_id: false,
    ///         stream_configuration: false,
    ///     },
    /// });
    /// let replies: Vec<Ump> = endpoint.respond(ask).into_iter().flatten().collect();
    /// // UMP 1.1, no Function Blocks, MIDI 1.0 only, no JR Timestamps.
    /// assert_eq!(replies, [Ump::masked([0xF001_0101, 0x0000_0100, 0, 0])]);
    /// ```
    pub fn respond(&mut self, packet: impl Into<Ump>) -> Option<Response<'_>> {
        let Ok(Message::Stream(stream)) = packet.into().decode() else {
            return None;
        };
        match stream {
            Stream::EndpointDiscovery(EndpointDiscovery { version, filter })
                if version >= UmpVersion::V1_1 =>
            {
                Some(Response::Discovery(Replies::new(
                    self,
                    Plan::endpoint(filter),
                )))
            }
            Stream::FunctionBlockDiscovery(FunctionBlockDiscovery {
                block: MaybeReserved::Value(select),
                filter,
            }) => {
                let plan = Plan::NONE.blocks(select, filter, self.count);
                Some(Response::Discovery(Replies::new(self, plan)))
            }
            Stream::FunctionBlockDiscovery(FunctionBlockDiscovery {
                block: MaybeReserved::Reserved(_),
                ..
            }) => Some(Response::Discovery(Replies::empty())),
            Stream::ConfigurationRequest(requested) => {
                let notification = self.configure(requested);
                Some(Response::Configuration {
                    notification,
                    replies: Replies::new(self, Plan::configuration()),
                })
            }
            _ => None,
        }
    }

    /// Returns messages about this Endpoint to send without being asked, for example after a
    /// rename.
    ///
    /// `endpoint` picks the Endpoint's own messages, as an Endpoint Discovery's Filter does.
    /// `blocks` picks Function Block descriptions and names: which block, and which of the two.
    ///
    /// An Endpoint may send its identity and names "at any time" (M2-104 sections 7.1.3 to 7.1.5),
    /// and its Function Block descriptions and names likewise (sections 7.1.8 and 7.1.9).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::discovery::{Capabilities, Endpoint, Protocols};
    /// use tutti_ump::stream::{DiscoveryFilter, EndpointName, Protocol};
    ///
    /// let endpoint = Endpoint::builder(Capabilities::new(Protocols::Midi2), Protocol::Midi2)
    ///     .name(EndpointName::new("Piano").unwrap())
    ///     .build()
    ///     .unwrap();
    /// let filter = DiscoveryFilter {
    ///     endpoint_info: false,
    ///     device_identity: false,
    ///     endpoint_name: true,
    ///     product_instance_id: false,
    ///     stream_configuration: false,
    /// };
    /// // "Piano" fits in one Endpoint Name packet.
    /// assert_eq!(endpoint.announce(filter, None).len(), 1);
    /// ```
    pub fn announce(
        &self,
        endpoint: DiscoveryFilter,
        blocks: Option<(BlockSelect, BlockFilter)>,
    ) -> Replies<'_> {
        let plan = Plan::endpoint(endpoint);
        let plan = match blocks {
            Some((select, filter)) => plan.blocks(select, filter, self.count),
            None => plan,
        };
        Replies::new(self, plan)
    }

    /// Takes the parts of `asked` the Capabilities allow.
    fn configure(&mut self, requested: stream::Configuration) -> Notification {
        if let MaybeReserved::Value(protocol) = requested.protocol
            && self.capabilities.protocols().contains(protocol)
        {
            self.protocol = protocol;
        }
        self.rx_jr = requested.rx_jr && self.capabilities.can_receive_jr_timestamps();
        self.tx_jr = requested.tx_jr && self.capabilities.can_transmit_jr_timestamps();
        let active = self.configuration();
        if active == requested {
            Notification::Confirmed(requested)
        } else {
            Notification::Current {
                requested,
                current: active,
            }
        }
    }
}
