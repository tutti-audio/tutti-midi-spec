//! How a Host describes itself so that others can find it on the network (M2-124 section 4).
//!
//! Devices are found with *mDNS* and *DNS-SD*, the local-network lookup that printers use. This
//! module has the service type, the names of the text fields, and the helpers for names. It does
//! not do the lookup itself: `tutti-network-midi-udp` publishes and finds Hosts.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use core::time::Duration;

use tutti_ump::stream::{InstanceIdError, NameError};
use tutti_ump::unicode::BoundedText;
use tutti_ump::unicode::BoundedTextError;

use crate::{EndpointIdentity, IdentityError};

/// The service type that a Host is published under (M2-124 section 4.2, Table 4).
pub const SERVICE_TYPE: &str = "_midi2._udp.local.";

/// The name of the text field that holds the device's name (M2-124 section 4.4, Table 6).
pub const TXT_KEY_UMP_ENDPOINT_NAME: &str = "UMPEndpointName";

/// The name of the text field that holds the device's ID (M2-124 section 4.4, Table 6).
pub const TXT_KEY_PRODUCT_INSTANCE_ID: &str = "ProductInstanceId";

/// The most octets a DNS label, and so a service instance name, holds
/// (RFC 1035 section 2.3.4; RFC 6763 section 4.1.1).
const LABEL_MAX: usize = 63;

/// Why the text fields of a Host do not give its identity (M2-124 section 4.4).
#[non_exhaustive]
#[derive(Debug, thiserror::Error, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// The name is not valid.
    #[error("the UMPEndpointName is invalid")]
    EndpointName(#[source] NameError),
    /// The ID is not valid.
    #[error("the ProductInstanceId is invalid")]
    ProductInstanceId(#[source] InstanceIdError),
    /// A text field is empty, which is not allowed.
    #[error("the TXT value of {0} is empty")]
    Empty(&'static str),
    /// A required text field is missing.
    #[error("the TXT record has no {0} key")]
    MissingKey(&'static str),
    /// A text field is not UTF-8.
    #[error("the TXT value of {key} is not UTF-8")]
    NotUtf8 {
        /// Which field.
        key: &'static str,
        /// What is wrong with the bytes.
        #[source]
        source: core::str::Utf8Error,
    },
}

/// The host name has a character outside ASCII, which a Host cannot publish (M2-124 section 4.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("a Host's mDNS host name must be ASCII")]
pub struct HostnameError;

/// How long others may remember a Host's records: 60 seconds (M2-124 section 4.6 recommends one
/// minute or less).
///
/// So a Host that vanishes without saying goodbye is forgotten soon.
pub const TTL: Duration = Duration::from_secs(60);

/// Returns the name a Host publishes in the `.local.` domain.
///
/// It removes a trailing dot and a `.local` ending from `hostname`, then adds `.local.` (M2-124
/// section 4.3).
///
/// # Errors
///
/// [`HostnameError`] if `hostname` is not ASCII.
///
/// # Examples
///
/// ```
/// use tutti_network_midi::discovery::local_hostname;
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

/// Reads the name and ID of a Host that was found on the network (M2-124 section 4.4).
///
/// `lookup` returns the bytes stored under a field name, or `None`. Both fields are required, must be
/// UTF-8 and must be valid ([`identity_from_txt`]).
///
/// # Errors
///
/// [`Error::MissingKey`] for a missing field, [`Error::NotUtf8`] for bytes that are not UTF-8, and
/// what [`identity_from_txt`] says for a value that is no name or ID.
///
/// # Examples
///
/// ```
/// use tutti_network_midi::discovery::{
///     TXT_KEY_PRODUCT_INSTANCE_ID, TXT_KEY_UMP_ENDPOINT_NAME, read_txt,
/// };
///
/// let identity = read_txt(|key| match key {
///     TXT_KEY_UMP_ENDPOINT_NAME => Some(&b"Workbench"[..]),
///     TXT_KEY_PRODUCT_INSTANCE_ID => Some(&b"173ACE"[..]),
///     _ => None,
/// })
/// .unwrap();
/// assert_eq!(identity.endpoint_name().as_str(), "Workbench");
/// assert!(read_txt(|_| None).is_err());
/// ```
pub fn read_txt<'a>(
    lookup: impl Fn(&'static str) -> Option<&'a [u8]>,
) -> Result<EndpointIdentity, Error> {
    let text = |key: &'static str| {
        let value = lookup(key).ok_or(Error::MissingKey(key))?;
        core::str::from_utf8(value).map_err(|source| Error::NotUtf8 { key, source })
    };
    identity_from_txt(
        text(TXT_KEY_UMP_ENDPOINT_NAME)?,
        text(TXT_KEY_PRODUCT_INSTANCE_ID)?,
    )
}

/// Returns the text fields a Host publishes for `identity`, as pairs of name and value (M2-124
/// section 4.4, Table 6).
///
/// # Examples
///
/// ```
/// use tutti_network_midi::EndpointIdentity;
/// use tutti_network_midi::discovery::{TXT_KEY_UMP_ENDPOINT_NAME, txt_properties};
///
/// let identity = EndpointIdentity::new("Workbench", "173ACE").unwrap();
/// let [(key, value), _] = txt_properties(&identity);
/// assert_eq!((key, value.as_str()), (TXT_KEY_UMP_ENDPOINT_NAME, "Workbench"));
/// ```
#[must_use]
pub fn txt_properties(identity: &EndpointIdentity) -> [(&'static str, String); 2] {
    [
        (
            TXT_KEY_UMP_ENDPOINT_NAME,
            identity.endpoint_name().as_str().to_owned(),
        ),
        (
            TXT_KEY_PRODUCT_INSTANCE_ID,
            identity.product_instance_id().as_str().to_owned(),
        ),
    ]
}

/// The name a Host is listed under: one DNS label of 1 to 63 bytes of UTF-8 (M2-124 section 4.2,
/// RFC 6763 section 4.1.1, RFC 1035 section 2.3.4).
///
/// It has no NUL and no leading Byte Order Mark.
pub type ServiceInstanceName = BoundedText<1, LABEL_MAX>;

/// Returns the listed name for `identity`: its ID, a dash and its name (M2-124 section 4.2).
///
/// # Errors
///
/// [`BoundedTextError::TooLong`] if that is longer than 63 bytes. A name is never cut to fit.
///
/// # Examples
///
/// ```
/// use tutti_network_midi::EndpointIdentity;
/// use tutti_network_midi::discovery::service_instance_name;
///
/// let identity = EndpointIdentity::new("Workbench", "173ACE").unwrap();
/// assert_eq!(service_instance_name(&identity).unwrap().as_str(), "173ACE-Workbench");
/// ```
pub fn service_instance_name(
    identity: &EndpointIdentity,
) -> Result<ServiceInstanceName, BoundedTextError> {
    format!(
        "{}-{}",
        identity.product_instance_id(),
        identity.endpoint_name()
    )
    .parse()
}

/// Creates an [`EndpointIdentity`] from the text of the two fields.
///
/// Both must be valid and not empty (M2-124 section 4.4).
///
/// # Errors
///
/// [`Error::EndpointName`] or [`Error::ProductInstanceId`] for a value that is not valid text, and
/// [`Error::Empty`] for an empty one.
///
/// # Examples
///
/// ```
/// use tutti_network_midi::discovery::{Error, identity_from_txt};
///
/// assert!(identity_from_txt("Workbench", "173ACE").is_ok());
/// assert_eq!(identity_from_txt("", "173ACE"), Err(Error::Empty("UMPEndpointName")));
/// ```
pub fn identity_from_txt(
    endpoint_name: &str,
    product_instance_id: &str,
) -> Result<EndpointIdentity, Error> {
    let endpoint_name = endpoint_name.parse().map_err(Error::EndpointName)?;
    let product_instance_id = product_instance_id
        .parse()
        .map_err(Error::ProductInstanceId)?;
    EndpointIdentity::from_parts(endpoint_name, product_instance_id).map_err(|empty| {
        Error::Empty(match empty {
            IdentityError::EmptyEndpointName => TXT_KEY_UMP_ENDPOINT_NAME,
            _ => TXT_KEY_PRODUCT_INSTANCE_ID,
        })
    })
}
