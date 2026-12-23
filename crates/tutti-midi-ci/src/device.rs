//! [`Device`]: a MIDI-CI device that finds other devices with Discovery, answers their
//! Discovery, and handles collisions of its MUID (M2-101 §3.3, §4, §5.5 to §5.9, Appendix E).
//!
//! A [`Device`] sends nothing and reads no clock. Give it every MIDI-CI message that
//! arrives on one Group of one connection (a [`Decoded`] from [`message::Message::decode`])
//! with [`on_message`](Device::on_message), and the current time when
//! [`deadline`](Device::deadline) comes with [`on_timeout`](Device::on_timeout). Each call
//! pushes [`Action`]s into the collection you pass: send every [`Action::Send`], and take
//! note of every [`Action::Event`].
//!
//! The device is not associated with a Function Block (§5.6.2): it speaks with Device ID
//! `0x7F` and answers Discovery with Function Block `0x7F`. A device with Function Blocks
//! must send a Function Block Info Notification (M2-104 §7.1.8) whenever its MUID changes
//! (§3.3.1). This one has none to notify, and [`Event::MuidChanged`] is how you
//! learn of the change.
//!
//! Every new MUID is drawn from the `entropy` closure you gave, and drawn again while the
//! MUID is reserved, the device's own or a found peer's. See [`Builder::start`] for what
//! happens if the closure keeps returning unusable numbers.
//!
//! # Behavior
//!
//! Each rule starts with the situation, and the specification section follows it.
//!
//! - **Starting.** [`Builder::start`], and every new MUID, begin a Discovery round: the
//!   device sends a Discovery from its MUID to the Broadcast MUID with Output Path ID 0,
//!   because it has one MIDI Out (§4.1, §5.5, §5.5.4). The round lasts [`discovery::TIMEOUT`]
//!   (§5.5.5), and [`Event::DiscoveryTimeout`] is reported once when it ends.
//! - **Discovering again.** [`Device::discover`] begins a new round under the same MUID, for
//!   when the user selects MIDI-CI Start or the application has another reason to look for
//!   devices (§5.5). The peers already found are kept, and one that answers again is
//!   reported as [`Event::Discovered`] again, with its entry made anew from that Reply. One
//!   that does not answer stays until something else drops it. The `max_peers` bound counts
//!   the kept peers. While a round's window is open the call is refused.
//! - **A Reply to its Discovery arrives.** A Reply addressed to the device records the
//!   peer and reports [`Event::Discovered`] (§5.6). Replies for another MUID are
//!   ignored. The device holds at most the `max_peers` of [`Device::builder`]: a Reply past
//!   that is refused and counted in [`Device::losses`].
//! - **Two Replies share a source MUID.** Two responders in one round have the same MUID
//!   (§5.9.2). The device sends an Invalidate MUID for it and forgets it, reporting
//!   [`Event::Invalidated`] if it had been found. Replies are counted for the whole
//!   round, not only inside the window.
//! - **Another device sends Discovery.** The device answers it, echoing its Output Path ID
//!   (§5.6.1), with Function Block `0x7F` (§4.1, §5.6).
//! - **Another device uses the device's own MUID** (§5.9.1). This is a Discovery whose
//!   source MUID is the device's own and whose body is not the one it sent, or a Reply from
//!   the device's MUID addressed to it (an answer from a device that drew the same MUID).
//!   The spec offers two ways out: Option A needs a MUID not yet used in any transaction,
//!   and the device's MUID always is one (its own Discovery), so the device takes Option B.
//!   It changes its MUID, sends an Invalidate MUID targeting the duplicated one, and starts
//!   a new round. The Invalidate MUID goes from the new MUID, because a source equal to the
//!   target would not tell the other device from this one.
//! - **A MIDI Thru or merge echoes the device's own messages** (Appendix A.1.1). Its
//!   Discovery returns with its MUID and its own body and is ignored. Its Reply to another
//!   device returns addressed to that device and is ignored. A device of the same model
//!   that drew the same MUID sends the same Discovery body and is not seen there, but it
//!   answers this device's Discovery from that MUID to it, which is seen. Treating an echo
//!   as a collision would change the MUID on every round, for ever.
//! - **An Invalidate MUID arrives** (§5.9). If it targets the device's MUID, every
//!   transaction ends and the device starts over under a new MUID. If it targets a peer's
//!   MUID, the peer is discarded and [`Event::Invalidated`] is reported. It is never
//!   answered.
//! - **A message the device cannot handle is addressed to it** (§5.3, §5.11, Appendix E).
//!   This is a message the codec could not read, or a Property Exchange inquiry when the
//!   device does not declare [`Categories::PROPERTY_EXCHANGE`]. The device answers with a
//!   NAK carrying the status of Table 16. A device that declares Property Exchange leaves
//!   those inquiries to its Property Exchange Responder, and
//!   [`Device::nak_property_exchange_inquiry`] is the NAK for the ones the Responder did not
//!   accept. A message for another MUID, one to the Broadcast MUID, an ACK and a NAK are
//!   never NAK'd.
//! - **A peer asks about Profiles** (§7, M2-102 §2.4 to §2.7). The device answers a Profile
//!   Inquiry, Set Profile On, Set Profile Off and Profile Details Inquiry from the Profiles
//!   you offered with [`Device::set_supported_profiles`]. With none offered it answers an Inquiry on
//!   the address it used with both lists empty (§7.13), and NAKs the rest with Status
//!   `0x04`, whose details are the Profile Id (M2-101 §5.11.3). Declaring the category is up
//!   to you. A Reply, Report, Details Reply or Profile Specific Data is for the initiator to
//!   read ([`profile_configuration::initiator::Initiator`]) and is ignored here. Profile Specific Data sent
//!   to a device with no Profiles is not answered, because nothing requires it and a NAK of
//!   data would invite one back.
//! - **A peer asks about Process Inquiry** (§9). A device that declares
//!   [`Categories::PROCESS_INQUIRY`] answers an Inquiry: Process Inquiry Capabilities with
//!   MIDI Message Report supported (§9.3, Table 42). It does not answer an Inquiry: MIDI
//!   Message Report, because it holds no MIDI state: [`Event::MidiMessageReportInquiry`] hands you
//!   the asker, the Message Data Control and the scope, and you send the report. The device
//!   also does not know which Channels are in use on its Function Block, so whether a
//!   Channel Device ID names one in use (§9.5: otherwise the Responder shall NAK it) is for
//!   you to say, and [`Device::nak_message_report_inquiry`] is that NAK, with Status `0x03`. A device that
//!   does not declare the category NAKs both inquiries with Status `0x01`, message not
//!   supported. A Reply or an End is for the initiator to read
//!   ([`process_inquiry::Initiator`]) and is ignored here.
//! - **The device asks a found peer about its Endpoint** (§5.7). It does this once for each
//!   found peer that declared a Function Block, with status `0x00`. The reply sets the
//!   peer's Product Instance Id and reports [`Event::EndpointInformation`]; a NAK leaves it
//!   `None`. There is no retry and no timeout, because §5.7 and §5.8 give none, the id is a
//!   convenience (Appendix A.1.1), and a peer that never answers is just one with no id.
//! - **A peer asks about the device's Endpoint** (§5.8). A device given the Product Instance
//!   Id of its UMP Endpoint ([`Builder::product_instance_id`]) replies with it (§5.8.3.1). One
//!   given none replies with a NAK of status `0x00`, as §5.8 has a device that cannot provide
//!   the requested information do.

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
use tutti_midi1::U7;
use tutti_midi1::device_inquiry::IdentityReply;
use tutti_ump::Instant;
use tutti_ump::function_block;
use tutti_ump::stream::ProductInstanceId;
use tutti_units::Losses;

/// The refusal of [`Device::discover`] while the Discovery already sent is still waiting for
/// its Replies (M2-101 §5.5.5). A Reply does not say which Discovery it answers, so a second
/// round inside the first would read two Replies of one device as two devices with one MUID
/// (§5.9.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("a Discovery is still waiting for its replies")]
pub struct DiscoveryPendingError;

/// Something that happened to a [`Device`], such as a peer being
/// found or lost.
///
/// See M2-101 §5.5.5 (Timeout for Discovery), §5.9 (Invalidate MUID) and §9.5 (Inquiry: MIDI Message Report).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Event {
    /// A peer answered the Discovery: [`Device::peer`] has it.
    Discovered(Muid),
    /// What a peer's entry holds changed (its Product Instance Id arrived).
    EndpointInformation(Muid),
    /// A peer is no longer usable: it invalidated its MUID, it collided with another
    /// device, or the device changed its own MUID. Discard anything you stored for it.
    Invalidated(Muid),
    /// The device changed its MUID after a collision (M2-101 §5.9, §3.3.1). Pending
    /// requests under the old MUID are cancelled and a new Discovery round has started.
    MuidChanged {
        /// The MUID that is no longer the device's.
        old: Muid,
        /// The device's MUID now.
        new: Muid,
    },
    /// The Discovery round's window ([`discovery::TIMEOUT`]) has ended.
    DiscoveryTimeout,
    /// A peer's Set Profile On or Off changed a Profile the device offers
    /// ([`Device::set_supported_profiles`]); the Report was sent with it.
    SetProfile {
        /// The peer that asked.
        peer: Muid,
        /// The Profile.
        profile: id::Id,
        /// Where, and the Channels it uses there.
        destination: profile_configuration::Destination,
        /// What the Profile is now.
        state: profile_configuration::State,
    },
    /// A peer asked for a MIDI Message Report of a device that declares Process Inquiry
    /// (M2-101 §9.5). This crate holds no MIDI state to report, so you must send the
    /// Reply to MIDI Message Report, the messages and the End of MIDI Message Report
    /// yourself, in that order, on the scope's Device ID (§9.6 to §9.8).
    MidiMessageReportInquiry {
        /// The peer that asked, the one the report goes to.
        peer: Muid,
        /// How much to report.
        message_data_control: MessageDataControl,
        /// Where, and which kinds of message.
        scope: ReportScope,
    },
}

/// What Discovery told about a peer, and what was learned since.
///
/// See M2-101 §5.6 (Reply to Discovery) and §5.8 (Reply to Endpoint Information).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Peer {
    data: ReplyData,
    instance_id: Option<ProductInstanceId>,
    inquired: bool,
}

impl Peer {
    /// What its Reply to Discovery declared: identity, categories, receivable
    /// size, and the Output Path ID and Function Block of the reply.
    #[must_use]
    pub fn discovery(&self) -> &ReplyData {
        &self.data
    }

    /// Its Endpoint's Product Instance Id, once an Endpoint Inquiry was answered.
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

/// A MIDI-CI device: it finds other devices with Discovery, answers their Discovery,
/// and handles collisions of its MUID. It serves one Group of one connection.
///
/// Create it with [`Device::builder`] and [`Builder::start`]. Feed it every MIDI-CI message
/// you receive with [`on_message`](Self::on_message), and send every [`Action::Send`] it
/// returns. The [module documentation](self) lists what it does in each situation.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::Action;
/// use tutti_midi_ci::device::{Device, Event};
/// use tutti_midi_ci::message::Message;
/// use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
/// use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
/// use tutti_midi1::sysex::ManufacturerId;
/// use tutti_midi1::{U7, U14};
/// use tutti_ump::Instant;
///
/// fn u7(n: u8) -> U7 {
///     U7::new(n).unwrap()
/// }
/// let identity = IdentityReply {
///     manufacturer: ManufacturerId::try_from([u7(0), u7(0x21), u7(0x09)]).unwrap(),
///     family_code: U14::from_le_bytes([1, 2]).unwrap(),
///     family_member_code: U14::from_le_bytes([3, 4]).unwrap(),
///     software_revision_level: SoftwareRevisionLevel::from([u7(5), u7(6), u7(7), u7(8)]),
/// };
/// let builder = Device::builder(identity, ReceivableMaximumSysExMessageSize::new(512).unwrap(), 8);
///
/// // Each device draws its MUID from the numbers its closure returns.
/// let random = |mut seed: u32| {
///     move || {
///         seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
///         seed
///     }
/// };
/// let now = Instant::from_micros(0);
/// let mut sent = Vec::new();
/// let mut first = builder.clone().start(random(1), now, &mut sent);
/// let mut second = builder.start(random(2), now, &mut Vec::new());
///
/// // Starting sends a Discovery. The second device answers it...
/// let discovery = sent.iter().find_map(Action::message).unwrap();
/// let mut replies = Vec::new();
/// second.on_message(&Message::decode(discovery.encode().payload()), now, &mut replies);
///
/// // ...and the Reply tells the first device that the second exists.
/// let reply = replies.iter().find_map(Action::message).unwrap();
/// let mut events = Vec::new();
/// first.on_message(&Message::decode(reply.encode().payload()), now, &mut events);
/// assert_eq!(events, [Action::Event(Event::Discovered(second.muid()))]);
/// assert!(first.peer(second.muid()).is_some());
/// ```
///
/// See M2-101 §4.1 (Discovery) and §5.5 to §5.9.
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

/// The options of a [`Device`]. Create one with [`Device::builder`], set the options you
/// want, then call [`start`](Self::start) to create the device.
///
/// See M2-101 §5.5 (Discovery), whose fields it holds.
#[derive(Clone)]
pub struct Builder {
    identity: IdentityReply,
    categories: Categories,
    receivable_maximum_sysex_message_size: ReceivableMaximumSysExMessageSize,
    max_peers: usize,
    instance_id: Option<ProductInstanceId>,
    rule: Option<Arc<dyn profile_configuration::rule::Rule>>,
    function_block: Option<function_block::Number>,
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
    /// The builder of a device that answers as `identity`, receives SysEx messages of up
    /// to `receivable_maximum_sysex_message_size` bytes (§5.5.3: 128 or more, which the type holds; the spec gives
    /// no default) and holds at most `max_peers` peers, taking at most that many Replies a
    /// round: a Reply past it is refused and counted ([`losses`](Device::losses)). The spec
    /// gives no limit.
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
        }
    }
}

impl Builder {
    /// The Function Block the device represents, which its Reply to Discovery names (M2-101
    /// §5.6.2); none unless set.
    #[must_use]
    pub fn function_block(mut self, number: function_block::Number) -> Self {
        self.function_block = Some(number);
        self
    }

    /// What the device supports, [`Categories::empty`] (Management alone) unless set.
    #[must_use]
    pub fn categories(mut self, categories: Categories) -> Self {
        self.categories = categories;
        self
    }

    /// The Product Instance Id of the UMP Endpoint the device belongs to, which
    /// it answers an Inquiry: Endpoint with (§5.8.3.1: it shall match the one the
    /// Endpoint's Product Instance Id Notification carries). Without it the
    /// Inquiry is NAK'd.
    #[must_use]
    pub fn product_instance_id(mut self, id: ProductInstanceId) -> Self {
        self.instance_id = Some(id);
        self
    }

    /// What the device inquires before it enables a Profile a peer's Set Profile On
    /// names (the default admits every Profile).
    #[must_use]
    pub fn profile_rule(mut self, rule: impl profile_configuration::rule::Rule + 'static) -> Self {
        self.rule = Some(Arc::new(rule));
        self
    }

    /// The device with a MUID drawn from `entropy`, and, in `out`, the actions that start its
    /// first round at `now`: the Discovery to send. The Output Path ID and Function Block of
    /// its Discovery data are the device's, not a caller's: 0 and none.
    ///
    /// `entropy` returns 32-bit random numbers. A number that is not a valid MUID, or whose
    /// MUID is already in use, is discarded and `entropy` is called again.
    ///
    /// # Hangs
    ///
    /// This call never returns if `entropy` stops giving usable numbers, for example by
    /// returning the same value every time. The device draws a new MUID the same way when
    /// it answers a collision in [`on_message`](Device::on_message), so the same closure
    /// must keep giving fresh numbers for the life of the device.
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
        let mut device = Device {
            muid,
            own: DiscoveryData::new(
                self.identity,
                self.categories,
                self.receivable_maximum_sysex_message_size,
            ),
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
    /// The Replies to Discovery refused because the device already had
    /// `max_peers` (of [`Device::builder`]) already, each [lost](Losses::lost) once.
    #[must_use]
    pub fn losses(&self) -> Losses {
        self.refused
    }

    /// The NAK that answers a [`Event::MidiMessageReportInquiry`] for a Channel the caller
    /// does not use on the device's Function Block (M2-101 §9.5: Status `0x03`,
    /// Table 16), on the Device ID of `scope`, from `peer`'s Inquiry: MIDI Message
    /// Report.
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

    /// The device's MUID.
    #[must_use]
    pub fn muid(&self) -> Muid {
        self.muid
    }

    /// Makes the device offer `offer` as its Profiles (M2-101 §7, M2-102 §2.4): each
    /// entry that differs from the one offered before is Report (Added, then
    /// Enabled; Disabled, then Removed), and an entry left equal keeps what a
    /// peer switched. An offer equal to the last one does nothing.
    pub fn set_supported_profiles(
        &mut self,
        offer: &profile_configuration::responder::SupportedProfiles,
        out: &mut impl Extend<Action<Event>>,
    ) {
        self.profiles.offer(self.muid, offer, out);
    }

    /// The Profiles enabled and offered on the device, whether the app or a peer's Set Profile On
    /// enabled them.
    #[must_use]
    pub const fn profiles(&self) -> &profile_configuration::initiator::Table {
        self.profiles.table()
    }

    /// The peers found, in MUID order.
    pub fn peers(&self) -> impl Iterator<Item = (Muid, &Peer)> {
        self.peers.iter().map(|(muid, peer)| (*muid, peer))
    }

    /// One found peer.
    #[must_use]
    pub fn peer(&self, muid: Muid) -> Option<&Peer> {
        self.peers.get(&muid)
    }

    /// Returns the time at which to call [`on_timeout`](Self::on_timeout): the end of the
    /// Discovery round's window, or `None` once the window has closed and nothing is waiting.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        if self.round.closed {
            None
        } else {
            self.round.window_end
        }
    }

    /// Sends Discovery again, from the same MUID, and begins a new round at `now`: what a
    /// device does when the user selects MIDI-CI Start or a similar button, or on any other
    /// event of the application's (M2-101 §5.5). [`Builder::start`] sends the first one.
    ///
    /// The peers already found are kept (see the [module documentation](self)). A round
    /// whose window has passed at `now` with no [`on_timeout`](Self::on_timeout) call is
    /// ended first, and reports its [`Event::DiscoveryTimeout`].
    ///
    /// # Errors
    ///
    /// [`DiscoveryPendingError`] while the window of the round in progress is open: nothing
    /// is pushed into `out`, and [`deadline`](Self::deadline) says when to call again.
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

    /// Call this when the time returned by [`deadline`](Self::deadline) is reached. It
    /// ends the Discovery round, and reports [`Event::DiscoveryTimeout`], once
    /// [`discovery::TIMEOUT`] has passed. Calling it earlier does nothing.
    pub fn on_timeout(&mut self, now: Instant, out: &mut impl Extend<Action<Event>>) {
        if !self.round.closed && has_passed(self.round.window_end, now) {
            self.round.closed = true;
            out.extend([Action::Event(Event::DiscoveryTimeout)]);
        }
    }

    /// Handles a decoded MIDI-CI message received on this device's Group, and pushes the
    /// actions it causes into `out`.
    ///
    /// Messages for another MUID are ignored, except where the module documentation says
    /// otherwise (for example a collision on the device's own MUID).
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

    /// The body of the Discovery this device sends: Output Path 0.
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

    /// The NAK a Property Exchange inquiry to this device is answered with when
    /// the caller's Responder does not serve its sender (M2-101 §5.11, Table 16),
    /// or `None` for any other message. A device that declares Property
    /// Exchange leaves its inquiries to a Responder: the caller sends this for
    /// the ones the Responder did not accept, a Subscription Start among them.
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

/// A MUID from `entropy` that `taken` does not refuse.
fn draw_muid(entropy: &mut impl FnMut() -> u32, taken: impl Fn(Muid) -> bool) -> Muid {
    loop {
        if let Some(muid) = Muid::from_entropy(entropy())
            && !taken(muid)
        {
            return muid;
        }
    }
}

#[cfg(test)]
mod tests;
