//! What something else says about an Endpoint: [`EndpointReport`].

use alloc::string::String;
use alloc::vec::Vec;

use tutti_midi1::device_inquiry::IdentityReply;

use super::Protocols;
use crate::function_block::{Count, FunctionBlockInfo};
use crate::reserved::MaybeReserved;
use crate::stream::{ProductInstanceId, Protocol, UmpVersion};

/// An Endpoint as an operating system reports it (M2-104 section 7.1).
///
/// An [`Endpoint`](super::Endpoint) is one you describe, and keeps the specification's rules. This
/// is a description read from elsewhere: the values are kept as they were given, including ones
/// the specification reserves and blocks that contradict each other, so your application decides
/// what to believe. A field the source cannot report is `None` or empty.
///
/// # Examples
///
/// A system that knows only a device's name and protocols:
///
/// ```
/// use tutti_ump::discovery::{EndpointReport, Protocols};
/// use tutti_ump::function_block::Count;
/// use tutti_ump::reserved::MaybeReserved;
///
/// let report = EndpointReport {
///     name: Some("Piano".into()),
///     version: None,
///     static_function_blocks: false,
///     number_of_function_blocks: MaybeReserved::Value(Count::new(0).unwrap()),
///     protocols: Some(Protocols::Both),
///     rx_jr: false,
///     tx_jr: false,
///     protocol: None,
///     identity: None,
///     product_instance_id: None,
///     blocks: Vec::new(),
/// };
/// assert_eq!(report.protocols, Some(Protocols::Both));
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct EndpointReport {
    /// The Endpoint's name (section 7.1.4).
    pub name: Option<String>,
    /// The version of the UMP format it speaks (section 7.1.2).
    pub version: Option<UmpVersion>,
    /// Whether its Function Blocks never change (section 7.1.2).
    pub static_function_blocks: bool,
    /// How many Function Blocks it has (section 7.1.2).
    pub number_of_function_blocks: MaybeReserved<Count>,
    /// The Protocols it supports (section 7.1.2).
    pub protocols: Option<Protocols>,
    /// Whether it receives JR Timestamps (section 7.1.2).
    pub rx_jr: bool,
    /// Whether it sends JR Timestamps (section 7.1.2).
    pub tx_jr: bool,
    /// The Protocol in use (section 7.1.6).
    pub protocol: Option<MaybeReserved<Protocol>>,
    /// The Device Identity (section 7.1.3).
    pub identity: Option<IdentityReply>,
    /// The Product Instance Id (section 7.1.5).
    pub product_instance_id: Option<ProductInstanceId>,
    /// The Function Blocks (sections 7.1.8 and 7.1.9).
    pub blocks: Vec<FunctionBlockInfo>,
}
