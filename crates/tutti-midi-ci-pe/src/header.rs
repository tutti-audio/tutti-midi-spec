//! The small JSON header at the start of each Property Exchange message (M2-103 §7).
//!
//! Read one with `Data::try_from`, and write one with [`Data::encode`]. The other types are the
//! values the header's properties take.
//!
//! # Examples
//!
//! Reading the header of a request for a device's information:
//!
//! ```
//! use tutti_midi_ci_pe::header::Data;
//!
//! let header = Data::try_from(&br#"{"resource":"DeviceInfo"}"#[..]).unwrap();
//! let Data::Request(request) = header else {
//!     panic!("a request");
//! };
//! assert_eq!(request.resource.as_str(), "DeviceInfo");
//! ```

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

/// Which part of a long list a Get asks for (M2-103 §8.6.2).
///
/// A *Resource* is one named thing that can be read or set, and some are lists. The spec has both
/// numbers present or neither, so they are one type.
///
/// # Examples
///
/// Asking for the first ten programs of a list:
///
/// ```
/// use core::num::NonZeroU32;
/// use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
/// use tutti_midi_ci_pe::header::{Data, Page, Request, ResourceName};
///
/// let mut request = Request::new(ResourceName::new("ProgramList").unwrap());
/// request.page = Some(Page { offset: 0, limit: NonZeroU32::new(10).unwrap() });
///
/// let max = ReceivableMaximumSysExMessageSize::new(512).unwrap();
/// let bytes = Data::Request(request).encode(max).unwrap();
/// assert_eq!(bytes, br#"{"resource":"ProgramList","offset":0,"limit":10}"#);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Page {
    /// The 0-based position of the first entry wanted.
    pub offset: u32,
    /// The most entries wanted, at least 1.
    pub limit: NonZeroU32,
}

/// Whether a change replaces all of a Resource's data or only parts of it.
///
/// It applies to a Set Property Data (M2-103 §10, `setPartial`) and to a Subscription update
/// (§11.1, the `full` and `partial` commands). `B` is the data that comes with it: `()` in a
/// header, the decoded data in an update you receive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Change<B = ()> {
    /// All of the data is replaced.
    Full(B),
    /// Only the properties the change names are replaced.
    Partial(B),
}

/// The header of a Get, a Set or a new Subscription (M2-103 §7.2, Table 13).
///
/// The device that asks, the *Initiator*, writes it. Each field is one JSON property.
///
/// # Examples
///
/// Writing a request, then reading it back:
///
/// ```
/// use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
/// use tutti_midi_ci_pe::header::{Data, Request, ResourceId, ResourceName};
///
/// // "Give me program list entry `bank_a`."
/// let mut request = Request::new(ResourceName::new("ProgramList").unwrap());
/// request.res_id = ResourceId::new("bank_a");
///
/// let max = ReceivableMaximumSysExMessageSize::new(512).unwrap();
/// let bytes = Data::Request(request.clone()).encode(max).unwrap();
/// assert_eq!(bytes, br#"{"resource":"ProgramList","resId":"bank_a"}"#);
/// assert_eq!(Data::try_from(bytes.as_slice()), Ok(Data::Request(request)));
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    /// Which Resource (`resource`).
    pub resource: ResourceName,
    /// Which entry, for a Resource that has several (`resId`, M2-103 §8.5).
    pub res_id: Option<ResourceId>,
    /// The encoding wanted in the reply, or used by the data sent (`mutualEncoding`).
    pub mutual_encoding: Option<Mutual>,
    /// Whether a Get acknowledges each piece (`flowControl`; absent means off).
    pub flow_control: FlowControl,
    /// Which part of a list (`offset` and `limit`).
    pub page: Option<Page>,
    /// Whether a Set replaces all the data or some of it (`setPartial`, M2-103 §10; absent means
    /// all).
    pub set_scope: Change,
    /// The type of data that is not JSON (`mediaType`, M2-103 §7.5).
    pub media_type: Option<MediaType>,
    /// Properties this type has no field for.
    pub extra: Extra,
}

impl Request {
    /// Creates a request for `resource` with no other property.
    ///
    /// # Examples
    ///
    /// Every optional property starts absent:
    ///
    /// ```
    /// use tutti_midi_ci_pe::chunk::FlowControl;
    /// use tutti_midi_ci_pe::header::{Request, ResourceName};
    ///
    /// let request = Request::new(ResourceName::new("DeviceInfo").unwrap());
    /// assert_eq!(request.res_id, None);
    /// assert_eq!(request.flow_control, FlowControl::Off);
    /// ```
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

/// How long a reply may be reused without asking again, in whole seconds (M2-103 §7.4.3, Table 14).
///
/// A fraction of a second cannot be written. See [`cache`](crate::cache).
///
/// # Examples
///
/// Turning a `cacheTime` into a [`Duration`]:
///
/// ```
/// use core::time::Duration;
/// use tutti_midi_ci_pe::header::CacheTime;
///
/// let minute = CacheTime::from_secs(60);
/// assert_eq!(Duration::from(minute), Duration::from_secs(60));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CacheTime(u32);

impl CacheTime {
    /// Creates a cache time of `secs` whole seconds.
    ///
    /// 0 means the data may not be reused.
    ///
    /// # Examples
    ///
    /// A reply that must not be reused:
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::CacheTime;
    ///
    /// assert_eq!(CacheTime::from_secs(0).as_secs(), 0);
    /// ```
    #[must_use]
    pub const fn from_secs(secs: u32) -> Self {
        Self(secs)
    }

    /// Returns the number of seconds.
    ///
    /// See [`CacheTime::from_secs`](Self::from_secs) for an example.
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

/// The header of an answer to a Get, a Set or a Subscription (M2-103 §7.3, Table 14).
///
/// The device that answers, the *Responder*, writes it.
///
/// # Examples
///
/// A "not found" answer with a reason:
///
/// ```
/// use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
/// use tutti_midi_ci_pe::header::{Data, Message, Reply};
/// use tutti_midi_ci_pe::status::Code;
///
/// let mut reply = Reply::new(Code::ResourceNotFound);
/// reply.message = Message::new("no such list");
///
/// let max = ReceivableMaximumSysExMessageSize::new(512).unwrap();
/// let bytes = Data::Reply(reply).encode(max).unwrap();
/// assert_eq!(bytes, br#"{"status":404,"message":"no such list"}"#);
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    /// How the request went (`status`).
    pub status: status::Code,
    /// Why, in words, when it did not go well (`message`).
    pub message: Option<Message>,
    /// The encoding of the data (`mutualEncoding`).
    pub mutual_encoding: Option<Mutual>,
    /// How long the data may be reused (`cacheTime`, M2-103 §7.4.3).
    pub cache_time: Option<CacheTime>,
    /// How many entries the whole list has, whichever part was asked for (`totalCount`, M2-103
    /// §8.6.2).
    pub total_count: Option<u32>,
    /// The id given to a new Subscription (`subscribeId`, M2-103 §11.1).
    pub subscribe_id: Option<SubscribeId>,
    /// The type of data that is not JSON (`mediaType`, M2-103 §7.5).
    pub media_type: Option<MediaType>,
    /// Properties this type has no field for.
    pub extra: Extra,
}

impl Reply {
    /// Creates a reply with `status` and no other property.
    ///
    /// # Examples
    ///
    /// A plain success:
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::Reply;
    /// use tutti_midi_ci_pe::status::Code;
    ///
    /// let reply = Reply::new(Code::Ok);
    /// assert_eq!(reply.status.get(), 200);
    /// assert_eq!(reply.message, None);
    /// ```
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

/// What a `full` or `partial` Subscription update says about its data (M2-103 §11.1, Table 39).
///
/// # Examples
///
/// Reading the header of a `full` update:
///
/// ```
/// use tutti_midi_ci_pe::header::{Data, Subscription};
///
/// let header = Data::try_from(&br#"{"command":"full","subscribeId":"sub1"}"#[..]).unwrap();
/// let Data::Subscription(Subscription::Full(update)) = header else {
///     panic!("a full update");
/// };
/// assert_eq!(update.subscribe_id.as_str(), "sub1");
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Update {
    /// Which Subscription (`subscribeId`).
    pub subscribe_id: SubscribeId,
    /// The encoding of the data (`mutualEncoding`).
    pub mutual_encoding: Option<Mutual>,
    /// The type of data that is not JSON (`mediaType`, M2-103 §7.5).
    pub media_type: Option<MediaType>,
    /// Properties this type has no field for.
    pub extra: Extra,
}

/// The header of a Subscription message (M2-103 §11.1, Table 39).
///
/// A *Subscription* asks the Responder to say when a Resource changes. The `command` property
/// comes first and picks the variant, one of the table's five commands.
///
/// # Examples
///
/// Reading the message that ends a Subscription:
///
/// ```
/// use tutti_midi_ci_pe::header::{Data, Subscription};
///
/// let bytes = br#"{"command":"end","subscribeId":"sub1"}"#;
/// let header = Data::try_from(&bytes[..]).unwrap();
/// assert!(matches!(
///     header,
///     Data::Subscription(Subscription::End { ended_by: None, .. })
/// ));
/// ```
#[derive(Clone, Debug, PartialEq)]
pub enum Subscription {
    /// `start`, from the Initiator: asks to be told of changes.
    ///
    /// The rest of the header is that of a Get. The Responder picks the Subscription Id.
    Start(Request),
    /// `partial`, from the Responder: the data that follows changes some properties, as a Partial
    /// Set does.
    Partial(Update),
    /// `full`, from the Responder: the data that follows is all of it, as in a reply to a Get.
    Full(Update),
    /// `notify`, from the Responder: "get the data again".
    ///
    /// No data follows (M2-103 §11.1, Table 39).
    Notify {
        /// Which Subscription (`subscribeId`).
        subscribe_id: SubscribeId,
        /// Properties this type has no field for.
        extra: Extra,
    },
    /// `end`, from either device: the Subscription is over. No data follows.
    End {
        /// Which Subscription ends (`subscribeId`).
        subscribe_id: SubscribeId,
        /// Which device ends it (`endedBy`).
        ended_by: Option<Role>,
        /// Properties this type has no field for.
        extra: Extra,
    },
}

/// The small JSON header each Property Exchange message starts with (M2-103 §7).
///
/// Its first property tells the kind (M2-103 §7.1.1). `resource` means a request, `status` a
/// reply and `command` a Subscription message.
///
/// # Examples
///
/// Reading bytes that arrived, then writing them again:
///
/// ```
/// use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
/// use tutti_midi_ci_pe::header::Data;
///
/// let bytes = br#"{"status":200,"totalCount":128}"#;
/// let header = Data::try_from(&bytes[..]).unwrap();
/// let Data::Reply(ref reply) = header else {
///     panic!("a reply");
/// };
/// assert_eq!(reply.total_count, Some(128));
///
/// let max = ReceivableMaximumSysExMessageSize::new(512).unwrap();
/// assert_eq!(header.encode(max).unwrap(), bytes);
/// ```
#[derive(Clone, Debug, PartialEq)]
pub enum Data {
    /// A Get or a Set.
    Request(Request),
    /// An answer to a Get, a Set or a Subscription message.
    Reply(Reply),
    /// A Subscription message.
    Subscription(Subscription),
}

/// Why bytes could not be read as a header (M2-103 §7).
///
/// # Examples
///
/// The first property must be `resource`, `status` or `command`:
///
/// ```
/// use tutti_midi_ci_pe::header::{Data, Error};
///
/// let read = Data::try_from(&br#"{"offset":0}"#[..]);
/// assert_eq!(read, Err(Error::FirstProperty));
///
/// // A list position needs both numbers.
/// let read = Data::try_from(&br#"{"resource":"ProgramList","offset":0}"#[..]);
/// assert_eq!(read, Err(Error::Missing("limit")));
/// ```
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum Error {
    /// The header is longer than a message can carry, 16383 bytes.
    #[error("the header is {len} bytes and a header holds at most {MAX_HEADER_DATA_LEN}")]
    TooLong {
        /// Its length.
        len: usize,
    },
    /// A byte is not 7-bit ASCII. Other characters are written as escapes (M2-103 §6.1.1).
    #[error("byte {offset} of the header is not 7-bit ASCII")]
    NotAscii {
        /// Where the byte is.
        offset: usize,
    },
    /// The text is not a one-line JSON object of numbers, booleans and strings (M2-103 §7.1.1).
    #[error(
        "the header is not a one-line JSON object of number, boolean and string properties (at byte {offset})"
    )]
    Malformed {
        /// Where the text stopped making sense.
        offset: usize,
    },
    /// A property name breaks the naming rules (M2-103 §6.1, §7.1.1).
    #[error("{0:?} is not a property name")]
    InvalidName(String),
    /// A property appears twice.
    #[error("the property {0:?} appears twice")]
    Duplicate(String),
    /// The first property is not `resource`, `status` or `command`, or there is none.
    #[error("the first property is not resource, status or command")]
    FirstProperty,
    /// A property this kind of header needs is missing.
    #[error("the property {0:?} is missing")]
    Missing(&'static str),
    /// A property has a value of the wrong type, or beyond its limit.
    #[error("the property {0:?} has an invalid value")]
    InvalidValue(&'static str),
    /// A property that belongs to another kind of header.
    #[error("the property {0:?} does not belong in this header")]
    Misplaced(String),
}

/// The header is too long for the message that would carry it (M2-103 §7).
///
/// # Examples
///
/// A device that accepts 128 bytes leaves 104 for the header:
///
/// ```
/// use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
/// use tutti_midi_ci_pe::header::{Data, Message, Reply};
/// use tutti_midi_ci_pe::status::Code;
///
/// let mut reply = Reply::new(Code::BadRequest);
/// reply.message = Message::new(&"x".repeat(200));
///
/// let small = ReceivableMaximumSysExMessageSize::new(128).unwrap();
/// let error = Data::Reply(reply).encode(small).unwrap_err();
/// assert_eq!(error.limit, 104);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("the header is {len} bytes and at most {limit} fit")]
pub struct SizeError {
    /// The header's length.
    pub len: usize,
    /// The most that fits.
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

    /// Reads a header from the bytes of a message.
    ///
    /// The reading is strict: ASCII only, no space outside a string and no repeated property. Each
    /// property must be within its limit.
    ///
    /// A property the spec does not name is kept in [`Extra`]. One that belongs to another kind of
    /// header is an error.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] that names what broke.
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
    /// Writes the header as the bytes a message carries.
    ///
    /// The JSON is compact, begins with the property that tells its kind, and escapes every
    /// character outside printable ASCII.
    ///
    /// `max` is the largest message the receiving device accepts. A header cannot be split
    /// (M2-101 §8.3.2), so the header and the 24 bytes around it must fit, `F0` and `F7` counted.
    /// A header is also at most [`MAX_HEADER_DATA_LEN`] bytes.
    ///
    /// # Errors
    ///
    /// Returns [`SizeError`] if the header does not fit.
    ///
    /// # Examples
    ///
    /// Writing a Subscription notice:
    ///
    /// ```
    /// use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// use tutti_midi_ci_pe::header::{Data, Extra, SubscribeId, Subscription};
    ///
    /// let notice = Data::Subscription(Subscription::Notify {
    ///     subscribe_id: SubscribeId::new("sub1").unwrap(),
    ///     extra: Extra::default(),
    /// });
    /// let max = ReceivableMaximumSysExMessageSize::new(128).unwrap();
    /// let bytes = notice.encode(max).unwrap();
    /// assert_eq!(bytes, br#"{"command":"notify","subscribeId":"sub1"}"#);
    /// ```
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
