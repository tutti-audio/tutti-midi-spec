//! What an Endpoint supports (M2-104 section 7.1.2): the Protocols and the JR
//! Timestamp directions.

use crate::stream::EndpointInfo;
use crate::stream::Protocol;

/// The MIDI Protocols an Endpoint supports: MIDI 1.0, MIDI 2.0, or both.
///
/// An Endpoint must support at least one, so there is no empty value. Endpoint Info's `M1`
/// and `M2` bits (M2-104 section 7.1.2) say which, and a Stream Configuration Notification
/// can name only Protocol 1 or 2 (section 7.1.6.2: "All other values are reserved"), so an
/// Endpoint that supports neither has no Notification it can truthfully send.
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
    /// Returns `true` if `protocol` is one of these Protocols.
    #[must_use]
    pub const fn contains(self, protocol: Protocol) -> bool {
        matches!(
            (self, protocol),
            (Self::Both, _) | (Self::Midi1, Protocol::Midi1) | (Self::Midi2, Protocol::Midi2)
        )
    }

    /// Returns the Protocols of the `M1` and `M2` bits of an Endpoint Info Notification, or
    /// `None` if neither is set.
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

/// What an Endpoint declares it supports in its Endpoint Info Notification (M2-104
/// section 7.1.2): the Protocols (`M1`, `M2`) and the Jitter Reduction (JR) Timestamp
/// directions (`RXJR`, `TXJR`).
///
/// [`Capabilities::new`] supports no JR Timestamps; use [`Capabilities::builder`] to enable
/// receiving or transmitting them.
///
/// # Examples
///
/// ```
/// use tutti_ump::discovery::{Capabilities, Protocols};
///
/// let capabilities = Capabilities::builder(Protocols::Both).receive_jr_timestamps(true).build();
/// assert!(capabilities.can_receive_jr_timestamps());
/// assert!(!capabilities.can_transmit_jr_timestamps());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Capabilities {
    protocols: Protocols,
    rx_jr: bool,
    tx_jr: bool,
}

impl Capabilities {
    /// Creates the capabilities of an Endpoint that supports `protocols` and neither JR
    /// Timestamp direction.
    #[must_use]
    pub const fn new(protocols: Protocols) -> Self {
        Self {
            protocols,
            rx_jr: false,
            tx_jr: false,
        }
    }

    /// Starts building capabilities that support `protocols`, with the JR Timestamp
    /// directions off until the builder turns them on.
    pub const fn builder(protocols: Protocols) -> Builder {
        Builder {
            capabilities: Self::new(protocols),
        }
    }

    /// Returns the capabilities an [`EndpointInfo`] message declares (M2-104 section 7.1.2):
    /// the Protocols of its `M1` and `M2` bits and its `RXJR` and `TXJR`. Returns `None` if
    /// it declares no Protocol, which no Endpoint can truthfully do ([`Protocols`]).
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

    /// The Protocols it supports.
    #[must_use]
    pub const fn protocols(self) -> Protocols {
        self.protocols
    }

    /// Whether it supports Receive JR Timestamps (`RXJR`).
    #[must_use]
    pub const fn can_receive_jr_timestamps(self) -> bool {
        self.rx_jr
    }

    /// Whether it supports Transmit JR Timestamps (`TXJR`).
    #[must_use]
    pub const fn can_transmit_jr_timestamps(self) -> bool {
        self.tx_jr
    }
}

/// A builder of [`Capabilities`], from [`Capabilities::builder`].
///
/// M2-104 section 7.1.2 (the M1, M2, RXJR and TXJR bits of the Endpoint Info Notification).
#[derive(Clone, Copy, Debug)]
#[must_use = "a Builder does nothing until `build`"]
pub struct Builder {
    capabilities: Capabilities,
}

impl Builder {
    /// Whether the Endpoint supports Receive JR Timestamps (`RXJR`).
    pub const fn receive_jr_timestamps(mut self, supported: bool) -> Self {
        self.capabilities.rx_jr = supported;
        self
    }

    /// Whether the Endpoint supports Transmit JR Timestamps (`TXJR`).
    pub const fn transmit_jr_timestamps(mut self, supported: bool) -> Self {
        self.capabilities.tx_jr = supported;
        self
    }

    /// The Capabilities built.
    #[must_use]
    pub const fn build(self) -> Capabilities {
        self.capabilities
    }
}
