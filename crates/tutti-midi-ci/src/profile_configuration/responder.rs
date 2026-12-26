//! [`SupportedProfiles`]: the Profiles your device offers to others.
//!
//! List each Profile and where it is (a Channel, the Group or the Function Block), then give the
//! list to [`Device::set_supported_profiles`](crate::device::Device::set_supported_profiles). The
//! device answers the other side's questions from it (M2-101 §7, M2-102 §2.4 to §2.7):
//!
//! - "Which Profiles do you have?" gets your list.
//! - "Turn it on" or "off" switches the Profile and tells everybody.
//! - A Profile that is not offered at that address is refused with a NAK, status `0x04`.
//! - A Profile that may not be switched is answered with the state it keeps.
//!
//! A Profile may not be switched when its entry is [`fixed`](SupportedProfile::fixed), when too
//! many Channels are asked for, or when your [`Rule`](crate::profile_configuration::rule::Rule)
//! says no.
//!
//! # Details
//!
//! A question on the Function Block gets one Reply for each Channel with Profiles, then the
//! Group's, then the Function Block's, which comes last even when empty (§2.4).
//!
//! A question about the number of Channels is answered from the entry. Any other defined detail
//! is answered with what you gave [`SupportedProfiles::with_details`]. M2-102 says nothing of
//! a detail that is not defined: it gets a plain NAK (status `0x00`) naming the Profile.
//!
//! A new offer replaces the old one, and each change is reported to peers. A changed entry takes
//! your value and drops a switch a peer made. An unchanged one keeps it. An entry you turn off
//! keeps the Channel count it last used.

use super::details::{self, InquiryTarget};
use super::rule::{Admission, AdmitAll};
use super::{Lists, id};
use crate::device::Event;
use crate::header::{DeviceId, Header, Muid};
use crate::message::{self, MESSAGE_FORMAT_VERSION, nak_message};
use crate::seven_bit::SevenBitData;
use crate::{Action, nak, profile_configuration};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::sync::Arc;
use alloc::vec::Vec;
use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::{U7, U14};

/// Whether a peer's Set Profile On or Off may switch an offered Profile.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum PeerSwitching {
    /// A peer may switch it.
    #[default]
    Allowed,
    /// Only the app switches it: a peer's request is answered with the state kept.
    Fixed,
}

/// One Profile your device offers at one address: whether it is on, and what peers may do.
///
/// Put it in a [`SupportedProfiles`].
///
/// See M2-101 §7.3 (Reply to Profile Inquiry).
///
/// # Examples
///
/// A Profile that can use up to 4 Channels, on with 2 of them, which peers may not switch:
///
/// ```
/// use tutti_midi_ci::profile_configuration::NumberOfChannels;
/// use tutti_midi_ci::profile_configuration::responder::SupportedProfile;
///
/// let four = NumberOfChannels::new(4).unwrap();
/// let entry = SupportedProfile::new(four)
///     .enabled(NumberOfChannels::new(2).unwrap())
///     .fixed();
/// // Not the same as the Profile left off.
/// assert_ne!(entry, SupportedProfile::new(four));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SupportedProfile {
    enabled: Option<profile_configuration::NumberOfChannels>,
    max: profile_configuration::NumberOfChannels,
    switching: PeerSwitching,
}

impl SupportedProfile {
    /// Creates an entry that is off and can use at most `max` Channels.
    ///
    /// Use 1 for a Profile on one Channel. For a Group or Function Block the count means nothing:
    /// use 0 (M2-102 §2.5.1). Peers may switch the Profile until you call [`fixed`](Self::fixed).
    ///
    /// See the [`SupportedProfile`] example.
    #[must_use]
    pub const fn new(max: profile_configuration::NumberOfChannels) -> Self {
        Self {
            enabled: None,
            max,
            switching: PeerSwitching::Allowed,
        }
    }

    /// Returns this entry turned on, using `channels` Channels.
    ///
    /// See the [`SupportedProfile`] example.
    #[must_use]
    pub const fn enabled(self, channels: profile_configuration::NumberOfChannels) -> Self {
        Self {
            enabled: Some(channels),
            ..self
        }
    }

    /// Returns this entry with peers forbidden to switch it.
    ///
    /// A peer's request is answered with the state the entry keeps.
    ///
    /// See the [`SupportedProfile`] example.
    #[must_use]
    pub const fn fixed(self) -> Self {
        Self {
            switching: PeerSwitching::Fixed,
            ..self
        }
    }

    /// The entry at `address`: a Group or Function Block has no count, so its
    /// maximum and count are the width of the address and carry no other value.
    fn normalised(self, address: DeviceId) -> Self {
        Self {
            enabled: self.enabled.map(|count| channels_at(address, count)),
            max: channels_at(address, self.max),
            ..self
        }
    }

    /// The table entry of this entry; `idle` is the Channel count a disabled entry last
    /// used, if it had been enabled.
    fn applied(
        &self,
        idle: Option<profile_configuration::NumberOfChannels>,
    ) -> profile_configuration::initiator::Entry {
        let count = self
            .enabled
            .or_else(|| idle.map(|last| last.min(self.max)))
            .unwrap_or(self.max);
        profile_configuration::initiator::Entry::new(
            self.enabled
                .map_or(profile_configuration::State::Disabled, |_| {
                    profile_configuration::State::Enabled
                }),
            Some(count),
            Some(self.max),
        )
    }
}

/// `count` as the Number of Channels of `address`: 0 for a Group or Function Block.
const fn channels_at(
    address: DeviceId,
    count: profile_configuration::NumberOfChannels,
) -> profile_configuration::NumberOfChannels {
    match address {
        DeviceId::Channel(_) => count,
        DeviceId::Group | DeviceId::FunctionBlock => {
            profile_configuration::NumberOfChannels::BY_ADDRESS
        }
    }
}

/// Why a list of offered Profiles cannot be built.
///
/// See M2-101 §7.3 and M2-102 §2.5.1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum SupportedProfilesError {
    /// An entry is on with more Channels than its maximum (M2-102 §2.5.1).
    #[error("{} Channels in use, past the declared maximum {}", .enabled.get(), .max.get())]
    OverMaximum {
        /// The count it is on with.
        enabled: profile_configuration::NumberOfChannels,
        /// Its maximum.
        max: profile_configuration::NumberOfChannels,
    },
    /// A Channel entry uses no Channels. On a Channel the count includes that Channel, so it is at
    /// least 1. Only a Group or Function Block may count 0 (M2-101 §7.8, §7.10).
    #[error("a Profile on a Channel uses at least 1 Channel")]
    NoChannels,
    /// One address has more Profiles than a reply can list: 16383 (M2-102 §2.4).
    #[error(
        "more than {} Profiles at one address",
        profile_configuration::List::MAX_LEN
    )]
    TooManyProfiles {
        /// The address.
        address: DeviceId,
    },
    /// Your [`Rule`](profile_configuration::rule::Rule) refused an entry.
    #[error("the Profile rule refuses to enable the Profile at that address")]
    NotAdmitted {
        /// Its address.
        address: DeviceId,
        /// Its Profile.
        profile: id::Id,
    },
    /// You gave details for a Profile the list does not have at that address.
    #[error("no entry for the Profile at that address")]
    NotOffered {
        /// The address.
        address: DeviceId,
        /// The Profile.
        profile: id::Id,
    },
    /// A manufacturer's Profile under the id kept for non-commercial use (M2-101 Appendix D).
    #[error("special id 0x7C is not for a manufacturer's Profile")]
    NonCommercialId {
        /// Where it was to be offered.
        address: DeviceId,
        /// The Profile.
        profile: id::Id,
    },
    /// You gave details for [`InquiryTarget::NUMBER_OF_CHANNELS`], which is answered from the
    /// entry.
    #[error("the Number of MIDI Channels is answered from the entry")]
    NumberOfChannelsDetails,
}

/// All the Profiles your device offers, keyed by address and Profile Id.
///
/// Build one with `try_from` and give it to
/// [`Device::set_supported_profiles`](crate::device::Device::set_supported_profiles). Two lists
/// are equal when their entries are.
///
/// See M2-101 §7.3 (Reply to Profile Inquiry).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::header::DeviceId;
/// use tutti_midi_ci::profile_configuration::{id::Id, NumberOfChannels};
/// use tutti_midi_ci::profile_configuration::responder::{SupportedProfile, SupportedProfiles};
/// use tutti_midi1::MidiChannel;
///
/// let id = Id::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap();
/// let one = NumberOfChannels::new(1).unwrap();
/// let offer = SupportedProfiles::try_from(vec![(
///     DeviceId::Channel(MidiChannel::MIN),
///     id,
///     SupportedProfile::new(one).enabled(one),
/// )])
/// .unwrap();
/// assert!(!offer.is_empty());
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct SupportedProfiles {
    entries: BTreeMap<(DeviceId, id::Id), SupportedProfile>,
    /// The Inquiry Target Data of each Profile Details Inquiry the offer answers.
    details: BTreeMap<(DeviceId, id::Id, InquiryTarget), SevenBitData<U14>>,
    announced: BTreeSet<(DeviceId, id::Id, InquiryTarget)>,
}

impl SupportedProfiles {
    fn insert(
        &mut self,
        address: DeviceId,
        profile: id::Id,
        entry: SupportedProfile,
    ) -> Result<(), SupportedProfilesError> {
        if let id::Id::Manufacturer(own) = profile
            && own.manufacturer() == ManufacturerId::MIDI2_NON_COMMERCIAL
        {
            return Err(SupportedProfilesError::NonCommercialId { address, profile });
        }
        let entry = entry.normalised(address);
        if matches!(address, DeviceId::Channel(_))
            && (entry.max.is_by_address()
                || entry
                    .enabled
                    .is_some_and(profile_configuration::NumberOfChannels::is_by_address))
        {
            return Err(SupportedProfilesError::NoChannels);
        }
        if let Some(enabled) = entry.enabled
            && enabled > entry.max
        {
            return Err(SupportedProfilesError::OverMaximum {
                enabled,
                max: entry.max,
            });
        }
        if self.entries.len() >= profile_configuration::List::MAX_LEN
            && !self.entries.contains_key(&(address, profile))
            && self.entries.keys().filter(|(at, _)| *at == address).count()
                >= profile_configuration::List::MAX_LEN
        {
            return Err(SupportedProfilesError::TooManyProfiles { address });
        }
        self.entries.insert((address, profile), entry);
        Ok(())
    }

    fn get(&self, address: DeviceId, profile: id::Id) -> Option<&SupportedProfile> {
        self.entries.get(&(address, profile))
    }

    /// The Profile a Set Profile On naming `requested` enables at `address`: `requested`,
    /// or for the Level `0x7F` ("Highest Possible", M2-102 Table 13) the highest
    /// Level offered of that Profile; `requested` again when nothing is offered.
    fn resolve(&self, address: DeviceId, requested: id::Id) -> id::Id {
        if self.entries.contains_key(&(address, requested)) {
            return requested;
        }
        self.entries
            .keys()
            .filter(|(at, offered)| *at == address && requested.is_met_by(*offered))
            .map(|&(_, offered)| offered)
            .max_by_key(|offered| match offered {
                id::Id::Standard(standard) => standard.level(),
                id::Id::Manufacturer(_) => U7::MIN,
            })
            .unwrap_or(requested)
    }

    /// Returns this list, also answering the detail question `target` about `profile` with `data`.
    ///
    /// It replaces any data given for that detail before. The Profile's specification says what the
    /// bytes mean (M2-102 §2.5, §3.3).
    ///
    /// # Errors
    ///
    /// Returns [`SupportedProfilesError::NotOffered`] if the list has no `profile` at `address`.
    /// Returns [`SupportedProfilesError::NumberOfChannelsDetails`] for
    /// [`InquiryTarget::NUMBER_OF_CHANNELS`], which is answered from the entry (§2.5.1).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci::header::DeviceId;
    /// use tutti_midi_ci::profile_configuration::{id::Id, NumberOfChannels};
    /// use tutti_midi_ci::profile_configuration::details::InquiryTarget;
    /// use tutti_midi_ci::profile_configuration::responder::{SupportedProfile, SupportedProfiles};
    /// use tutti_midi_ci::seven_bit::SevenBitData;
    /// use tutti_midi1::{MidiChannel, U7, U14};
    ///
    /// let id = Id::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap();
    /// let at = DeviceId::Channel(MidiChannel::MIN);
    /// let entry = SupportedProfile::new(NumberOfChannels::new(1).unwrap());
    /// let target = InquiryTarget::new(U7::new(0x01).unwrap());
    /// let data = SevenBitData::<U14>::try_from(vec![0x01]).unwrap();
    ///
    /// let offer = SupportedProfiles::try_from(vec![(at, id, entry)])?
    ///     .with_details(at, id, target, data)?;
    /// assert!(!offer.is_empty());
    /// # Ok::<(), tutti_midi_ci::profile_configuration::responder::SupportedProfilesError>(())
    /// ```
    pub fn with_details(
        mut self,
        address: DeviceId,
        profile: id::Id,
        target: InquiryTarget,
        data: SevenBitData<U14>,
    ) -> Result<Self, SupportedProfilesError> {
        if target == InquiryTarget::NUMBER_OF_CHANNELS {
            return Err(SupportedProfilesError::NumberOfChannelsDetails);
        }
        if !self.entries.contains_key(&(address, profile)) {
            return Err(SupportedProfilesError::NotOffered { address, profile });
        }
        self.details.insert((address, profile, target), data);
        Ok(self)
    }

    /// Marks the details of `target` as ones a change is told of, without being asked (M2-102
    /// §2.5, M2-125 §7.1.2).
    ///
    /// When a later [offer](crate::device::Device::set_supported_profiles) holds other data for
    /// them, every peer that supports Profiles gets the Details Reply. Only a target whose Profile
    /// allows this may be marked.
    ///
    /// # Errors
    ///
    /// Returns [`SupportedProfilesError::NotOffered`] if no details were set for `target`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci::header::DeviceId;
    /// use tutti_midi_ci::profile_configuration::NumberOfChannels;
    /// use tutti_midi_ci::profile_configuration::details::InquiryTarget;
    /// use tutti_midi_ci::profile_configuration::id::Id;
    /// use tutti_midi_ci::profile_configuration::responder::{SupportedProfile, SupportedProfiles};
    /// use tutti_midi_ci::seven_bit::SevenBitData;
    /// use tutti_midi1::{U7, U14};
    ///
    /// let drums = Id::from_bytes([0x7E, 0x20, 0x03, 0x01, 0x01]).unwrap();
    /// let at = DeviceId::Group;
    /// let one = NumberOfChannels::new(1).unwrap();
    /// let target = InquiryTarget::new(U7::new(1).unwrap());
    /// let data = SevenBitData::<U14>::try_from(vec![0x01]).unwrap();
    /// let offer = SupportedProfiles::try_from(vec![(at, drums, SupportedProfile::new(one))])
    ///     .unwrap()
    ///     .with_details(at, drums, target, data)
    ///     .unwrap()
    ///     .with_announced_details(at, drums, target);
    /// assert!(offer.is_ok());
    /// ```
    pub fn with_announced_details(
        mut self,
        address: DeviceId,
        profile: id::Id,
        target: InquiryTarget,
    ) -> Result<Self, SupportedProfilesError> {
        let key = (address, profile, target);
        if !self.details.contains_key(&key) {
            return Err(SupportedProfilesError::NotOffered { address, profile });
        }
        self.announced.insert(key);
        Ok(self)
    }

    /// Returns `true` if nothing is offered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Returns this list if `rule` allows every Profile that is on, checked in order of address and
    /// Profile.
    ///
    /// # Errors
    ///
    /// Returns [`SupportedProfilesError::NotAdmitted`] for the first one the rule refuses.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci::header::DeviceId;
    /// use tutti_midi_ci::profile_configuration::{id::Id, NumberOfChannels};
    /// use tutti_midi_ci::profile_configuration::responder::{SupportedProfile, SupportedProfiles};
    /// use tutti_midi_ci::profile_configuration::rule::AdmitAll;
    ///
    /// let id = Id::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap();
    /// let zero = NumberOfChannels::new(0).unwrap();
    /// let offer = SupportedProfiles::try_from(vec![(
    ///     DeviceId::Group,
    ///     id,
    ///     SupportedProfile::new(zero).enabled(zero),
    /// )])?;
    /// assert_eq!(offer.clone().admitted(&AdmitAll), Ok(offer));
    /// # Ok::<(), tutti_midi_ci::profile_configuration::responder::SupportedProfilesError>(())
    /// ```
    pub fn admitted(
        self,
        rule: &dyn profile_configuration::rule::Rule,
    ) -> Result<Self, SupportedProfilesError> {
        let mut enabled = profile_configuration::initiator::Table::default();
        for (&(address, profile), entry) in &self.entries {
            let Some(count) = entry.enabled else {
                continue;
            };
            if rule.admit(&enabled, address, profile, count) != Admission::Admit {
                return Err(SupportedProfilesError::NotAdmitted { address, profile });
            }
            enabled.set(
                address,
                profile,
                profile_configuration::initiator::Entry::new(
                    profile_configuration::State::Enabled,
                    Some(count),
                    Some(entry.max),
                ),
            );
        }
        Ok(self)
    }
}

impl TryFrom<Vec<(DeviceId, id::Id, SupportedProfile)>> for SupportedProfiles {
    type Error = SupportedProfilesError;

    /// Creates the list from `entries`. A later entry replaces an earlier one for the same Profile
    /// and address.
    ///
    /// A Group or Function Block has no Channel count, so its entry's counts become 0.
    ///
    /// # Errors
    ///
    /// Returns [`SupportedProfilesError::NoChannels`] for a Channel entry with no Channels, and
    /// [`SupportedProfilesError::OverMaximum`] for one on with more than its maximum (M2-102
    /// §2.5.1).
    fn try_from(
        entries: Vec<(DeviceId, id::Id, SupportedProfile)>,
    ) -> Result<Self, SupportedProfilesError> {
        let mut offer = Self::default();
        for (address, profile, entry) in entries {
            offer.insert(address, profile, entry)?;
        }
        Ok(offer)
    }
}

/// The Responder of Profile Configuration: what is offered, and the state it is
/// in with the peers' switches.
#[derive(Clone, Debug)]
pub(crate) struct ProfileResponder {
    offer: SupportedProfiles,
    table: profile_configuration::initiator::Table,
    rule: Arc<dyn profile_configuration::rule::Rule>,
}

impl Default for ProfileResponder {
    fn default() -> Self {
        Self {
            offer: SupportedProfiles::default(),
            table: profile_configuration::initiator::Table::default(),
            rule: Arc::new(AdmitAll),
        }
    }
}

fn header(own: Muid, address: DeviceId) -> Header {
    Header {
        device_id: address,
        message_format_version: MESSAGE_FORMAT_VERSION,
        source: own,
    }
}

/// The Enabled or Disabled Report of `entry`.
fn report(
    own: Muid,
    address: DeviceId,
    profile: id::Id,
    entry: &profile_configuration::initiator::Entry,
) -> Action<Event> {
    let target = profile_configuration::Destination::from_parts(
        address,
        entry
            .channels()
            .unwrap_or(profile_configuration::NumberOfChannels::BY_ADDRESS),
    );
    let (header, channels) = (header(own, address), Some(target.channels()));
    Action::Send(match entry.state() {
        profile_configuration::State::Enabled => message::Message::ProfileConfiguration(
            profile_configuration::Message::EnabledReport(profile_configuration::EnabledReport {
                header,
                profile,
                channels,
            }),
        ),
        profile_configuration::State::Disabled => message::Message::ProfileConfiguration(
            profile_configuration::Message::DisabledReport(profile_configuration::DisabledReport {
                header,
                profile,
                channels,
            }),
        ),
    })
}

impl ProfileResponder {
    /// The Profiles enabled and offered now.
    pub(crate) const fn table(&self) -> &profile_configuration::initiator::Table {
        &self.table
    }

    /// Takes `rule` as what a Set Profile On is requested against.
    pub(crate) fn set_rule(&mut self, rule: Arc<dyn profile_configuration::rule::Rule>) {
        self.rule = rule;
    }

    /// Takes `offer` as what the device offers, Reporting what changed.
    pub(crate) fn offer(
        &mut self,
        own: Muid,
        offer: &SupportedProfiles,
        peers: &[Muid],
        out: &mut impl Extend<Action<Event>>,
    ) {
        if *offer == self.offer {
            return;
        }
        let before = core::mem::replace(&mut self.offer, offer.clone());
        for (&(address, profile), _) in before
            .entries
            .iter()
            .filter(|(key, _)| !offer.entries.contains_key(key))
        {
            if let Some(entry) = self.table.get(address, profile)
                && entry.state() == profile_configuration::State::Enabled
            {
                let disabled = profile_configuration::initiator::Entry::new(
                    profile_configuration::State::Disabled,
                    entry.channels(),
                    entry.max(),
                );
                out.extend([report(own, address, profile, &disabled)]);
            }
            self.table.remove(address, profile);
            out.extend([Action::Send(message::Message::ProfileConfiguration(
                profile_configuration::Message::RemovedReport(
                    profile_configuration::RemovedReport {
                        header: header(own, address),
                        profile,
                    },
                ),
            ))]);
        }
        for (&(address, profile), entry) in &offer.entries {
            let was = before.entries.get(&(address, profile));
            if was == Some(entry) {
                continue;
            }
            let kept = self.table.get(address, profile).copied();
            let applied = entry.applied(kept.and_then(|k| k.channels()));
            self.table.set(address, profile, applied);
            if was.is_none() {
                out.extend([Action::Send(message::Message::ProfileConfiguration(
                    profile_configuration::Message::AddedReport(
                        profile_configuration::AddedReport {
                            header: header(own, address),
                            profile,
                        },
                    ),
                ))]);
            }
            let reported = kept.is_none_or(|kept| {
                kept.state() != applied.state()
                    || (applied.state() == profile_configuration::State::Enabled
                        && kept.channels() != applied.channels())
            });
            if reported
                && (was.is_some() || applied.state() == profile_configuration::State::Enabled)
            {
                out.extend([report(own, address, profile, &applied)]);
            }
        }
        for key @ &(address, profile, target) in &offer.announced {
            let (Some(data), Some(old)) = (offer.details.get(key), before.details.get(key)) else {
                continue;
            };
            if data == old {
                continue;
            }
            out.extend(peers.iter().map(|&destination| {
                Action::Send(message::Message::ProfileConfiguration(
                    profile_configuration::Message::DetailsReply(
                        profile_configuration::DetailsReply {
                            header: header(own, address),
                            destination,
                            profile,
                            target,
                            data: data.clone(),
                        },
                    ),
                ))
            }));
        }
    }

    /// The answer to `message` if it is a Profile Configuration inquiry or request
    /// to the device of `own`.
    pub(crate) fn on_message(
        &mut self,
        own: Muid,
        message: &message::Message,
        out: &mut impl Extend<Action<Event>>,
    ) {
        match message {
            message::Message::ProfileConfiguration(profile_configuration::Message::Inquiry(
                profile_configuration::Inquiry {
                    header,
                    destination,
                },
            )) if *destination == own => self.inquiry(own, header.device_id, header.source, out),
            message::Message::ProfileConfiguration(
                profile_configuration::Message::SetProfileOn(profile_configuration::SetProfileOn {
                    header,
                    destination,
                    profile,
                    channels,
                }),
            ) if *destination == own => {
                self.set_on(
                    own,
                    header.source,
                    header.device_id,
                    *channels,
                    *profile,
                    out,
                );
            }
            message::Message::ProfileConfiguration(
                profile_configuration::Message::SetProfileOff(
                    profile_configuration::SetProfileOff {
                        header,
                        destination,
                        profile,
                    },
                ),
            ) if *destination == own => {
                self.set_off(own, header.source, header.device_id, *profile, out)
            }
            message::Message::ProfileConfiguration(
                profile_configuration::Message::DetailsInquiry(
                    profile_configuration::DetailsInquiry {
                        header,
                        destination,
                        profile,
                        target,
                    },
                ),
            ) if *destination == own => {
                self.details(own, header.source, header.device_id, *profile, *target, out)
            }
            _ => {}
        }
    }

    fn inquiry(
        &self,
        own: Muid,
        address: DeviceId,
        destination: Muid,
        out: &mut impl Extend<Action<Event>>,
    ) {
        let reply = |at: DeviceId| {
            Action::Send(message::Message::ProfileConfiguration(
                profile_configuration::Message::Reply(profile_configuration::Reply {
                    header: header(own, at),
                    destination,
                    profiles: self.lists(at),
                }),
            ))
        };
        match address {
            DeviceId::FunctionBlock => out.extend(
                self.table
                    .addresses()
                    .filter(|at| *at != DeviceId::FunctionBlock)
                    .chain([DeviceId::FunctionBlock])
                    .map(reply),
            ),
            _ => out.extend([reply(address)]),
        }
    }

    /// The two lists of the Reply for `address`: an offer holds at most `MAX_LEN` Profiles at an
    /// address ([`SupportedProfilesError::TooManyProfiles`]), so each list fits its count.
    fn lists(&self, address: DeviceId) -> Lists {
        let (mut enabled, mut disabled) = (Vec::new(), Vec::new());
        for (profile, entry) in self.table.profiles(address) {
            match entry.state() {
                profile_configuration::State::Enabled => enabled.push(profile),
                profile_configuration::State::Disabled => disabled.push(profile),
            }
        }
        let list = |ids: Vec<id::Id>| {
            profile_configuration::List::new(ids)
                .expect("an offer holds at most MAX_LEN Profiles at an address")
        };
        Lists::new(list(enabled), list(disabled))
    }

    /// The NAK for a Profile not offered at `address`.
    fn not_offered(
        own: Muid,
        destination: Muid,
        address: DeviceId,
        original: U7,
        profile: id::Id,
        out: &mut impl Extend<Action<Event>>,
    ) {
        out.extend([Action::Send(nak_message(
            header(own, address),
            destination,
            original,
            nak::Status::ProfileNotSupported,
            Some(profile),
        ))]);
    }

    fn set_on(
        &mut self,
        own: Muid,
        peer: Muid,
        address: DeviceId,
        channels: Option<profile_configuration::NumberOfChannels>,
        profile: id::Id,
        out: &mut impl Extend<Action<Event>>,
    ) {
        let requested = profile;
        let profile = self.offer.resolve(address, requested);
        let (Some(offered), Some(kept)) = (
            self.offer.get(address, profile).copied(),
            self.table.get(address, profile).copied(),
        ) else {
            return Self::not_offered(
                own,
                peer,
                address,
                profile_configuration::SetProfileOn::SUB_ID_2,
                requested,
                out,
            );
        };
        // A count of 0, or none from a Version 1 sender, takes the Channels the Profile last used.
        let count = channels_at(
            address,
            channels
                .filter(|count| !count.is_by_address())
                .or(kept.channels())
                .unwrap_or(offered.max),
        );
        let replaced = if offered.switching == PeerSwitching::Fixed || !kept.allows(count) {
            None
        } else {
            match self.rule.admit(&self.table, address, profile, count) {
                Admission::Admit => Some(Vec::new()),
                Admission::Replace(others) => self.replaceable(&others),
                Admission::Refuse => None,
            }
        };
        let Some(replaced) = replaced else {
            out.extend([report(own, address, profile, &kept)]);
            return;
        };
        for (at, other, entry) in replaced {
            let off = profile_configuration::initiator::Entry::new(
                profile_configuration::State::Disabled,
                entry.channels(),
                entry.max(),
            );
            self.switched(own, peer, at, other, entry, off, out);
        }
        let now = profile_configuration::initiator::Entry::new(
            profile_configuration::State::Enabled,
            Some(count),
            kept.max(),
        );
        self.switched(own, peer, address, profile, kept, now, out);
    }

    /// The enabled entries among `others`, or `None` if a peer may not turn one of them off.
    fn replaceable(
        &self,
        others: &[(DeviceId, id::Id)],
    ) -> Option<Vec<(DeviceId, id::Id, profile_configuration::initiator::Entry)>> {
        let mut found = Vec::new();
        for &(address, profile) in others {
            let Some(entry) = self.table.get(address, profile).copied() else {
                continue;
            };
            if entry.state() != profile_configuration::State::Enabled {
                continue;
            }
            let fixed = self
                .offer
                .get(address, profile)
                .is_some_and(|offered| offered.switching == PeerSwitching::Fixed);
            if fixed {
                return None;
            }
            found.push((address, profile, entry));
        }
        Some(found)
    }

    fn set_off(
        &mut self,
        own: Muid,
        peer: Muid,
        address: DeviceId,
        profile: id::Id,
        out: &mut impl Extend<Action<Event>>,
    ) {
        let (Some(offered), Some(kept)) = (
            self.offer.get(address, profile).copied(),
            self.table.get(address, profile).copied(),
        ) else {
            return Self::not_offered(
                own,
                peer,
                address,
                profile_configuration::SetProfileOff::SUB_ID_2,
                profile,
                out,
            );
        };
        if offered.switching == PeerSwitching::Fixed {
            out.extend([report(own, address, profile, &kept)]);
            return;
        }
        let now = profile_configuration::initiator::Entry::new(
            profile_configuration::State::Disabled,
            kept.channels(),
            kept.max(),
        );
        self.switched(own, peer, address, profile, kept, now, out);
    }

    /// Takes `now` for the Profile, Reports it, and says so if it changed.
    fn switched(
        &mut self,
        own: Muid,
        peer: Muid,
        address: DeviceId,
        profile: id::Id,
        kept: profile_configuration::initiator::Entry,
        now: profile_configuration::initiator::Entry,
        out: &mut impl Extend<Action<Event>>,
    ) {
        out.extend([report(own, address, profile, &now)]);
        if kept.state() != now.state() || kept.channels() != now.channels() {
            self.table.set(address, profile, now);
            out.extend([Action::Event(Event::SetProfile {
                peer,
                profile,
                destination: profile_configuration::Destination::from_parts(
                    address,
                    now.channels()
                        .unwrap_or(profile_configuration::NumberOfChannels::BY_ADDRESS),
                ),
                state: now.state(),
            })]);
        }
    }

    fn details(
        &self,
        own: Muid,
        destination: Muid,
        address: DeviceId,
        profile: id::Id,
        target: InquiryTarget,
        out: &mut impl Extend<Action<Event>>,
    ) {
        let Some(entry) = self.table.get(address, profile) else {
            return Self::not_offered(
                own,
                destination,
                address,
                profile_configuration::DetailsInquiry::SUB_ID_2,
                profile,
                out,
            );
        };
        let reply = |data| {
            Action::Send(message::Message::ProfileConfiguration(
                profile_configuration::Message::DetailsReply(profile_configuration::DetailsReply {
                    header: header(own, address),
                    destination,
                    profile,
                    target,
                    data,
                }),
            ))
        };
        if target != InquiryTarget::NUMBER_OF_CHANNELS {
            out.extend([match self.offer.details.get(&(address, profile, target)) {
                Some(data) => reply(data.clone()),
                None => Action::Send(nak_message(
                    header(own, address),
                    destination,
                    profile_configuration::DetailsInquiry::SUB_ID_2,
                    nak::Status::Nak,
                    Some(profile),
                )),
            }]);
            return;
        }
        let in_use = match entry.state() {
            profile_configuration::State::Enabled => entry
                .channels()
                .unwrap_or(profile_configuration::NumberOfChannels::BY_ADDRESS),
            profile_configuration::State::Disabled => {
                profile_configuration::NumberOfChannels::BY_ADDRESS
            }
        };
        let detail = details::NumberOfMidiChannels {
            in_use,
            maximum: entry
                .max()
                .unwrap_or(profile_configuration::NumberOfChannels::BY_ADDRESS),
        };
        out.extend([reply(detail.to_data())]);
    }
}

#[cfg(test)]
mod tests;
