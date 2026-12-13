//! [`EndpointIdentity`]: the UMP Endpoint Name and Product Instance Id an endpoint presents (M2-124
//! sections 4.4 and 6.4).

use tutti_ump::stream::{EndpointName, InstanceIdError, NameError, ProductInstanceId};
use tutti_ump::unicode::BoundedTextError;

/// Why a text is not half of an [`EndpointIdentity`] (M2-124 section 4.4, "DNS Text (TXT)
/// Record": the Endpoint Name and the Product Instance Id are both required; M2-104 sections 7.1.4
/// and 7.1.5 bound them).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum IdentityError {
    /// The UMP Endpoint Name is empty.
    #[error("the Endpoint Name is empty")]
    EmptyEndpointName,
    /// The Product Instance Id is empty.
    #[error("the Product Instance Id is empty")]
    EmptyProductInstanceId,
    /// The UMP Endpoint Name is longer than `max` bytes.
    #[error("the Endpoint Name is longer than {max} bytes")]
    EndpointNameTooLong {
        /// The most bytes an Endpoint Name holds.
        max: usize,
        /// The refusal of the name type.
        #[source]
        source: BoundedTextError,
    },
    /// The Product Instance Id is longer than `max` bytes.
    #[error("the Product Instance Id is longer than {max} bytes")]
    ProductInstanceIdTooLong {
        /// The most bytes a Product Instance Id holds.
        max: usize,
        /// The refusal of the Id type.
        #[source]
        source: BoundedTextError,
    },
    /// The Endpoint Name holds a NUL or a leading Byte Order Mark, or is not in Unicode
    /// Normalization Form C.
    #[error("the Endpoint Name is invalid")]
    InvalidEndpointName(#[source] NameError),
    /// The Product Instance Id holds a character outside printable ASCII (`32..=126`).
    #[error("the Product Instance Id is invalid")]
    InvalidProductInstanceId(#[source] InstanceIdError),
}

/// The UMP Endpoint Name and Product Instance Id an endpoint presents to its peer in an
/// Invitation and in every reply to one, and a Host publishes in its TXT
/// record (M2-124 sections 4.4, 6.4 to 6.8 and 9): neither is empty. A device that is
/// both a Host and a Client, or a Host for each of its Endpoints, builds one
/// per UMP Endpoint and hands it to every role that represents it (section 9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EndpointIdentity {
    endpoint_name: EndpointName,
    product_instance_id: ProductInstanceId,
}

impl EndpointIdentity {
    /// Creates the identity of an Endpoint called `endpoint_name` whose Product Instance Id is
    /// `product_instance_id`.
    ///
    /// # Errors
    ///
    /// [`IdentityError`] naming the half that is empty, longer than its bound (98 bytes for the
    /// name, 42 for the Id) or otherwise invalid (a name with a NUL, a leading Byte Order Mark
    /// or text not in Unicode Normalization Form C; an Id outside printable ASCII).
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

    /// The identity of two already checked texts, which only the emptiness of each remains to check.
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

    /// The UMP Endpoint Name.
    #[must_use]
    pub const fn endpoint_name(&self) -> &EndpointName {
        &self.endpoint_name
    }

    /// The Product Instance Id.
    #[must_use]
    pub const fn product_instance_id(&self) -> &ProductInstanceId {
        &self.product_instance_id
    }
}
