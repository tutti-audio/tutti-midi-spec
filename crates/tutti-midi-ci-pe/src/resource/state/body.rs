use super::{StateRev, UnixSeconds, integer_json};

use crate::ExpectedJson;
use crate::data::{Binary, UntypedBody};
use crate::fields::{self, InvalidValueError, Path, text};
use crate::header;
use crate::header::Extra;
use crate::header::{MediaType, PropertyName};

/// The Property Data of State: what a device's state is, as the device gives it
/// (M2-111 §3), with the revision and time its reply carries in its header.
///
/// The body is the device's own: bytes with the media type that names them, or
/// JSON.
#[derive(Clone, Debug, PartialEq)]
pub struct Body {
    pub(super) body: UntypedBody,
    pub(super) state_rev: Option<StateRev>,
    pub(super) timestamp: Option<UnixSeconds>,
}

impl Body {
    /// A state of `bytes` that are no format a media type names:
    /// `application/octet-stream`.
    #[must_use]
    pub fn octet_stream(bytes: Vec<u8>) -> Self {
        Self {
            body: UntypedBody::Binary(Binary::octet_stream(bytes)),
            state_rev: None,
            timestamp: None,
        }
    }

    /// A state of `bytes` of `media_type`, or `None` for `application/json`,
    /// which [`json`](Self::json) holds.
    #[must_use]
    pub fn binary(media_type: MediaType, bytes: Vec<u8>) -> Option<Self> {
        Binary::new(media_type, bytes).map(|binary| Self {
            body: UntypedBody::Binary(binary),
            state_rev: None,
            timestamp: None,
        })
    }

    /// A state that is JSON.
    #[must_use]
    pub fn json(json: header::Json) -> Self {
        Self {
            body: UntypedBody::Json(json),
            state_rev: None,
            timestamp: None,
        }
    }

    /// Sets the revision the device gave.
    #[must_use]
    pub fn with_state_rev(mut self, state_rev: StateRev) -> Self {
        self.state_rev = Some(state_rev);
        self
    }

    /// Sets the time the state was last changed.
    #[must_use]
    pub fn with_timestamp(mut self, timestamp: UnixSeconds) -> Self {
        self.timestamp = Some(timestamp);
        self
    }

    /// Returns the contents of the state.
    #[must_use]
    pub fn body(&self) -> &UntypedBody {
        &self.body
    }

    /// The revision the device gave.
    #[must_use]
    pub fn state_rev(&self) -> Option<&StateRev> {
        self.state_rev.as_ref()
    }

    /// The time the device gave.
    #[must_use]
    pub fn timestamp(&self) -> Option<UnixSeconds> {
        self.timestamp
    }

    /// The body as it is sent before its encoding: the media type, none for JSON,
    /// and the bytes.
    #[must_use]
    pub fn to_wire(&self) -> (Option<MediaType>, Vec<u8>) {
        self.body.to_wire()
    }

    /// The state in `bytes` of `media_type`, none for JSON.
    ///
    /// # Errors
    ///
    /// [`fields::DataError`] for JSON text that is not JSON.
    pub fn from_wire(
        media_type: Option<&MediaType>,
        bytes: &[u8],
    ) -> Result<Self, fields::DataError> {
        match media_type {
            Some(media_type) => Self::binary(media_type.clone(), bytes.to_vec())
                .map_or_else(|| Self::parse_json(bytes), Ok),
            None => Self::parse_json(bytes),
        }
    }

    fn parse_json(bytes: &[u8]) -> Result<Self, fields::DataError> {
        header::Json::try_from(bytes)
            .map(Self::json)
            .map_err(|e| fields::DataError::new("State", fields::ValueError::NotValid(e.into())))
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
    /// [`fields::DataError`] for a `stateRev` that is no string and a `timestamp` that is
    /// no time.
    pub(crate) fn read_header(mut self, extra: &Extra) -> Result<Self, fields::DataError> {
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

/// The revision and time a device gives a state: the `stateRev` and `timestamp` of
/// the header of a reply to Get State and to Set State (M2-111 §3.2, §3.3).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct StateStamp {
    /// The device's mark of the state's content.
    pub state_rev: Option<StateRev>,
    /// When the device last changed the state.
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
    /// [`fields::DataError`] for a `stateRev` that is no string and a `timestamp` that is
    /// no time.
    pub(crate) fn read(extra: &Extra) -> Result<Self, fields::DataError> {
        let state_rev = match extra.get("stateRev") {
            Some(json) => Some(text(json).map(StateRev::from).ok_or_else(|| {
                fields::DataError::new(
                    Path::new("State").property("stateRev"),
                    fields::ValueError::WrongType(ExpectedJson::String),
                )
            })?),
            None => None,
        };
        let timestamp = match extra.get("timestamp") {
            Some(json) => {
                let place = Path::new("State").property("timestamp");
                let header::Json::Integer(n) = json else {
                    return Err(fields::DataError::new(
                        place,
                        fields::ValueError::WrongType(ExpectedJson::Integer),
                    ));
                };
                // A non-negative i64 is below 2^63, the range of UnixSeconds.
                let raw = u64::try_from(*n).map_err(|source| {
                    fields::DataError::new(
                        place,
                        fields::ValueError::NotValid(InvalidValueError::Width {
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
