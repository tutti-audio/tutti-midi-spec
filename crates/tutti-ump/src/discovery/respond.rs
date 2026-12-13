//! The Endpoint's answers to the Stream messages it receives (M2-104 sections 7.1.1,
//! 7.1.6 to 7.1.9).

use super::replies::{Plan, Replies};
use crate::discovery::Endpoint;
use crate::reserved::Field;
use crate::stream;
use crate::stream::{
    BlockDiscovery, BlockFilter, BlockSelect, DiscoveryFilter, EndpointDiscovery, Stream,
    UmpVersion,
};
use crate::{Message, Ump};

/// What a Stream Configuration Request changed (M2-104 §7.1.6.1 step 3): "the Receiver
/// replies with a Stream Configuration Notification message to confirm the requested
/// configuration. If the Receiver is unable to change some or all parts of the
/// configuration, the Receiver replies with its current configuration."
///
/// A part the Endpoint is able to take is one its Capabilities declare (§7.1.2's `M1`,
/// `M2`, `RXJR` and `TXJR`): a Protocol it supports, a JR direction it supports, or any JR
/// direction turned off. A part it cannot take keeps its value.
///
/// The owner switches its transport when it sees a configuration: §7.1.6.2 has an Endpoint
/// that was requested to transmit JR Timestamps "prefix all messages with JR Timestamps", and
/// the Endpoint that requested to receive them send none "until after a Stream Configuration
/// Notification" arrives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Notification {
    /// The Notification confirms the requested configuration: every part of it is active.
    Confirmed(stream::Configuration),
    /// The Endpoint could not change some or all parts, and the Notification reports its
    /// current configuration.
    Current {
        /// The Stream Configuration Request.
        requested: stream::Configuration,
        /// The configuration the Endpoint is in, which the Notification reports.
        current: stream::Configuration,
    },
}

impl Notification {
    /// The configuration the Endpoint is in after the request.
    #[must_use]
    pub const fn configuration(self) -> stream::Configuration {
        match self {
            Self::Confirmed(current) | Self::Current { current, .. } => current,
        }
    }
}

/// The Endpoint's answer to one Stream message: see [`Endpoint::respond`].
///
/// It iterates as the [`Replies`] it holds, so `queue.extend(endpoint.respond(stream).into_iter().flatten())`
/// sends them.
#[derive(Clone, Debug)]
#[must_use = "the replies are the answer"]
pub enum Response<'a> {
    /// A Discovery, answered with as many packets as it asks for and the Endpoint has,
    /// possibly none.
    Discovery(Replies<'a>),
    /// A Stream Configuration Request: what became active, and its Notification (§7.1.6.3:
    /// an Endpoint "shall send a Stream Configuration Notification ... as a reply to a
    /// Stream Configuration Request message").
    Configuration {
        /// What the request changed.
        notification: Notification,
        /// The Notification.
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
    /// The answer to one received Stream message, `None` for a message an Endpoint does not
    /// answer, applying a Stream Configuration Request's
    /// effect to [`configuration`](Self::configuration).
    ///
    /// - **Endpoint Discovery** (§7.1.1): each Filter bit set gets its own reply, the Endpoint
    ///   Info (§7.1.2), Device Identity (§7.1.3), Endpoint Name (§7.1.4), Product Instance Id
    ///   (§7.1.5) and Stream Configuration (§7.1.6.3), the three optional ones when the
    ///   Endpoint holds the part. The Discovery of a version below 1.1 gets `None`:
    ///   UMP 1.0 defines no Stream message, so "only the fields, values, and bits defined in
    ///   the received version" are none. A higher version is answered by the 1.1 fields.
    /// - **Function Block Discovery** (§7.1.7 to §7.1.9): the Info of the block requested for, and
    ///   its Name; `0xFF` is one of each per Function Block. A number the Endpoint does not
    ///   have, and a reserved one, is answered with nothing: the spec has no negative reply.
    /// - **Stream Configuration Request** (§7.1.6.1): see [`Notification`]. The Notification
    ///   is always sent.
    /// - Anything else, a packet that is no Stream message too, gets `None`.
    ///
    /// The `packet` is a [`Ump`] or a [`Stream`] (which converts to one).
    ///
    /// The Endpoint's own version in an Endpoint Info is always [`Endpoint::VERSION`].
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
            Stream::FunctionBlockDiscovery(BlockDiscovery {
                block: Field::Value(select),
                filter,
            }) => {
                let plan = Plan::NONE.blocks(select, filter, self.count);
                Some(Response::Discovery(Replies::new(self, plan)))
            }
            Stream::FunctionBlockDiscovery(BlockDiscovery {
                block: Field::Reserved(_),
                ..
            }) => Some(Response::Discovery(Replies::empty())),
            Stream::StreamConfigurationRequest(requested) => {
                let notification = self.configure(requested);
                Some(Response::Configuration {
                    notification,
                    replies: Replies::new(self, Plan::configuration()),
                })
            }
            _ => None,
        }
    }

    /// What a Discovery would ask for, without the Discovery: §7.1.3 to §7.1.5 let an
    /// Endpoint send its Device Identity, Name and Instance Id "at any time", §7.1.8 and
    /// §7.1.9 its Function Block Info and Name. `endpoint` is the Endpoint Discovery's
    /// Filter bitmap and `blocks` the Function Block Discovery's block and Filter.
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
        if let Field::Value(protocol) = requested.protocol
            && self.capabilities.protocols().contains(protocol)
        {
            self.protocol = protocol;
        }
        self.rx_jr = requested.rx_jr && self.capabilities.receive_jr_timestamps();
        self.tx_jr = requested.tx_jr && self.capabilities.transmit_jr_timestamps();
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
