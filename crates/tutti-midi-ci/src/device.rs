//! A [`Device`] announces itself, finds the other devices, and answers when they ask.
//!
//! Finding devices is called *Discovery*. A device sends a Discovery to everybody. Each device
//! that hears it sends back a Reply to Discovery, which names it.
//!
//! A [`Device`] sends nothing and reads no clock. You give it each MIDI-CI message that arrives
//! with [`on_message`](Device::on_message), and it tells you what to do in return, as a list of
//! [`Action`]s. Use one [`Device`] per Function Block of one connection, or per Group Terminal
//! Block where there are no Function Blocks (M2-101 §3.1). Each has its own MUID, however many
//! Groups it spans.
//!
//! The rules it follows are in M2-101 §3.3, §4, §5.5 to §5.9 and Appendix E.
//!
//! # Addresses
//!
//! Each device has a *MUID*, a random 28-bit address it gives itself. Two devices can pick the
//! same one by chance. The device then picks a new one and tells the others, and reports
//! [`Event::MuidChanged`].
//!
//! Every new MUID comes from the `entropy` closure you give to [`Builder::start`].
//!
//! # Searching
//!
//! [`Builder::start`], and every new MUID, begin a Discovery: the message goes to everybody,
//! with Output Path ID 0, because the device has one output (§4.1, §5.5, §5.5.4). Replies are
//! awaited for [`discovery::TIMEOUT`] (§5.5.5), then [`Event::DiscoveryTimeout`] is reported
//! once.
//!
//! Each Reply addressed to the device records a peer (§5.6). A peer that answers again is
//! reported again, and its details are replaced. One that does not answer stays. The limit
//! `max_peers` counts those kept.
//!
//! # Two devices with one MUID
//!
//! - **Two peers use one MUID** (§5.9.2). Two Replies in one Discovery share a sender. The
//!   device sends an Invalidate MUID for it and forgets it, even if the second Reply is late.
//! - **A peer uses this device's MUID** (§5.9.1). The device sees a Discovery from its own
//!   MUID that it did not send, or a Reply from its MUID to its MUID. It takes a new MUID,
//!   sends an Invalidate MUID for the old one and searches again.
//! - **Its own messages come back** through a MIDI Thru or a merge (Appendix A.1.1). They are
//!   ignored.
//! - **An Invalidate MUID arrives** (§5.9). If it names this device, all its requests end and
//!   it starts again with a new MUID. If it names a peer, the peer is dropped. It is never
//!   answered.
//!
//! # What it answers
//!
//! - **Profiles** (§7, M2-102 §2.4 to §2.7). Questions and requests are answered from
//!   [`Device::set_supported_profiles`]. With none offered, a Profile Inquiry gets two empty
//!   lists (§7.13) and the rest a NAK with status `0x04` naming the Profile (M2-101 §5.11.3).
//!   Saying the device supports Profiles is up to you, with
//!   [`Categories::PROFILE_CONFIGURATION`](crate::discovery::Categories::PROFILE_CONFIGURATION).
//!   Replies and reports are for the asking side, and are ignored. So is Profile Specific Data
//!   sent to a device with no Profiles.
//! - **Process Inquiry** (§9). A device that declares it answers the capabilities question with
//!   MIDI Message Report supported (§9.3, Table 42). A request for the report itself becomes
//!   [`Event::MidiMessageReportInquiry`]. A device that does not declare it refuses both with
//!   status `0x01`. A Channel you do not use is refused with
//!   [`Device::nak_message_report_inquiry`] (§9.5).
//! - **Messages it cannot handle** (§5.3, §5.11, Appendix E). A message addressed to it that it
//!   cannot read gets a NAK with the status of Table 16. So does a Property Exchange question
//!   when the device does not declare Property Exchange. One that does declare it leaves those
//!   to your Responder. Messages to everybody, an ACK and a NAK are never refused.
//! - **The Endpoint question** (§5.8). A device with a Product Instance Id
//!   ([`Builder::product_instance_id`]) gives it (§5.8.3.1). One without answers with a NAK of
//!   status `0x00`.
//!
//! It also asks each new peer that has a Function Block for its Product Instance Id, once
//! (§5.7). There is no retry or time limit, since the spec gives none. A peer that refuses or
//! never answers has no id.
//!
//! # Function Blocks
//!
//! A *Function Block* is a part of a device with its own MIDI ports. This device sends with Device
//! ID `0x7F`, and its Reply to Discovery names no Function Block unless you set one with
//! [`Builder::function_block`]. A device with Function Blocks must send a Function Block Info
//! Notification (M2-104 §7.1.8) when its MUID changes (§3.3.1). Do that on
//! [`Event::FunctionBlockInfoDue`].
//!
//! When a Function Block moves to other Groups or changes how many it covers, call
//! [`Device::invalidate_muid`] (§3.3.2).

use crate::discovery::{Categories, DiscoveryData, ReceivableMaximumSysExMessageSize, ReplyData};
use crate::header::{Destination, DeviceId, Header, Muid};
use crate::management::{self, endpoint};
use crate::message::{self, Decoded, MESSAGE_FORMAT_VERSION, nak_message};
use crate::process_inquiry::{self, MessageDataControl, ReportScope, SupportedFeatures};
use crate::profile_configuration::responder::ProfileResponder;
use crate::profile_configuration::{self, id};
use crate::timeout::has_passed;
use crate::{Action, discovery, nak, property_exchange};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::sync::Arc;
use alloc::vec::Vec;
use tutti_midi1::U7;
use tutti_midi1::device_inquiry::IdentityReply;
use tutti_ump::Instant;
use tutti_ump::function_block;
use tutti_ump::stream::ProductInstanceId;
use tutti_units::Losses;

/// The error of [`Device::discover`] while the last Discovery still waits for replies.
///
/// A Reply does not say which Discovery it answers. A second round inside the first would make
/// two Replies of one device look like two devices with one MUID (M2-101 §5.5.5, §5.9.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("a Discovery is still waiting for its replies")]
pub struct DiscoveryPendingError;

/// Something that happened to a [`Device`], such as another device being found or lost.
///
/// You get these as [`Action::Event`]. The other devices are called *peers*.
///
/// See M2-101 §5.5.5 (Timeout for Discovery), §5.9 (Invalidate MUID) and §9.5 (Inquiry: MIDI
/// Message Report).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Event {
    /// A peer answered the Discovery. [`Device::peer`] has its details.
    Discovered(Muid),
    /// More is known about a peer: its Product Instance Id arrived.
    EndpointInformation(Muid),
    /// A peer is gone or can no longer be trusted. Drop what you stored for it.
    ///
    /// It gave up its MUID, two devices were found using it, or this device changed its own.
    Invalidated(Muid),
    /// This device changed its MUID (M2-101 §5.9, §3.3.1).
    ///
    /// Another device used the same one, one asked for it, or you called
    /// [`Device::invalidate_muid`].
    ///
    /// Requests made under the old MUID are cancelled, and a new Discovery has started.
    MuidChanged {
        /// The address the device no longer has.
        old: Muid,
        /// The address it has now.
        new: Muid,
    },
    /// The Function Block this device speaks for has a new MUID, so send its information.
    ///
    /// Send the block's Function Block Info Notification (M2-101 §3.3.1, M2-104 §7.1.8). It
    /// follows [`Event::MuidChanged`], only if [`Builder::function_block`] was set.
    FunctionBlockInfoDue(function_block::Number),
    /// The time to reply to a Discovery ([`discovery::TIMEOUT`]) has passed.
    DiscoveryTimeout,
    /// A peer turned on or off one of the Profiles this device offers
    /// ([`Device::set_supported_profiles`]).
    ///
    /// The device has already sent the Report that confirms it. Where a Profile was turned on,
    /// reset the Control Change destinations of its Channels (M2-102 section 3.6.1): with
    /// `tutti-universal-sysex`'s receiver, call its `clear_controller_destinations` on each.
    SetProfile {
        /// The peer that asked.
        peer: Muid,
        /// The Profile.
        profile: id::Id,
        /// The part of the device it applies to, and how many Channels it uses there.
        destination: profile_configuration::Destination,
        /// Whether the Profile is now on or off.
        state: profile_configuration::State,
    },
    /// A peer asked for the current controller and note state (M2-101 §9.5).
    ///
    /// This crate keeps no MIDI state, so you send the answer: the Reply to MIDI Message Report,
    /// the messages, then the End of MIDI Message Report, in that order, on the scope's Device ID
    /// (§9.6 to §9.8). With the `receiver` feature, `process_inquiry::ReportResponder` writes
    /// that answer. Only a device that declares Process Inquiry gets this event.
    MidiMessageReportInquiry {
        /// The peer that asked, and the one to send the report to.
        peer: Muid,
        /// How much to report.
        message_data_control: MessageDataControl,
        /// Which Channels, and which kinds of message.
        scope: ReportScope,
    },
}

/// What is known about another device that was found.
///
/// See M2-101 §5.6 (Reply to Discovery) and §5.8 (Reply to Endpoint Information).
///
/// # Examples
///
/// After the other device's Reply arrives, ask for it by MUID:
///
/// ```
/// # use tutti_midi_ci::Action;
/// # use tutti_midi_ci::device::{Device, Event};
/// # use tutti_midi_ci::message::Message;
/// # use tutti_ump::Instant;
/// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
/// # use tutti_midi1::sysex::ManufacturerId;
/// # use tutti_midi1::{U7, U14};
/// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
/// # let zero = U7::MIN;
/// # let identity = IdentityReply {
/// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
/// #     family_code: U14::MIN,
/// #     family_member_code: U14::MIN,
/// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
/// # };
/// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
/// # let builder = Device::builder(identity, size, 8);
/// # let numbers = |mut next: u32| move || { next += 1; next };
/// # let now = Instant::from_micros(0);
/// # let mut from_keyboard = Vec::new();
/// # let mut keyboard = builder.clone().start(numbers(100), now, &mut from_keyboard);
/// # let mut synth = builder.start(numbers(200), now, &mut Vec::new());
/// # let carry = |message: &Message| Message::decode(message.encode().payload());
/// # let mut replies = Vec::new();
/// # synth.on_message(&carry(from_keyboard[0].message().unwrap()), now, &mut replies);
/// # keyboard.on_message(&carry(replies[0].message().unwrap()), now, &mut Vec::new());
/// let peer = keyboard.peer(synth.muid()).unwrap();
/// assert_eq!(peer.discovery().receivable_maximum_sysex_message_size.get(), 512);
/// // This peer named no Function Block, so it was not asked for a serial number.
/// assert!(peer.product_instance_id().is_none());
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Peer {
    data: ReplyData,
    instance_id: Option<ProductInstanceId>,
    inquired: bool,
}

impl Peer {
    /// Returns what the peer's Reply to Discovery said: identity, categories and message size.
    #[must_use]
    pub fn discovery(&self) -> &ReplyData {
        &self.data
    }

    /// Returns the Product Instance Id of the peer's UMP Endpoint, if it has sent one.
    ///
    /// This is text such as a serial number. Only a peer whose Reply named a Function Block is
    /// asked for it.
    #[must_use]
    pub fn product_instance_id(&self) -> Option<&ProductInstanceId> {
        self.instance_id.as_ref()
    }
}

#[derive(Clone, Debug)]
struct Round {
    /// `None`: the window ends at a time the clock cannot represent, never.
    window_end: Option<Instant>,
    closed: bool,
    /// Every source of a Reply to Discovery addressed to us this round, found
    /// or in collision.
    replied: BTreeSet<Muid>,
}

/// The error of [`Builder::categories`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum CategoriesError {
    /// Profile Configuration and Property Exchange need messages of at least 512 bytes.
    #[error("a device with Profiles or Property Exchange must take messages of 512 bytes, not {}", size.get())]
    TooSmall {
        /// The size the builder has.
        size: ReceivableMaximumSysExMessageSize,
    },
}

/// A MIDI-CI device: it finds other devices and answers them.
///
/// Create one with [`Device::builder`] and [`Builder::start`]. Pass it every MIDI-CI message that
/// arrives, and send every [`Action::Send`] it gives back. It serves one Group of one connection.
///
/// `R` is the type of your random number closure.
///
/// # Examples
///
/// A new device announces itself at once:
///
/// ```
/// # use tutti_midi_ci::device::{Device, Event};
/// # use tutti_midi_ci::Action;
/// # use tutti_ump::Instant;
/// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
/// # use tutti_midi1::sysex::ManufacturerId;
/// # use tutti_midi1::{U7, U14};
/// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
/// # let zero = U7::MIN;
/// # let identity = IdentityReply {
/// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
/// #     family_code: U14::MIN,
/// #     family_member_code: U14::MIN,
/// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
/// # };
/// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
/// # let builder = Device::builder(identity, size, 8);
/// let mut next_muid = 100;
/// let mut out = Vec::new();
/// let now = Instant::from_micros(0);
/// let mut device = builder.start(move || { next_muid += 1; next_muid }, now, &mut out);
/// // One message to send: the Discovery.
/// assert_eq!(out.len(), 1);
/// // And no peers yet.
/// assert_eq!(device.peers().count(), 0);
/// ```
///
/// The [crate page](crate#quick-start) shows two devices finding each other.
///
/// The [module documentation](self) says what it does in each case.
///
/// See M2-101 §4.1 and §5.5 to §5.9.
pub struct Device<R> {
    muid: Muid,
    own: DiscoveryData,
    entropy: R,
    peers: BTreeMap<Muid, Peer>,
    max_peers: usize,
    refused: Losses,
    instance_id: Option<ProductInstanceId>,
    round: Round,
    profiles: ProfileResponder,
    /// The Function Block the device's Reply to Discovery names.
    function_block: Option<function_block::Number>,
}

impl<R> core::fmt::Debug for Device<R> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Device")
            .field("muid", &self.muid)
            .field("peers", &self.peers)
            .field("round", &self.round)
            .finish_non_exhaustive()
    }
}

/// The settings of a [`Device`] before it starts.
///
/// Create one with [`Device::builder`], change the settings you need, then call
/// [`start`](Self::start).
///
/// See M2-101 §5.5 (Discovery).
///
/// # Examples
///
/// A device that offers Profiles, so it says so in its Discovery:
///
/// ```
/// # use tutti_midi_ci::device::Device;
/// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
/// # use tutti_midi1::sysex::ManufacturerId;
/// # use tutti_midi1::{U7, U14};
/// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
/// # let zero = U7::MIN;
/// # let identity = IdentityReply {
/// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
/// #     family_code: U14::MIN,
/// #     family_member_code: U14::MIN,
/// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
/// # };
/// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
/// # let builder = Device::builder(identity, size, 8);
/// use tutti_midi_ci::discovery::Categories;
///
/// let builder = builder.categories(Categories::PROFILE_CONFIGURATION).unwrap();
/// ```
#[derive(Clone)]
pub struct Builder {
    identity: IdentityReply,
    categories: Categories,
    receivable_maximum_sysex_message_size: ReceivableMaximumSysExMessageSize,
    max_peers: usize,
    instance_id: Option<ProductInstanceId>,
    rule: Option<Arc<dyn profile_configuration::rule::Rule>>,
    function_block: Option<function_block::Number>,
    output_path: U7,
}

impl core::fmt::Debug for Builder {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Builder")
            .field("identity", &self.identity)
            .field("categories", &self.categories)
            .field(
                "receivable_maximum_sysex_message_size",
                &self.receivable_maximum_sysex_message_size,
            )
            .field("max_peers", &self.max_peers)
            .finish_non_exhaustive()
    }
}

impl Device<()> {
    /// Creates the settings of a device with an `identity`.
    ///
    /// `receivable_maximum_sysex_message_size` is the longest message the device can take in, at
    /// least 128 bytes (M2-101 §5.5.3). The spec gives no default.
    ///
    /// The device keeps at most `max_peers` peers. A Reply past that is refused and counted by
    /// [`losses`](Device::losses). The spec gives no limit.
    ///
    /// The [crate page](crate#quick-start) has an example.
    #[must_use]
    pub fn builder(
        identity: IdentityReply,
        receivable_maximum_sysex_message_size: ReceivableMaximumSysExMessageSize,
        max_peers: usize,
    ) -> Builder {
        Builder {
            identity,
            categories: Categories::empty(),
            receivable_maximum_sysex_message_size,
            max_peers,
            instance_id: None,
            rule: None,
            function_block: None,
            output_path: U7::MIN,
        }
    }
}

impl Builder {
    /// Sets the Function Block this device speaks for, named in its Reply to Discovery (M2-101
    /// §5.6.2). None unless set.
    ///
    /// # Examples
    ///
    /// The other device reads the number in the Reply to its Discovery:
    ///
    /// ```
    /// # use tutti_midi_ci::Action;
    /// # use tutti_midi_ci::device::{Device, Event};
    /// # use tutti_midi_ci::message::Message;
    /// # use tutti_ump::Instant;
    /// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
    /// # use tutti_midi1::sysex::ManufacturerId;
    /// # use tutti_midi1::{U7, U14};
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # let zero = U7::MIN;
    /// # let identity = IdentityReply {
    /// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
    /// #     family_code: U14::MIN,
    /// #     family_member_code: U14::MIN,
    /// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
    /// # };
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let builder = Device::builder(identity, size, 8);
    /// # let numbers = |mut next: u32| move || { next += 1; next };
    /// # let now = Instant::from_micros(0);
    /// # let carry = |message: &Message| Message::decode(message.encode().payload());
    /// use tutti_ump::function_block;
    ///
    /// let second = function_block::Number::new(1).unwrap();
    /// let mut synth = builder.clone().function_block(second).start(numbers(200), now, &mut Vec::new());
    /// # // The keyboard asks, and messages go back and forth until both are quiet.
    /// # let mut from_keyboard = Vec::new();
    /// # let mut keyboard = builder.clone().start(numbers(100), now, &mut from_keyboard);
    /// # while !from_keyboard.is_empty() {
    /// #     let mut from_synth = Vec::new();
    /// #     for message in from_keyboard.drain(..).filter_map(|a: Action<Event>| a.message().cloned()) {
    /// #         synth.on_message(&carry(&message), now, &mut from_synth);
    /// #     }
    /// #     for message in from_synth.iter().filter_map(Action::message) {
    /// #         keyboard.on_message(&carry(message), now, &mut from_keyboard);
    /// #     }
    /// # }
    /// let peer = keyboard.peer(synth.muid()).unwrap();
    /// assert_eq!(peer.discovery().version_2.unwrap().function_block, Some(second));
    /// ```
    #[must_use]
    pub fn function_block(mut self, number: function_block::Number) -> Self {
        self.function_block = Some(number);
        self
    }

    /// Sets what the device supports: Profiles, Property Exchange, Process Inquiry.
    ///
    /// None unless set, which leaves only Discovery and the other management messages.
    ///
    /// # Errors
    ///
    /// Returns [`CategoriesError::TooSmall`] for Profile Configuration or Property Exchange when
    /// the device takes messages under 512 bytes (M2-101 Appendix F).
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_ci::device::Device;
    /// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
    /// # use tutti_midi1::sysex::ManufacturerId;
    /// # use tutti_midi1::{U7, U14};
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # let zero = U7::MIN;
    /// # let identity = IdentityReply {
    /// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
    /// #     family_code: U14::MIN,
    /// #     family_member_code: U14::MIN,
    /// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
    /// # };
    /// use tutti_midi_ci::discovery::Categories;
    ///
    /// let size = ReceivableMaximumSysExMessageSize::new(128).unwrap();
    /// let builder = Device::builder(identity, size, 8);
    /// assert!(builder.clone().categories(Categories::PROCESS_INQUIRY).is_ok());
    /// assert!(builder.categories(Categories::PROPERTY_EXCHANGE).is_err());
    /// ```
    pub fn categories(mut self, categories: Categories) -> Result<Self, CategoriesError> {
        let large = Categories::PROFILE_CONFIGURATION | Categories::PROPERTY_EXCHANGE;
        let size = self.receivable_maximum_sysex_message_size;
        if categories.intersects(large)
            && size.get() < ReceivableMaximumSysExMessageSize::INITIATOR_MIN
        {
            return Err(CategoriesError::TooSmall { size });
        }
        self.categories = categories;
        Ok(self)
    }

    /// Sets the Output Path ID of the connection this device speaks on (M2-101 §5.5.4).
    ///
    /// Give each MIDI output of one product its own number, and never change it. It is 0 unless
    /// set, which is right for one output.
    ///
    /// # Examples
    ///
    /// The second output of a product:
    ///
    /// ```
    /// # use tutti_midi_ci::device::Device;
    /// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
    /// # use tutti_midi1::sysex::ManufacturerId;
    /// # use tutti_midi1::{U7, U14};
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # let zero = U7::MIN;
    /// # let identity = IdentityReply {
    /// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
    /// #     family_code: U14::MIN,
    /// #     family_member_code: U14::MIN,
    /// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
    /// # };
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let builder = Device::builder(identity, size, 8);
    /// let builder = builder.output_path(U7::new(1).unwrap());
    /// ```
    #[must_use]
    pub fn output_path(mut self, id: U7) -> Self {
        self.output_path = id;
        self
    }

    /// Sets the Product Instance Id of the UMP Endpoint this device belongs to.
    ///
    /// The device gives it to a peer that asks (M2-101 §5.8.3.1). A [`Device`] of this crate asks
    /// only a peer that also names a [Function Block](Self::function_block). It must be the one the
    /// Endpoint reports itself. Without it the device answers the question with a NAK.
    ///
    /// # Examples
    ///
    /// The other device asks for it after finding this one:
    ///
    /// ```
    /// # use tutti_midi_ci::Action;
    /// # use tutti_midi_ci::device::{Device, Event};
    /// # use tutti_midi_ci::message::Message;
    /// # use tutti_ump::Instant;
    /// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
    /// # use tutti_midi1::sysex::ManufacturerId;
    /// # use tutti_midi1::{U7, U14};
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # let zero = U7::MIN;
    /// # let identity = IdentityReply {
    /// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
    /// #     family_code: U14::MIN,
    /// #     family_member_code: U14::MIN,
    /// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
    /// # };
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let builder = Device::builder(identity, size, 8);
    /// # let numbers = |mut next: u32| move || { next += 1; next };
    /// # let now = Instant::from_micros(0);
    /// # let carry = |message: &Message| Message::decode(message.encode().payload());
    /// use tutti_ump::stream::ProductInstanceId;
    ///
    /// let serial = ProductInstanceId::new("SN-0001").unwrap();
    /// let block = tutti_ump::function_block::Number::new(0).unwrap();
    /// let mut synth = builder
    ///     .clone()
    ///     .function_block(block)
    ///     .product_instance_id(serial)
    ///     .start(numbers(200), now, &mut Vec::new());
    /// # // The keyboard asks, and messages go back and forth until both are quiet.
    /// # let mut from_keyboard = Vec::new();
    /// # let mut keyboard = builder.clone().start(numbers(100), now, &mut from_keyboard);
    /// # while !from_keyboard.is_empty() {
    /// #     let mut from_synth = Vec::new();
    /// #     for message in from_keyboard.drain(..).filter_map(|a: Action<Event>| a.message().cloned()) {
    /// #         synth.on_message(&carry(&message), now, &mut from_synth);
    /// #     }
    /// #     for message in from_synth.iter().filter_map(Action::message) {
    /// #         keyboard.on_message(&carry(message), now, &mut from_keyboard);
    /// #     }
    /// # }
    /// let peer = keyboard.peer(synth.muid()).unwrap();
    /// assert_eq!(peer.product_instance_id(), Some(&serial));
    /// ```
    #[must_use]
    pub fn product_instance_id(mut self, id: ProductInstanceId) -> Self {
        self.instance_id = Some(id);
        self
    }

    /// Sets a check made before a peer turns a Profile on.
    ///
    /// Every Profile is allowed unless set. See [`Rule`](profile_configuration::rule::Rule) for an
    /// example.
    #[must_use]
    pub fn profile_rule(mut self, rule: impl profile_configuration::rule::Rule + 'static) -> Self {
        self.rule = Some(Arc::new(rule));
        self
    }

    /// Creates the device and begins the first Discovery at `now`.
    ///
    /// The message to send is pushed into `out`.
    ///
    /// `entropy` returns random 32-bit numbers, from which the device makes its MUID. A number that
    /// cannot be a MUID, or is already in use, is thrown away and `entropy` is called again. After
    /// 16 such numbers in a row the device takes the next free MUID after the last one, so a broken
    /// source gives predictable MUIDs, never a hang. The device draws new MUIDs the same way later,
    /// in [`on_message`](Device::on_message).
    ///
    /// # Examples
    ///
    /// Numbers that are not MUIDs are skipped. Here the first is the broadcast value:
    ///
    /// ```
    /// # use tutti_midi_ci::device::Device;
    /// # use tutti_ump::Instant;
    /// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
    /// # use tutti_midi1::sysex::ManufacturerId;
    /// # use tutti_midi1::{U7, U14};
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # let zero = U7::MIN;
    /// # let identity = IdentityReply {
    /// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
    /// #     family_code: U14::MIN,
    /// #     family_member_code: U14::MIN,
    /// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
    /// # };
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let builder = Device::builder(identity, size, 8);
    /// let mut draws = [0x0FFF_FFFF, 0x1234].into_iter();
    /// let device = builder.start(
    ///     move || draws.next().unwrap(),
    ///     Instant::from_micros(0),
    ///     &mut Vec::new(),
    /// );
    /// assert_eq!(device.muid().get(), 0x1234);
    /// ```
    pub fn start<R: FnMut() -> u32>(
        self,
        mut entropy: R,
        now: Instant,
        out: &mut impl Extend<Action<Event>>,
    ) -> Device<R> {
        let muid = draw_muid(&mut entropy, |_| false);
        let mut profiles = ProfileResponder::default();
        if let Some(rule) = self.rule {
            profiles.set_rule(rule);
        }
        let mut own = DiscoveryData::new(
            self.identity,
            self.categories,
            self.receivable_maximum_sysex_message_size,
        );
        own.output_path_id = Some(self.output_path);
        let mut device = Device {
            muid,
            own,
            entropy,
            peers: BTreeMap::new(),
            max_peers: self.max_peers,
            refused: Losses::ZERO,
            instance_id: self.instance_id,
            function_block: self.function_block,
            round: Round {
                window_end: Some(now),
                closed: true,
                replied: BTreeSet::new(),
            },
            profiles,
        };
        device.start_round(now, out);
        device
    }
}

impl<R: FnMut() -> u32> Device<R> {
    /// Returns how many Replies were refused because the device already had `max_peers` peers.
    ///
    /// The count only goes up.
    #[must_use]
    pub fn losses(&self) -> Losses {
        self.refused
    }

    /// Returns the refusal to a [`Event::MidiMessageReportInquiry`] about a Channel you do not use.
    ///
    /// The NAK has status `0x03`, not in use (M2-101 §9.5, Table 16). The device cannot know which
    /// Channels you use, so this is yours to send.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_ci::device::{Device, Event};
    /// # use tutti_midi_ci::Action;
    /// # use tutti_ump::Instant;
    /// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
    /// # use tutti_midi1::sysex::ManufacturerId;
    /// # use tutti_midi1::{U7, U14};
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # let zero = U7::MIN;
    /// # let identity = IdentityReply {
    /// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
    /// #     family_code: U14::MIN,
    /// #     family_member_code: U14::MIN,
    /// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
    /// # };
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let builder = Device::builder(identity, size, 8);
    /// # let mut next_muid = 100;
    /// # let mut out = Vec::new();
    /// # let now = Instant::from_micros(0);
    /// # let mut device = builder.start(move || { next_muid += 1; next_muid }, now, &mut out);
    /// use tutti_midi_ci::Muid;
    /// use tutti_midi_ci::header::DeviceId;
    /// use tutti_midi_ci::process_inquiry::ReportScope;
    ///
    /// let peer = Muid::new(0x42).unwrap();
    /// let scope = ReportScope::empty(DeviceId::Group);
    /// let nak = device.nak_message_report_inquiry(peer, scope);
    /// assert_eq!(nak.header().device_id, DeviceId::Group);
    /// assert_eq!(nak.sub_id2().get(), 0x7F); // a NAK
    /// ```
    #[must_use]
    pub fn nak_message_report_inquiry(&self, peer: Muid, scope: ReportScope) -> message::Message {
        nak_message(
            self.header_on(scope.device_id()),
            peer,
            process_inquiry::MidiMessageReportInquiry::SUB_ID_2,
            nak::Status::NotInUse,
            None,
        )
    }

    /// Returns the device's own address. It changes after a collision.
    #[must_use]
    pub fn muid(&self) -> Muid {
        self.muid
    }

    /// Returns the identity the device's Discovery and Replies carry (M2-101 §5.5.1).
    ///
    /// What says the same elsewhere, such as the `DeviceInfo` Resource of Property Exchange, must
    /// use it (M2-105 §3.2).
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_ci::device::Device;
    /// # use tutti_ump::Instant;
    /// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
    /// # use tutti_midi1::sysex::ManufacturerId;
    /// # use tutti_midi1::{U7, U14};
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # let zero = U7::MIN;
    /// # let identity = IdentityReply {
    /// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
    /// #     family_code: U14::MIN,
    /// #     family_member_code: U14::MIN,
    /// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
    /// # };
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let builder = Device::builder(identity, size, 8);
    /// # let mut next_muid = 100;
    /// # let now = Instant::from_micros(0);
    /// let device = builder.start(move || { next_muid += 1; next_muid }, now, &mut Vec::new());
    /// assert_eq!(device.identity(), identity);
    /// ```
    #[must_use]
    pub fn identity(&self) -> IdentityReply {
        self.own.identity
    }

    /// Sets the Profiles this device offers (M2-101 §7, M2-102 §2.4).
    ///
    /// Peers are told what changed, with Reports pushed into `out`. A new entry is reported Added,
    /// then Enabled if it is on. A removed one is reported Disabled if it was on, then Removed.
    ///
    /// An entry that did not change keeps the on or off state a peer gave it. An offer equal to the
    /// last one does nothing.
    ///
    /// # Examples
    ///
    /// Offer one Profile, switched off, on Channel 1:
    ///
    /// ```
    /// # use tutti_midi_ci::device::{Device, Event};
    /// # use tutti_midi_ci::Action;
    /// # use tutti_ump::Instant;
    /// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
    /// # use tutti_midi1::sysex::ManufacturerId;
    /// # use tutti_midi1::{U7, U14};
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # let zero = U7::MIN;
    /// # let identity = IdentityReply {
    /// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
    /// #     family_code: U14::MIN,
    /// #     family_member_code: U14::MIN,
    /// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
    /// # };
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let builder = Device::builder(identity, size, 8);
    /// # let mut next_muid = 100;
    /// # let mut out = Vec::new();
    /// # let now = Instant::from_micros(0);
    /// # let mut device = builder.start(move || { next_muid += 1; next_muid }, now, &mut out);
    /// use tutti_midi_ci::header::DeviceId;
    /// use tutti_midi_ci::profile_configuration::{id::Id, NumberOfChannels};
    /// use tutti_midi_ci::profile_configuration::responder::{SupportedProfile, SupportedProfiles};
    /// use tutti_midi1::MidiChannel;
    ///
    /// let id = Id::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap();
    /// let at = DeviceId::Channel(MidiChannel::MIN);
    /// let entry = SupportedProfile::new(NumberOfChannels::new(1).unwrap());
    /// let offer = SupportedProfiles::try_from(vec![(at, id, entry)]).unwrap();
    ///
    /// out.clear();
    /// device.set_supported_profiles(&offer, &mut out);
    /// assert_eq!(out.len(), 1); // the Added Report
    /// out.clear();
    /// device.set_supported_profiles(&offer, &mut out);
    /// assert!(out.is_empty()); // nothing changed
    /// ```
    pub fn set_supported_profiles(
        &mut self,
        offer: &profile_configuration::responder::SupportedProfiles,
        out: &mut impl Extend<Action<Event>>,
    ) {
        let peers: Vec<Muid> = self
            .peers
            .iter()
            .filter(|(_, peer)| {
                let categories = peer.data.categories;
                categories.contains(Categories::PROFILE_CONFIGURATION)
            })
            .map(|(muid, _)| *muid)
            .collect();
        self.profiles.offer(self.muid, offer, &peers, out);
    }

    /// Returns the Profiles this device offers, each on or off.
    #[must_use]
    pub const fn profiles(&self) -> &profile_configuration::initiator::Table {
        self.profiles.table()
    }

    /// Gives up the MUID, takes a new one and looks for devices again (M2-101 §3.3.2).
    ///
    /// Call it when this device's Function Block moves to other Groups or changes how many it
    /// covers. An Invalidate MUID is sent, every peer is dropped and reported, and a new
    /// Discovery starts.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_ci::device::{Device, Event};
    /// # use tutti_midi_ci::Action;
    /// # use tutti_ump::Instant;
    /// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
    /// # use tutti_midi1::sysex::ManufacturerId;
    /// # use tutti_midi1::{U7, U14};
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # let zero = U7::MIN;
    /// # let identity = IdentityReply {
    /// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
    /// #     family_code: U14::MIN,
    /// #     family_member_code: U14::MIN,
    /// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
    /// # };
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let builder = Device::builder(identity, size, 8);
    /// # let mut next_muid = 100;
    /// # let mut out = Vec::new();
    /// # let now = Instant::from_micros(0);
    /// # let mut device = builder.start(move || { next_muid += 1; next_muid }, now, &mut out);
    /// let old = device.muid();
    /// out.clear();
    /// device.invalidate_muid(now, &mut out);
    /// assert_ne!(device.muid(), old);
    /// // The change, the Invalidate MUID and the new Discovery.
    /// assert_eq!(out.len(), 3);
    /// ```
    pub fn invalidate_muid(&mut self, now: Instant, out: &mut impl Extend<Action<Event>>) {
        let old = self.muid;
        self.renew(Some(old), now, out);
    }

    /// Returns the peers found, in MUID order.
    pub fn peers(&self) -> impl Iterator<Item = (Muid, &Peer)> {
        self.peers.iter().map(|(muid, peer)| (*muid, peer))
    }

    /// Returns the peer with the address `muid`, if it has been found. See [`Peer`].
    ///
    /// See the [`Peer`] example.
    #[must_use]
    pub fn peer(&self, muid: Muid) -> Option<&Peer> {
        self.peers.get(&muid)
    }

    /// Returns when to call [`on_timeout`](Self::on_timeout), or `None` if nothing is waiting.
    ///
    /// # Examples
    ///
    /// A new Discovery waits three seconds for replies:
    ///
    /// ```
    /// # use tutti_midi_ci::device::{Device, Event};
    /// # use tutti_midi_ci::Action;
    /// # use tutti_ump::Instant;
    /// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
    /// # use tutti_midi1::sysex::ManufacturerId;
    /// # use tutti_midi1::{U7, U14};
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # let zero = U7::MIN;
    /// # let identity = IdentityReply {
    /// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
    /// #     family_code: U14::MIN,
    /// #     family_member_code: U14::MIN,
    /// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
    /// # };
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let builder = Device::builder(identity, size, 8);
    /// # let mut next_muid = 100;
    /// # let mut out = Vec::new();
    /// # let now = Instant::from_micros(0);
    /// # let mut device = builder.start(move || { next_muid += 1; next_muid }, now, &mut out);
    /// assert_eq!(device.deadline(), Some(Instant::from_micros(3_000_000)));
    /// ```
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        if self.round.closed {
            None
        } else {
            self.round.window_end
        }
    }

    /// Looks for devices again, with the same MUID.
    ///
    /// Call it when the user asks to search, or for any reason of your own (M2-101 §5.5). The peers
    /// already found are kept. One that answers again is reported [`Event::Discovered`] again. One
    /// that does not stays.
    ///
    /// If the last round's time has passed, it is ended first and reports
    /// [`Event::DiscoveryTimeout`].
    ///
    /// # Errors
    ///
    /// Returns [`DiscoveryPendingError`] while the last Discovery still waits for replies. Nothing
    /// is pushed into `out`; [`deadline`](Self::deadline) says when to try again.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_ci::device::{Device, Event};
    /// # use tutti_midi_ci::Action;
    /// # use tutti_ump::Instant;
    /// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
    /// # use tutti_midi1::sysex::ManufacturerId;
    /// # use tutti_midi1::{U7, U14};
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # let zero = U7::MIN;
    /// # let identity = IdentityReply {
    /// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
    /// #     family_code: U14::MIN,
    /// #     family_member_code: U14::MIN,
    /// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
    /// # };
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let builder = Device::builder(identity, size, 8);
    /// # let mut next_muid = 100;
    /// # let mut out = Vec::new();
    /// # let now = Instant::from_micros(0);
    /// # let mut device = builder.start(move || { next_muid += 1; next_muid }, now, &mut out);
    /// // The first Discovery is still waiting.
    /// assert!(device.discover(now, &mut out).is_err());
    /// // Three seconds later it is over.
    /// let later = device.deadline().unwrap();
    /// assert!(device.discover(later, &mut out).is_ok());
    /// ```
    pub fn discover(
        &mut self,
        now: Instant,
        out: &mut impl Extend<Action<Event>>,
    ) -> Result<(), DiscoveryPendingError> {
        self.on_timeout(now, out);
        if !self.round.closed {
            return Err(DiscoveryPendingError);
        }
        self.start_round(now, out);
        Ok(())
    }

    /// Ends the current Discovery if its time has passed at `now`.
    ///
    /// It then reports [`Event::DiscoveryTimeout`]. Calling it early does nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_ci::device::{Device, Event};
    /// # use tutti_midi_ci::Action;
    /// # use tutti_ump::Instant;
    /// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
    /// # use tutti_midi1::sysex::ManufacturerId;
    /// # use tutti_midi1::{U7, U14};
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # let zero = U7::MIN;
    /// # let identity = IdentityReply {
    /// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
    /// #     family_code: U14::MIN,
    /// #     family_member_code: U14::MIN,
    /// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
    /// # };
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let builder = Device::builder(identity, size, 8);
    /// # let mut next_muid = 100;
    /// # let mut out = Vec::new();
    /// # let now = Instant::from_micros(0);
    /// # let mut device = builder.start(move || { next_muid += 1; next_muid }, now, &mut out);
    /// out.clear();
    /// device.on_timeout(Instant::from_micros(1_000_000), &mut out);
    /// assert!(out.is_empty());
    /// device.on_timeout(Instant::from_micros(3_000_000), &mut out);
    /// assert_eq!(out, [Action::Event(Event::DiscoveryTimeout)]);
    /// assert_eq!(device.deadline(), None);
    /// ```
    pub fn on_timeout(&mut self, now: Instant, out: &mut impl Extend<Action<Event>>) {
        if !self.round.closed && has_passed(self.round.window_end, now) {
            self.round.closed = true;
            out.extend([Action::Event(Event::DiscoveryTimeout)]);
        }
    }

    /// Handles one MIDI-CI message that arrived, and pushes what to do into `out`.
    ///
    /// A message for another device is ignored. The exception is one that shows somebody else is
    /// using this device's MUID. See the [crate page](crate#quick-start) for a whole exchange.
    pub fn on_message(
        &mut self,
        decoded: &Decoded,
        now: Instant,
        out: &mut impl Extend<Action<Event>>,
    ) {
        match decoded {
            Decoded::NotCi => {}
            Decoded::NotUnderstood(unread) => {
                if unread.destination == Some(Destination::Muid(self.muid))
                    && let Some(nak) = unread.nak(self.muid)
                {
                    out.extend([Action::Send(nak)]);
                }
            }
            Decoded::Message(message) => self.on_decoded(message, now, out),
        }
    }

    fn on_decoded(
        &mut self,
        message: &message::Message,
        now: Instant,
        out: &mut impl Extend<Action<Event>>,
    ) {
        match message {
            message::Message::Management(management::Message::Discovery(
                management::Discovery { header, data },
            )) => {
                let source = &header.source;
                if *source == self.muid {
                    // Appendix A.1.1: our own Discovery, looped back by a Thru or a
                    // merge, is the message we sent; anything else under our MUID is
                    // another device that drew it.
                    if *data != self.sent_discovery() {
                        self.collide(now, out);
                    }
                } else {
                    out.extend([Action::Send(message::Message::Management(
                        management::Message::ReplyToDiscovery(management::ReplyToDiscovery {
                            header: self.header(),
                            destination: *source,
                            data: self.reply_data(data),
                        }),
                    ))]);
                }
            }
            message::Message::Management(management::Message::ReplyToDiscovery(
                management::ReplyToDiscovery {
                    header,
                    destination,
                    data,
                },
            )) => {
                let source = &header.source;
                if *source == self.muid {
                    // A Reply from our MUID to our MUID answers our Discovery from a
                    // device that drew our MUID (we never answer ourselves); one to
                    // another MUID is our own Reply looped back.
                    if *destination == self.muid {
                        self.collide(now, out);
                    }
                } else if *destination == self.muid {
                    self.on_reply(*source, *data, out);
                }
            }
            message::Message::Management(management::Message::InvalidateMuid(
                management::InvalidateMuid { target, .. },
            )) => {
                if *target == self.muid {
                    self.renew(None, now, out);
                } else if self.peers.remove(target).is_some() {
                    out.extend([Action::Event(Event::Invalidated(*target))]);
                }
            }
            message::Message::Management(management::Message::EndpointInquiry(
                management::EndpointInquiry {
                    header,
                    destination,
                    status,
                },
            )) => {
                if *destination == self.muid {
                    out.extend([match (status, self.instance_id) {
                        (endpoint::Status::ProductInstanceId, Some(id)) => {
                            Action::Send(message::Message::Management(
                                management::Message::ReplyToEndpointInformation(
                                    management::ReplyToEndpointInformation {
                                        header: self.header(),
                                        destination: header.source,
                                        information_data: endpoint::Information::ProductInstanceId(
                                            id,
                                        ),
                                    },
                                ),
                            ))
                        }
                        _ => self.nak(
                            DeviceId::FunctionBlock,
                            header.source,
                            management::EndpointInquiry::SUB_ID_2,
                            nak::Status::Nak,
                        ),
                    }]);
                }
            }
            message::Message::Management(management::Message::ReplyToEndpointInformation(
                management::ReplyToEndpointInformation {
                    header,
                    destination,
                    information_data: info,
                },
            )) => {
                if *destination == self.muid
                    && let Some(peer) = self.peers.get_mut(&header.source)
                    && peer.inquired
                {
                    let endpoint::Information::ProductInstanceId(id) = info;
                    peer.instance_id = Some(*id);
                    out.extend([Action::Event(Event::EndpointInformation(header.source))]);
                }
            }
            // A NAK of the Endpoint Inquiry ends it: the peer has no id to give.
            message::Message::Management(management::Message::Nak(management::Nak {
                header,
                destination,
                nak,
            })) => {
                if *destination == self.muid
                    && nak.original_transaction_sub_id2 == management::EndpointInquiry::SUB_ID_2
                    && let Some(peer) = self.peers.get_mut(&header.source)
                {
                    peer.inquired = false;
                }
            }
            message::Message::ProfileConfiguration(profile_configuration::Message::Inquiry(
                profile_configuration::Inquiry { .. },
            ))
            | message::Message::ProfileConfiguration(
                profile_configuration::Message::SetProfileOn(profile_configuration::SetProfileOn {
                    ..
                }),
            )
            | message::Message::ProfileConfiguration(
                profile_configuration::Message::SetProfileOff(
                    profile_configuration::SetProfileOff { .. },
                ),
            )
            | message::Message::ProfileConfiguration(
                profile_configuration::Message::DetailsInquiry(
                    profile_configuration::DetailsInquiry { .. },
                ),
            ) => {
                self.profiles.on_message(self.muid, message, out);
            }
            message::Message::ProcessInquiry(process_inquiry::Message::CapabilitiesInquiry(
                process_inquiry::CapabilitiesInquiry {
                    header,
                    destination,
                },
            )) => {
                let source = &header.source;
                if *destination == self.muid {
                    out.extend([match self.process_refusal(message) {
                        Some(refusal) => refusal,
                        None => Action::Send(message::Message::ProcessInquiry(
                            process_inquiry::Message::CapabilitiesReply(
                                process_inquiry::CapabilitiesReply {
                                    header: self.header(),
                                    destination: *source,
                                    supported_features: SupportedFeatures::MIDI_MESSAGE_REPORT,
                                },
                            ),
                        )),
                    }]);
                }
            }
            message::Message::ProcessInquiry(
                process_inquiry::Message::MidiMessageReportInquiry(
                    process_inquiry::MidiMessageReportInquiry {
                        source,
                        destination,
                        message_data_control: control,
                        scope,
                        ..
                    },
                ),
            ) => {
                if *destination == self.muid {
                    out.extend([self.process_refusal(message).unwrap_or(Action::Event(
                        Event::MidiMessageReportInquiry {
                            peer: *source,
                            message_data_control: *control,
                            scope: *scope,
                        },
                    ))]);
                }
            }
            // A Property Exchange Responder is not the Management core's: a device
            // that declares none refuses the inquiries one would answer, and one
            // that declares it leaves them to its Responder. The rest is the
            // Initiator's.
            message::Message::PropertyExchange(message) => {
                if message.destination() == self.muid
                    && !self.own.categories.contains(Categories::PROPERTY_EXCHANGE)
                    && is_property_inquiry(message)
                {
                    out.extend([self.nak(
                        DeviceId::FunctionBlock,
                        message.header().source,
                        message.sub_id2(),
                        nak::Status::MessageNotSupported,
                    )]);
                }
            }
            // The Initiator's to read, not the Management core's.
            message::Message::ProcessInquiry(process_inquiry::Message::CapabilitiesReply(
                process_inquiry::CapabilitiesReply { .. },
            ))
            | message::Message::ProcessInquiry(process_inquiry::Message::MidiMessageReportReply(
                process_inquiry::MidiMessageReportReply { .. },
            ))
            | message::Message::ProcessInquiry(process_inquiry::Message::EndOfMidiMessageReport(
                process_inquiry::EndOfMidiMessageReport { .. },
            ))
            | message::Message::ProfileConfiguration(profile_configuration::Message::Reply(
                profile_configuration::Reply { .. },
            ))
            | message::Message::ProfileConfiguration(
                profile_configuration::Message::EnabledReport(
                    profile_configuration::EnabledReport { .. },
                ),
            )
            | message::Message::ProfileConfiguration(
                profile_configuration::Message::DisabledReport(
                    profile_configuration::DisabledReport { .. },
                ),
            )
            | message::Message::ProfileConfiguration(
                profile_configuration::Message::AddedReport(profile_configuration::AddedReport {
                    ..
                }),
            )
            | message::Message::ProfileConfiguration(
                profile_configuration::Message::RemovedReport(
                    profile_configuration::RemovedReport { .. },
                ),
            )
            | message::Message::ProfileConfiguration(
                profile_configuration::Message::DetailsReply(profile_configuration::DetailsReply {
                    ..
                }),
            )
            | message::Message::ProfileConfiguration(
                profile_configuration::Message::SpecificData(_),
            ) => {}
            // Never answered: a pair of devices would trade NAKs for ever.
            message::Message::Management(management::Message::Ack(management::Ack { .. })) => {}
        }
    }

    /// The NAK a Process Inquiry Capabilities or MIDI Message Report inquiry
    /// addressed to this device is refused with, on the address it used, when
    /// the device does not declare Process Inquiry (§9), or `None`.
    fn process_refusal(&self, inquiry: &message::Message) -> Option<Action<Event>> {
        if self.own.categories.contains(Categories::PROCESS_INQUIRY) {
            return None;
        }
        let inquiry_header = inquiry.header();
        Some(self.nak(
            inquiry_header.device_id,
            inquiry_header.source,
            inquiry.sub_id2(),
            nak::Status::MessageNotSupported,
        ))
    }

    fn on_reply(&mut self, source: Muid, data: ReplyData, out: &mut impl Extend<Action<Event>>) {
        // `replied` holds every source of the round, found or in collision. The peers
        // of an earlier round are kept across `discover`, so they are bounded too.
        let past_round =
            self.round.replied.len() >= self.max_peers && !self.round.replied.contains(&source);
        let past_peers = self.peers.len() >= self.max_peers && !self.peers.contains_key(&source);
        if past_round || past_peers {
            self.refused += Losses::lost(1);
            return;
        }
        if !self.round.replied.insert(source) {
            // §5.9.2: a second reply with the same MUID.
            out.extend([Action::Send(message::Message::Management(
                management::Message::InvalidateMuid(management::InvalidateMuid {
                    header: self.header(),
                    target: source,
                }),
            ))]);
            if self.peers.remove(&source).is_some() {
                out.extend([Action::Event(Event::Invalidated(source))]);
            }
            return;
        }
        let inquires = data.function_block().is_some();
        self.peers.insert(
            source,
            Peer {
                data,
                instance_id: None,
                inquired: inquires,
            },
        );
        out.extend([Action::Event(Event::Discovered(source))]);
        if inquires {
            out.extend([Action::Send(message::Message::Management(
                management::Message::EndpointInquiry(management::EndpointInquiry {
                    header: self.header(),
                    destination: source,
                    status: endpoint::Status::ProductInstanceId,
                }),
            ))]);
        }
    }

    /// §5.9.1 Option B: a Discovery or Reply carried our own MUID.
    // Option A needs a MUID unused in any transaction, and ours never is one (our own
    // Discovery). The Invalidate MUID goes from the new MUID: a source equal to the target
    // would not tell the other device from this one.
    fn collide(&mut self, now: Instant, out: &mut impl Extend<Action<Event>>) {
        let duplicated = self.muid;
        self.renew(Some(duplicated), now, out);
    }

    /// Changes the MUID, drops every peer, announces the Invalidate (when one is
    /// due) and starts a new round.
    fn renew(
        &mut self,
        invalidate: Option<Muid>,
        now: Instant,
        out: &mut impl Extend<Action<Event>>,
    ) {
        let old = self.muid;
        let peers = &self.peers;
        self.muid = draw_muid(&mut self.entropy, |m| m == old || peers.contains_key(&m));
        out.extend([Action::Event(Event::MuidChanged {
            old,
            new: self.muid,
        })]);
        if let Some(block) = self.function_block {
            out.extend([Action::Event(Event::FunctionBlockInfoDue(block))]);
        }
        for (peer, _) in core::mem::take(&mut self.peers) {
            out.extend([Action::Event(Event::Invalidated(peer))]);
        }
        if let Some(target) = invalidate {
            out.extend([Action::Send(message::Message::Management(
                management::Message::InvalidateMuid(management::InvalidateMuid {
                    header: self.header(),
                    target,
                }),
            ))]);
        }
        self.start_round(now, out);
    }

    fn start_round(&mut self, now: Instant, out: &mut impl Extend<Action<Event>>) {
        self.round = Round {
            window_end: now.checked_add(discovery::TIMEOUT),
            closed: false,
            replied: BTreeSet::new(),
        };
        out.extend([Action::Send(message::Message::Management(
            management::Message::Discovery(management::Discovery {
                header: self.header(),
                data: self.sent_discovery(),
            }),
        ))]);
    }

    /// The body of the Reply to `discovery`, naming the device's Function Block.
    fn reply_data(&self, discovery: &DiscoveryData) -> ReplyData {
        let mut data = ReplyData::reply_to(discovery, &self.own);
        if let Some(version_2) = &mut data.version_2 {
            version_2.function_block = self.function_block;
        }
        data
    }

    /// The body of the Discovery this device sends.
    fn sent_discovery(&self) -> DiscoveryData {
        self.own
    }

    fn header(&self) -> Header {
        Header {
            device_id: DeviceId::FunctionBlock,
            message_format_version: MESSAGE_FORMAT_VERSION,
            source: self.muid,
        }
    }

    /// The preamble of a message from this device on `address`.
    fn header_on(&self, address: DeviceId) -> Header {
        Header {
            device_id: address,
            ..self.header()
        }
    }

    /// Returns the NAK for a Property Exchange message your Responder did not accept.
    ///
    /// A device that declares Property Exchange leaves those messages to your Responder. Send this
    /// for a sender it turns away (M2-101 §5.11, Table 16). Returns `None` for any other message.
    ///
    /// # Examples
    ///
    /// A Get from a sender you do not accept:
    ///
    /// ```
    /// # use tutti_midi_ci::device::Device;
    /// # use tutti_ump::Instant;
    /// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
    /// # use tutti_midi1::sysex::ManufacturerId;
    /// # use tutti_midi1::{U7, U14};
    /// # use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
    /// # let zero = U7::MIN;
    /// # let identity = IdentityReply {
    /// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
    /// #     family_code: U14::MIN,
    /// #     family_member_code: U14::MIN,
    /// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
    /// # };
    /// # let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    /// # let mut next_muid = 100;
    /// # let now = Instant::from_micros(0);
    /// use tutti_midi_ci::Muid;
    /// use tutti_midi_ci::discovery::Categories;
    /// use tutti_midi_ci::header::Header;
    /// use tutti_midi_ci::message::{Decoded, Message};
    /// use tutti_midi_ci::property_exchange::{self, Chunk, ChunkNumber, MessageKind};
    /// use tutti_midi_ci::property_exchange::{NumberOfThisChunk, RequestId};
    ///
    /// let device = Device::builder(identity, size, 8)
    ///     .categories(Categories::PROPERTY_EXCHANGE).unwrap()
    ///     .start(move || { next_muid += 1; next_muid }, now, &mut Vec::new());
    /// let chunk = Chunk::new(
    ///     RequestId::new(1).unwrap(),
    ///     Some(ChunkNumber::FIRST),
    ///     NumberOfThisChunk::Number(ChunkNumber::FIRST),
    ///     br#"{"resource":"DeviceInfo"}"#.to_vec(),
    ///     Vec::new(),
    /// )
    /// .unwrap();
    /// let stranger = Header::new(Muid::new(0x42).unwrap());
    /// let get = property_exchange::Message::from_kind(
    ///     MessageKind::GET_INQUIRY, stranger, device.muid(), chunk,
    /// );
    /// let nak = device
    ///     .nak_property_exchange_inquiry(&Decoded::Message(Message::PropertyExchange(get)))
    ///     .expect("a question to this device");
    /// assert_eq!(nak.sub_id2().get(), 0x7F); // a NAK
    /// ```
    #[must_use]
    pub fn nak_property_exchange_inquiry(&self, decoded: &Decoded) -> Option<message::Message> {
        let Decoded::Message(message::Message::PropertyExchange(message)) = decoded else {
            return None;
        };
        let subscription = matches!(message, property_exchange::Message::Subscription(_));
        (message.destination() == self.muid && (is_property_inquiry(message) || subscription)).then(
            || {
                nak_message(
                    self.header(),
                    message.header().source,
                    message.sub_id2(),
                    nak::Status::MessageNotSupported,
                    None,
                )
            },
        )
    }

    /// A NAK of `original` to `destination`, on `address`.
    fn nak(
        &self,
        address: DeviceId,
        destination: Muid,
        original: U7,
        status: nak::Status,
    ) -> Action<Event> {
        Action::Send(nak_message(
            self.header_on(address),
            destination,
            original,
            status,
            None,
        ))
    }
}

/// Whether `message` is an inquiry a Property Exchange Responder answers.
fn is_property_inquiry(message: &property_exchange::Message) -> bool {
    matches!(
        message,
        property_exchange::Message::CapabilitiesInquiry(_)
            | property_exchange::Message::GetPropertyDataInquiry(_)
            | property_exchange::Message::SetPropertyDataInquiry(_)
    )
}

/// The random words tried for a MUID before the search stops asking. A working source gives an
/// unusable word about once in a million draws.
const DRAWS: usize = 16;

/// A MUID from `entropy` that `taken` does not refuse.
///
/// After [`DRAWS`] unusable words it counts up from the last one, so a source that has stopped
/// being random cannot keep the call from ending. `taken` refuses finitely many, far fewer than
/// there are MUIDs.
fn draw_muid(entropy: &mut impl FnMut() -> u32, taken: impl Fn(Muid) -> bool) -> Muid {
    let free = |word| Muid::from_entropy(word).filter(|&muid| !taken(muid));
    let mut word = 0;
    for _ in 0..DRAWS {
        word = entropy();
        if let Some(muid) = free(word) {
            return muid;
        }
    }
    loop {
        word = word.wrapping_add(1);
        if let Some(muid) = free(word) {
            return muid;
        }
    }
}

#[cfg(test)]
mod tests;
