use super::{StateRev, UnixSeconds, integer_json};
use crate::property;
use alloc::vec::Vec;

use crate::header;
use crate::header::Extra;
use crate::header::{MediaType, PropertyName};
use crate::property::ExpectedJson;
use crate::property::InvalidValueError;
use crate::property::Path;
use crate::property::text;
use crate::property::{NonJson, OtherBody};

/// The data of a `State`: a device's snapshot, with the revision and time it gave (M2-111 §3).
///
/// The bytes are the device's own, with a media type that names their format, or they are JSON.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::resource::state::{Body, StateRev};
///
/// let body = Body::octet_stream(vec![1, 2, 3]).with_state_rev(StateRev::from("r7"));
/// assert_eq!(body.to_wire().1, [1, 2, 3]);
/// assert_eq!(body.state_rev().map(StateRev::as_str), Some("r7"));
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Body {
    pub(super) body: OtherBody,
    pub(super) state_rev: Option<StateRev>,
    pub(super) timestamp: Option<UnixSeconds>,
}

impl Body {
    /// Creates a state from bytes in no named format, `application/octet-stream`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::MediaType;
    /// use tutti_midi_ci_pe::resource::state::Body;
    ///
    /// let (media_type, _) = Body::octet_stream(vec![0]).to_wire();
    /// assert_eq!(media_type, Some(MediaType::OCTET_STREAM));
    /// ```
    #[must_use]
    pub fn octet_stream(bytes: Vec<u8>) -> Self {
        Self {
            body: OtherBody::NonJson(NonJson::octet_stream(bytes)),
            state_rev: None,
            timestamp: None,
        }
    }

    /// Creates a state from bytes of `media_type`, or `None` for `application/json`.
    ///
    /// Use [`json`](Self::json) for JSON.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::MediaType;
    /// use tutti_midi_ci_pe::resource::state::Body;
    ///
    /// assert!(Body::binary(MediaType::OCTET_STREAM, vec![0]).is_some());
    /// assert!(Body::binary(MediaType::JSON, vec![0]).is_none());
    /// ```
    #[must_use]
    pub fn binary(media_type: MediaType, bytes: Vec<u8>) -> Option<Self> {
        NonJson::new(media_type, bytes).map(|binary| Self {
            body: OtherBody::NonJson(binary),
            state_rev: None,
            timestamp: None,
        })
    }

    /// Creates a state that is JSON.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::Json;
    /// use tutti_midi_ci_pe::resource::state::Body;
    ///
    /// let (media_type, bytes) = Body::json(Json::Bool(true)).to_wire();
    /// assert_eq!(media_type, None);
    /// assert_eq!(bytes, b"true");
    /// ```
    #[must_use]
    pub fn json(json: header::Json) -> Self {
        Self {
            body: OtherBody::Json(json),
            state_rev: None,
            timestamp: None,
        }
    }

    /// Sets the revision the device gave.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::state::{Body, StateRev};
    ///
    /// let body = Body::octet_stream(vec![]).with_state_rev(StateRev::from("2"));
    /// assert_eq!(body.state_rev(), Some(&StateRev::from("2")));
    /// ```
    #[must_use]
    pub fn with_state_rev(mut self, state_rev: StateRev) -> Self {
        self.state_rev = Some(state_rev);
        self
    }

    /// Sets the time the state was last changed.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::state::{Body, UnixSeconds};
    ///
    /// let time = UnixSeconds::new(1_700_000_000).unwrap();
    /// let body = Body::octet_stream(vec![]).with_timestamp(time);
    /// assert_eq!(body.timestamp(), Some(time));
    /// ```
    #[must_use]
    pub fn with_timestamp(mut self, timestamp: UnixSeconds) -> Self {
        self.timestamp = Some(timestamp);
        self
    }

    /// Returns the contents of the state.
    #[must_use]
    pub fn body(&self) -> &OtherBody {
        &self.body
    }

    /// Returns the revision the device gave.
    #[must_use]
    pub fn state_rev(&self) -> Option<&StateRev> {
        self.state_rev.as_ref()
    }

    /// Returns the time the device gave.
    #[must_use]
    pub fn timestamp(&self) -> Option<UnixSeconds> {
        self.timestamp
    }

    /// Returns the media type (none for JSON) and the bytes, before any encoding.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::state::Body;
    ///
    /// assert_eq!(Body::octet_stream(vec![4, 5]).to_wire().1, [4, 5]);
    /// ```
    #[must_use]
    pub fn to_wire(&self) -> (Option<MediaType>, Vec<u8>) {
        self.body.to_wire()
    }

    /// Reads a state from `bytes` of `media_type`, none for JSON.
    ///
    /// The revision and time are not set.
    ///
    /// # Errors
    ///
    /// Returns [`property::Error`] if the bytes should be JSON and are not.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::state::Body;
    ///
    /// assert!(Body::from_wire(None, b"[1,2]").is_ok());
    /// assert!(Body::from_wire(None, b"not json").is_err());
    /// ```
    pub fn from_wire(
        media_type: Option<&MediaType>,
        bytes: &[u8],
    ) -> Result<Self, property::Error> {
        match media_type {
            Some(media_type) => Self::binary(media_type.clone(), bytes.to_vec())
                .map_or_else(|| Self::parse_json(bytes), Ok),
            None => Self::parse_json(bytes),
        }
    }

    fn parse_json(bytes: &[u8]) -> Result<Self, property::Error> {
        header::Json::try_from(bytes)
            .map(Self::json)
            .map_err(|e| property::Error::new("State", property::ValueError::NotValid(e.into())))
    }

    /// Writes the revision and time into the header of a reply.
    pub(crate) fn write_header(&self, extra: &mut Extra) {
        StateStamp {
            state_rev: self.state_rev.clone(),
            timestamp: self.timestamp,
        }
        .write(extra);
    }

    /// The state with the revision and time a reply's header carries.
    ///
    /// # Errors
    ///
    /// [`property::Error`] for a `stateRev` that is no string and a `timestamp` that is
    /// no time.
    pub(crate) fn read_header(mut self, extra: &Extra) -> Result<Self, property::Error> {
        let stamp = StateStamp::read(extra)?;
        self.state_rev = stamp.state_rev.or(self.state_rev);
        self.timestamp = stamp.timestamp.or(self.timestamp);
        Ok(self)
    }

    pub(crate) fn stamped_with(mut self, stamp: StateStamp) -> Self {
        self.state_rev = stamp.state_rev;
        self.timestamp = stamp.timestamp;
        self
    }
}

/// The revision and time a device gives a state (M2-111 §3.2, §3.3).
///
/// They are the `stateRev` and `timestamp` of a reply to Get State and to Set State. See
/// [`StateDevice::stamp`](super::StateDevice::stamp).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::resource::state::{StateRev, StateStamp};
///
/// let rev = Some(StateRev::from("3"));
/// let stamp = StateStamp { state_rev: rev, ..StateStamp::default() };
/// assert_eq!(stamp.timestamp, None);
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct StateStamp {
    /// The device's mark for the content (`stateRev`).
    pub state_rev: Option<StateRev>,
    /// When the device last changed the state (`timestamp`).
    pub timestamp: Option<UnixSeconds>,
}

impl StateStamp {
    pub(crate) fn write(&self, extra: &mut Extra) {
        // Both names are no field of the header types and both values scalars, so an
        // insert cannot be refused.
        if let (Some(state_rev), Some(name)) = (&self.state_rev, PropertyName::new("stateRev")) {
            let _ = extra.insert(name, state_rev.as_str().into());
        }
        if let (Some(t), Some(name)) = (self.timestamp, PropertyName::new("timestamp")) {
            let _ = extra.insert(name, integer_json(t.get()));
        }
    }

    /// The stamp a reply's header carries.
    ///
    /// # Errors
    ///
    /// [`property::Error`] for a `stateRev` that is no string and a `timestamp` that is
    /// no time.
    pub(crate) fn read(extra: &Extra) -> Result<Self, property::Error> {
        let state_rev = match extra.get("stateRev") {
            Some(json) => Some(text(json).map(StateRev::from).ok_or_else(|| {
                property::Error::new(
                    Path::new("State").property("stateRev"),
                    property::ValueError::WrongType(ExpectedJson::String),
                )
            })?),
            None => None,
        };
        let timestamp = match extra.get("timestamp") {
            Some(json) => {
                let place = Path::new("State").property("timestamp");
                let header::Json::Integer(n) = json else {
                    return Err(property::Error::new(
                        place,
                        property::ValueError::WrongType(ExpectedJson::Integer),
                    ));
                };
                // A non-negative i64 is below 2^63, the range of UnixSeconds.
                let raw = u64::try_from(*n).map_err(|source| {
                    property::Error::new(
                        place,
                        property::ValueError::NotValid(InvalidValueError::Width {
                            value: *n,
                            bits: 63,
                            source,
                        }),
                    )
                })?;
                Some(UnixSeconds::masked(raw))
            }
            None => None,
        };
        Ok(Self {
            state_rev,
            timestamp,
        })
    }
}
