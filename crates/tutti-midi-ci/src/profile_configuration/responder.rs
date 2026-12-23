//! [`SupportedProfiles`], the Profiles a device offers, and the Responder that answers
//! Profile Configuration from it (M2-101 §7, M2-102 §2.4 to §2.7).
//!
//! The Responder answers a peer's Profile Configuration messages from the Profiles the
//! device offers. It sends no bytes and keeps no clock: each step puts the [`Action`]s to
//! carry out in the collection it is given. A [`Device`](crate::device::Device) holds one and
//! passes it the Profile messages addressed to the device.
//!
//! # Behavior
//!
//! - Profile Inquiry (§2.4): on a Channel or the Group, one Reply for that address; on the
//!   Function Block, a Reply for each Channel with Profiles, in Channel order, then the
//!   Group's if it has any, then the Function Block's, which comes last whether or not it lists
//!   any and so shows that no further Replies follow.
//! - Set Profile On and Off (§2.6, §2.7): the Profile at that address is switched and the
//!   Enabled or Disabled Report goes to the Broadcast MUID. A Profile that is not offered at the
//!   address is a NAK, Status `0x04`. A Profile that cannot be switched is answered with the
//!   Report of the state it keeps: an entry that is [`fixed`](SupportedProfile::fixed), a Set On
//!   for more NumberOfChannels than the entry's maximum (§2.5.1), and a Profile its [`profile_configuration::rule::Rule`] does
//!   not admit (the MPE Profile's zones share no Channel, M2-120 §3.4).
//!   A switch that changed the Profile is a [`Event::SetProfile`].
//! - Profile Details Inquiry (§2.5.1): the Registered Target Data `Number of MIDI
//!   NumberOfChannels` is the NumberOfChannels in use and the entry's maximum. Any other target
//!   the Profile's specification defines is answered with the data the offer has for it
//!   ([`SupportedProfiles::with_details`]). M2-102 says nothing of a target not defined: it is
//!   answered with a generic NAK (Status `0x00`) carrying the Profile Id.
//! - A new offer replaces the old one. Each entry that differs from the previous offer is
//!   reported to peers: a new entry is reported Added (§7.4), and also Enabled if it is
//!   enabled; an entry that is gone is reported Disabled if it was enabled, then Removed
//!   (§7.5); an entry whose state or NumberOfChannels changed is reported Enabled or Disabled. An
//!   entry that changed takes the app's value and drops any switch a peer made; an
//!   unchanged entry keeps the switch. An entry the app disables keeps the NumberOfChannels it last
//!   used (at most its maximum), as a peer's Set Profile Off does.
//! - An offer cannot hold an invalid entry ([`SupportedProfiles::try_from`]): a count above the maximum;
//!   [`SupportedProfiles::admitted`] holds it to a [`profile_configuration::rule::Rule`] too.

use super::details::{self, InquiryTarget};
use super::rule::AdmitAll;
use super::{Lists, id};
use crate::device::Event;
use crate::header::{DeviceId, Header, Muid};
use crate::message::{self, MESSAGE_FORMAT_VERSION, nak_message};
use crate::seven_bit::SevenBitData;
use crate::{Action, nak, profile_configuration};
use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;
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

/// A Profile a device offers at one Channel, Group or Function Block, and whether it is
/// enabled.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::profile_configuration::NumberOfChannels;
/// use tutti_midi_ci::profile_configuration::responder::SupportedProfile;
///
/// // A Profile that can use up to 4 NumberOfChannels, enabled on 2 of them, which peers may not switch.
/// let entry = SupportedProfile::new(NumberOfChannels::new(4).unwrap())
///     .enabled(NumberOfChannels::new(2).unwrap())
///     .fixed();
/// // The entry differs from the same Profile left disabled.
/// assert_ne!(entry, SupportedProfile::new(NumberOfChannels::new(4).unwrap()));
/// ```
///
/// See M2-101 §7.3 (Reply to Profile Inquiry).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SupportedProfile {
    enabled: Option<profile_configuration::NumberOfChannels>,
    max: profile_configuration::NumberOfChannels,
    switching: PeerSwitching,
}

impl SupportedProfile {
    /// Creates a disabled entry for a Profile that can use at most `max` NumberOfChannels.
    /// Peers may switch it until [`fixed`](Self::fixed) is called.
    ///
    /// Use 1 for a Profile at a single Channel address. At a Group or Function Block
    /// address use `NumberOfChannels::new(0)`: the count is then the width of that address
    /// (M2-102 §2.5.1).
    ///
    /// [`NumberOfChannels::new(0)`]: profile_configuration::NumberOfChannels::new
    #[must_use]
    pub const fn new(max: profile_configuration::NumberOfChannels) -> Self {
        Self {
            enabled: None,
            max,
            switching: PeerSwitching::Allowed,
        }
    }

    /// Returns this entry enabled, using `channels` NumberOfChannels.
    #[must_use]
    pub const fn enabled(self, channels: profile_configuration::NumberOfChannels) -> Self {
        Self {
            enabled: Some(channels),
            ..self
        }
    }

    /// Returns this entry with peers forbidden to switch the Profile. A peer's Set Profile On
    /// or Off is answered with the state the entry keeps.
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

    /// The table entry of this entry; `idle` is the NumberOfChannels a disabled entry last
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

/// `count` as the Number of NumberOfChannels of `address`: 0 for a Group or Function Block.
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

/// Why an entry cannot be part of a [`SupportedProfiles`].
///
/// See M2-101 §7.3 and M2-102 §2.5.1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum SupportedProfilesError {
    /// The entry is enabled with more NumberOfChannels than its maximum: a Responder never
    /// reports a count above its declared maximum (M2-102 §2.5.1).
    #[error("{} Channels in use, past the declared maximum {}", .enabled.get(), .max.get())]
    OverMaximum {
        /// The NumberOfChannels the entry is enabled with.
        enabled: profile_configuration::NumberOfChannels,
        /// Its maximum.
        max: profile_configuration::NumberOfChannels,
    },
    /// A Channel entry has a maximum of no NumberOfChannels, or is enabled with none. On a
    /// Channel the count includes the Manager and all Members, so it is at least 1. A
    /// count of 0 is only valid for a Group or Function Block (M2-101 §7.8, §7.10).
    #[error("a Profile on a Channel uses at least 1 Channel")]
    NoChannels,
    /// More Profiles at one address than a Reply to Profile Inquiry lists: each of its two lists
    /// counts its Ids in two 7-bit bytes ([`profile_configuration::List::MAX_LEN`], M2-102 §2.4), and an address
    /// whose Profiles are all enabled, or all disabled, fills one list.
    #[error(
        "more than {} Profiles at one address",
        profile_configuration::List::MAX_LEN
    )]
    TooManyProfiles {
        /// The address.
        address: DeviceId,
    },
    /// The rule given to [`SupportedProfiles::admitted`] refuses the entry: it enables a Profile the
    /// rule does not admit alongside the entries of the offer before it.
    #[error("the Profile rule refuses to enable the Profile at that address")]
    NotAdmitted {
        /// The address of the entry.
        address: DeviceId,
        /// Its Profile.
        profile: id::Id,
    },
    /// Details were given for a Profile the offer has no entry for at the address.
    #[error("no entry for the Profile at that address")]
    NotOffered {
        /// The address.
        address: DeviceId,
        /// The Profile.
        profile: id::Id,
    },
    /// Details were given for [`InquiryTarget::NUMBER_OF_CHANNELS`], which the Responder answers
    /// from the entry.
    #[error("the Number of MIDI Channels is answered from the entry")]
    NumberOfChannelsDetails,
}

/// The Profiles a device offers, keyed by address (a Channel, the Group or the Function
/// Block, a [`DeviceId`]) and Profile Id. Two offers are equal when they hold the same
/// entries.
///
/// Build one with [`SupportedProfiles::try_from`] and give it to
/// [`Device::set_supported_profiles`](crate::device::Device::set_supported_profiles).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::header::DeviceId;
/// use tutti_midi_ci::profile_configuration::NumberOfChannels;
/// use tutti_midi_ci::profile_configuration::responder::{SupportedProfiles, SupportedProfile};
/// use tutti_midi_ci::profile_configuration::id;
/// use tutti_midi1::MidiChannel;
///
/// let id = id::Id::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap();
/// let one = NumberOfChannels::new(1).unwrap();
/// let offer = SupportedProfiles::try_from(vec![(
///     DeviceId::Channel(MidiChannel::MIN),
///     id,
///     SupportedProfile::new(one).enabled(one),
/// )])
/// .unwrap();
/// assert!(!offer.is_empty());
/// ```
///
/// See M2-101 §7.3 (Reply to Profile Inquiry).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct SupportedProfiles {
    entries: BTreeMap<(DeviceId, id::Id), SupportedProfile>,
    /// The Inquiry Target Data of each Profile Details Inquiry the offer answers.
    details: BTreeMap<(DeviceId, id::Id, InquiryTarget), SevenBitData<U14>>,
}

impl SupportedProfiles {
    fn insert(
        &mut self,
        address: DeviceId,
        profile: id::Id,
        entry: SupportedProfile,
    ) -> Result<(), SupportedProfilesError> {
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

    /// Returns this offer answering a Profile Details Inquiry for `target` of `profile` at
    /// `address` with `data`, in place of any data it had for that target. The format of the
    /// data is the Profile specification's to say (M2-102 §2.5 and §3.3).
    ///
    /// # Errors
    ///
    /// [`SupportedProfilesError::NotOffered`] if there is no entry for `profile` at `address`,
    /// and [`SupportedProfilesError::NumberOfChannelsDetails`] for
    /// [`InquiryTarget::NUMBER_OF_CHANNELS`], which the Responder answers itself (§2.5.1).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci::header::DeviceId;
    /// use tutti_midi_ci::profile_configuration::NumberOfChannels;
    /// use tutti_midi_ci::profile_configuration::details::InquiryTarget;
    /// use tutti_midi_ci::profile_configuration::id;
    /// use tutti_midi_ci::profile_configuration::responder::{SupportedProfile, SupportedProfiles};
    /// use tutti_midi_ci::seven_bit::SevenBitData;
    /// use tutti_midi1::{MidiChannel, U7, U14};
    ///
    /// let id = id::Id::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap();
    /// let at = DeviceId::Channel(MidiChannel::MIN);
    /// let offer = SupportedProfiles::try_from(vec![(
    ///     at,
    ///     id,
    ///     SupportedProfile::new(NumberOfChannels::new(1).unwrap()),
    /// )])?
    /// .with_details(
    ///     at,
    ///     id,
    ///     InquiryTarget::new(U7::new(0x01).unwrap()),
    ///     SevenBitData::<U14>::try_from(vec![0x01]).unwrap(),
    /// )?;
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

    /// Returns `true` if nothing is offered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Returns this offer if `rule` admits each of its enabled entries alongside the enabled
    /// entries before it, in order of address and Profile.
    ///
    /// # Errors
    ///
    /// [`SupportedProfilesError::NotAdmitted`] for the first enabled entry the rule refuses.
    pub fn admitted(
        self,
        rule: &dyn profile_configuration::rule::Rule,
    ) -> Result<Self, SupportedProfilesError> {
        let mut enabled = profile_configuration::initiator::Table::default();
        for (&(address, profile), entry) in &self.entries {
            let Some(count) = entry.enabled else {
                continue;
            };
            if !rule.admit(&enabled, address, profile, count) {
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

    /// Creates the offer of `entries`, each an entry for a Profile at an address. A later
    /// entry replaces an earlier one for the same Profile and address. A Group or Function
    /// Block has no Channel count: its entry's maximum and count become 0, the width of the
    /// address, so entries that differ only in a count that means nothing there are equal.
    ///
    /// # Errors
    ///
    /// [`SupportedProfilesError::NoChannels`] for a Channel entry with no NumberOfChannels as its maximum
    /// or enabled count; [`SupportedProfilesError::OverMaximum`] for an entry enabled with more NumberOfChannels than its
    /// maximum (M2-102 §2.5.1).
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
        if offered.switching == PeerSwitching::Fixed
            || !kept.allows(count)
            || !self.rule.admit(&self.table, address, profile, count)
        {
            out.extend([report(own, address, profile, &kept)]);
            return;
        }
        let now = profile_configuration::initiator::Entry::new(
            profile_configuration::State::Enabled,
            Some(count),
            kept.max(),
        );
        self.switched(own, peer, address, profile, kept, now, out);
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
