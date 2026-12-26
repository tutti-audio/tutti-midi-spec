//! Which versions of MIDI an Endpoint speaks, and which way it can send timing marks (M2-104
//! section 7.1.2).

use crate::stream::EndpointInfo;
use crate::stream::Protocol;

/// The versions of MIDI an Endpoint supports: 1.0, 2.0 or both.
///
/// The spec calls a version a *Protocol*. An Endpoint supports at least one, so there is no empty
/// value. The `M1` and `M2` bits of Endpoint Info say which (M2-104 section 7.1.2). A Stream
/// Configuration Notification can name only Protocol 1 or 2 (section 7.1.6.2: "All other values are
/// reserved"), so an Endpoint with neither would have no truthful one to send.
///
/// # Examples
///
/// ```
/// use tutti_ump::stream::Protocol;
/// use tutti_ump::discovery::Protocols;
///
/// assert!(Protocols::Both.contains(Protocol::Midi2));
/// assert!(!Protocols::Midi1.contains(Protocol::Midi2));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Protocols {
    /// MIDI 1.0 only.
    Midi1,
    /// MIDI 2.0 only.
    Midi2,
    /// Both.
    Both,
}

impl Protocols {
    /// Returns `true` if `protocol` is one of these, as the [type's example](Self#examples) shows.
    #[must_use]
    pub const fn contains(self, protocol: Protocol) -> bool {
        matches!(
            (self, protocol),
            (Self::Both, _) | (Self::Midi1, Protocol::Midi1) | (Self::Midi2, Protocol::Midi2)
        )
    }

    /// Creates the value from the `M1` and `M2` bits of Endpoint Info, or `None` if neither is set.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::discovery::Protocols;
    ///
    /// assert_eq!(Protocols::from_bits(true, true), Some(Protocols::Both));
    /// assert_eq!(Protocols::from_bits(false, false), None);
    /// ```
    #[must_use]
    pub const fn from_bits(midi1: bool, midi2: bool) -> Option<Self> {
        match (midi1, midi2) {
            (true, true) => Some(Self::Both),
            (true, false) => Some(Self::Midi1),
            (false, true) => Some(Self::Midi2),
            (false, false) => None,
        }
    }

    /// The Protocol that remains when `self` no longer holds `protocol`: the one `self`
    /// holds, or `protocol` itself when it is still kept.
    #[must_use]
    pub(crate) const fn remaining(self, protocol: Protocol) -> Protocol {
        match self {
            Self::Midi1 => Protocol::Midi1,
            Self::Midi2 => Protocol::Midi2,
            Self::Both => protocol,
        }
    }
}

impl From<Protocol> for Protocols {
    /// `protocol` alone.
    fn from(protocol: Protocol) -> Self {
        match protocol {
            Protocol::Midi1 => Self::Midi1,
            Protocol::Midi2 => Self::Midi2,
        }
    }
}

/// What an Endpoint can do: which Protocols it speaks and which way it sends timing marks.
///
/// The timing marks are Jitter Reduction (JR) Timestamps, which let a receiver even out delays. An
/// Endpoint reports all this in its Endpoint Info (M2-104 section 7.1.2: bits `M1`, `M2`, `RXJR`
/// and `TXJR`).
///
/// # Examples
///
/// [`Capabilities::new`] supports no JR Timestamps, and [`Capabilities::builder`] turns them on,
/// each direction by itself:
///
/// ```
/// use tutti_ump::discovery::{Capabilities, Protocols};
///
/// let plain = Capabilities::new(Protocols::Midi1);
/// assert_eq!(plain.protocols(), Protocols::Midi1);
/// assert!(!plain.can_receive_jr_timestamps());
///
/// let receiver = Capabilities::builder(Protocols::Both)
///     .receive_jr_timestamps(true)
///     .transmit_jr_timestamps(false)
///     .build();
/// assert!(receiver.can_receive_jr_timestamps());
/// assert!(!receiver.can_transmit_jr_timestamps());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Capabilities {
    protocols: Protocols,
    rx_jr: bool,
    tx_jr: bool,
}

impl Capabilities {
    /// Creates capabilities with `protocols` and no JR Timestamps in either direction.
    ///
    /// See the example on [`Capabilities`].
    #[must_use]
    pub const fn new(protocols: Protocols) -> Self {
        Self {
            protocols,
            rx_jr: false,
            tx_jr: false,
        }
    }

    /// Creates a builder with `protocols` and both JR Timestamp directions off.
    ///
    /// See the example on [`Capabilities`].
    pub const fn builder(protocols: Protocols) -> Builder {
        Builder {
            capabilities: Self::new(protocols),
        }
    }

    /// Returns the capabilities that an [`EndpointInfo`] message reports (M2-104 section 7.1.2).
    ///
    /// Returns `None` if it reports no Protocol, which no Endpoint can truthfully do
    /// ([`Protocols`]).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::discovery::{Capabilities, Protocols};
    /// use tutti_ump::stream::{EndpointInfo, UmpVersion};
    /// use tutti_ump::reserved::MaybeReserved;
    ///
    /// let info = EndpointInfo {
    ///     version: UmpVersion::V1_1,
    ///     static_function_blocks: true,
    ///     number_of_function_blocks: MaybeReserved::Value(tutti_ump::function_block::Count::ONE),
    ///     protocols: Some(Protocols::Both),
    ///     rx_jr: true,
    ///     tx_jr: false,
    /// };
    /// assert_eq!(
    ///     Capabilities::from_endpoint_info(&info),
    ///     Some(Capabilities::builder(Protocols::Both).receive_jr_timestamps(true).build())
    /// );
    /// ```
    #[must_use]
    pub const fn from_endpoint_info(info: &EndpointInfo) -> Option<Self> {
        match info.protocols {
            Some(protocols) => Some(Self {
                protocols,
                rx_jr: info.rx_jr,
                tx_jr: info.tx_jr,
            }),
            None => None,
        }
    }

    /// Returns the Protocols.
    ///
    /// See the example on [`Capabilities`].
    #[must_use]
    pub const fn protocols(self) -> Protocols {
        self.protocols
    }

    /// Returns `true` if it can receive JR Timestamps (`RXJR`).
    ///
    /// See the example on [`Capabilities`].
    #[must_use]
    pub const fn can_receive_jr_timestamps(self) -> bool {
        self.rx_jr
    }

    /// Returns `true` if it can send JR Timestamps (`TXJR`).
    ///
    /// See the example on [`Capabilities`].
    #[must_use]
    pub const fn can_transmit_jr_timestamps(self) -> bool {
        self.tx_jr
    }
}

/// A builder for [`Capabilities`], made by [`Capabilities::builder`].
///
/// See the [example there](Capabilities#examples).
#[derive(Clone, Copy, Debug)]
#[must_use = "a Builder does nothing until `build`"]
pub struct Builder {
    capabilities: Capabilities,
}

impl Builder {
    /// Sets whether the Endpoint can receive JR Timestamps (`RXJR`).
    ///
    /// See the example on [`Capabilities`].
    pub const fn receive_jr_timestamps(mut self, supported: bool) -> Self {
        self.capabilities.rx_jr = supported;
        self
    }

    /// Sets whether the Endpoint can send JR Timestamps (`TXJR`).
    ///
    /// See the example on [`Capabilities`].
    pub const fn transmit_jr_timestamps(mut self, supported: bool) -> Self {
        self.capabilities.tx_jr = supported;
        self
    }

    /// Returns the finished capabilities.
    ///
    /// See the example on [`Capabilities`].
    #[must_use]
    pub const fn build(self) -> Capabilities {
        self.capabilities
    }
}
