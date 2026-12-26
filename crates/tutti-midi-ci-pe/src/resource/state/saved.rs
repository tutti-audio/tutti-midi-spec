use super::StateDeviceError;
use super::{Body, RestoreError, StateId, UnixSeconds};
use crate::inquiry;

use tutti_midi1::device_inquiry::IdentityReply;

use crate::property;
use crate::resource::Defined;
#[cfg(feature = "serde")]
use alloc::string::String;

/// A state saved from a device, to put back later (M2-111 §3.1.1).
///
/// It keeps the device's identity, the state's id, and the data with its revision and time. Only
/// the same model and version can use the data, so [`restore`](Self::restore) refuses a different
/// identity. With the `serde` feature your app can store it in any format.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::resource::state::{Body, SavedState, StateId};
/// use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
/// use tutti_midi1::sysex::ManufacturerId;
/// use tutti_midi1::{U7, U14};
///
/// let zero = U7::new(0).unwrap();
/// let synth = IdentityReply {
///     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
///     family_code: U14::from_le_bytes([0, 0]).unwrap(),
///     family_member_code: U14::from_le_bytes([48, 0]).unwrap(),
///     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
/// };
/// let saved = SavedState::new(synth, StateId::FULL_STATE, Body::octet_stream(vec![1]));
/// assert!(saved.restore(&synth).is_ok());
///
/// let other = IdentityReply { family_member_code: U14::from_le_bytes([49, 0]).unwrap(), ..synth };
/// assert!(saved.restore(&other).is_err());
/// ```
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "wire::Wire", into = "wire::Wire"))]
pub struct SavedState {
    device: IdentityReply,
    state_id: StateId,
    state: Body,
}

impl SavedState {
    /// Creates a saved state from what `device` gave for `state_id`.
    ///
    /// See the [type's example](Self).
    #[must_use]
    pub fn new(device: IdentityReply, state_id: StateId, state: Body) -> Self {
        Self {
            device,
            state_id,
            state,
        }
    }

    /// Sets the time to `now` if the device gave none.
    ///
    /// The spec leaves that to the Initiator (M2-111 §3.1.1).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::state::{Body, SavedState, StateId, UnixSeconds};
    /// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
    /// # use tutti_midi1::sysex::ManufacturerId;
    /// # use tutti_midi1::{U7, U14};
    /// # let zero = U7::new(0).unwrap();
    /// # let synth = IdentityReply {
    /// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
    /// #     family_code: U14::from_le_bytes([0, 0]).unwrap(),
    /// #     family_member_code: U14::from_le_bytes([48, 0]).unwrap(),
    /// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
    /// # };
    ///
    /// let time = |t| UnixSeconds::new(t).unwrap();
    /// let saved = SavedState::new(synth, StateId::FULL_STATE, Body::octet_stream(vec![]))
    ///     .with_timestamp_if_none(time(100))
    ///     .with_timestamp_if_none(time(200));
    /// assert_eq!(saved.state().timestamp(), Some(time(100)));
    /// ```
    #[must_use]
    pub fn with_timestamp_if_none(mut self, now: UnixSeconds) -> Self {
        self.state.timestamp.get_or_insert(now);
        self
    }

    /// Returns the identity of the device it came from.
    #[must_use]
    pub fn device(&self) -> &IdentityReply {
        &self.device
    }

    /// Returns the id of the state.
    #[must_use]
    pub fn state_id(&self) -> &StateId {
        &self.state_id
    }

    /// Returns the state.
    #[must_use]
    pub fn state(&self) -> &Body {
        &self.state
    }

    /// Returns the Set request that puts the state back on `peer`.
    ///
    /// [`Initiator::restore_state`](crate::Initiator::restore_state) does this and sends it. See
    /// the [type's example](Self).
    ///
    /// # Errors
    ///
    /// Returns [`RestoreError::WrongDevice`] unless `peer` is the identity the state was saved
    /// with.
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

/// A stored saved state that cannot be read back, because a field is invalid (M2-111 §3.1.1).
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
    /// The bytes are not valid for the media type.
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
