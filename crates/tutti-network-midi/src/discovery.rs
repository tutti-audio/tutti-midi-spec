//! Describing Hosts on the network (M2-124 section 4): the DNS-SD service type, the TXT keys and
//! the service instance name. Publishing and finding them over mDNS is `tutti-network-midi-udp`'s.

use std::time::Duration;

use tutti_ump::stream::{InstanceIdError, NameError};
use tutti_ump::unicode::BoundedText;
use tutti_ump::unicode::BoundedTextError;

use crate::{EndpointIdentity, IdentityError};

/// The service type a Host is published under.
pub const SERVICE_TYPE: &str = "_midi2._udp.local.";

/// The TXT key that holds the UMP Endpoint Name.
pub const KEY_ENDPOINT_NAME: &str = "UMPEndpointName";

/// The TXT key that holds the Product Instance Id.
pub const KEY_PRODUCT_INSTANCE_ID: &str = "ProductInstanceId";

/// The most octets a DNS label, and so a service instance name, holds
/// (RFC 1035 section 2.3.4; RFC 6763 section 4.1.1).
const LABEL_MAX: usize = 63;

/// Why the values of a TXT record are not a Host's identity.
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum DiscoveryError {
    /// The Endpoint Name in the TXT record is not a valid name.
    #[error("the UMPEndpointName is invalid")]
    EndpointName(#[source] NameError),
    /// The Product Instance Id in the TXT record is not a valid Id.
    #[error("the ProductInstanceId is invalid")]
    InstanceId(#[source] InstanceIdError),
    /// A TXT value is empty, which M2-124 section 4.4 does not allow.
    #[error("the TXT value of {0} is empty")]
    Empty(&'static str),
    /// A TXT key M2-124 section 4.4 requires is missing.
    #[error("the TXT record has no {0} key")]
    MissingKey(&'static str),
    /// A TXT value is not UTF-8.
    #[error("the TXT value of {key} is not UTF-8")]
    NotUtf8 {
        /// The TXT key.
        key: &'static str,
        /// What is wrong with the bytes.
        #[source]
        source: std::str::Utf8Error,
    },
}

/// Why a host name is not a name a Host can publish.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("a Host's mDNS host name must be ASCII")]
pub struct HostnameError;

/// The TTL of every DNS record a Host publishes: M2-124 section 4.6 recommends a service TTL
/// of one minute or less, and a Host that vanishes without unpublishing is forgotten by its
/// neighbours within it.
pub const SERVICE_TTL: Duration = Duration::from_secs(60);

/// The host name a Host publishes in the `.local.` domain: `hostname` with a trailing dot and
/// a `.local` suffix taken off, then `.local.` (M2-124 section 4.3).
///
/// # Errors
///
/// [`HostnameError`] when `hostname` is not ASCII: a host name of the SRV record is ASCII.
///
/// ```
/// use tutti_network_midi::local_hostname;
///
/// assert_eq!(local_hostname("studio").unwrap(), "studio.local.");
/// assert_eq!(local_hostname("studio.local.").unwrap(), "studio.local.");
/// assert!(local_hostname("stüdio").is_err());
/// ```
pub fn local_hostname(hostname: &str) -> Result<String, HostnameError> {
    if !hostname.is_ascii() {
        return Err(HostnameError);
    }
    let bare = hostname.trim_end_matches('.');
    let bare = bare.strip_suffix(".local").unwrap_or(bare);
    Ok(format!("{bare}.local."))
}

/// Reads the Endpoint Name and Product Instance Id out of the TXT record of a Host found by mDNS
/// (M2-124 section 4.4). `lookup` returns the bytes stored under a key, or `None`. Both values
/// are required, must be UTF-8, and must be valid ([`identity_from_txt`]).
///
/// # Errors
///
/// [`DiscoveryError::MissingKey`] for a key `lookup` has no value for,
/// [`DiscoveryError::NotUtf8`] for a value that is not UTF-8, and what
/// [`identity_from_txt`] says for a value that is no identity.
///
/// ```
/// use tutti_network_midi::{KEY_ENDPOINT_NAME, KEY_PRODUCT_INSTANCE_ID, read_txt};
///
/// let identity = read_txt(|key| match key {
///     KEY_ENDPOINT_NAME => Some(&b"Workbench"[..]),
///     KEY_PRODUCT_INSTANCE_ID => Some(&b"173ACE"[..]),
///     _ => None,
/// })
/// .unwrap();
/// assert_eq!(identity.name().as_str(), "Workbench");
/// assert!(read_txt(|_| None).is_err());
/// ```
pub fn read_txt<'a>(
    lookup: impl Fn(&'static str) -> Option<&'a [u8]>,
) -> Result<EndpointIdentity, DiscoveryError> {
    let text = |key: &'static str| {
        let value = lookup(key).ok_or(DiscoveryError::MissingKey(key))?;
        std::str::from_utf8(value).map_err(|source| DiscoveryError::NotUtf8 { key, source })
    };
    identity_from_txt(text(KEY_ENDPOINT_NAME)?, text(KEY_PRODUCT_INSTANCE_ID)?)
}

/// Returns the TXT key and value pairs a Host publishes for `identity`.
///
/// # Examples
///
/// ```
/// use tutti_network_midi::tutti_ump::stream::{EndpointName, ProductInstanceId};
/// use tutti_network_midi::{EndpointIdentity, KEY_ENDPOINT_NAME, txt_properties};
///
/// let identity = EndpointIdentity::new(
///     EndpointName::new("Workbench").unwrap(),
///     ProductInstanceId::new("173ACE").unwrap(),
/// )
/// .unwrap();
/// let [(key, value), _] = txt_properties(&identity);
/// assert_eq!((key, value.as_str()), (KEY_ENDPOINT_NAME, "Workbench"));
/// ```
#[must_use]
pub fn txt_properties(identity: &EndpointIdentity) -> [(&'static str, String); 2] {
    [
        (KEY_ENDPOINT_NAME, identity.name().as_str().to_owned()),
        (
            KEY_PRODUCT_INSTANCE_ID,
            identity.instance_id().as_str().to_owned(),
        ),
    ]
}

/// A DNS-SD service instance name: one DNS label of 1 to 63 octets of UTF-8
/// (RFC 6763 section 4.1.1, RFC 1035 section 2.3.4), with no NUL and no leading Byte Order
/// Mark.
pub type InstanceName = BoundedText<1, LABEL_MAX>;

/// Returns the DNS-SD service instance name for `identity`: its Product Instance Id, a dash
/// and its name.
///
/// # Examples
///
/// ```
/// use tutti_network_midi::tutti_ump::stream::{EndpointName, ProductInstanceId};
/// use tutti_network_midi::{EndpointIdentity, instance_name};
///
/// let identity = EndpointIdentity::new(
///     EndpointName::new("Workbench").unwrap(),
///     ProductInstanceId::new("173ACE").unwrap(),
/// )
/// .unwrap();
/// assert_eq!(instance_name(&identity).unwrap().as_str(), "173ACE-Workbench");
/// ```
///
/// # Errors
///
/// [`BoundedTextError::TooLong`] when that is longer than 63 octets: a name is never
/// cut to fit.
pub fn instance_name(identity: &EndpointIdentity) -> Result<InstanceName, BoundedTextError> {
    format!("{}-{}", identity.instance_id(), identity.name()).parse()
}

/// Creates an [`EndpointIdentity`] from the text of the two TXT values, the Endpoint Name and the
/// Product Instance Id. Both must be valid and neither may be empty (M2-124 section 4.4).
///
/// # Errors
///
/// [`DiscoveryError::EndpointName`] or [`DiscoveryError::InstanceId`] for a
/// value that is not valid text, and [`DiscoveryError::Empty`] for an empty
/// one.
pub fn identity_from_txt(name: &str, id: &str) -> Result<EndpointIdentity, DiscoveryError> {
    let name = name.parse().map_err(DiscoveryError::EndpointName)?;
    let id = id.parse().map_err(DiscoveryError::InstanceId)?;
    EndpointIdentity::new(name, id).map_err(|empty| {
        DiscoveryError::Empty(match empty {
            IdentityError::EmptyName => KEY_ENDPOINT_NAME,
            IdentityError::EmptyInstanceId => KEY_PRODUCT_INSTANCE_ID,
        })
    })
}
