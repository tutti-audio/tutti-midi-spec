//! [`EndpointIdentity`]: the UMP Endpoint Name and Product Instance Id an endpoint presents (M2-124
//! sections 4.4 and 6.4).

use tutti_ump::stream::{EndpointName, ProductInstanceId};

/// Which half of an [`EndpointIdentity`] is empty (M2-124 section 4.4, "DNS Text (TXT) Record":
/// the Endpoint Name and the Product Instance Id are both required).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum IdentityError {
    /// The UMP Endpoint Name is empty.
    #[error("the Endpoint Name is empty")]
    EmptyEndpointName,
    /// The Product Instance Id is empty.
    #[error("the Product Instance Id is empty")]
    EmptyProductInstanceId,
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
    /// [`IdentityError`] naming the one that is empty.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_network_midi::tutti_ump::stream::{EndpointName, ProductInstanceId};
    /// use tutti_network_midi::EndpointIdentity;
    ///
    /// let identity = EndpointIdentity::new(
    ///     EndpointName::new("Laptop").unwrap(),
    ///     ProductInstanceId::new("CLIENT-1").unwrap(),
    /// )
    /// .unwrap();
    /// assert_eq!(identity.endpoint_name().as_str(), "Laptop");
    /// ```
    pub fn new(
        endpoint_name: EndpointName,
        product_instance_id: ProductInstanceId,
    ) -> Result<Self, IdentityError> {
        if endpoint_name.is_empty() {
            return Err(IdentityError::EmptyEndpointName);
        }
        if product_instance_id.as_str().is_empty() {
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
