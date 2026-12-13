//! What an Endpoint supports (M2-104 section 7.1.2): the Protocols and the JR
//! Timestamp directions.

use crate::Protocol;
use crate::stream::EndpointInfoNotification;

/// The MIDI Protocols an Endpoint supports: at least one.
///
/// Endpoint Info's `M1` and `M2` bits (M2-104 §7.1.2) say which, and a Stream
/// Configuration Notification can name only Protocol 1 or 2 (§7.1.6.2: "All other
/// values are reserved"), so an Endpoint that supports neither has no
/// Notification it can truthfully send. This type has no such value.
///
/// ```
/// use tutti_ump::Protocol;
/// use tutti_ump::stream::Protocols;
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
    /// Whether `protocol` is one of them.
    #[must_use]
    pub const fn contains(self, protocol: Protocol) -> bool {
        matches!(
            (self, protocol),
            (Self::Both, _) | (Self::Midi1, Protocol::Midi1) | (Self::Midi2, Protocol::Midi2)
        )
    }

    /// The Protocols of the `M1` and `M2` bits of an Endpoint Info Notification, or `None`
    /// when neither is set.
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
    /// holds, or `protocol` itself when it is still held.
    #[must_use]
    pub(crate) const fn keeping(self, protocol: Protocol) -> Protocol {
        match self {
            Self::Midi1 => Protocol::Midi1,
            Self::Midi2 => Protocol::Midi2,
            Self::Both => protocol,
        }
    }
}

/// What an Endpoint declares it supports in its Endpoint Info Notification (M2-104
/// §7.1.2): the Protocols (`M1`, `M2`) and the JR Timestamp directions (`RXJR`,
/// `TXJR`).
///
/// The JR directions start off: `Capabilities::new(protocols)` supports neither, and
/// [`receiving_jr`](Self::receiving_jr) and [`sending_jr`](Self::sending_jr) add them.
///
/// ```
/// use tutti_ump::stream::{Capabilities, Protocols};
///
/// let capabilities = Capabilities::new(Protocols::Both).receiving_jr(true);
/// assert!(capabilities.receives_jr());
/// assert!(!capabilities.sends_jr());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Capabilities {
    protocols: Protocols,
    rx_jr: bool,
    tx_jr: bool,
}

impl Capabilities {
    /// An Endpoint that supports `protocols` and neither JR Timestamp direction.
    #[must_use]
    pub const fn new(protocols: Protocols) -> Self {
        Self {
            protocols,
            rx_jr: false,
            tx_jr: false,
        }
    }

    /// Whether the Endpoint supports receiving JR Timestamps (`RXJR`).
    #[must_use]
    pub const fn receiving_jr(mut self, supported: bool) -> Self {
        self.rx_jr = supported;
        self
    }

    /// What `info` declares (M2-104 §7.1.2): the Protocols of its `M1` and `M2` bits and its
    /// `RXJR` and `TXJR`. `None` when neither Protocol bit is set, which no Endpoint can
    /// truthfully declare ([`Protocols`]): what to read such a peer as is the caller's.
    ///
    /// ```
    /// use tutti_ump::stream::{Capabilities, EndpointInfoNotification, Protocols, UmpVersion};
    /// use tutti_ump::Field;
    ///
    /// let info = EndpointInfoNotification {
    ///     version: UmpVersion::V1_1,
    ///     static_function_blocks: true,
    ///     function_blocks: Field::Value(tutti_ump::stream::FunctionBlockCount::ONE),
    ///     midi2: true,
    ///     midi1: true,
    ///     rx_jr: true,
    ///     tx_jr: false,
    /// };
    /// assert_eq!(
    ///     Capabilities::declared(&info),
    ///     Some(Capabilities::new(Protocols::Both).receiving_jr(true))
    /// );
    /// ```
    #[must_use]
    pub const fn declared(info: &EndpointInfoNotification) -> Option<Self> {
        match Protocols::from_bits(info.midi1, info.midi2) {
            Some(protocols) => Some(Self {
                protocols,
                rx_jr: info.rx_jr,
                tx_jr: info.tx_jr,
            }),
            None => None,
        }
    }

    /// Whether the Endpoint supports sending JR Timestamps (`TXJR`).
    #[must_use]
    pub const fn sending_jr(mut self, supported: bool) -> Self {
        self.tx_jr = supported;
        self
    }

    /// The Protocols it supports.
    #[must_use]
    pub const fn protocols(self) -> Protocols {
        self.protocols
    }

    /// Whether it supports receiving JR Timestamps.
    #[must_use]
    pub const fn receives_jr(self) -> bool {
        self.rx_jr
    }

    /// Whether it supports sending JR Timestamps.
    #[must_use]
    pub const fn sends_jr(self) -> bool {
        self.tx_jr
    }
}
