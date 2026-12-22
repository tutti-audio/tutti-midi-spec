//! The Header Data field of a Property Exchange message (M2-103 §7): its three
//! shapes, the closed sets of its enumerated properties, and the reader and
//! writer around them.

use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;
mod json;
mod limits;
mod pairs;
mod partial;
mod tree;
mod value;
mod write;

pub use limits::{
    MediaType, Message, PropertyName, PropertyNameError, ResourceId, ResourceName, SubscribeId,
    TextError,
};
pub use pairs::Pairs;
pub use partial::{JsonPointer, JsonPointerError, PartialError, PartialUpdate, PartialValue};
pub use tree::{Decimal, Json, JsonError, MAX_JSON_DEPTH, Object};
pub use value::{Extra, ExtraError};

use core::num::NonZeroU32;
use core::time::Duration;

use crate::chunk::FlowControl;
use crate::encoding::Mutual;
use crate::status;
use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
use tutti_midi_ci::property_exchange::MAX_HEADER_DATA_LEN;
use tutti_midi_ci::property_exchange::MESSAGE_OVERHEAD;
use tutti_midi_ci::property_exchange::Role;
use write::ObjectWriter;

/// The pagination of a List Resource inquiry (M2-103 §8.6.2): the spec has both
/// properties present or neither.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Page {
    /// The 0-based position of the first object wanted.
    pub offset: u32,
    /// The most objects wanted, at least 1.
    pub limit: NonZeroU32,
}

/// What a message that changes Property Data replaces: a Set Property Data (§10,
/// `setPartial`) or a Subscription update (§11.1, the `full` and `partial` commands).
/// The type parameter `B` holds the update's data: `()` in a header, the decoded Property Data
/// in a received update.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Change<B = ()> {
    /// The whole Property Data.
    Full(B),
    /// The properties a Partial Set or a `partial` update names.
    Partial(B),
}

/// An Inquiry: Get Property Data or Set Property Data header, or the body of a
/// Start Subscription (§7.2, Table 13).
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    /// The Resource the request targets.
    pub resource: ResourceName,
    /// The entry of the Resource, for one that has several (§8.5).
    pub res_id: Option<ResourceId>,
    /// The encoding wanted of a reply, or that of the Property Data sent.
    pub mutual_encoding: Option<Mutual>,
    /// Whether a Get uses Flow Control (`flowControl`; absent is off).
    pub flow_control: FlowControl,
    /// The pagination of a List Resource.
    pub page: Option<Page>,
    /// Whether a Set replaces the whole Property Data or is a Partial Set
    /// (`setPartial`, §10; absent is whole).
    pub set_scope: Change,
    /// The media type of Property Data that is not JSON (§7.5).
    pub media_type: Option<MediaType>,
    /// The properties this type does not name.
    pub extra: Extra,
}

impl Request {
    /// Creates a request for `resource` with no other property.
    #[must_use]
    pub fn new(resource: ResourceName) -> Self {
        Self {
            resource,
            res_id: None,
            mutual_encoding: None,
            flow_control: FlowControl::Off,
            page: None,
            set_scope: Change::Full(()),
            media_type: None,
            extra: Extra::default(),
        }
    }

    fn read(props: &mut Props) -> Result<Self, Error> {
        let resource = props
            .string("resource", ResourceName::new)?
            .ok_or(Error::Missing("resource"))?;
        let offset = props.unsigned("offset")?;
        let limit = props.unsigned("limit")?;
        let page = match (offset, limit) {
            (None, None) => None,
            (Some(offset), Some(limit)) => Some(Page {
                offset,
                limit: NonZeroU32::new(limit).ok_or(Error::InvalidValue("limit"))?,
            }),
            (Some(_), None) => return Err(Error::Missing("limit")),
            (None, Some(_)) => return Err(Error::Missing("offset")),
        };
        Ok(Self {
            resource,
            res_id: props.string("resId", ResourceId::new)?,
            mutual_encoding: props.string("mutualEncoding", Mutual::new)?,
            flow_control: match props.boolean("flowControl")? {
                Some(true) => FlowControl::On,
                Some(false) | None => FlowControl::Off,
            },
            page,
            set_scope: match props.boolean("setPartial")? {
                Some(true) => Change::Partial(()),
                Some(false) | None => Change::Full(()),
            },
            media_type: props.string("mediaType", MediaType::new)?,
            extra: Extra::default(),
        })
    }

    fn write(&self, out: &mut ObjectWriter) {
        out.text("resource", self.resource.as_str());
        if let Some(id) = &self.res_id {
            out.text("resId", id.as_str());
        }
        write_encoding(out, self.mutual_encoding);
        if self.flow_control == FlowControl::On {
            out.boolean("flowControl", true);
        }
        if let Some(page) = self.page {
            out.integer("offset", page.offset.into());
            out.integer("limit", page.limit.get().into());
        }
        if self.set_scope == Change::Partial(()) {
            out.boolean("setPartial", true);
        }
        write_media_type(out, self.media_type.as_ref());
        write_extra(out, &self.extra);
    }
}

/// How long the Initiator keeps Property Data: the whole seconds of a `cacheTime`
/// (§7.4.3, Table 14), so a fraction of a second cannot be written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CacheTime(u32);

impl CacheTime {
    /// Creates a cache time of `secs` whole seconds. 0 means the data may not be cached.
    #[must_use]
    pub const fn from_secs(secs: u32) -> Self {
        Self(secs)
    }

    /// The whole seconds.
    #[must_use]
    pub const fn as_secs(self) -> u32 {
        self.0
    }
}

impl From<CacheTime> for Duration {
    fn from(time: CacheTime) -> Self {
        Self::from_secs(time.0.into())
    }
}

/// A reply to an inquiry or to a Subscription message (§7.3, Table 14).
#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    /// How the inquiry went.
    pub status: status::Code,
    /// Why, in words, when it did not go well.
    pub message: Option<Message>,
    /// The encoding of the Property Data.
    pub mutual_encoding: Option<Mutual>,
    /// How long the Property Data may be cached (§7.4.3).
    pub cache_time: Option<CacheTime>,
    /// The objects a List Resource holds, whatever the pagination (§8.6.2).
    pub total_count: Option<u32>,
    /// The Subscription a reply to Start Subscription assigns (§11.1).
    pub subscribe_id: Option<SubscribeId>,
    /// The media type of Property Data that is not JSON (§7.5).
    pub media_type: Option<MediaType>,
    /// The properties this type does not name.
    pub extra: Extra,
}

impl Reply {
    /// Creates a reply with `status` and no other property.
    #[must_use]
    pub fn new(status: status::Code) -> Self {
        Self {
            status,
            message: None,
            mutual_encoding: None,
            cache_time: None,
            total_count: None,
            subscribe_id: None,
            media_type: None,
            extra: Extra::default(),
        }
    }

    fn read(props: &mut Props) -> Result<Self, Error> {
        let status = props.unsigned("status")?.ok_or(Error::Missing("status"))?;
        Ok(Self {
            status: u16::try_from(status)
                .ok()
                .and_then(status::Code::new)
                .ok_or(Error::InvalidValue("status"))?,
            message: props.string("message", Message::new)?,
            mutual_encoding: props.string("mutualEncoding", Mutual::new)?,
            cache_time: props.unsigned("cacheTime")?.map(CacheTime::from_secs),
            total_count: props.unsigned("totalCount")?,
            subscribe_id: props.string("subscribeId", SubscribeId::new)?,
            media_type: props.string("mediaType", MediaType::new)?,
            extra: Extra::default(),
        })
    }

    fn write(&self, out: &mut ObjectWriter) {
        out.integer("status", self.status.get().into());
        if let Some(message) = &self.message {
            out.text("message", message.as_str());
        }
        write_encoding(out, self.mutual_encoding);
        if let Some(time) = self.cache_time {
            out.integer("cacheTime", time.as_secs().into());
        }
        if let Some(count) = self.total_count {
            out.integer("totalCount", count.into());
        }
        if let Some(id) = &self.subscribe_id {
            out.text("subscribeId", id.as_str());
        }
        write_media_type(out, self.media_type.as_ref());
        write_extra(out, &self.extra);
    }
}

/// The properties of a Subscription update, which `partial` and `full` share (M2-103 §11.1,
/// Table 39).
#[derive(Clone, Debug, PartialEq)]
pub struct Update {
    /// The Subscription the update belongs to.
    pub subscribe_id: SubscribeId,
    /// The encoding of the Property Data.
    pub mutual_encoding: Option<Mutual>,
    /// The media type of Property Data that is not JSON (§7.5).
    pub media_type: Option<MediaType>,
    /// The properties this type does not name.
    pub extra: Extra,
}

/// A Subscription message header (§11.1, Table 39): the `command` property comes
/// first, and it decides which others the message has. The five variants are the table's five
/// commands.
#[derive(Clone, Debug, PartialEq)]
pub enum Subscription {
    /// `start`, from the Initiator: the header is that of a Get, which the
    /// [`Request`] holds, and the Responder assigns the Subscription Id.
    Start(Request),
    /// `partial` (Partial Property Data Update), from the Responder: the Property Data that
    /// follows has the format of a Partial Set Property Data.
    Partial(Update),
    /// `full` (Full Property Data Update), from the Responder: the Property Data that follows is
    /// the whole data, in the format of a Reply to Get Property Data.
    Full(Update),
    /// `notify`, from the Responder: a request that the Initiator get the Property
    /// Data again; no Property Data follows (§11.1, Table 39).
    Notify {
        /// The Subscription the notice belongs to.
        subscribe_id: SubscribeId,
        /// The properties this type does not name.
        extra: Extra,
    },
    /// `end`, from either device; no Property Data follows.
    End {
        /// The Subscription that ends.
        subscribe_id: SubscribeId,
        /// Which device ends it.
        ended_by: Option<Role>,
        /// The properties this type does not name.
        extra: Extra,
    },
}

/// The typed Header Data of a Property Exchange message (M2-103 §7).
///
/// The first property of the JSON object tells the shape: `resource` a
/// request, `status` a reply and `command` a Subscription message (§7.1.1).
#[derive(Clone, Debug, PartialEq)]
pub enum Data {
    /// The header of an Inquiry: Get Property Data or Set Property Data.
    Request(Request),
    /// The header of a Reply to Get, Set or Subscription.
    Reply(Reply),
    /// The header of a Subscription message.
    Subscription(Subscription),
}

/// The error returned when Header Data cannot be read as a header (M2-103 §7).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum Error {
    /// The Header Data is longer than its 14-bit length holds.
    #[error("the header is {len} bytes and a header holds at most {MAX_HEADER_DATA_LEN}")]
    TooLong {
        /// Its length.
        len: usize,
    },
    /// A byte is not 7-bit ASCII; the Header Data escapes such characters
    /// (M2-103 §6.1.1).
    #[error("byte {offset} of the header is not 7-bit ASCII")]
    NotAscii {
        /// The offset of the byte.
        offset: usize,
    },
    /// The text is not a one-line JSON object of number, boolean and string
    /// properties (M2-103 §7.1.1).
    #[error(
        "the header is not a one-line JSON object of number, boolean and string properties (at byte {offset})"
    )]
    Malformed {
        /// The offset where the grammar stopped.
        offset: usize,
    },
    /// A property name is not one (M2-103 §6.1, §7.1.1).
    #[error("{0:?} is not a property name")]
    InvalidName(String),
    /// A property appears twice.
    #[error("the property {0:?} appears twice")]
    Duplicate(String),
    /// The first property is not `resource`, `status` or `command`, or there is none.
    #[error("the first property is not resource, status or command")]
    FirstProperty,
    /// A property the shape requires is missing.
    #[error("the property {0:?} is missing")]
    Missing(&'static str),
    /// A property has a value of the wrong type, or past its limit.
    #[error("the property {0:?} has an invalid value")]
    InvalidValue(&'static str),
    /// A property that belongs to another shape of header.
    #[error("the property {0:?} does not belong in this header")]
    Misplaced(String),
}

/// A header that does not fit the message that carries it (M2-103 §7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("the header is {len} bytes and at most {limit} fit")]
pub struct SizeError {
    /// Its length.
    pub len: usize,
    /// The most that fit.
    pub limit: usize,
}

/// The properties of a header being read, in order, as a set to take from.
struct Props(Vec<(PropertyName, Json)>);

impl Props {
    fn new(members: Vec<json::Member>) -> Result<Self, Error> {
        let mut props: Vec<(PropertyName, Json)> = Vec::with_capacity(members.len());
        for (name, value) in members {
            let name = PropertyName::new(&name).ok_or(Error::InvalidName(name))?;
            if props.iter().any(|(n, _)| *n == name) {
                return Err(Error::Duplicate(name.into()));
            }
            props.push((name, value));
        }
        Ok(Self(props))
    }

    fn take(&mut self, key: &str) -> Option<Json> {
        let at = self.0.iter().position(|(n, _)| n.as_str() == key)?;
        Some(self.0.remove(at).1)
    }

    /// A string property read through `new`.
    fn string<T>(
        &mut self,
        key: &'static str,
        new: impl FnOnce(&str) -> Option<T>,
    ) -> Result<Option<T>, Error> {
        match self.take(key) {
            None => Ok(None),
            Some(Json::String(s)) => new(&s).map(Some).ok_or(Error::InvalidValue(key)),
            Some(_) => Err(Error::InvalidValue(key)),
        }
    }

    /// An integer property of at least 0 that fits 32 bits.
    fn unsigned(&mut self, key: &'static str) -> Result<Option<u32>, Error> {
        match self.take(key) {
            None => Ok(None),
            Some(Json::Integer(n)) => u32::try_from(n)
                .map(Some)
                .map_err(|_| Error::InvalidValue(key)),
            Some(_) => Err(Error::InvalidValue(key)),
        }
    }

    fn boolean(&mut self, key: &'static str) -> Result<Option<bool>, Error> {
        match self.take(key) {
            None => Ok(None),
            Some(Json::Bool(b)) => Ok(Some(b)),
            Some(_) => Err(Error::InvalidValue(key)),
        }
    }

    /// What is left: the extra properties.
    fn extra(self) -> Result<Extra, Error> {
        let mut extra = Extra::default();
        for (name, value) in self.0 {
            // The reader makes scalars of every property, so only a reserved name
            // is refused.
            let misplaced = name.as_str().to_owned();
            extra
                .insert(name, value)
                .map_err(|_| Error::Misplaced(misplaced))?;
        }
        Ok(extra)
    }
}

fn write_encoding(out: &mut ObjectWriter, encoding: Option<Mutual>) {
    if let Some(encoding) = encoding {
        out.text("mutualEncoding", encoding.as_str());
    }
}

fn write_media_type(out: &mut ObjectWriter, media_type: Option<&MediaType>) {
    if let Some(media_type) = media_type {
        out.text("mediaType", media_type.as_str());
    }
}

fn write_extra(out: &mut ObjectWriter, extra: &Extra) {
    for (name, value) in extra.iter() {
        out.value(name.as_str(), value);
    }
}

impl TryFrom<&[u8]> for Data {
    type Error = Error;

    /// Reads the Header Data field `bytes`.
    ///
    /// The reader is strict: ASCII only, no whitespace outside a string, no
    /// duplicate property, and each property within its limit. A property the
    /// spec does not name is kept in the header's [`Extra`]; one that belongs to
    /// another shape of header is an error.
    ///
    /// # Errors
    ///
    /// A [`Error`] naming what broke.
    fn try_from(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() > MAX_HEADER_DATA_LEN {
            return Err(Error::TooLong { len: bytes.len() });
        }
        if let Some(at) = bytes.iter().position(|b| !b.is_ascii()) {
            return Err(Error::NotAscii { offset: at });
        }
        let mut props =
            Props::new(json::object(bytes).map_err(|at| Error::Malformed { offset: at })?)?;
        let first = props.0.first().map(|(n, _)| n.as_str().to_owned());
        match first.as_deref() {
            Some("resource") => {
                let mut request = Request::read(&mut props)?;
                request.extra = props.extra()?;
                Ok(Self::Request(request))
            }
            Some("status") => {
                let mut reply = Reply::read(&mut props)?;
                reply.extra = props.extra()?;
                Ok(Self::Reply(reply))
            }
            Some("command") => Subscription::read(props).map(Self::Subscription),
            _ => Err(Error::FirstProperty),
        }
    }
}

impl Data {
    /// Writes the Header Data field: compact JSON with the first property the
    /// shape requires, and every character outside printable ASCII escaped.
    ///
    /// `max` is the Receivable Maximum SysEx Message Size of the device the
    /// message goes to. A header has no Property Data to chunk (M2-101 §8.3.2),
    /// so it fits when the whole message does: the header and the 24 bytes of the
    /// message around it, `F0` and `F7` counted, are at most `max`. A header
    /// is also at most [`MAX_HEADER_DATA_LEN`].
    ///
    /// # Errors
    ///
    /// [`SizeError`] when it does not fit.
    ///
    /// # Examples
    ///
    /// See the [crate-level example](crate#examples).
    pub fn encode(&self, max: ReceivableMaximumSysExMessageSize) -> Result<Vec<u8>, SizeError> {
        let mut out = ObjectWriter::new();
        match self {
            Self::Request(request) => request.write(&mut out),
            Self::Reply(reply) => reply.write(&mut out),
            Self::Subscription(Subscription::Start(request)) => {
                out.text("command", "start");
                request.write(&mut out);
            }
            Self::Subscription(Subscription::Partial(update)) => {
                out.text("command", "partial");
                update.write(&mut out);
            }
            Self::Subscription(Subscription::Full(update)) => {
                out.text("command", "full");
                update.write(&mut out);
            }
            Self::Subscription(Subscription::Notify {
                subscribe_id,
                extra,
            }) => {
                out.text("command", "notify");
                out.text("subscribeId", subscribe_id.as_str());
                write_extra(&mut out, extra);
            }
            Self::Subscription(Subscription::End {
                subscribe_id,
                ended_by,
                extra,
            }) => {
                out.text("command", "end");
                out.text("subscribeId", subscribe_id.as_str());
                if let Some(ended_by) = ended_by {
                    out.text("endedBy", ended_by.as_str());
                }
                write_extra(&mut out, extra);
            }
        }
        let bytes = out.finish();
        let limit = MAX_HEADER_DATA_LEN.min((max.get() as usize).saturating_sub(MESSAGE_OVERHEAD));
        if bytes.len() > limit {
            return Err(SizeError {
                len: bytes.len(),
                limit,
            });
        }
        Ok(bytes)
    }
}

impl Update {
    fn write(&self, out: &mut ObjectWriter) {
        out.text("subscribeId", self.subscribe_id.as_str());
        write_encoding(out, self.mutual_encoding);
        write_media_type(out, self.media_type.as_ref());
        write_extra(out, &self.extra);
    }

    fn read(mut props: Props) -> Result<Self, Error> {
        Ok(Self {
            subscribe_id: props
                .string("subscribeId", SubscribeId::new)?
                .ok_or(Error::Missing("subscribeId"))?,
            mutual_encoding: props.string("mutualEncoding", Mutual::new)?,
            media_type: props.string("mediaType", MediaType::new)?,
            extra: props.extra()?,
        })
    }
}

impl Subscription {
    fn read(mut props: Props) -> Result<Self, Error> {
        let command = props
            .string("command", |s| Some(s.to_owned()))?
            .ok_or(Error::Missing("command"))?;
        let subscribe_id = |props: &mut Props| {
            props
                .string("subscribeId", SubscribeId::new)?
                .ok_or(Error::Missing("subscribeId"))
        };
        match command.as_str() {
            "start" => {
                let mut request = Request::read(&mut props)?;
                request.extra = props.extra()?;
                Ok(Self::Start(request))
            }
            "partial" => Update::read(props).map(Self::Partial),
            "full" => Update::read(props).map(Self::Full),
            "notify" => Ok(Self::Notify {
                subscribe_id: subscribe_id(&mut props)?,
                extra: props.extra()?,
            }),
            "end" => Ok(Self::End {
                subscribe_id: subscribe_id(&mut props)?,
                ended_by: props.string("endedBy", Role::new)?,
                extra: props.extra()?,
            }),
            _ => Err(Error::InvalidValue("command")),
        }
    }
}

#[cfg(test)]
mod tests;
