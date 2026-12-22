//! The Endpoint's answers to the Stream messages it receives (M2-104 sections 7.1.1,
//! 7.1.6 to 7.1.9).

use super::replies::{Plan, Replies};
use crate::discovery::Endpoint;
use crate::reserved::MaybeReserved;
use crate::stream;
use crate::stream::{
    BlockFilter, BlockSelect, DiscoveryFilter, EndpointDiscovery, FunctionBlockDiscovery, Stream,
    UmpVersion,
};
use crate::{Message, Ump};

/// What a Stream Configuration Request changed: either the Endpoint took the whole request
/// ([`Confirmed`](Self::Confirmed)) or it kept part of its current configuration
/// ([`Current`](Self::Current)) (M2-104 section 7.1.6.1 step 3).
///
/// A part the Endpoint can take is one its [`Capabilities`](super::Capabilities) declare
/// (the `M1`, `M2`, `RXJR` and `TXJR` bits of section 7.1.2): a Protocol it supports, a JR
/// direction it supports, or any JR direction turned off. A part it cannot take keeps its
/// value.
///
/// After sending the reply, switch your transport to the new configuration, for example
/// start or stop sending JR Timestamps. Section 7.1.6.2 has an Endpoint that was requested to
/// transmit JR Timestamps "prefix all messages with JR Timestamps", and the Endpoint that
/// requested to receive them send none "until after a Stream Configuration Notification"
/// arrives.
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
/// M2-104 section 7.1.1 (Endpoint Discovery: each bit set results in an individual reply) and section 7.1.7.
///
/// Both variants are iterators over the reply packets (see [`Replies`]); use
/// `.into_iter().flatten()` on the `Option<Response>` that [`Endpoint::respond`] returns,
/// as in `queue.extend(endpoint.respond(stream).into_iter().flatten())`.
#[derive(Clone, Debug)]
#[must_use = "the replies are the answer"]
pub enum Response<'a> {
    /// A Discovery, answered with as many packets as it asks for and the Endpoint has,
    /// possibly none.
    Discovery(Replies<'a>),
    /// A Stream Configuration Request: what became active, and its Notification (section 7.1.6.3:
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
    /// Handles a received Stream message and returns the reply, if any. Returns `None` for a
    /// message an Endpoint does not answer. A Stream Configuration Request also changes this
    /// Endpoint's [`configuration`](Self::configuration).
    ///
    /// - **Endpoint Discovery** (M2-104 section 7.1.1): replies with one notification for each
    ///   Filter bit set: the Endpoint Info (section 7.1.2), Device Identity (7.1.3), Endpoint
    ///   Name (7.1.4), Product Instance Id (7.1.5) and Stream Configuration (7.1.6.3), the
    ///   three optional ones only when the Endpoint holds the part. The Discovery of a
    ///   version below 1.1 gets `None`:
    ///   UMP 1.0 defines no Stream message, so "only the fields, values, and bits defined in
    ///   the received version" are none. A higher version is answered by the 1.1 fields.
    /// - **Function Block Discovery** (sections 7.1.7 to 7.1.9): replies with the Info and the
    ///   Name of the block asked for; `0xFF` asks for every block. A number the Endpoint does
    ///   not have, and a reserved one, is answered with nothing: the specification has no
    ///   negative reply.
    /// - **Stream Configuration Request** (section 7.1.6.1): replies with a Stream
    ///   Configuration Notification, always; see [`Notification`].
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

    /// Returns the notifications a Discovery would have asked for, for sending without having
    /// been asked, for example when a name changes. `endpoint` selects which Endpoint
    /// notifications to include (the Endpoint Discovery's Filter bitmap), and `blocks`
    /// selects Function Block Info and Name notifications (the Function Block Discovery's
    /// block and Filter).
    ///
    /// An Endpoint may send its Device Identity, Name and Instance Id "at any time" (M2-104
    /// sections 7.1.3 to 7.1.5), and its Function Block Info and Name likewise (sections
    /// 7.1.8 and 7.1.9).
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
