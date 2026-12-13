use super::{StateRev, UnixSeconds, integer_json};

use crate::ExpectedJson;
use crate::data::{OpaqueBody, PeBinary};
use crate::fields::{InvalidValueError, PeDataError, PeDataValueError, Place, text};
use crate::header::PeExtra;
use crate::header::PeJson;
use crate::header::{MediaType, PropertyName};

/// The Property Data of State: what a device's state is, as the device gives it
/// (M2-111 §3), with the revision and time its reply carries in its header.
///
/// The body is the device's own: bytes with the media type that names them, or
/// JSON.
#[derive(Clone, Debug, PartialEq)]
pub struct PeState {
    pub(super) body: OpaqueBody,
    pub(super) rev: Option<StateRev>,
    pub(super) timestamp: Option<UnixSeconds>,
}

impl PeState {
    /// A state of `bytes` that are no format a media type names:
    /// `application/octet-stream`.
    #[must_use]
    pub fn octet_stream(bytes: Vec<u8>) -> Self {
        Self {
            body: OpaqueBody::Binary(PeBinary::octet_stream(bytes)),
            rev: None,
            timestamp: None,
        }
    }

    /// A state of `bytes` of `media_type`, or `None` for `application/json`,
    /// which [`json`](Self::json) holds.
    #[must_use]
    pub fn binary(media_type: MediaType, bytes: Vec<u8>) -> Option<Self> {
        PeBinary::new(media_type, bytes).map(|binary| Self {
            body: OpaqueBody::Binary(binary),
            rev: None,
            timestamp: None,
        })
    }

    /// A state that is JSON.
    #[must_use]
    pub fn json(json: PeJson) -> Self {
        Self {
            body: OpaqueBody::Json(json),
            rev: None,
            timestamp: None,
        }
    }

    /// The state with its revision.
    #[must_use]
    pub fn revised(mut self, rev: StateRev) -> Self {
        self.rev = Some(rev);
        self
    }

    /// The state with the time it was last changed.
    #[must_use]
    pub fn stamped(mut self, timestamp: UnixSeconds) -> Self {
        self.timestamp = Some(timestamp);
        self
    }

    /// The body.
    #[must_use]
    pub fn body(&self) -> &OpaqueBody {
        &self.body
    }

    /// The revision the device gave.
    #[must_use]
    pub fn rev(&self) -> Option<&StateRev> {
        self.rev.as_ref()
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
    /// [`PeDataError`] for JSON text that is not JSON.
    pub fn from_wire(media_type: Option<&MediaType>, bytes: &[u8]) -> Result<Self, PeDataError> {
        match media_type {
            Some(media_type) => Self::binary(media_type.clone(), bytes.to_vec())
                .map_or_else(|| Self::parse_json(bytes), Ok),
            None => Self::parse_json(bytes),
        }
    }

    fn parse_json(bytes: &[u8]) -> Result<Self, PeDataError> {
        PeJson::try_from(bytes)
            .map(Self::json)
            .map_err(|e| PeDataError::new("State", PeDataValueError::NotValid(e.into())))
    }

    /// Writes the revision and time into the header of a reply.
    pub(crate) fn write_header(&self, extra: &mut PeExtra) {
        StateStamp {
            rev: self.rev.clone(),
            timestamp: self.timestamp,
        }
        .write(extra);
    }

    /// The state with the revision and time a reply's header carries.
    ///
    /// # Errors
    ///
    /// [`PeDataError`] for a `stateRev` that is no string and a `timestamp` that is
    /// no time.
    pub(crate) fn read_header(mut self, extra: &PeExtra) -> Result<Self, PeDataError> {
        let stamp = StateStamp::read(extra)?;
        self.rev = stamp.rev.or(self.rev);
        self.timestamp = stamp.timestamp.or(self.timestamp);
        Ok(self)
    }

    pub(crate) fn stamped_with(mut self, stamp: StateStamp) -> Self {
        self.rev = stamp.rev;
        self.timestamp = stamp.timestamp;
        self
    }
}

/// The revision and time a device gives a state: the `stateRev` and `timestamp` of
/// the header of a reply to Get State and to Set State (M2-111 §3.2, §3.3).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct StateStamp {
    /// The device's mark of the state's content.
    pub rev: Option<StateRev>,
    /// When the device last changed the state.
    pub timestamp: Option<UnixSeconds>,
}

impl StateStamp {
    pub(crate) fn write(&self, extra: &mut PeExtra) {
        // Both names are no field of the header types and both values scalars, so an
        // insert cannot be refused.
        if let (Some(rev), Some(name)) = (&self.rev, PropertyName::new("stateRev")) {
            let _ = extra.insert(name, rev.as_str().into());
        }
        if let (Some(t), Some(name)) = (self.timestamp, PropertyName::new("timestamp")) {
            let _ = extra.insert(name, integer_json(t.get()));
        }
    }

    /// The stamp a reply's header carries.
    ///
    /// # Errors
    ///
    /// [`PeDataError`] for a `stateRev` that is no string and a `timestamp` that is
    /// no time.
    pub(crate) fn read(extra: &PeExtra) -> Result<Self, PeDataError> {
        let rev = match extra.get("stateRev") {
            Some(json) => Some(text(json).map(StateRev::from).ok_or_else(|| {
                PeDataError::new(
                    Place::of("State").property("stateRev"),
                    PeDataValueError::WrongType(ExpectedJson::String),
                )
            })?),
            None => None,
        };
        let timestamp = match extra.get("timestamp") {
            Some(json) => {
                let place = Place::of("State").property("timestamp");
                let PeJson::Integer(n) = json else {
                    return Err(PeDataError::new(
                        place,
                        PeDataValueError::WrongType(ExpectedJson::Integer),
                    ));
                };
                // A non-negative i64 is below 2^63, the range of UnixSeconds.
                let raw = u64::try_from(*n).map_err(|source| {
                    PeDataError::new(
                        place,
                        PeDataValueError::NotValid(InvalidValueError::Width {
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
        Ok(Self { rev, timestamp })
    }
}
