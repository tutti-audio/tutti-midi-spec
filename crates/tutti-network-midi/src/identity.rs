//! [`EndpointIdentity`]: the name and ID that a device shows to others (M2-124 sections 4.4 and
//! 6.4).

use tutti_ump::stream::{EndpointName, InstanceIdError, NameError, ProductInstanceId};
use tutti_ump::unicode::BoundedTextError;

/// Why a name or ID cannot be used in an [`EndpointIdentity`].
///
/// Both are required (M2-124 section 4.4), and M2-104 sections 7.1.4 and 7.1.5 limit them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum IdentityError {
    /// The name is empty.
    #[error("the Endpoint Name is empty")]
    EmptyEndpointName,
    /// The ID is empty.
    #[error("the Product Instance Id is empty")]
    EmptyProductInstanceId,
    /// The name is longer than `max` bytes.
    #[error("the Endpoint Name is longer than {max} bytes")]
    EndpointNameTooLong {
        /// The most bytes a name can have.
        max: usize,
        /// Why the name type refused it.
        #[source]
        source: BoundedTextError,
    },
    /// The ID is longer than `max` bytes.
    #[error("the Product Instance Id is longer than {max} bytes")]
    ProductInstanceIdTooLong {
        /// The most bytes an ID can have.
        max: usize,
        /// Why the ID type refused it.
        #[source]
        source: BoundedTextError,
    },
    /// The name holds a NUL byte or a leading Byte Order Mark, or is not in Unicode Normalization
    /// Form C.
    #[error("the Endpoint Name is invalid")]
    InvalidEndpointName(#[source] NameError),
    /// The ID holds a character that is not printable ASCII (`32..=126`).
    #[error("the Product Instance Id is invalid")]
    InvalidProductInstanceId(#[source] InstanceIdError),
}

/// The name and ID that a device shows to the other side.
///
/// The name, the *UMP Endpoint Name*, is for people to read. The ID, the *Product Instance Id*,
/// tells two units of one product apart. They go in an invitation and in each reply, and a Host
/// publishes them on the network (M2-124 sections 4.4, 6.4 to 6.8 and 9). Neither is empty.
///
/// A device that is both a Host and a Client, or a Host for each of its Endpoints, builds one per
/// Endpoint and uses it in every role (section 9).
///
/// # Examples
///
/// ```
/// use tutti_network_midi::EndpointIdentity;
///
/// let identity = EndpointIdentity::new("Laptop", "CLIENT-1").unwrap();
/// assert_eq!(identity.product_instance_id().as_str(), "CLIENT-1");
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EndpointIdentity {
    endpoint_name: EndpointName,
    product_instance_id: ProductInstanceId,
}

impl EndpointIdentity {
    /// Creates the identity of a device called `endpoint_name` with the ID `product_instance_id`.
    ///
    /// # Errors
    ///
    /// [`IdentityError`] says which of the two is empty, too long (more than 98 bytes for the name,
    /// 42 for the ID) or otherwise invalid. A name may not hold a NUL or a leading Byte Order Mark
    /// and must be in Unicode Normalization Form C. An ID must be printable ASCII.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_network_midi::{EndpointIdentity, IdentityError};
    ///
    /// let identity = EndpointIdentity::new("Laptop", "CLIENT-1").unwrap();
    /// assert_eq!(identity.endpoint_name().as_str(), "Laptop");
    /// assert_eq!(
    ///     EndpointIdentity::new("Laptop", ""),
    ///     Err(IdentityError::EmptyProductInstanceId)
    /// );
    /// ```
    pub fn new(endpoint_name: &str, product_instance_id: &str) -> Result<Self, IdentityError> {
        let endpoint_name = EndpointName::new(endpoint_name).map_err(|source| match source {
            NameError::Text(text @ BoundedTextError::TooLong { max }) => {
                IdentityError::EndpointNameTooLong { max, source: text }
            }
            other => IdentityError::InvalidEndpointName(other),
        })?;
        let product_instance_id =
            ProductInstanceId::new(product_instance_id).map_err(|source| match source {
                InstanceIdError::Text(text @ BoundedTextError::TooLong { max }) => {
                    IdentityError::ProductInstanceIdTooLong { max, source: text }
                }
                other => IdentityError::InvalidProductInstanceId(other),
            })?;
        Self::from_parts(endpoint_name, product_instance_id)
    }

    /// The identity of two already checked texts, which only the emptiness of each remains to
    /// check.
    pub(crate) fn from_parts(
        endpoint_name: EndpointName,
        product_instance_id: ProductInstanceId,
    ) -> Result<Self, IdentityError> {
        if endpoint_name.is_empty() {
            return Err(IdentityError::EmptyEndpointName);
        }
        if product_instance_id.is_empty() {
            return Err(IdentityError::EmptyProductInstanceId);
        }
        Ok(Self {
            endpoint_name,
            product_instance_id,
        })
    }

    /// Returns the name.
    #[must_use]
    pub const fn endpoint_name(&self) -> &EndpointName {
        &self.endpoint_name
    }

    /// Returns the ID.
    #[must_use]
    pub const fn product_instance_id(&self) -> &ProductInstanceId {
        &self.product_instance_id
    }
}
