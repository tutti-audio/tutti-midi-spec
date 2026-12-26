//! [`Initiator`]: asks another device which Profiles it has, and turns them on or off.
//!
//! A *Profile* is an agreed way of behaving, such as "I act as a drawbar organ", with a meaning for
//! each controller. A *Channel* is one of the 16 separate streams on a MIDI connection, and a
//! Profile can be on at one Channel, a whole Group or the whole Function Block.
//!
//! Make one [`Initiator`] for each device that Discovery finds
//! ([`device::Event::Discovered`](crate::device::Event::Discovered)). Pass it every message that
//! arrives on that connection, and send every [`Action::Send`] it gives. It sends nothing and
//! reads no clock. Drop it when the device is
//! [lost](crate::device::Event::Invalidated) or your own MUID changes.
//!
//! A message carries no Group, so note which Group each device is on yourself.
//!
//! # Which Profiles it has
//!
//! The question goes to the Function Block (`0x7F`) and asks for every Profile. The device
//! sends one Reply for each address with Profiles: Channels first, then the Group (`0x7E`). It
//! ends with a Reply on `0x7F`, which may be empty, to say there is no more (M2-102 §2.4).
//!
//! Only then is the [`Table`] complete, and addresses that did not answer are dropped from it.
//! No spec gives a time limit. After `reply_timeout` the table keeps what arrived and drops
//! nothing, since the list may not be whole.
//!
//! The device may report changes at any time: added (§7.4), removed (§7.5), turned on (§7.10)
//! or off (§7.11). A report about a Profile the table lacks adds it.
//!
//! # Turning a Profile on or off
//!
//! A request ends on the Enabled or Disabled report for that Profile at that address, whatever
//! state it gives: a device that cannot comply reports the state it kept (M2-102 §2.6, §2.7). It
//! also ends on a NAK naming that Profile (§5.11.3) or on the time limit. A report about another
//! Profile (M2-102 §2.8) changes the table but ends nothing. A question about a detail ends on
//! the reply for that Profile and detail, on a NAK or on the time limit.
//!
//! A device may ask for more time with an ACK of status `0x10`, worth 0 to 12.7 s (§5.10).
//! It is matched by its kind of question and address. For a request about one Profile it is
//! matched by the Profile Id in its detail bytes (§5.10.3), or zeroes. Each one adds to the time
//! left (M2-103 §12.2.1). Any other ACK, `0x00` included, ends nothing.
//!
//! Replies, refusals and ACKs from another device, or addressed to another, are ignored.
//! Profile Specific Data is handed to you as [`Event::SpecificData`].
//!
//! See M2-101 §7 and M2-102 §2.

use super::details::InquiryTarget;
use super::{Lists, id};
use crate::handshake::Handshake;
use crate::header::{self, DeviceId, Header, Muid};
use crate::link::Link;
use crate::management::{self, InquiryError, StatusMessage};
use crate::message::{self, Decoded};
use crate::seven_bit::SevenBitData;
use crate::timeout::{self, earlier, has_passed};
use crate::{Action, ack, nak, profile_configuration};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;
use core::iter;
use core::time::Duration;
use tutti_midi1::data_types::U28;
use tutti_midi1::{U7, U14};
use tutti_ump::Instant;
use tutti_ump::function_block::MidiCiVersion;

/// A request that is waiting for its answer. [`Event::Resolved`] names it.
///
/// See M2-101 §7.8, §7.9 and §7.6 (Set Profile On, Set Profile Off, Profile Details Inquiry).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Request {
    /// Turn a Profile on.
    SetProfileOn {
        /// Where, and how many Channels to give it.
        destination: profile_configuration::Destination,
        /// Which Profile.
        profile: id::Id,
    },
    /// Turn a Profile off.
    SetProfileOff {
        /// The Channel, Group or Function Block.
        device_id: DeviceId,
        /// Which Profile.
        profile: id::Id,
    },
    /// Ask for one detail of a Profile.
    ProfileDetailsInquiry {
        /// The Channel, Group or Function Block asked.
        device_id: DeviceId,
        /// Which Profile.
        profile: id::Id,
        /// Which detail.
        target: InquiryTarget,
    },
}

impl Request {
    fn address(&self) -> DeviceId {
        match self {
            Self::SetProfileOn { destination, .. } => destination.address(),
            Self::SetProfileOff { device_id, .. }
            | Self::ProfileDetailsInquiry { device_id, .. } => *device_id,
        }
    }

    fn profile(&self) -> id::Id {
        match self {
            Self::SetProfileOn { profile, .. }
            | Self::SetProfileOff { profile, .. }
            | Self::ProfileDetailsInquiry { profile, .. } => *profile,
        }
    }

    fn sub_id2(&self) -> U7 {
        match self {
            Self::SetProfileOn { .. } => profile_configuration::SetProfileOn::SUB_ID_2,
            Self::SetProfileOff { .. } => profile_configuration::SetProfileOff::SUB_ID_2,
            Self::ProfileDetailsInquiry { .. } => profile_configuration::DetailsInquiry::SUB_ID_2,
        }
    }

    fn is_set(&self) -> bool {
        !matches!(self, Self::ProfileDetailsInquiry { .. })
    }
}

/// The answer to a [`Request`].
///
/// A request with no answer ends with an [`InquiryError`] in place of a `Reply`.
/// [`nak::Status::ProfileNotSupported`] in it means the peer does not have the Profile.
///
/// See M2-101 §7.10, §7.11 and §7.7 (Profile Enabled and Disabled Report, Reply to Profile Details
/// Inquiry).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Reply {
    /// The peer reported the state of the Profile after a Set Profile On or Off.
    ///
    /// It is the state asked for, unless the peer could not do it.
    Report {
        /// On or off.
        state: profile_configuration::State,
        /// The Number of Channels of the Report: 0 for a Group or Function Block, `None` from a
        /// device that uses the older Message Format Version 1.
        channels: Option<profile_configuration::NumberOfChannels>,
    },
    /// The detail asked for, as bytes.
    DetailsReply(SevenBitData<U14>),
}

/// What a message from the peer changed in the [`Table`], reported by [`Event::Changed`].
///
/// See M2-101 §7.4, §7.5, §7.10, §7.11 and M2-102 §2.5.1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Change {
    /// The peer now supports the Profile (Profile Added Report). It is off.
    Added,
    /// The peer no longer supports it (Profile Removed Report).
    Removed,
    /// It was turned on (Profile Enabled Report).
    Enabled,
    /// It was turned off (Profile Disabled Report).
    Disabled,
    /// The peer said how many Channels it can use ([`Entry::max`]).
    MaximumNumberOfChannels,
}

/// Something that happened to an [`Initiator`].
///
/// See M2-101 §7.3 to §7.12.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Event {
    /// The question "which Profiles do you have?" ended.
    ///
    /// `Ok` means the peer sent its last Reply, so the [`Table`] is complete.
    /// [`InquiryError::Timeout`] means the time ran out first, and the table holds what arrived.
    /// [`InquiryError::Nak`] means the peer refused: it has no Profiles to configure.
    Inquiry(Result<(), InquiryError>),
    /// The peer changed what the [`Table`] holds.
    Changed {
        /// The Channel, Group or Function Block it was about.
        address: DeviceId,
        /// Which Profile.
        profile: id::Id,
        /// What happened to it.
        change: Change,
    },
    /// A request ended.
    Resolved {
        /// The request.
        request: Request,
        /// The answer, or why none came.
        result: Result<Reply, InquiryError>,
    },
    /// The peer sent data that a Profile's own specification defines (§7.12).
    SpecificData {
        /// The Channel, Group or Function Block it came on.
        address: DeviceId,
        /// The Profile it belongs to.
        profile: id::Id,
        /// The bytes, passed on unread.
        data: SevenBitData<U28>,
    },
}

/// Why a request was not sent.
///
/// See M2-101 §7.8 and M2-102 §2.5.1 (Maximum Number of Channels).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum RequestError {
    /// A request for that Profile at that address is still waiting. A Set Profile On and Off of one
    /// Profile count as the same request.
    #[error("a request for that Profile at that address is already pending")]
    AlreadyPending,
    /// The peer speaks a Message Format Version without this message (M2-101 §5.3).
    #[error("the device speaks MIDI-CI version {}, which has no such message", .version.get())]
    PeerTooOld {
        /// The version of its Reply to Profile Inquiry.
        version: MidiCiVersion,
    },
    /// You asked for more Channels than the peer said the Profile can use (M2-102 §2.5.1; M2-120
    /// §3.1, §A.3).
    #[error("{} Channels requested, past the declared maximum {}", .requested.get(), .max.get())]
    OverMaximum {
        /// How many you asked for.
        requested: profile_configuration::NumberOfChannels,
        /// The most the peer allows.
        max: profile_configuration::NumberOfChannels,
    },
}

/// What is known about one Profile of a peer at one address.
///
/// It says whether the Profile is on, on how many Channels, and the most it can use. Read it
/// from a [`Table`].
///
/// See M2-101 §7.3 (Reply to Profile Inquiry) and §7.10.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Entry {
    state: profile_configuration::State,
    channels: Option<profile_configuration::NumberOfChannels>,
    max: Option<profile_configuration::NumberOfChannels>,
}

impl Entry {
    pub(crate) const fn new(
        state: profile_configuration::State,
        channels: Option<profile_configuration::NumberOfChannels>,
        max: Option<profile_configuration::NumberOfChannels>,
    ) -> Self {
        Self {
            state,
            channels,
            max,
        }
    }

    /// Returns the most Channels the Profile can use, or `None` if the peer has not said.
    ///
    /// The peer says so in answer to [`Initiator::inquire_number_of_channels`] (M2-102 §2.5.1).
    #[must_use]
    pub const fn max(&self) -> Option<profile_configuration::NumberOfChannels> {
        self.max
    }

    /// Returns `true` if `channels` is within the maximum. Any count is allowed while it is
    /// unknown.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::time::Duration;
    /// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
    /// # use tutti_midi1::sysex::ManufacturerId;
    /// # use tutti_midi1::{MidiChannel, U7, U14};
    /// # use tutti_midi_ci::Action;
    /// # use tutti_midi_ci::device::Device;
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # use tutti_midi_ci::header::DeviceId;
    /// # use tutti_midi_ci::message::Message;
    /// # use tutti_midi_ci::profile_configuration::{Destination, NumberOfChannels, State, id::Id};
    /// # use tutti_midi_ci::profile_configuration::initiator::{Event, Initiator};
    /// # use tutti_midi_ci::profile_configuration::responder::{SupportedProfile, SupportedProfiles};
    /// # use tutti_ump::Instant;
    /// # let zero = U7::MIN;
    /// # let identity = IdentityReply {
    /// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
    /// #     family_code: U14::MIN,
    /// #     family_member_code: U14::MIN,
    /// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
    /// # };
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let mut n = 200;
    /// # let mut synth = Device::builder(identity, size, 8)
    /// #     .start(move || { n += 1; n }, now, &mut Vec::new());
    /// # // The synth offers one Profile, switched off, on Channel 1.
    /// # let id = Id::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap();
    /// # let channel = MidiChannel::MIN;
    /// # let at = DeviceId::Channel(channel);
    /// # let one = NumberOfChannels::new(1).unwrap();
    /// # let offer = SupportedProfiles::try_from(vec![(at, id, SupportedProfile::new(one))]).unwrap();
    /// # synth.set_supported_profiles(&offer, &mut Vec::new());
    /// # let synth_muid = synth.muid();
    /// # let carry = |message: &Message| Message::decode(message.encode().payload());
    /// # // Carry what the keyboard sends to the synth, and the answers back.
    /// # let mut exchange = |out: &mut Vec<Action<Event>>, keyboard: &mut Initiator| {
    /// #     let mut answers = Vec::new();
    /// #     for message in out.drain(..).filter_map(|a| a.message().cloned()) {
    /// #         synth.on_message(&carry(&message), now, &mut answers);
    /// #     }
    /// #     for message in answers.iter().filter_map(Action::message) {
    /// #         keyboard.on_message(&carry(message), now, out);
    /// #     }
    /// # };
    /// # let mut out = Vec::new();
    /// # let keyboard_muid = tutti_midi_ci::Muid::new(0x42).unwrap();
    /// # let mut keyboard =
    /// #     Initiator::new(keyboard_muid, synth_muid, Duration::from_secs(1), now, &mut out);
    /// # exchange(&mut out, &mut keyboard);
    /// let entry = keyboard.table().get(at, id).unwrap();
    /// assert_eq!(entry.max(), None);
    /// assert!(entry.allows(NumberOfChannels::new(16).unwrap()));
    /// ```
    #[must_use]
    pub fn allows(&self, channels: profile_configuration::NumberOfChannels) -> bool {
        self.max.is_none_or(|max| channels <= max)
    }

    /// Returns whether the Profile is on or off.
    #[must_use]
    pub const fn state(&self) -> profile_configuration::State {
        self.state
    }

    /// Returns the Channel count from the last Report that turned it on or off.
    ///
    /// `None` until one arrives, since the reply to "which Profiles do you have?" carries no count.
    #[must_use]
    pub const fn channels(&self) -> Option<profile_configuration::NumberOfChannels> {
        self.channels
    }
}

/// The Profiles a peer supports, listed by address and Profile Id.
///
/// See M2-101 §7.3 (Reply to Profile Inquiry).
///
/// # Examples
///
/// After the synth answers, its one Profile is in the table, switched off:
///
/// ```
/// # use std::time::Duration;
/// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
/// # use tutti_midi1::sysex::ManufacturerId;
/// # use tutti_midi1::{MidiChannel, U7, U14};
/// # use tutti_midi_ci::Action;
/// # use tutti_midi_ci::device::Device;
/// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
/// # use tutti_midi_ci::header::DeviceId;
/// # use tutti_midi_ci::message::Message;
/// # use tutti_midi_ci::profile_configuration::{Destination, NumberOfChannels, State, id::Id};
/// # use tutti_midi_ci::profile_configuration::initiator::{Event, Initiator};
/// # use tutti_midi_ci::profile_configuration::responder::{SupportedProfile, SupportedProfiles};
/// # use tutti_ump::Instant;
/// # let zero = U7::MIN;
/// # let identity = IdentityReply {
/// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
/// #     family_code: U14::MIN,
/// #     family_member_code: U14::MIN,
/// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
/// # };
/// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
/// # let now = Instant::from_micros(0);
/// # let mut n = 200;
/// # let mut synth = Device::builder(identity, size, 8)
/// #     .start(move || { n += 1; n }, now, &mut Vec::new());
/// # // The synth offers one Profile, switched off, on Channel 1.
/// # let id = Id::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap();
/// # let channel = MidiChannel::MIN;
/// # let at = DeviceId::Channel(channel);
/// # let one = NumberOfChannels::new(1).unwrap();
/// # let offer = SupportedProfiles::try_from(vec![(at, id, SupportedProfile::new(one))]).unwrap();
/// # synth.set_supported_profiles(&offer, &mut Vec::new());
/// # let synth_muid = synth.muid();
/// # let carry = |message: &Message| Message::decode(message.encode().payload());
/// # // Carry what the keyboard sends to the synth, and the answers back.
/// # let mut exchange = |out: &mut Vec<Action<Event>>, keyboard: &mut Initiator| {
/// #     let mut answers = Vec::new();
/// #     for message in out.drain(..).filter_map(|a| a.message().cloned()) {
/// #         synth.on_message(&carry(&message), now, &mut answers);
/// #     }
/// #     for message in answers.iter().filter_map(Action::message) {
/// #         keyboard.on_message(&carry(message), now, out);
/// #     }
/// # };
/// # let mut out = Vec::new();
/// # let keyboard_muid = tutti_midi_ci::Muid::new(0x42).unwrap();
/// # let mut keyboard =
/// #     Initiator::new(keyboard_muid, synth_muid, Duration::from_secs(1), now, &mut out);
/// # exchange(&mut out, &mut keyboard);
/// let table = keyboard.table();
/// assert_eq!(table.addresses().collect::<Vec<_>>(), [at]);
/// assert_eq!(table.profiles(at).count(), 1);
/// assert_eq!(table.get(at, id).unwrap().state(), State::Disabled);
/// // Nothing on the other addresses.
/// assert_eq!(table.profiles(DeviceId::Group).count(), 0);
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Table {
    addresses: BTreeMap<DeviceId, BTreeMap<id::Id, Entry>>,
}

impl Table {
    /// Returns the addresses that have a Profile: Channels first, then the Group, then the Function
    /// Block.
    pub fn addresses(&self) -> impl Iterator<Item = DeviceId> + '_ {
        self.addresses.keys().copied()
    }

    /// Returns the Profiles at `address`, in Id order. An address with none gives none.
    ///
    /// See the [`Table`] example.
    pub fn profiles(&self, address: DeviceId) -> impl Iterator<Item = (id::Id, &Entry)> + '_ {
        self.addresses
            .get(&address)
            .into_iter()
            .flat_map(|profiles| profiles.iter().map(|(id, entry)| (*id, entry)))
    }

    /// Returns what is known about `profile` at `address`, or `None` if the peer does not list it.
    ///
    /// See the [`Table`] example.
    #[must_use]
    pub fn get(&self, address: DeviceId, profile: id::Id) -> Option<&Entry> {
        self.addresses.get(&address)?.get(&profile)
    }

    /// Returns `true` if no Profile is listed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.addresses.is_empty()
    }

    /// Records the maximum a Details reply declared; whether it differs from what
    /// was known.
    fn declare_max(
        &mut self,
        address: DeviceId,
        profile: id::Id,
        max: profile_configuration::NumberOfChannels,
    ) -> bool {
        let Some(entry) = self
            .addresses
            .get_mut(&address)
            .and_then(|profiles| profiles.get_mut(&profile))
        else {
            return false;
        };
        let changed = entry.max != Some(max);
        entry.max = Some(max);
        changed
    }

    /// Sets one entry; whether it differs from what was there.
    pub(crate) fn set(&mut self, address: DeviceId, profile: id::Id, entry: Entry) -> bool {
        self.addresses
            .entry(address)
            .or_default()
            .insert(profile, entry)
            != Some(entry)
    }

    pub(crate) fn remove(&mut self, address: DeviceId, profile: id::Id) -> bool {
        let Some(profiles) = self.addresses.get_mut(&address) else {
            return false;
        };
        let removed = profiles.remove(&profile).is_some();
        if profiles.is_empty() {
            self.addresses.remove(&address);
        }
        removed
    }

    /// An address as a Reply declares it: the lists replace what was there, and a
    /// Profile that stays enabled keeps its Channel count.
    fn replace(&mut self, address: DeviceId, lists: &Lists) {
        let before = self.addresses.remove(&address).unwrap_or_default();
        let mut after = BTreeMap::new();
        for (list, state) in [
            (lists.disabled(), profile_configuration::State::Disabled),
            (lists.enabled(), profile_configuration::State::Enabled),
        ] {
            for profile in list {
                let kept = before
                    .get(profile)
                    .filter(|entry| entry.state == state)
                    .and_then(|entry| entry.channels);
                after.insert(
                    *profile,
                    Entry {
                        state,
                        channels: kept,
                        max: before.get(profile).and_then(|entry| entry.max),
                    },
                );
            }
        }
        if !after.is_empty() {
            self.addresses.insert(address, after);
        }
    }
}

#[derive(Clone, Debug)]
struct InFlight {
    request: Request,
    wait: Option<Instant>,
}

/// Asks one device which Profiles it has, and turns them on or off.
///
/// [`new`](Self::new) sends the first question. Pass the answers to
/// [`on_message`](Self::on_message) and they fill [`table`](Self::table).
///
/// # Examples
///
/// The keyboard asks the synth which Profiles it has, then turns one on. The helper `exchange`
/// plays the cable:
///
/// ```
/// # use std::time::Duration;
/// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
/// # use tutti_midi1::sysex::ManufacturerId;
/// # use tutti_midi1::{MidiChannel, U7, U14};
/// # use tutti_midi_ci::Action;
/// # use tutti_midi_ci::device::Device;
/// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
/// # use tutti_midi_ci::header::DeviceId;
/// # use tutti_midi_ci::message::Message;
/// # use tutti_midi_ci::profile_configuration::{Destination, NumberOfChannels, State, id::Id};
/// # use tutti_midi_ci::profile_configuration::initiator::{Event, Initiator};
/// # use tutti_midi_ci::profile_configuration::responder::{SupportedProfile, SupportedProfiles};
/// # use tutti_ump::Instant;
/// # let zero = U7::MIN;
/// # let identity = IdentityReply {
/// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
/// #     family_code: U14::MIN,
/// #     family_member_code: U14::MIN,
/// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
/// # };
/// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
/// # let now = Instant::from_micros(0);
/// # let mut n = 200;
/// # let mut synth = Device::builder(identity, size, 8)
/// #     .start(move || { n += 1; n }, now, &mut Vec::new());
/// # // The synth offers one Profile, switched off, on Channel 1.
/// # let id = Id::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap();
/// # let channel = MidiChannel::MIN;
/// # let at = DeviceId::Channel(channel);
/// # let one = NumberOfChannels::new(1).unwrap();
/// # let offer = SupportedProfiles::try_from(vec![(at, id, SupportedProfile::new(one))]).unwrap();
/// # synth.set_supported_profiles(&offer, &mut Vec::new());
/// # let synth_muid = synth.muid();
/// # let carry = |message: &Message| Message::decode(message.encode().payload());
/// # // Carry what the keyboard sends to the synth, and the answers back.
/// # let mut exchange = |out: &mut Vec<Action<Event>>, keyboard: &mut Initiator| {
/// #     let mut answers = Vec::new();
/// #     for message in out.drain(..).filter_map(|a| a.message().cloned()) {
/// #         synth.on_message(&carry(&message), now, &mut answers);
/// #     }
/// #     for message in answers.iter().filter_map(Action::message) {
/// #         keyboard.on_message(&carry(message), now, out);
/// #     }
/// # };
/// let mut out = Vec::new();
/// let keyboard_muid = tutti_midi_ci::Muid::new(0x42).unwrap();
/// let mut keyboard =
///     Initiator::new(keyboard_muid, synth_muid, Duration::from_secs(1), now, &mut out);
///
/// // "Which Profiles do you have?" The synth answers, with its one Profile off.
/// exchange(&mut out, &mut keyboard);
/// assert!(keyboard.has_reply_to_profile_inquiry());
/// assert_eq!(keyboard.table().get(at, id).unwrap().state(), State::Disabled);
///
/// // "Turn it on." The synth confirms with a report.
/// let on = Destination::Channel { channel, channels: one };
/// keyboard.set_profile_on(on, id, now, &mut out).unwrap();
/// exchange(&mut out, &mut keyboard);
/// assert_eq!(keyboard.table().get(at, id).unwrap().state(), State::Enabled);
/// ```
///
/// See M2-101 §7.2 to §7.12.
#[derive(Clone, Debug)]
pub struct Initiator {
    link: Link,
    reply_timeout: Duration,
    table: Table,
    /// The Profile Inquiry: waiting with the addresses that replied, or answered
    /// by the final Reply.
    inquiry: Handshake<(), BTreeSet<DeviceId>>,
    pending: Vec<InFlight>,
    /// The version of the peer's Reply to Profile Inquiry.
    peer_version: Option<MidiCiVersion>,
}

impl Initiator {
    /// Creates an Initiator for the device `peer`, and asks it which Profiles it has.
    ///
    /// `own` is your MUID. The question to send is pushed into `out`.
    ///
    /// `reply_timeout` is how long to wait for each reply. M2-101 gives no value, so you choose it.
    ///
    /// The [type page](Initiator) has an example.
    pub fn new(
        own: Muid,
        peer: Muid,
        reply_timeout: Duration,
        now: Instant,
        out: &mut impl Extend<Action<Event>>,
    ) -> Self {
        let mut initiator = Self {
            link: Link { own, peer },
            reply_timeout,
            table: Table::default(),
            inquiry: Handshake::Idle,
            pending: Vec::new(),
            peer_version: None,
        };
        initiator.inquire_profiles(now, out);
        initiator
    }

    /// Returns the peer's MUID.
    #[must_use]
    pub fn peer(&self) -> Muid {
        self.link.peer
    }

    /// Returns the Profiles the peer is known to have. See [`Table`].
    #[must_use]
    pub fn table(&self) -> &Table {
        &self.table
    }

    /// Returns `true` once the peer has sent its last Reply, so the [`table`](Self::table) is
    /// complete.
    ///
    /// While a new question is waiting, the table mixes old and new data, because each Reply
    /// replaces one address at a time.
    #[must_use]
    pub fn has_reply_to_profile_inquiry(&self) -> bool {
        matches!(self.inquiry, Handshake::Reply(()))
    }

    /// Asks again which Profiles the peer has, replacing a question still waiting.
    ///
    /// The message is pushed into `out`. The table is kept until the last Reply replaces it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::time::Duration;
    /// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
    /// # use tutti_midi1::sysex::ManufacturerId;
    /// # use tutti_midi1::{MidiChannel, U7, U14};
    /// # use tutti_midi_ci::Action;
    /// # use tutti_midi_ci::device::Device;
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # use tutti_midi_ci::header::DeviceId;
    /// # use tutti_midi_ci::message::Message;
    /// # use tutti_midi_ci::profile_configuration::{Destination, NumberOfChannels, State, id::Id};
    /// # use tutti_midi_ci::profile_configuration::initiator::{Event, Initiator};
    /// # use tutti_midi_ci::profile_configuration::responder::{SupportedProfile, SupportedProfiles};
    /// # use tutti_ump::Instant;
    /// # let zero = U7::MIN;
    /// # let identity = IdentityReply {
    /// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
    /// #     family_code: U14::MIN,
    /// #     family_member_code: U14::MIN,
    /// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
    /// # };
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let mut n = 200;
    /// # let mut synth = Device::builder(identity, size, 8)
    /// #     .start(move || { n += 1; n }, now, &mut Vec::new());
    /// # // The synth offers one Profile, switched off, on Channel 1.
    /// # let id = Id::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap();
    /// # let channel = MidiChannel::MIN;
    /// # let at = DeviceId::Channel(channel);
    /// # let one = NumberOfChannels::new(1).unwrap();
    /// # let offer = SupportedProfiles::try_from(vec![(at, id, SupportedProfile::new(one))]).unwrap();
    /// # synth.set_supported_profiles(&offer, &mut Vec::new());
    /// # let synth_muid = synth.muid();
    /// # let carry = |message: &Message| Message::decode(message.encode().payload());
    /// # // Carry what the keyboard sends to the synth, and the answers back.
    /// # let mut exchange = |out: &mut Vec<Action<Event>>, keyboard: &mut Initiator| {
    /// #     let mut answers = Vec::new();
    /// #     for message in out.drain(..).filter_map(|a| a.message().cloned()) {
    /// #         synth.on_message(&carry(&message), now, &mut answers);
    /// #     }
    /// #     for message in answers.iter().filter_map(Action::message) {
    /// #         keyboard.on_message(&carry(message), now, out);
    /// #     }
    /// # };
    /// # let mut out = Vec::new();
    /// # let keyboard_muid = tutti_midi_ci::Muid::new(0x42).unwrap();
    /// # let mut keyboard =
    /// #     Initiator::new(keyboard_muid, synth_muid, Duration::from_secs(1), now, &mut out);
    /// # exchange(&mut out, &mut keyboard);
    /// keyboard.inquire_profiles(now, &mut out);
    /// assert!(!keyboard.has_reply_to_profile_inquiry());
    /// exchange(&mut out, &mut keyboard);
    /// assert!(keyboard.has_reply_to_profile_inquiry());
    /// ```
    pub fn inquire_profiles(&mut self, now: Instant, out: &mut impl Extend<Action<Event>>) {
        self.inquiry
            .inquire(now, self.reply_timeout, BTreeSet::new());
        out.extend([self.send(DeviceId::FunctionBlock, |header, destination| {
            message::Message::ProfileConfiguration(profile_configuration::Message::Inquiry(
                profile_configuration::Inquiry {
                    header,
                    destination,
                },
            ))
        })]);
    }

    /// Asks the peer to turn `profile` on at `target`.
    ///
    /// The message is pushed into `out`. The answer comes later as [`Event::Resolved`].
    ///
    /// # Errors
    ///
    /// Returns [`RequestError::AlreadyPending`] while a request for that Profile at that address is
    /// waiting. Returns [`RequestError::OverMaximum`] if `target` asks for more Channels than the
    /// peer allows ([`Entry::max`]). Nothing is sent either way. An unknown maximum refuses
    /// nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::time::Duration;
    /// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
    /// # use tutti_midi1::sysex::ManufacturerId;
    /// # use tutti_midi1::{MidiChannel, U7, U14};
    /// # use tutti_midi_ci::Action;
    /// # use tutti_midi_ci::device::Device;
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # use tutti_midi_ci::header::DeviceId;
    /// # use tutti_midi_ci::message::Message;
    /// # use tutti_midi_ci::profile_configuration::{Destination, NumberOfChannels, State, id::Id};
    /// # use tutti_midi_ci::profile_configuration::initiator::{Event, Initiator};
    /// # use tutti_midi_ci::profile_configuration::responder::{SupportedProfile, SupportedProfiles};
    /// # use tutti_ump::Instant;
    /// # let zero = U7::MIN;
    /// # let identity = IdentityReply {
    /// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
    /// #     family_code: U14::MIN,
    /// #     family_member_code: U14::MIN,
    /// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
    /// # };
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let mut n = 200;
    /// # let mut synth = Device::builder(identity, size, 8)
    /// #     .start(move || { n += 1; n }, now, &mut Vec::new());
    /// # // The synth offers one Profile, switched off, on Channel 1.
    /// # let id = Id::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap();
    /// # let channel = MidiChannel::MIN;
    /// # let at = DeviceId::Channel(channel);
    /// # let one = NumberOfChannels::new(1).unwrap();
    /// # let offer = SupportedProfiles::try_from(vec![(at, id, SupportedProfile::new(one))]).unwrap();
    /// # synth.set_supported_profiles(&offer, &mut Vec::new());
    /// # let synth_muid = synth.muid();
    /// # let carry = |message: &Message| Message::decode(message.encode().payload());
    /// # // Carry what the keyboard sends to the synth, and the answers back.
    /// # let mut exchange = |out: &mut Vec<Action<Event>>, keyboard: &mut Initiator| {
    /// #     let mut answers = Vec::new();
    /// #     for message in out.drain(..).filter_map(|a| a.message().cloned()) {
    /// #         synth.on_message(&carry(&message), now, &mut answers);
    /// #     }
    /// #     for message in answers.iter().filter_map(Action::message) {
    /// #         keyboard.on_message(&carry(message), now, out);
    /// #     }
    /// # };
    /// # let mut out = Vec::new();
    /// # let keyboard_muid = tutti_midi_ci::Muid::new(0x42).unwrap();
    /// # let mut keyboard =
    /// #     Initiator::new(keyboard_muid, synth_muid, Duration::from_secs(1), now, &mut out);
    /// # exchange(&mut out, &mut keyboard);
    /// let on = Destination::Channel { channel, channels: one };
    /// keyboard.set_profile_on(on, id, now, &mut out).unwrap();
    /// // The first one is still waiting.
    /// assert!(keyboard.set_profile_on(on, id, now, &mut out).is_err());
    /// ```
    pub fn set_profile_on(
        &mut self,
        target: profile_configuration::Destination,
        profile: id::Id,
        now: Instant,
        out: &mut impl Extend<Action<Event>>,
    ) -> Result<(), RequestError> {
        let address = target.address();
        if let Some(entry) = self.table.get(address, profile)
            && let Some(max) = entry.max()
            && !entry.allows(target.channels())
        {
            return Err(RequestError::OverMaximum {
                requested: target.channels(),
                max,
            });
        }
        self.begin(
            Request::SetProfileOn {
                destination: target,
                profile,
            },
            now,
        )?;
        out.extend([self.send(address, |header, destination| {
            message::Message::ProfileConfiguration(profile_configuration::Message::SetProfileOn(
                profile_configuration::SetProfileOn {
                    header,
                    destination,
                    profile,
                    channels: Some(target.channels()),
                },
            ))
        })]);
        Ok(())
    }

    /// Asks the peer to turn `profile` off at `address`.
    ///
    /// The message is pushed into `out`. The answer comes later as [`Event::Resolved`].
    ///
    /// # Errors
    ///
    /// Returns [`RequestError::AlreadyPending`], as [`set_profile_on`](Self::set_profile_on) does.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::time::Duration;
    /// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
    /// # use tutti_midi1::sysex::ManufacturerId;
    /// # use tutti_midi1::{MidiChannel, U7, U14};
    /// # use tutti_midi_ci::Action;
    /// # use tutti_midi_ci::device::Device;
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # use tutti_midi_ci::header::DeviceId;
    /// # use tutti_midi_ci::message::Message;
    /// # use tutti_midi_ci::profile_configuration::{Destination, NumberOfChannels, State, id::Id};
    /// # use tutti_midi_ci::profile_configuration::initiator::{Event, Initiator};
    /// # use tutti_midi_ci::profile_configuration::responder::{SupportedProfile, SupportedProfiles};
    /// # use tutti_ump::Instant;
    /// # let zero = U7::MIN;
    /// # let identity = IdentityReply {
    /// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
    /// #     family_code: U14::MIN,
    /// #     family_member_code: U14::MIN,
    /// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
    /// # };
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let mut n = 200;
    /// # let mut synth = Device::builder(identity, size, 8)
    /// #     .start(move || { n += 1; n }, now, &mut Vec::new());
    /// # // The synth offers one Profile, switched off, on Channel 1.
    /// # let id = Id::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap();
    /// # let channel = MidiChannel::MIN;
    /// # let at = DeviceId::Channel(channel);
    /// # let one = NumberOfChannels::new(1).unwrap();
    /// # let offer = SupportedProfiles::try_from(vec![(at, id, SupportedProfile::new(one))]).unwrap();
    /// # synth.set_supported_profiles(&offer, &mut Vec::new());
    /// # let synth_muid = synth.muid();
    /// # let carry = |message: &Message| Message::decode(message.encode().payload());
    /// # // Carry what the keyboard sends to the synth, and the answers back.
    /// # let mut exchange = |out: &mut Vec<Action<Event>>, keyboard: &mut Initiator| {
    /// #     let mut answers = Vec::new();
    /// #     for message in out.drain(..).filter_map(|a| a.message().cloned()) {
    /// #         synth.on_message(&carry(&message), now, &mut answers);
    /// #     }
    /// #     for message in answers.iter().filter_map(Action::message) {
    /// #         keyboard.on_message(&carry(message), now, out);
    /// #     }
    /// # };
    /// # let mut out = Vec::new();
    /// # let keyboard_muid = tutti_midi_ci::Muid::new(0x42).unwrap();
    /// # let mut keyboard =
    /// #     Initiator::new(keyboard_muid, synth_muid, Duration::from_secs(1), now, &mut out);
    /// # exchange(&mut out, &mut keyboard);
    /// keyboard.set_profile_off(at, id, now, &mut out).unwrap();
    /// exchange(&mut out, &mut keyboard);
    /// assert_eq!(keyboard.table().get(at, id).unwrap().state(), State::Disabled);
    /// ```
    pub fn set_profile_off(
        &mut self,
        address: DeviceId,
        profile: id::Id,
        now: Instant,
        out: &mut impl Extend<Action<Event>>,
    ) -> Result<(), RequestError> {
        self.begin(
            Request::SetProfileOff {
                device_id: address,
                profile,
            },
            now,
        )?;
        out.extend([self.send(address, |header, destination| {
            message::Message::ProfileConfiguration(profile_configuration::Message::SetProfileOff(
                profile_configuration::SetProfileOff {
                    header,
                    destination,
                    profile,
                },
            ))
        })]);
        Ok(())
    }

    /// Asks the peer for one detail of `profile` at `address`.
    ///
    /// The [`InquiryTarget`] says which. The answer comes as [`Event::Resolved`] with a
    /// [`Reply::DetailsReply`].
    ///
    /// # Errors
    ///
    /// Returns [`RequestError::AlreadyPending`] while the same question is waiting.
    ///
    /// # Examples
    ///
    /// The one detail every Profile has is how many Channels it uses:
    ///
    /// ```
    /// # use std::time::Duration;
    /// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
    /// # use tutti_midi1::sysex::ManufacturerId;
    /// # use tutti_midi1::{MidiChannel, U7, U14};
    /// # use tutti_midi_ci::Action;
    /// # use tutti_midi_ci::device::Device;
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # use tutti_midi_ci::header::DeviceId;
    /// # use tutti_midi_ci::message::Message;
    /// # use tutti_midi_ci::profile_configuration::{Destination, NumberOfChannels, State, id::Id};
    /// # use tutti_midi_ci::profile_configuration::initiator::{Event, Initiator};
    /// # use tutti_midi_ci::profile_configuration::responder::{SupportedProfile, SupportedProfiles};
    /// # use tutti_ump::Instant;
    /// # let zero = U7::MIN;
    /// # let identity = IdentityReply {
    /// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
    /// #     family_code: U14::MIN,
    /// #     family_member_code: U14::MIN,
    /// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
    /// # };
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let mut n = 200;
    /// # let mut synth = Device::builder(identity, size, 8)
    /// #     .start(move || { n += 1; n }, now, &mut Vec::new());
    /// # // The synth offers one Profile, switched off, on Channel 1.
    /// # let id = Id::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap();
    /// # let channel = MidiChannel::MIN;
    /// # let at = DeviceId::Channel(channel);
    /// # let one = NumberOfChannels::new(1).unwrap();
    /// # let offer = SupportedProfiles::try_from(vec![(at, id, SupportedProfile::new(one))]).unwrap();
    /// # synth.set_supported_profiles(&offer, &mut Vec::new());
    /// # let synth_muid = synth.muid();
    /// # let carry = |message: &Message| Message::decode(message.encode().payload());
    /// # // Carry what the keyboard sends to the synth, and the answers back.
    /// # let mut exchange = |out: &mut Vec<Action<Event>>, keyboard: &mut Initiator| {
    /// #     let mut answers = Vec::new();
    /// #     for message in out.drain(..).filter_map(|a| a.message().cloned()) {
    /// #         synth.on_message(&carry(&message), now, &mut answers);
    /// #     }
    /// #     for message in answers.iter().filter_map(Action::message) {
    /// #         keyboard.on_message(&carry(message), now, out);
    /// #     }
    /// # };
    /// # let mut out = Vec::new();
    /// # let keyboard_muid = tutti_midi_ci::Muid::new(0x42).unwrap();
    /// # let mut keyboard =
    /// #     Initiator::new(keyboard_muid, synth_muid, Duration::from_secs(1), now, &mut out);
    /// # exchange(&mut out, &mut keyboard);
    /// use tutti_midi_ci::profile_configuration::details::InquiryTarget;
    ///
    /// let target = InquiryTarget::NUMBER_OF_CHANNELS;
    /// keyboard.inquire_profile_details(at, id, target, now, &mut out).unwrap();
    /// exchange(&mut out, &mut keyboard);
    /// assert_eq!(keyboard.table().get(at, id).unwrap().max(), Some(one));
    /// ```
    pub fn inquire_profile_details(
        &mut self,
        address: DeviceId,
        profile: id::Id,
        target: InquiryTarget,
        now: Instant,
        out: &mut impl Extend<Action<Event>>,
    ) -> Result<(), RequestError> {
        // Profile Details came in version 2 (M2-101 §5.3).
        if let Some(version) = self.peer_version.filter(|version| version.get() < 2) {
            return Err(RequestError::PeerTooOld { version });
        }
        self.begin(
            Request::ProfileDetailsInquiry {
                device_id: address,
                profile,
                target,
            },
            now,
        )?;
        out.extend([self.send(address, |header, destination| {
            message::Message::ProfileConfiguration(profile_configuration::Message::DetailsInquiry(
                profile_configuration::DetailsInquiry {
                    header,
                    destination,
                    profile,
                    target,
                },
            ))
        })]);
        Ok(())
    }

    /// Asks how many Channels each Profile on a Channel can use, where you do not know yet.
    ///
    /// [`set_profile_on`](Self::set_profile_on) then refuses a request that is too large. A
    /// question already waiting is not repeated. Nothing is sent when every maximum is known.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::time::Duration;
    /// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
    /// # use tutti_midi1::sysex::ManufacturerId;
    /// # use tutti_midi1::{MidiChannel, U7, U14};
    /// # use tutti_midi_ci::Action;
    /// # use tutti_midi_ci::device::Device;
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # use tutti_midi_ci::header::DeviceId;
    /// # use tutti_midi_ci::message::Message;
    /// # use tutti_midi_ci::profile_configuration::{Destination, NumberOfChannels, State, id::Id};
    /// # use tutti_midi_ci::profile_configuration::initiator::{Event, Initiator};
    /// # use tutti_midi_ci::profile_configuration::responder::{SupportedProfile, SupportedProfiles};
    /// # use tutti_ump::Instant;
    /// # let zero = U7::MIN;
    /// # let identity = IdentityReply {
    /// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
    /// #     family_code: U14::MIN,
    /// #     family_member_code: U14::MIN,
    /// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
    /// # };
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let mut n = 200;
    /// # let mut synth = Device::builder(identity, size, 8)
    /// #     .start(move || { n += 1; n }, now, &mut Vec::new());
    /// # // The synth offers one Profile, switched off, on Channel 1.
    /// # let id = Id::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap();
    /// # let channel = MidiChannel::MIN;
    /// # let at = DeviceId::Channel(channel);
    /// # let one = NumberOfChannels::new(1).unwrap();
    /// # let offer = SupportedProfiles::try_from(vec![(at, id, SupportedProfile::new(one))]).unwrap();
    /// # synth.set_supported_profiles(&offer, &mut Vec::new());
    /// # let synth_muid = synth.muid();
    /// # let carry = |message: &Message| Message::decode(message.encode().payload());
    /// # // Carry what the keyboard sends to the synth, and the answers back.
    /// # let mut exchange = |out: &mut Vec<Action<Event>>, keyboard: &mut Initiator| {
    /// #     let mut answers = Vec::new();
    /// #     for message in out.drain(..).filter_map(|a| a.message().cloned()) {
    /// #         synth.on_message(&carry(&message), now, &mut answers);
    /// #     }
    /// #     for message in answers.iter().filter_map(Action::message) {
    /// #         keyboard.on_message(&carry(message), now, out);
    /// #     }
    /// # };
    /// # let mut out = Vec::new();
    /// # let keyboard_muid = tutti_midi_ci::Muid::new(0x42).unwrap();
    /// # let mut keyboard =
    /// #     Initiator::new(keyboard_muid, synth_muid, Duration::from_secs(1), now, &mut out);
    /// # exchange(&mut out, &mut keyboard);
    /// keyboard.inquire_number_of_channels(now, &mut out);
    /// exchange(&mut out, &mut keyboard);
    /// assert_eq!(keyboard.table().get(at, id).unwrap().max(), Some(one));
    /// let too_many = Destination::Channel { channel, channels: NumberOfChannels::new(2).unwrap() };
    /// assert!(keyboard.set_profile_on(too_many, id, now, &mut out).is_err());
    /// ```
    pub fn inquire_number_of_channels(
        &mut self,
        now: Instant,
        out: &mut impl Extend<Action<Event>>,
    ) {
        let unknown: Vec<_> = self
            .table
            .addresses()
            .filter(|address| matches!(address, DeviceId::Channel(_)))
            .flat_map(|address| {
                self.table
                    .profiles(address)
                    .filter(|(_, entry)| entry.max().is_none())
                    .map(move |(profile, _)| (address, profile))
            })
            .collect();
        for (address, profile) in unknown {
            // An inquiry already waiting for the same answer is not asked again.
            let _ = self.inquire_profile_details(
                address,
                profile,
                InquiryTarget::NUMBER_OF_CHANNELS,
                now,
                out,
            );
        }
    }

    fn on_reply(&mut self, address: DeviceId, lists: &Lists, out: &mut impl Extend<Action<Event>>) {
        // A Reply is only an answer to an Inquiry.
        let Some(replied) = self.inquiry.progress_mut() else {
            return;
        };
        replied.insert(address);
        self.table.replace(address, lists);
        if address == DeviceId::FunctionBlock {
            // The final reply, with no Profiles, shows that no further replies will follow (M2-102 §2.4).
            let replied = core::mem::take(replied);
            self.inquiry = Handshake::Reply(());
            self.table.addresses.retain(|at, _| replied.contains(at));
            out.extend([Action::Event(Event::Inquiry(Ok(())))]);
        }
    }

    fn on_state(
        &mut self,
        profile: id::Id,
        state: profile_configuration::State,
        header: Header,
        channels: Option<profile_configuration::NumberOfChannels>,
        out: &mut impl Extend<Action<Event>>,
    ) {
        let address = header.device_id;
        let entry = Entry {
            state,
            // A Version 1 sender has no count to report.
            channels,
            max: self.table.get(address, profile).and_then(|e| e.max),
        };
        if self.table.set(address, profile, entry) {
            out.extend([Action::Event(Event::Changed {
                address,
                profile,
                change: match state {
                    profile_configuration::State::Enabled => Change::Enabled,
                    profile_configuration::State::Disabled => Change::Disabled,
                },
            })]);
        }
        let at = self.pending.iter().position(|p| {
            p.request.is_set()
                && p.request.address() == address
                && p.request.profile().is_met_by(profile)
        });
        if let Some(at) = at {
            let pending = self.pending.remove(at);
            out.extend([Action::Event(Event::Resolved {
                request: pending.request,
                result: Ok(Reply::Report { state, channels }),
            })]);
        }
    }

    /// A Timeout Wait: the time asked is added to the deadline of the transaction it
    /// names.
    fn on_wait(
        &mut self,
        address: DeviceId,
        ack: &StatusMessage<ack::Status>,
        wait: timeout::Wait,
    ) {
        let original = ack.original_transaction_sub_id2;
        if original == profile_configuration::Inquiry::SUB_ID_2 {
            if address == DeviceId::FunctionBlock {
                self.inquiry.extend(wait);
            }
            return;
        }
        if let Some(pending) = self.pending.iter_mut().find(|p| {
            p.request.sub_id2() == original
                && p.request.address() == address
                && ack.names_profile(p.request.profile())
        }) {
            pending.wait = wait.extended(pending.wait);
        }
    }

    fn on_nak(
        &mut self,
        address: DeviceId,
        nak: &StatusMessage<nak::Status>,
        out: &mut impl Extend<Action<Event>>,
    ) {
        let original = nak.original_transaction_sub_id2;
        if original == profile_configuration::Inquiry::SUB_ID_2 {
            if self.inquiry.nak() {
                out.extend([Action::Event(Event::Inquiry(Err(InquiryError::Nak(
                    nak.clone(),
                ))))]);
            }
            return;
        }
        // The details are the Profile Id (§5.11.3); a peer with none to give sends
        // zeroes.
        let at = self.pending.iter().position(|p| {
            p.request.sub_id2() == original
                && p.request.address() == address
                && nak.names_profile(p.request.profile())
        });
        if let Some(at) = at {
            let pending = self.pending.remove(at);
            out.extend([Action::Event(Event::Resolved {
                request: pending.request,
                result: Err(InquiryError::Nak(nak.clone())),
            })]);
        }
    }

    fn begin(&mut self, request: Request, now: Instant) -> Result<(), RequestError> {
        let clash = self.pending.iter().any(|pending| {
            pending.request == request
                || (request.is_set()
                    && pending.request.is_set()
                    && pending.request.address() == request.address()
                    && pending.request.profile() == request.profile())
        });
        if clash {
            return Err(RequestError::AlreadyPending);
        }
        self.pending.push(InFlight {
            request,
            wait: now.checked_add(self.reply_timeout),
        });
        Ok(())
    }

    fn send(
        &self,
        address: DeviceId,
        message: impl FnOnce(Header, Muid) -> message::Message,
    ) -> Action<Event> {
        Action::Send(self.link.message(address, message))
    }
}

impl Initiator {
    /// Returns when to call [`on_timeout`](Self::on_timeout), or `None` if nothing is waiting.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        iter::once(self.inquiry.deadline())
            .chain(self.pending.iter().map(|pending| pending.wait))
            .fold(None, earlier)
    }

    /// Handles a message that arrived on this connection, and pushes what follows into `out`.
    ///
    /// A message from another device is ignored. So is a reply or refusal meant for somebody else.
    pub fn on_message(
        &mut self,
        decoded: &Decoded,
        _now: Instant,
        out: &mut impl Extend<Action<Event>>,
    ) {
        let Decoded::Message(message) = decoded else {
            return;
        };
        let from_peer = self.link.is_from_peer(message);
        let to_us = self.link.is_addressed_to_this_device(message);
        let address = message.header().device_id;
        match message {
            message::Message::ProfileConfiguration(profile_configuration::Message::Reply(
                profile_configuration::Reply { profiles, .. },
            )) if from_peer && to_us => {
                self.peer_version = Some(message.header().message_format_version);
                self.on_reply(address, profiles, out);
            }
            message::Message::ProfileConfiguration(
                profile_configuration::Message::EnabledReport(
                    profile_configuration::EnabledReport {
                        header,
                        profile,
                        channels,
                    },
                ),
            ) if from_peer => {
                self.on_state(
                    *profile,
                    profile_configuration::State::Enabled,
                    *header,
                    *channels,
                    out,
                );
            }
            message::Message::ProfileConfiguration(
                profile_configuration::Message::DisabledReport(
                    profile_configuration::DisabledReport {
                        header,
                        profile,
                        channels,
                    },
                ),
            ) if from_peer => {
                self.on_state(
                    *profile,
                    profile_configuration::State::Disabled,
                    *header,
                    *channels,
                    out,
                );
            }
            message::Message::ProfileConfiguration(
                profile_configuration::Message::AddedReport(profile_configuration::AddedReport {
                    profile,
                    ..
                }),
            ) if from_peer => {
                let entry = Entry::new(profile_configuration::State::Disabled, None, None);
                // A Profile already listed keeps its state: the Report says only
                // that it is supported.
                if self.table.get(address, *profile).is_none() {
                    self.table.set(address, *profile, entry);
                    out.extend([Action::Event(Event::Changed {
                        address,
                        profile: *profile,
                        change: Change::Added,
                    })]);
                }
            }
            message::Message::ProfileConfiguration(
                profile_configuration::Message::RemovedReport(
                    profile_configuration::RemovedReport { profile, .. },
                ),
            ) if from_peer => {
                if self.table.remove(address, *profile) {
                    out.extend([Action::Event(Event::Changed {
                        address,
                        profile: *profile,
                        change: Change::Removed,
                    })]);
                }
            }
            message::Message::ProfileConfiguration(
                profile_configuration::Message::DetailsReply(profile_configuration::DetailsReply {
                    profile,
                    target,
                    data,
                    ..
                }),
            ) if from_peer && to_us => {
                let at = self.pending.iter().position(|pending| {
                    pending.request
                        == Request::ProfileDetailsInquiry {
                            device_id: address,
                            profile: *profile,
                            target: *target,
                        }
                });
                if let Some(at) = at {
                    let pending = self.pending.remove(at);
                    if *target == InquiryTarget::NUMBER_OF_CHANNELS
                        && let Some(detail) = data.as_number_of_midi_channels()
                        && self.table.declare_max(address, *profile, detail.maximum)
                    {
                        out.extend([Action::Event(Event::Changed {
                            address,
                            profile: *profile,
                            change: Change::MaximumNumberOfChannels,
                        })]);
                    }
                    out.extend([Action::Event(Event::Resolved {
                        request: pending.request,
                        result: Ok(Reply::DetailsReply(data.clone())),
                    })]);
                }
            }
            message::Message::ProfileConfiguration(
                profile_configuration::Message::SpecificData(specific),
            ) if from_peer
                && (specific.destination() == header::Destination::Broadcast || to_us) =>
            {
                out.extend([Action::Event(Event::SpecificData {
                    address,
                    profile: specific.profile(),
                    data: specific.data().clone(),
                })]);
            }
            message::Message::Management(management::Message::Ack(management::Ack {
                ack, ..
            })) if from_peer && to_us => {
                if let ack::Status::TimeoutWait(wait) = ack.status {
                    self.on_wait(address, ack, wait);
                }
            }
            message::Message::Management(management::Message::Nak(management::Nak {
                nak, ..
            })) if from_peer && to_us => {
                self.on_nak(address, nak, out);
            }
            _ => {}
        }
    }

    /// Ends every wait that has run out at `now`, and reports each one.
    ///
    /// Calling it early does nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::time::Duration;
    /// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
    /// # use tutti_midi1::sysex::ManufacturerId;
    /// # use tutti_midi1::{MidiChannel, U7, U14};
    /// # use tutti_midi_ci::Action;
    /// # use tutti_midi_ci::device::Device;
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # use tutti_midi_ci::header::DeviceId;
    /// # use tutti_midi_ci::message::Message;
    /// # use tutti_midi_ci::profile_configuration::{Destination, NumberOfChannels, State, id::Id};
    /// # use tutti_midi_ci::profile_configuration::initiator::{Event, Initiator};
    /// # use tutti_midi_ci::profile_configuration::responder::{SupportedProfile, SupportedProfiles};
    /// # use tutti_ump::Instant;
    /// # let zero = U7::MIN;
    /// # let identity = IdentityReply {
    /// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
    /// #     family_code: U14::MIN,
    /// #     family_member_code: U14::MIN,
    /// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
    /// # };
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let mut n = 200;
    /// # let mut synth = Device::builder(identity, size, 8)
    /// #     .start(move || { n += 1; n }, now, &mut Vec::new());
    /// # // The synth offers one Profile, switched off, on Channel 1.
    /// # let id = Id::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap();
    /// # let channel = MidiChannel::MIN;
    /// # let at = DeviceId::Channel(channel);
    /// # let one = NumberOfChannels::new(1).unwrap();
    /// # let offer = SupportedProfiles::try_from(vec![(at, id, SupportedProfile::new(one))]).unwrap();
    /// # synth.set_supported_profiles(&offer, &mut Vec::new());
    /// # let synth_muid = synth.muid();
    /// # let carry = |message: &Message| Message::decode(message.encode().payload());
    /// # // Carry what the keyboard sends to the synth, and the answers back.
    /// # let mut exchange = |out: &mut Vec<Action<Event>>, keyboard: &mut Initiator| {
    /// #     let mut answers = Vec::new();
    /// #     for message in out.drain(..).filter_map(|a| a.message().cloned()) {
    /// #         synth.on_message(&carry(&message), now, &mut answers);
    /// #     }
    /// #     for message in answers.iter().filter_map(Action::message) {
    /// #         keyboard.on_message(&carry(message), now, out);
    /// #     }
    /// # };
    /// # let mut out = Vec::new();
    /// # let keyboard_muid = tutti_midi_ci::Muid::new(0x42).unwrap();
    /// # let mut keyboard =
    /// #     Initiator::new(keyboard_muid, synth_muid, Duration::from_secs(1), now, &mut out);
    /// out.clear();
    /// keyboard.on_timeout(Instant::from_micros(1_000_000), &mut out);
    /// // The synth never answered: the question is given up.
    /// assert_eq!(out.len(), 1);
    /// ```
    pub fn on_timeout(&mut self, now: Instant, out: &mut impl Extend<Action<Event>>) {
        if self.inquiry.on_timeout(now) {
            out.extend([Action::Event(Event::Inquiry(Err(InquiryError::Timeout)))]);
        }
        let (expired, waiting): (Vec<_>, Vec<_>) = core::mem::take(&mut self.pending)
            .into_iter()
            .partition(|pending| has_passed(pending.wait, now));
        self.pending = waiting;
        out.extend(expired.into_iter().map(|pending| {
            Action::Event(Event::Resolved {
                request: pending.request,
                result: Err(InquiryError::Timeout),
            })
        }));
    }
}

#[cfg(test)]
mod tests;
