//! [`Initiator`]: asks one peer which Profiles it supports and turns them on or off
//! (M2-101 §7, M2-102 §2).
//!
//! An [`Initiator`] sends no bytes and keeps no clock. Each call puts the [`Action`]s to
//! carry out in the collection you pass, and the current time is an [`Instant`] argument.
//! Make one for each peer a [`Device`](crate::device::Device) finds
//! ([`device::Event::Discovered`](crate::device::Event::Discovered)), pass it every decoded message of
//! that Group, send each [`Action::Send`] on that Group, and drop it when the peer is
//! [`Lost`](crate::device::Event::Invalidated) or the device's MUID changes. A CI message carries no
//! Group, so you track the Group yourself.
//!
//! # Behavior
//!
//! - The inquiry (M2-102 §2.4, the `0x21` Reply to Profile Inquiry): [`new`](Initiator::new)
//!   sends a Profile Inquiry to the Function Block (`0x7F`), which asks for every Profile
//!   whatever the MIDI Channel structure. The peer answers with one Reply per address that
//!   has Profiles, in the order Channels, then Groups (`0x7E`), and then a final Reply on
//!   `0x7F`, reporting no Profiles to show that no further replies will follow,
//!   when it has none. That last Reply is the rule for the set being complete
//!   ([`Event::Inquiry`]); an address that replied is replaced by its Reply, and
//!   an address that did not is dropped from the table then. Neither spec gives a time limit,
//!   so a peer that never sends the final Reply is given up on after the reply timeout
//!   ([`Event::Inquiry`]): the table keeps what it heard, and nothing is
//!   pruned, since the set is not known to be complete. A NAK of the Inquiry
//!   ([`Event::Inquiry`]) ends it too: the peer has no Profile Configuration.
//! - The table ([`Table`]): per address (a Channel, the Group, the Function Block),
//!   the Profiles the peer supports, each enabled or disabled, and the number of Channels it
//!   reported while enabled. The reports update it at any time after, from the peer only:
//!   Added (§7.4, disabled), Removed (§7.5), Enabled (§7.10) and Disabled (§7.11), each a
//!   [`Event::Changed`] when it changed something. An Enabled or Disabled Report for a
//!   Profile the table lacks adds it: the peer supports it, since it says so.
//! - Set On and Set Off ([`set_profile_on`](Initiator::set_profile_on),
//!   [`set_profile_off`](Initiator::set_profile_off)): the Enabled Report acknowledges a Set
//!   Profile On (§7.10), so the request resolves on the Enabled or Disabled Report of
//!   that Profile at that address, whichever state it reports (M2-102 §2.6 and §2.7: a peer that
//!   cannot comply reports the state it kept), on a NAK of that message for that Profile
//!   (Status `0x04`, Profile not supported on the requested Channel, Group, or Function Block,
//!   or any other; the NAK's five detail bytes are the Profile Id, §5.11.3), or on
//!   the reply timeout. A Report of another Profile (M2-102 §2.8: a Profile Disabled
//!   Report for the Profile it replaced) is a change and resolves nothing.
//! - Details ([`inquire_profile_details`](Initiator::inquire_profile_details)): the Reply that echoes the Profile
//!   and Inquiry Target at that address resolves it; so does a NAK or the timeout.
//! - Profile Specific Data from the peer, to this device or to the Broadcast MUID, is
//!   handed out as it is ([`Event::SpecificData`]).
//!
//! - Timeout Wait (M2-101 §5.10, Table 14): an ACK with Status Code `0x10` from the peer, to
//!   this device, says to wait for Status Data times 100 ms (0 to 12.7 s). It names its transaction
//!   by the Original Transaction Sub-ID#2 and the address it is on (§5.10.1, along with other
//!   fields), and for a Set or a Details request by the Profile Id in its five detail bytes
//!   (§5.10.3; zeroes from a peer with none to give, as for a NAK). A Profile Inquiry names no
//!   Profile, so its details are not read; it is matched on the Function Block address it was sent
//!   to. The wait is added to the transaction's current deadline (M2-103 §12.2.1): a wait of 0
//!   leaves the deadline where it is, and each new wait adds again. An ACK for nothing in flight, and an ACK with any other status, resolve and extend
//!   nothing: a success ACK (`0x00`) does not end a Set, because the answer to a Set is the
//!   Enabled or Disabled Report (the Enabled Report is the acknowledgement of a Set Profile On,
//!   §7.10; M2-102 §2.6, §2.7), and §5.10 reserves the ACK for new mechanisms that other
//!   specifications describe, none of which M2-102 does for Profiles.
//!
//! A message from another source, or a Reply, Details Reply, ACK or NAK not addressed to this device,
//! is not this peer's and changes nothing.
//!
//! # The timeout
//!
//! An inquiry waits the reply timeout for its reply.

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

/// A request in flight: what [`Event::Resolved`] names.
///
/// See M2-101 §7.8, §7.9 and §7.6 (Set Profile On, Set Profile Off, Profile Details Inquiry).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Request {
    /// A Set Profile On.
    SetProfileOn {
        /// The address to enable the Profile at, and the number of Channels to give it.
        destination: profile_configuration::Destination,
        /// The Profile to enable.
        profile: id::Id,
    },
    /// A Set Profile Off.
    SetProfileOff {
        /// The Channel, Group or Function Block to disable the Profile at.
        device_id: DeviceId,
        /// The Profile to disable.
        profile: id::Id,
    },
    /// A Profile Details Inquiry.
    ProfileDetailsInquiry {
        /// The Channel, Group or Function Block the inquiry was sent to.
        device_id: DeviceId,
        /// The Profile the inquiry is about.
        profile: id::Id,
        /// The Inquiry Target, which says what kind of detail was asked for.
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

/// How a [`Request`] ended with an answer; one that got none ended with an
/// [`InquiryError`] ([`nak::Status::ProfileNotSupported`] says the peer lacks the Profile).
///
/// See M2-101 §7.10, §7.11 and §7.7 (Profile Enabled and Disabled Report, Reply to Profile Details Inquiry).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Reply {
    /// A Set Profile On or Off was answered by a Report: the state the peer says
    /// the Profile is in now (it is the state asked for unless the peer could not
    /// comply) and its Channel count: 0 for a Group or Function Block address,
    /// none from a Version 1 peer, whose Report has no such field.
    Report {
        /// Enabled or disabled.
        state: profile_configuration::State,
        /// The Number Channels field of the Report.
        channels: Option<profile_configuration::NumberOfChannels>,
    },
    /// A Details Inquiry was answered with this data.
    DetailsReply(SevenBitData<U14>),
}

/// What a Report changed ([`Event::Changed`]).
///
/// See M2-101 §7.4, §7.5, §7.10, §7.11 and M2-102 §2.5.1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Change {
    /// Profile Added Report: newly supported, disabled.
    Added,
    /// Profile Removed Report: no longer supported.
    Removed,
    /// Profile Enabled Report.
    Enabled,
    /// Profile Disabled Report.
    Disabled,
    /// A reply to the inquiry for the Registered Target Data `Number of MIDI
    /// Channels` declared the Profile's maximum ([`Entry::max`]).
    MaximumNumberOfChannels,
}

/// Something that happened to an [`Initiator`]: an inquiry ended, a peer's Report changed
/// its table, a request was answered, or Profile Specific Data arrived.
///
/// See M2-101 §7.3 to §7.12.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Event {
    /// The Profile Inquiry ended: `Ok` when the final Reply (address `0x7F`) arrived and the
    /// table holds every Profile the peer declared; [`InquiryError::Timeout`] when
    /// the reply timeout passed before it and the table holds what was heard;
    /// [`InquiryError::Nak`] when the peer NAKed it.
    Inquiry(Result<(), InquiryError>),
    /// A Report changed the table.
    Changed {
        /// The Channel, Group or Function Block the Report was about.
        address: DeviceId,
        /// The Profile the Report was about.
        profile: id::Id,
        /// What the Report did to the table.
        change: Change,
    },
    /// A request ended.
    Resolved {
        /// The request that ended.
        request: Request,
        /// The peer's answer, or why none came.
        result: Result<Reply, InquiryError>,
    },
    /// Profile Specific Data arrived (§7.12), uninterpreted.
    SpecificData {
        /// The Device ID it came on.
        address: DeviceId,
        /// The Profile it belongs to.
        profile: id::Id,
        /// The data.
        data: SevenBitData<U28>,
    },
}

/// A request that cannot be made.
///
/// See M2-101 §7.8 and M2-102 §2.5.1 (Maximum Number of Channels).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum RequestError {
    /// The same request, or a Set On or Off of the same Profile at the same
    /// address, is still waiting for its answer.
    #[error("a request for that Profile at that address is already pending")]
    AlreadyPending,
    /// A Set Profile On asks for more Channels than the peer declared as the
    /// Profile's maximum (M2-102 §2.5.1; M2-120 §3.1, §A.3).
    #[error("{} Channels requested, past the declared maximum {}", .requested.get(), .max.get())]
    OverMaximum {
        /// The count asked.
        requested: profile_configuration::NumberOfChannels,
        /// The count the peer declared.
        max: profile_configuration::NumberOfChannels,
    },
}

/// What the table holds about one Profile of a peer at one address: whether it is enabled,
/// with how many Channels, and the most Channels it can use.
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

    /// The most Channels the Profile can use, as declared by the Registered Target
    /// Data `Number of MIDI Channels` (M2-102 §2.5.1): `None` while none was read
    /// or declared.
    #[must_use]
    pub const fn max(&self) -> Option<profile_configuration::NumberOfChannels> {
        self.max
    }

    /// Returns `true` if `channels` is within the declared maximum. Any count is allowed
    /// while the maximum is unknown.
    #[must_use]
    pub fn allows(&self, channels: profile_configuration::NumberOfChannels) -> bool {
        self.max.is_none_or(|max| channels <= max)
    }

    /// Enabled or disabled.
    #[must_use]
    pub const fn state(&self) -> profile_configuration::State {
        self.state
    }

    /// The Number Channels of the last Enabled or Disabled Report of a Version 2
    /// peer, `None` while none arrived (a Reply to Profile Inquiry carries no count).
    #[must_use]
    pub const fn channels(&self) -> Option<profile_configuration::NumberOfChannels> {
        self.channels
    }
}

/// The Profiles a peer supports, by address (a Channel, the Group or the Function Block) and
/// Profile Id.
///
/// See M2-101 §7.3 (Reply to Profile Inquiry).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Table {
    addresses: BTreeMap<DeviceId, BTreeMap<id::Id, Entry>>,
}

impl Table {
    /// The addresses with at least one Profile, Channels first, then the Group,
    /// then the Function Block.
    pub fn addresses(&self) -> impl Iterator<Item = DeviceId> + '_ {
        self.addresses.keys().copied()
    }

    /// The Profiles at one address, by Profile Id; none for an address with none.
    pub fn profiles(&self, address: DeviceId) -> impl Iterator<Item = (id::Id, &Entry)> + '_ {
        self.addresses
            .get(&address)
            .into_iter()
            .flat_map(|profiles| profiles.iter().map(|(id, entry)| (*id, entry)))
    }

    /// One Profile at one address.
    #[must_use]
    pub fn get(&self, address: DeviceId, profile: id::Id) -> Option<&Entry> {
        self.addresses.get(&address)?.get(&profile)
    }

    /// Whether the table has no Profile.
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

/// Asks one peer which Profiles it supports, and turns them on or off. Create one for each
/// peer a [`Device`](crate::device::Device) finds.
///
/// [`new`](Self::new) sends the first Profile Inquiry. The peer's answers, passed to
/// [`on_message`](Self::on_message), fill [`table`](Self::table).
///
/// # Examples
///
/// ```
/// use std::time::Duration;
/// use tutti_midi_ci::action::Action;
/// use tutti_midi_ci::profile_configuration::initiator::{Event, Initiator};
/// use tutti_midi_ci::Muid;
/// use tutti_ump::Instant;
///
/// let own = Muid::new(0x0123_4567).unwrap();
/// let peer = Muid::new(0x0765_4321).unwrap();
/// let mut out: Vec<Action<Event>> = Vec::new();
/// let initiator = Initiator::new(own, peer, Duration::from_secs(1), Instant::from_micros(0), &mut out);
///
/// // The Profile Inquiry to send to the peer.
/// assert_eq!(out.len(), 1);
/// assert!(out[0].message().is_some());
/// // Nothing is known until the peer's final Reply arrives.
/// assert!(!initiator.has_reply_to_profile_inquiry());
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
}

impl Initiator {
    /// Creates an Initiator for `peer`, from this device's MUID `own`, and puts in `out` the
    /// Profile Inquiry to the Function Block that starts it at `now`.
    ///
    /// `reply_timeout` is how long to wait for each reply. M2-101 gives no value for Profile
    /// Configuration, so you choose one.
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
        };
        initiator.inquire_profiles(now, out);
        initiator
    }

    /// The peer's MUID.
    #[must_use]
    pub fn peer(&self) -> Muid {
        self.link.peer
    }

    /// The Profiles the peer is known to support.
    #[must_use]
    pub fn table(&self) -> &Table {
        &self.table
    }

    /// Returns `true` once the peer has sent its last Reply to the Profile Inquiry, so
    /// [`table`](Self::table) lists all of its Profiles. While a new inquiry is waiting, the
    /// table mixes old and new data, because each Reply replaces the table one address at a
    /// time.
    #[must_use]
    pub fn has_reply_to_profile_inquiry(&self) -> bool {
        matches!(self.inquiry, Handshake::Reply(()))
    }

    /// Sends a new Profile Inquiry to the Function Block, replacing one that is still
    /// waiting. The action to send is put in `out`. The table is kept until the final Reply
    /// replaces it.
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

    /// Asks the peer to enable `profile` at `target`. The Set Profile On to send is put in
    /// `out`, and the answer arrives as an [`Event::Resolved`].
    ///
    /// # Errors
    ///
    /// [`RequestError::AlreadyPending`] when a Set On or Off of that Profile at
    /// that address is waiting; [`RequestError::OverMaximum`] when `target`
    /// names more Channels than the peer declared for the Profile
    /// ([`Entry::max`]): nothing is sent, and a maximum not yet known
    /// refuses nothing.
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

    /// Asks the peer to disable `profile` at `address`. The Set Profile Off to send is put in
    /// `out`, and the answer arrives as an [`Event::Resolved`].
    ///
    /// # Errors
    ///
    /// [`RequestError::AlreadyPending`] as for [`set_profile_on`](Self::set_profile_on).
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

    /// Asks the peer for the detail of `profile` at `address` that `target` names. The
    /// Profile Details Inquiry to send is put in `out`, and the answer arrives as an
    /// [`Event::Resolved`] with a [`Reply::DetailsReply`].
    ///
    /// # Errors
    ///
    /// [`RequestError::AlreadyPending`] when the same inquiry is waiting.
    pub fn inquire_profile_details(
        &mut self,
        address: DeviceId,
        profile: id::Id,
        target: InquiryTarget,
        now: Instant,
        out: &mut impl Extend<Action<Event>>,
    ) -> Result<(), RequestError> {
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

    /// Asks for the Registered Target Data `Number of MIDI Channels` (M2-102 §2.5.1)
    /// of every Profile the peer lists on a Channel without a declared maximum, so
    /// that [`set_profile_on`](Self::set_profile_on) can refuse a request over it. An inquiry already
    /// waiting for the same answer is not asked again. Nothing is sent, and `out` is left
    /// unchanged, when every Profile on a Channel already has a declared maximum.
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
    /// When [`on_timeout`](Self::on_timeout) is next needed: `None` while nothing waits.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        iter::once(self.inquiry.deadline())
            .chain(self.pending.iter().map(|pending| pending.wait))
            .fold(None, earlier)
    }

    /// A CI message of the connection's Group arrived: kept, or ignored when it is not this
    /// peer's.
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

    /// Time has passed: every wait that has run out ends as an action of its own. Calling it
    /// early is harmless: a wait that has not run out is kept.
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
