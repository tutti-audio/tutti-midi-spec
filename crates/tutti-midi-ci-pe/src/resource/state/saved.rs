use super::StateDeviceError;
use super::{Body, RestoreError, StateId, UnixSeconds};
use crate::inquiry;

use tutti_midi1::device_inquiry::IdentityReply;

use crate::property;
use crate::resource::Defined;
#[cfg(feature = "serde")]
use alloc::string::String;

/// A state saved from a device, to restore to it later: the device's identity, the
/// state's id, and its Property Data with the revision and time the device gave
/// (M2-111 §3.1.1).
///
/// A state is useful only to the device it came from, or one of the same model
/// and version, so [`restore`](Self::restore) refuses a device whose identity
/// differs. With the `serde` feature it is a value an app writes in the format it
/// chooses.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "wire::Wire", into = "wire::Wire"))]
pub struct SavedState {
    device: IdentityReply,
    state_id: StateId,
    state: Body,
}

impl SavedState {
    /// The state `state_id` as `device` gave it.
    #[must_use]
    pub fn new(device: IdentityReply, state_id: StateId, state: Body) -> Self {
        Self {
            device,
            state_id,
            state,
        }
    }

    /// The saved state with `now` as its time when the device gave none, which the
    /// spec leaves the Initiator to tag (M2-111 §3.1.1).
    #[must_use]
    pub fn with_timestamp_if_none(mut self, now: UnixSeconds) -> Self {
        self.state.timestamp.get_or_insert(now);
        self
    }

    /// The device it was saved from.
    #[must_use]
    pub fn device(&self) -> &IdentityReply {
        &self.device
    }

    /// The id of the state.
    #[must_use]
    pub fn state_id(&self) -> &StateId {
        &self.state_id
    }

    /// The state.
    #[must_use]
    pub fn state(&self) -> &Body {
        &self.state
    }

    /// The Set that restores the state to `peer`.
    ///
    /// # Errors
    ///
    /// [`StateDeviceError`] unless `peer` is the identity the state was saved with.
    pub fn restore(&self, peer: &IdentityReply) -> Result<inquiry::Set, RestoreError> {
        if self.device != *peer {
            return Err(StateDeviceError {
                saved: self.device,
                peer: *peer,
            }
            .into());
        }
        let target = inquiry::Target::entry(Defined::State, self.state_id.resource_id())?;
        Ok(inquiry::Set::full(
            target,
            property::Data::State(self.state.clone()),
        )?)
    }
}

/// A saved state whose document does not read back: a field fails the check of
/// its type (M2-111 §3.1.1).
#[cfg(feature = "serde")]
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SavedStateError {
    /// The state id is not a valid [`StateId`].
    #[error("{0:?} is not a state id")]
    StateId(String),
    /// The media type is not a valid [`MediaType`](crate::header::MediaType).
    #[error("{0:?} is not a media type")]
    MediaType(String),
    /// The bytes are not the state of the media type.
    #[error("the state's bytes do not read back: {}: {}", .0, .0.fault)]
    State(#[source] property::Error),
}

#[cfg(feature = "serde")]
mod wire {
    //! The document of a saved state: plain fields that read back through the
    //! checks of their types.

    use alloc::borrow::ToOwned;
    use alloc::string::String;
    use alloc::vec::Vec;

    use crate::header::MediaType;
    use crate::resource::state::Body;
    use crate::resource::state::SavedState;
    use crate::resource::state::SavedStateError;
    use crate::resource::state::StateId;
    use crate::resource::state::StateRev;
    use crate::resource::state::UnixSeconds;
    use tutti_midi1::device_inquiry::IdentityReply;

    #[derive(serde::Serialize, serde::Deserialize)]
    pub(crate) struct Wire {
        pub(crate) device: IdentityReply,
        pub(crate) state_id: String,
        pub(crate) rev: Option<String>,
        pub(crate) timestamp: Option<UnixSeconds>,
        pub(crate) media_type: Option<String>,
        pub(crate) bytes: Vec<u8>,
    }

    impl From<SavedState> for Wire {
        fn from(saved: SavedState) -> Self {
            let (media_type, bytes) = saved.state.to_wire();
            Self {
                device: saved.device,
                state_id: saved.state_id.as_str().to_owned(),
                rev: saved.state.state_rev.map(|r| r.as_str().to_owned()),
                timestamp: saved.state.timestamp,
                media_type: media_type.map(|m| m.as_str().to_owned()),
                bytes,
            }
        }
    }

    impl TryFrom<Wire> for SavedState {
        type Error = SavedStateError;

        fn try_from(wire: Wire) -> Result<Self, SavedStateError> {
            let state_id = StateId::new(&wire.state_id)
                .ok_or_else(|| SavedStateError::StateId(wire.state_id.clone()))?;
            let media_type = wire
                .media_type
                .as_deref()
                .map(|m| MediaType::new(m).ok_or_else(|| SavedStateError::MediaType(m.to_owned())))
                .transpose()?;
            let mut state = Body::from_wire(media_type.as_ref(), &wire.bytes)
                .map_err(SavedStateError::State)?;
            state.state_rev = wire.rev.as_deref().map(StateRev::from);
            state.timestamp = wire.timestamp;
            Ok(Self::new(wire.device, state_id, state))
        }
    }
}
