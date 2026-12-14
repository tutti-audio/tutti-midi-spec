use super::{Entry, SavedState, StateDeviceError, StateSize};
use std::num::NonZeroU32;
use tutti_ump::Instant;

use tutti_midi1::device_inquiry::IdentityReply;

use crate::chunk::FlowControl;
use crate::encoding::BodyLimit;
use crate::encoding::Mutual;

use crate::client::{InquiryError, InquiryId, ResourceInitiator};
use crate::kind::{self, StandardResource};
use crate::request::{RequestRefusedError, ResourceGet, ResourceTarget};
use crate::resource::resource_list::ResourceEntry;

/// A fetch of a state that cannot be made.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum GetStateError {
    /// The StateList says the state is bigger than the caller takes.
    #[error("the state is {} bytes, past the limit of {}", .size.get(), .limit.get())]
    TooLarge {
        /// The size the entry gives.
        size: StateSize,
        /// The caller's limit.
        limit: BodyLimit,
    },
    /// The Get cannot be made.
    #[error(transparent)]
    Inquiry(#[from] InquiryError),
}

/// A restore that cannot be made.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum RestoreError {
    /// The state belongs to another device.
    #[error(transparent)]
    WrongDevice(#[from] StateDeviceError),
    /// The Set cannot be made.
    #[error(transparent)]
    Inquiry(#[from] InquiryError),
}

impl ResourceInitiator {
    /// The `encoding` a call for `resource` is made in: ASCII where the entry
    /// takes it, and the first it lists otherwise.
    fn state_encoding<R>(&self, resource: &R) -> Mutual
    where
        kind::Resource: PartialEq<R>,
    {
        match self.resource_list().and_then(|l| l.entry(resource)) {
            Some(entry) if !entry.encodings().contains(&Mutual::Ascii) => {
                entry.encodings().first().copied().unwrap_or(Mutual::Ascii)
            }
            _ => Mutual::Ascii,
        }
    }

    fn state_get(&self, target: ResourceTarget) -> ResourceGet {
        let encoding = self.state_encoding(target.resource());
        let get = ResourceGet::new(target).with_mutual_encoding(encoding);
        let flows = self
            .resource_list()
            .and_then(|l| l.entry(get.target().resource()))
            .is_some_and(ResourceEntry::fc_on_get);
        if flows {
            get.with_flow_control(FlowControl::On)
        } else {
            get
        }
    }

    /// Gets the list of the device's states. The result is a
    /// [`ResourceEvent::Get`](crate::ResourceEvent::Get) with a
    /// [`data::Property::StateList`](crate::data::Property::StateList).
    ///
    /// # Errors
    ///
    /// As for [`get_list`](Self::get_list).
    pub fn list_states(
        &mut self,
        page_size: NonZeroU32,
        now: Instant,
        out: &mut impl Extend<crate::ResourceAction>,
    ) -> Result<InquiryId, InquiryError> {
        let target = ResourceTarget::state_list();
        let get = self.state_get(target);
        self.get_list(&get, page_size, now, out)
    }

    /// Gets the state `entry` lists, under Flow Control when the entry of State
    /// declares it, as long as it stays within `limit`. The result is a
    /// [`ResourceEvent::Get`](crate::ResourceEvent::Get) with a
    /// [`data::Property::State`](crate::data::Property::State), or a [`TransactionError::TooLarge`](crate::exchange::TransactionError::TooLarge)
    /// failure when the body grew past `limit` and the Responder was told to stop
    /// (M2-111 §3.2).
    ///
    /// # Errors
    ///
    /// [`GetStateError::TooLarge`] before anything is sent when `entry` gives a size
    /// past `limit`, and [`GetStateError::Inquiry`] as for [`get`](Self::get).
    pub fn get_state(
        &mut self,
        entry: &Entry,
        limit: BodyLimit,
        now: Instant,
        out: &mut impl Extend<crate::ResourceAction>,
    ) -> Result<InquiryId, GetStateError> {
        if let Some(size) = entry.size
            && size.get() > limit.get() as u64
        {
            return Err(GetStateError::TooLarge { size, limit });
        }
        let target = ResourceTarget::entry(StandardResource::State, entry.state_id.resource_id())
            .map_err(InquiryError::from)?;
        let get = self.state_get(target).with_body_limit(limit);
        Ok(self.get(&get, now, out)?)
    }

    /// Restores a saved state to the device `peer`, the identity of which the
    /// caller has from Discovery or DeviceInfo.
    ///
    /// # Errors
    ///
    /// [`RestoreError::WrongDevice`] before anything is sent when `peer` is not the
    /// device the state came from, and [`RestoreError::Inquiry`] as for
    /// [`set`](Self::set).
    pub fn restore_state(
        &mut self,
        saved: &SavedState,
        peer: &IdentityReply,
        now: Instant,
        out: &mut impl Extend<crate::ResourceAction>,
    ) -> Result<InquiryId, RestoreError> {
        let set = saved
            .restore(peer)?
            .with_mutual_encoding(self.state_encoding(&StandardResource::State));
        Ok(self.set(&set, now, out)?)
    }
}

impl From<RequestRefusedError> for RestoreError {
    fn from(refused: RequestRefusedError) -> Self {
        Self::Inquiry(refused.into())
    }
}
