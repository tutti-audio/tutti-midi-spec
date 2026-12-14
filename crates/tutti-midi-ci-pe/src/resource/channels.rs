//! The Property Data of the ChannelList Resource, which lists the Channels in use across a device
//! or a Function Block (M2-105 section 4).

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
use tutti_midi1::channel_mode;

mod values;

pub use values::*;

/// A Cluster of Channels, described by the Channel it starts on (M2-105 Table 10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Cluster {
    /// The lowest Channel of the Cluster (`clusterChannelStart`).
    pub cluster_channel_start: channels::Channel,
    /// How many Channels there are in it, the first included (`clusterLength`).
    pub cluster_length: channels::Channel,
    /// Its MIDI mode (`clusterMidiMode`).
    pub cluster_midi_mode: channel_mode::Mode,
    /// Its kind (`clusterType`).
    pub cluster_type: ClusterType,
}

impl Cluster {
    /// Creates a Cluster starting at `start` with `length` Channels, in MIDI mode 3 and of kind
    /// `other` (the defaults of M2-105 Table 10).
    #[must_use]
    pub fn new(start: channels::Channel, length: channels::Channel) -> Self {
        Self {
            cluster_channel_start: start,
            cluster_length: length,
            cluster_midi_mode: channel_mode::Mode::OmniOffPoly,
            cluster_type: ClusterType::Other,
        }
    }

    /// The highest Channel of the Cluster, or `None` when its length runs it past
    /// Channel 256.
    #[must_use]
    pub fn last(self) -> Option<channels::Channel> {
        channels::Channel::new(self.cluster_channel_start.get() + self.cluster_length.get() - 1)
    }

    /// Whether `channel` is a member of the Cluster.
    #[must_use]
    pub fn contains(self, channel: channels::Channel) -> bool {
        self.cluster_channel_start <= channel
            && channel.get() < self.cluster_channel_start.get() + self.cluster_length.get()
    }
}

/// Where the `channel` of a ChannelList entry stands against the entry's Cluster, and
/// so what the Channel may be (M2-105 §4.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChannelPlacement {
    /// The entry has no Cluster: the Channel is a Basic Channel, or both a Basic
    /// Channel and a Manager Channel.
    Single,
    /// The Channel is the first of the Cluster: the Basic Channel of a Mode 3 or 4
    /// Cluster is this one. A member of the Cluster is neither a Global nor a Manager
    /// Channel.
    FirstOfCluster,
    /// The Channel is a member of the Cluster after the first: not the Basic Channel
    /// of a Mode 3 or 4 Cluster and not a Global or Manager Channel. The entry of a
    /// Mode 1 or 2 Cluster is on its Basic Channel, which may be any of its members.
    LaterInCluster,
    /// The Channel is no member of the Cluster: it may be a Global Channel or a Manager
    /// Channel, which are never members of the Cluster they go with, or none of these.
    OutsideCluster,
}

/// A ChannelList entry whose Cluster breaks a rule of M2-105 §4.4 or Table 10.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ClusterRuleError {
    /// The Cluster runs past Channel 256 (Table 10: `clusterChannelStart` and
    /// `clusterLength` are Channels of the Function Block, 1 to 256).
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
    /// A Mode 1 or Mode 2 device declares a Cluster that is not the 16 Channels of one
    /// Group (§4.4).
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
    /// A Mode 1 or Mode 2 device declares two entries for one Group (§4.4).
    #[error("a second entry for the Mode 1 or 2 Cluster that starts at Channel {}", .start.get())]
    GroupListedTwice {
        /// The `clusterChannelStart` of both.
        start: channels::Channel,
    },
}

impl Entry {
    /// Where the entry's `channel` stands against its Cluster (M2-105 §4.4).
    #[must_use]
    pub fn placement(&self) -> ChannelPlacement {
        match &self.cluster {
            None => ChannelPlacement::Single,
            Some(c) if self.channel == c.cluster_channel_start => ChannelPlacement::FirstOfCluster,
            Some(c) if c.contains(self.channel) => ChannelPlacement::LaterInCluster,
            Some(_) => ChannelPlacement::OutsideCluster,
        }
    }

    /// Returns the entry's Basic Channel (M2-105 section 4.4): `channel` itself when the entry has no
    /// Cluster or a Mode 1 or 2 Cluster, and the first Channel of the Cluster for a Mode 3 or 4 Cluster.
    #[must_use]
    pub fn basic_channel(&self) -> channels::Channel {
        match &self.cluster {
            Some(c)
                if matches!(
                    c.cluster_midi_mode,
                    channel_mode::Mode::OmniOffPoly | channel_mode::Mode::OmniOffMono
                ) =>
            {
                c.cluster_channel_start
            }
            _ => self.channel,
        }
    }

    /// Checks the Cluster of the entry against the rules that hold for it alone
    /// (M2-105 §4.4, Table 10). Whether the `channel` is a Basic, Global or Manager
    /// Channel is not declared, so [`placement`](Self::placement) is what the rules
    /// leave to say.
    ///
    /// # Errors
    ///
    /// [`ClusterRuleError::PastLastChannel`] for a Cluster that runs past Channel 256,
    /// and [`ClusterRuleError::NotOneGroup`] for a Mode 1 or 2 Cluster that is not the 16
    /// Channels of one Group.
    pub fn check_cluster(&self) -> Result<(), ClusterRuleError> {
        let Some(c) = &self.cluster else {
            return Ok(());
        };
        let (start, length) = (c.cluster_channel_start, c.cluster_length);
        if c.last().is_none() {
            return Err(ClusterRuleError::PastLastChannel { start, length });
        }
        let omni_on = matches!(
            c.cluster_midi_mode,
            channel_mode::Mode::OmniOnPoly | channel_mode::Mode::OmniOnMono
        );
        if omni_on && !(length.get() == 16 && (start.get() - 1) % 16 == 0) {
            return Err(ClusterRuleError::NotOneGroup { start, length });
        }
        Ok(())
    }
}

/// The Property Data of ChannelList (M2-105 §4.3).
impl EntryList<Entry> {
    /// Checks every entry's Cluster ([`Entry::check_cluster`]) and that a Mode 1
    /// or 2 Group has a single entry (M2-105 §4.4).
    ///
    /// # Errors
    ///
    /// The first [`ClusterRuleError`] found, in the order of the entries.
    pub fn check_clusters(&self) -> Result<(), ClusterRuleError> {
        let mut groups: Vec<channels::Channel> = Vec::new();
        for entry in self {
            entry.check_cluster()?;
            let Some(c) = &entry.cluster else { continue };
            if matches!(
                c.cluster_midi_mode,
                channel_mode::Mode::OmniOnPoly | channel_mode::Mode::OmniOnMono
            ) {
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

/// One Channel, or the Channel of a Cluster, of the ChannelList (M2-105 §4.3, Table 10).
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The name of the Channel.
    pub title: property::Text,
    /// The Channel described.
    pub channel: channels::Channel,
    /// The name of the Program active on it.
    pub program_title: Option<String>,
    /// The Program active on it, as Bank Select and Program Change.
    pub bank_pc: Option<BankPc>,
    /// The Cluster it belongs to.
    pub cluster: Option<Cluster>,
    /// Links to the Resources of the Channel, ProgramList and ChCtrlList
    /// among them (§4.5).
    pub links: Vec<links::Link>,
    /// The manufacturer-specific properties.
    pub manufacturer_specific: ManufacturerSpecific,
}

impl Entry {
    /// Creates an entry for `channel` with a title and nothing else.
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
