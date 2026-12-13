use super::{PeStateEntry, SavedState, StateDeviceError, StateSize};
use std::num::NonZeroU32;
use web_time::Instant;

use tutti_midi1::identity::DeviceIdentity;

use crate::encoding::BodyLimit;
use crate::encoding::PeEncoding;

use crate::client::{CallError, CallId, ResourceInitiator};
use crate::kind::{PeResource, StandardResource};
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
    Call(#[from] CallError),
}

/// A restore that cannot be made.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum RestoreError {
    /// The state belongs to another device.
    #[error(transparent)]
    StateDeviceError(#[from] StateDeviceError),
    /// The Set cannot be made.
    #[error(transparent)]
    Call(#[from] CallError),
}

impl ResourceInitiator {
    /// The `encoding` a call for `resource` is made in: ASCII where the entry
    /// takes it, and the first it lists otherwise.
    fn state_encoding<R>(&self, resource: &R) -> PeEncoding
    where
        PeResource: PartialEq<R>,
    {
        match self.resource_list().and_then(|l| l.entry(resource)) {
            Some(entry) if !entry.encodings().contains(&PeEncoding::Ascii) => entry
                .encodings()
                .first()
                .copied()
                .unwrap_or(PeEncoding::Ascii),
            _ => PeEncoding::Ascii,
        }
    }

    fn state_get(&self, target: ResourceTarget) -> ResourceGet {
        let encoding = self.state_encoding(target.resource());
        let get = ResourceGet::new(target).encoded(encoding);
        let flows = self
            .resource_list()
            .and_then(|l| l.entry(get.target().resource()))
            .is_some_and(ResourceEntry::fc_on_get);
        if flows { get.flow_controlled() } else { get }
    }

    /// Gets the list of the device's states. The result is a
    /// [`ResourceEvent::Got`](crate::ResourceEvent::Got) with a
    /// [`PeData::StateList`](crate::PeData::StateList).
    ///
    /// # Errors
    ///
    /// As for [`get_list`](Self::get_list).
    pub fn list_states(
        &mut self,
        page_size: NonZeroU32,
        now: Instant,
        out: &mut impl Extend<crate::ResourceAction>,
    ) -> Result<CallId, CallError> {
        let target = ResourceTarget::state_list();
        let get = self.state_get(target);
        self.get_list(&get, page_size, now, out)
    }

    /// Gets the state `entry` lists, under Flow Control when the entry of State
    /// declares it, as long as it stays within `limit`. The result is a
    /// [`ResourceEvent::Got`](crate::ResourceEvent::Got) with a
    /// [`PeData::State`](crate::PeData::State), or a [`PeTransactionError::TooLarge`](crate::PeTransactionError::TooLarge)
    /// failure when the body grew past `limit` and the Responder was told to stop
    /// (M2-111 §3.2).
    ///
    /// # Errors
    ///
    /// [`GetStateError::TooLarge`] before anything is sent when `entry` gives a size
    /// past `limit`, and [`GetStateError::Call`] as for [`get`](Self::get).
    pub fn get_state(
        &mut self,
        entry: &PeStateEntry,
        limit: BodyLimit,
        now: Instant,
        out: &mut impl Extend<crate::ResourceAction>,
    ) -> Result<CallId, GetStateError> {
        if let Some(size) = entry.size
            && size.get() > limit.get() as u64
        {
            return Err(GetStateError::TooLarge { size, limit });
        }
        let target = ResourceTarget::entry(StandardResource::State, entry.state_id.resource_id())
            .map_err(CallError::from)?;
        let get = self.state_get(target).limited(limit);
        Ok(self.get(&get, now, out)?)
    }

    /// Restores a saved state to the device `peer`, the identity of which the
    /// caller has from Discovery or DeviceInfo.
    ///
    /// # Errors
    ///
    /// [`RestoreError::StateDeviceError`] before anything is sent when `peer` is not the
    /// device the state came from, and [`RestoreError::Call`] as for
    /// [`set`](Self::set).
    pub fn restore_state(
        &mut self,
        saved: &SavedState,
        peer: &DeviceIdentity,
        now: Instant,
        out: &mut impl Extend<crate::ResourceAction>,
    ) -> Result<CallId, RestoreError> {
        let set = saved
            .restore(peer)?
            .encoded(self.state_encoding(&StandardResource::State));
        Ok(self.set(&set, now, out)?)
    }
}

impl From<RequestRefusedError> for RestoreError {
    fn from(refused: RequestRefusedError) -> Self {
        Self::Call(refused.into())
    }
}
