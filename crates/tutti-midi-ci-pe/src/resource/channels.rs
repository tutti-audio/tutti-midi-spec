//! The `ChannelList` Resource: the Channels a device is using (M2-105 §4).
//!
//! A *Function Block* is one part of a device that has MIDI Channels of its own. A list entry names
//! one Channel, or a *Cluster*: neighbouring Channels that work together.
//!
//! # Examples
//!
//! Reading a list from its JSON:
//!
//! ```
//! use tutti_midi_ci_pe::header::Json;
//! use tutti_midi_ci_pe::property::Data;
//! use tutti_midi_ci_pe::resource::Defined;
//!
//! let json = Json::try_from(br#"[{"title":"Bass","channel":2}]"#.as_slice()).unwrap();
//! let Data::ChannelList(list) = Data::decode(Defined::ChannelList, &json).unwrap() else {
//!     unreachable!()
//! };
//! assert_eq!(list.as_slice()[0].channel.get(), 2);
//! ```

use crate::header;
use crate::property;
use crate::property::ExpectedJson;
use crate::property::Fields;
use crate::property::ManufacturerSpecific;
use crate::property::integer;
use crate::property::list;
use crate::property::narrowed;
use crate::property::required_text;
use crate::property::text;
use crate::resource::Defined;
use crate::resource::channels;
use crate::resource::links;
use crate::resource::list::EntryList;
use crate::resource::list::ListEntry;
use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;
use tutti_midi1::channel_mode;

mod values;

pub use values::*;

/// Neighbouring Channels that work together, named by the first one (M2-105 Table 10).
///
/// # Examples
///
/// Eight Channels starting at Channel 1:
///
/// ```
/// use tutti_midi_ci_pe::resource::channels::{Channel, Cluster};
///
/// let cluster = Cluster::new(Channel::new(1).unwrap(), Channel::new(8).unwrap());
/// assert!(cluster.contains(Channel::new(8).unwrap()));
/// assert!(!cluster.contains(Channel::new(9).unwrap()));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Cluster {
    /// The lowest Channel of the Cluster (`clusterChannelStart`).
    pub cluster_channel_start: channels::Channel,
    /// How many Channels it has, the first included (`clusterLength`).
    pub cluster_length: channels::Channel,
    /// Its MIDI mode, 1 to 4 (`clusterMidiMode`).
    pub cluster_midi_mode: channel_mode::Mode,
    /// What kind of Cluster it is (`clusterType`).
    pub cluster_type: ClusterType,
}

impl Cluster {
    /// Creates a Cluster of `length` Channels starting at `start`.
    ///
    /// It gets MIDI mode 3 (Omni Off, Poly) and kind `other`, the defaults of M2-105 Table 10.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::channel_mode::Mode;
    /// use tutti_midi_ci_pe::resource::channels::{Channel, Cluster};
    ///
    /// let cluster = Cluster::new(Channel::new(2).unwrap(), Channel::new(3).unwrap());
    /// assert_eq!(cluster.cluster_midi_mode, Mode::OmniOffPoly);
    /// ```
    #[must_use]
    pub fn new(start: channels::Channel, length: channels::Channel) -> Self {
        Self {
            cluster_channel_start: start,
            cluster_length: length,
            cluster_midi_mode: channel_mode::Mode::OmniOffPoly,
            cluster_type: ClusterType::Other,
        }
    }

    /// Returns the highest Channel of the Cluster, or `None` if it would pass Channel 256.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::channels::{Channel, Cluster};
    ///
    /// let ch = |n| Channel::new(n).unwrap();
    /// assert_eq!(Cluster::new(ch(2), ch(3)).last(), Some(ch(4)));
    /// assert_eq!(Cluster::new(ch(250), ch(16)).last(), None);
    /// ```
    #[must_use]
    pub fn last(self) -> Option<channels::Channel> {
        channels::Channel::new(self.cluster_channel_start.get() + self.cluster_length.get() - 1)
    }

    /// Returns whether `channel` is one of the Cluster's Channels.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::channels::{Channel, Cluster};
    ///
    /// let ch = |n| Channel::new(n).unwrap();
    /// let cluster = Cluster::new(ch(5), ch(2));
    /// assert!(cluster.contains(ch(6)));
    /// assert!(!cluster.contains(ch(7)));
    /// ```
    #[must_use]
    pub fn contains(self, channel: channels::Channel) -> bool {
        self.cluster_channel_start <= channel
            && channel.get() < self.cluster_channel_start.get() + self.cluster_length.get()
    }
}

/// Where an entry's Channel sits relative to its Cluster (M2-105 §4.4).
///
/// It decides what the Channel may be. A *Basic Channel* is the one a device listens to for its
/// mode settings. A *Global* or *Manager Channel* controls a whole Cluster from outside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChannelPlacement {
    /// The entry has no Cluster: its Channel is a Basic Channel, which may be a Manager Channel
    /// as well.
    Single,
    /// The Channel starts the Cluster.
    ///
    /// It is the Basic Channel of a Mode 3 or 4 Cluster. No member of a Cluster is a Global or
    /// Manager Channel.
    FirstOfCluster,
    /// The Channel is a member after the first.
    ///
    /// It is not a Global or Manager Channel, nor the Basic Channel of a Mode 3 or 4 Cluster. In
    /// Mode 1 or 2 the Basic Channel may be any member, and the entry sits on it.
    LaterInCluster,
    /// The Channel is not a member.
    ///
    /// It may be the Cluster's Global or Manager Channel, which are never members, or neither.
    OutsideCluster,
}

/// A Cluster that breaks a rule of M2-105 §4.4 or Table 10.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum ClusterRuleError {
    /// The Cluster runs past Channel 256 (Table 10: its start and length count Channels 1 to 256).
    #[error(
        "the Cluster of {} Channels from Channel {} runs past Channel 256",
        .length.get(),
        .start.get()
    )]
    PastLastChannel {
        /// Its `clusterChannelStart`.
        start: channels::Channel,
        /// Its `clusterLength`.
        length: channels::Channel,
    },
    /// A Mode 1 or 2 Cluster is not exactly the 16 Channels of one MIDI Group (§4.4).
    #[error(
        "a Mode 1 or 2 Cluster spans the 16 Channels of one Group, not {} from Channel {}",
        .length.get(),
        .start.get()
    )]
    NotOneGroup {
        /// Its `clusterChannelStart`.
        start: channels::Channel,
        /// Its `clusterLength`.
        length: channels::Channel,
    },
    /// Two entries for one Mode 1 or 2 Group (§4.4).
    #[error("a second entry for the Mode 1 or 2 Cluster that starts at Channel {}", .start.get())]
    GroupListedTwice {
        /// The `clusterChannelStart` of both.
        start: channels::Channel,
    },
}

impl Entry {
    /// Returns where the entry's Channel sits relative to its Cluster (M2-105 §4.4).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::property::Text;
    /// use tutti_midi_ci_pe::resource::channels::{Channel, ChannelPlacement, Cluster, Entry};
    ///
    /// let ch = |n| Channel::new(n).unwrap();
    /// let mut entry = Entry::new(Text::new("Pads").unwrap(), ch(1));
    /// assert_eq!(entry.placement(), ChannelPlacement::Single);
    /// entry.cluster = Some(Cluster::new(ch(2), ch(4)));
    /// assert_eq!(entry.placement(), ChannelPlacement::OutsideCluster);
    /// entry.channel = ch(3);
    /// assert_eq!(entry.placement(), ChannelPlacement::LaterInCluster);
    /// ```
    #[must_use]
    pub fn placement(&self) -> ChannelPlacement {
        match &self.cluster {
            None => ChannelPlacement::Single,
            Some(c) if self.channel == c.cluster_channel_start => ChannelPlacement::FirstOfCluster,
            Some(c) if c.contains(self.channel) => ChannelPlacement::LaterInCluster,
            Some(_) => ChannelPlacement::OutsideCluster,
        }
    }

    /// Returns the entry's Basic Channel (M2-105 §4.4).
    ///
    /// That is `channel` itself with no Cluster or a Mode 1 or 2 Cluster. For a Mode 3 or 4 Cluster
    /// it is the Cluster's first Channel.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::property::Text;
    /// use tutti_midi_ci_pe::resource::channels::{Channel, Cluster, Entry};
    ///
    /// let ch = |n| Channel::new(n).unwrap();
    /// let mut entry = Entry::new(Text::new("Pads").unwrap(), ch(3));
    /// assert_eq!(entry.basic_channel(), ch(3));
    /// entry.cluster = Some(Cluster::new(ch(2), ch(4))); // Mode 3
    /// assert_eq!(entry.basic_channel(), ch(2));
    /// ```
    #[must_use]
    pub fn basic_channel(&self) -> channels::Channel {
        match &self.cluster {
            Some(c) if !c.cluster_midi_mode.is_omni_on() => c.cluster_channel_start,
            _ => self.channel,
        }
    }

    /// Checks the entry's Cluster against the rules that need only this entry (M2-105 §4.4, Table
    /// 10).
    ///
    /// It cannot check what the entry's Channel is used for, because the data does not say. Use
    /// [`placement`](Self::placement) to see what the rules still allow.
    ///
    /// # Errors
    ///
    /// Returns [`ClusterRuleError::PastLastChannel`] if the Cluster runs past Channel 256, and
    /// [`ClusterRuleError::NotOneGroup`] if a Mode 1 or 2 Cluster is not the 16 Channels of one
    /// Group.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::channel_mode::Mode;
    /// use tutti_midi_ci_pe::property::Text;
    /// use tutti_midi_ci_pe::resource::channels::{Channel, Cluster, ClusterRuleError, Entry};
    ///
    /// let ch = |n| Channel::new(n).unwrap();
    /// let mut entry = Entry::new(Text::new("Organ").unwrap(), ch(1));
    /// let mut cluster = Cluster::new(ch(1), ch(8));
    /// cluster.cluster_midi_mode = Mode::OmniOnPoly; // Mode 1
    /// entry.cluster = Some(cluster);
    /// let error = entry.check_cluster().unwrap_err();
    /// assert_eq!(error, ClusterRuleError::NotOneGroup { start: ch(1), length: ch(8) });
    /// ```
    pub fn check_cluster(&self) -> Result<(), ClusterRuleError> {
        let Some(c) = &self.cluster else {
            return Ok(());
        };
        let (start, length) = (c.cluster_channel_start, c.cluster_length);
        if c.last().is_none() {
            return Err(ClusterRuleError::PastLastChannel { start, length });
        }
        let omni_on = c.cluster_midi_mode.is_omni_on();
        if omni_on && !(length.get() == 16 && (start.get() - 1) % 16 == 0) {
            return Err(ClusterRuleError::NotOneGroup { start, length });
        }
        Ok(())
    }
}

/// The Property Data of ChannelList (M2-105 §4.3).
impl EntryList<Entry> {
    /// Checks every entry's Cluster, and that no Mode 1 or 2 Group appears twice (M2-105 §4.4).
    ///
    /// # Errors
    ///
    /// Returns the first [`ClusterRuleError`] found, in the order of the entries.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::channel_mode::Mode;
    /// use tutti_midi_ci_pe::property::Text;
    /// use tutti_midi_ci_pe::resource::channels::{Channel, Cluster, ClusterRuleError, Entry};
    /// use tutti_midi_ci_pe::resource::list::EntryList;
    ///
    /// let ch = |n| Channel::new(n).unwrap();
    /// let mut group = Cluster::new(ch(1), ch(16));
    /// group.cluster_midi_mode = Mode::OmniOnPoly;
    /// let mut entry = Entry::new(Text::new("Organ").unwrap(), ch(1));
    /// entry.cluster = Some(group);
    ///
    /// let list = EntryList::from(vec![entry.clone(), entry]);
    /// assert_eq!(list.check_clusters(), Err(ClusterRuleError::GroupListedTwice { start: ch(1) }));
    /// ```
    pub fn check_clusters(&self) -> Result<(), ClusterRuleError> {
        let mut groups: Vec<channels::Channel> = Vec::new();
        for entry in self {
            entry.check_cluster()?;
            let Some(c) = &entry.cluster else { continue };
            if c.cluster_midi_mode.is_omni_on() {
                if groups.contains(&c.cluster_channel_start) {
                    return Err(ClusterRuleError::GroupListedTwice {
                        start: c.cluster_channel_start,
                    });
                }
                groups.push(c.cluster_channel_start);
            }
        }
        Ok(())
    }
}

/// One Channel, or one Cluster's Channel, in the ChannelList (M2-105 §4.3, Table 10).
///
/// # Examples
///
/// Building an entry and writing it as JSON:
///
/// ```
/// use tutti_midi_ci_pe::property::{Data, Text};
/// use tutti_midi_ci_pe::resource::channels::{Channel, Entry};
/// use tutti_midi_ci_pe::resource::list::EntryList;
///
/// let entry = Entry::new(Text::new("Bass").unwrap(), Channel::new(2).unwrap());
/// let json = Data::ChannelList(EntryList::from(vec![entry])).to_json().unwrap();
/// assert_eq!(json.encode(), br#"[{"title":"Bass","channel":2}]"#);
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The name of the Channel (`title`).
    pub title: property::Text,
    /// The Channel described (`channel`).
    pub channel: channels::Channel,
    /// The name of the Program playing on it (`programTitle`).
    pub program_title: Option<String>,
    /// That Program, as Bank Select and Program Change (`bankPC`).
    pub bank_pc: Option<BankPc>,
    /// The Cluster it goes with.
    pub cluster: Option<Cluster>,
    /// Links to the Channel's Resources, such as `ProgramList` and `ChCtrlList` (§4.5).
    pub links: Vec<links::Link>,
    /// The manufacturer's own properties.
    pub manufacturer_specific: ManufacturerSpecific,
}

impl Entry {
    /// Creates an entry with a title and a Channel and nothing else.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::property::Text;
    /// use tutti_midi_ci_pe::resource::channels::{Channel, Entry};
    ///
    /// let entry = Entry::new(Text::new("Bass").unwrap(), Channel::new(2).unwrap());
    /// assert!(entry.cluster.is_none() && entry.links.is_empty());
    /// ```
    #[must_use]
    pub fn new(title: property::Text, channel: channels::Channel) -> Self {
        Self {
            title,
            channel,
            program_title: None,
            bank_pc: None,
            cluster: None,
            links: Vec::new(),
            manufacturer_specific: ManufacturerSpecific::default(),
        }
    }
}

impl ListEntry for Entry {
    const RESOURCE: Defined = Defined::ChannelList;

    fn wrap(list: EntryList<Self>) -> property::Data {
        property::Data::ChannelList(list)
    }

    fn links(&self) -> &[links::Link] {
        &self.links
    }

    fn to_json(&self) -> header::Json {
        let mut o = header::Object::new();
        o.insert("title", self.title.as_str().into());
        o.insert("channel", i64::from(self.channel.get()).into());
        if let Some(t) = &self.program_title {
            o.insert("programTitle", t.as_str().into());
        }
        if let Some(bank_pc) = self.bank_pc {
            o.insert("bankPC", bank_pc.to_json());
        }
        if let Some(c) = &self.cluster {
            o.insert(
                "clusterChannelStart",
                i64::from(c.cluster_channel_start.get()).into(),
            );
            o.insert("clusterLength", i64::from(c.cluster_length.get()).into());
            if c.cluster_midi_mode != channel_mode::Mode::OmniOffPoly {
                o.insert(
                    "clusterMidiMode",
                    i64::from(c.cluster_midi_mode.number()).into(),
                );
            }
            if c.cluster_type != ClusterType::Other {
                o.insert("clusterType", c.cluster_type.as_str().into());
            }
        }
        if !self.links.is_empty() {
            o.insert(
                "links",
                header::Json::Array(self.links.iter().map(links::Link::to_json).collect()),
            );
        }
        self.manufacturer_specific.write(&mut o);
        header::Json::Object(o)
    }

    fn from_json(json: &header::Json) -> Result<Self, property::Error> {
        let mut f = Fields::new(json, "ChannelList entry")?;
        let title = required_text(&mut f, "title")?;
        let channel = channel(&mut f, "channel")?
            .ok_or_else(|| f.fail("channel", property::ValueError::Missing))?;
        let program_title = f.optional("programTitle", ExpectedJson::String, |j| {
            text(j).map(str::to_owned)
        })?;
        let bank_pc = f.optional("bankPC", ExpectedJson::DataBytes(3), BankPc::from_json)?;
        let start = self::channel(&mut f, "clusterChannelStart")?;
        let length = self::channel(&mut f, "clusterLength")?;
        let mode = f
            .optional("clusterMidiMode", ExpectedJson::Integer, integer)?
            .map(|n| midi_mode(n).map_err(|e| f.invalid("clusterMidiMode", e)))
            .transpose()?;
        let kind = f
            .optional("clusterType", ExpectedJson::String, text)?
            .map(|t| ClusterType::try_from(t).map_err(|e| f.invalid("clusterType", e)))
            .transpose()?;
        let cluster = match (start, length) {
            (Some(start), Some(length)) => Some(Cluster {
                cluster_channel_start: start,
                cluster_length: length,
                cluster_midi_mode: mode.unwrap_or(channel_mode::Mode::OmniOffPoly),
                cluster_type: kind.unwrap_or(ClusterType::Other),
            }),
            (None, None) if mode.is_none() && kind.is_none() => None,
            (None, _) => return Err(f.fail("clusterChannelStart", property::ValueError::Missing)),
            (Some(_), None) => return Err(f.fail("clusterLength", property::ValueError::Missing)),
        };
        let links = list(&mut f, "links", |j| {
            links::Link::from_json(j).map_err(|e| e.fault)
        })?;
        Ok(Self {
            title,
            channel,
            program_title,
            bank_pc,
            cluster,
            links,
            manufacturer_specific: f.finish()?,
        })
    }
}

/// A Channel number property: 1 to 256.
pub(crate) fn channel(
    f: &mut Fields<'_>,
    name: &'static str,
) -> Result<Option<channels::Channel>, property::Error> {
    f.optional(name, ExpectedJson::Integer, integer)?
        .map(|n| narrowed::<u16, channels::Channel>(n).map_err(|e| f.invalid(name, e)))
        .transpose()
}

#[cfg(test)]
mod tests;
