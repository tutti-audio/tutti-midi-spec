//! The MIDI-CI message and its codec (M2-101 §5).

use crate::read;
use crate::sysex7_packets;
use crate::{
    AckStatus, CiDeviceId, CiHeader, DataControl, Decoded, Destination, DiscoveryData,
    EndpointInfo, EndpointStatus, InquiryTarget, Muid, NakStatus, PeCiMessage, ProcessFeatures,
    ProfileFormat, ProfileId, ProfileLists, ProfileSpecific, ReplyData, ReportScope, SUB_ID2_ACK,
    SUB_ID2_DISCOVERY, SUB_ID2_DISCOVERY_REPLY, SUB_ID2_ENDPOINT_INQUIRY, SUB_ID2_ENDPOINT_REPLY,
    SUB_ID2_INVALIDATE_MUID, SUB_ID2_MESSAGE_REPORT_END, SUB_ID2_MESSAGE_REPORT_INQUIRY,
    SUB_ID2_MESSAGE_REPORT_REPLY, SUB_ID2_NAK, SUB_ID2_PROCESS_CAPABILITIES_INQUIRY,
    SUB_ID2_PROCESS_CAPABILITIES_REPLY, SUB_ID2_PROFILE_ADDED, SUB_ID2_PROFILE_DETAILS_INQUIRY,
    SUB_ID2_PROFILE_DETAILS_REPLY, SUB_ID2_PROFILE_DISABLED, SUB_ID2_PROFILE_ENABLED,
    SUB_ID2_PROFILE_INQUIRY, SUB_ID2_PROFILE_REMOVED, SUB_ID2_PROFILE_REPLY,
    SUB_ID2_PROFILE_SPECIFIC_DATA, SUB_ID2_SET_PROFILE_OFF, SUB_ID2_SET_PROFILE_ON, SevenBitData,
    StatusMessage, Unread, UnreadReason,
};
use std::vec::Vec;
use tutti_ump::stream::ProductInstanceId;
use tutti_ump::sysex::Sysex7Error;
use tutti_ump::{CiVersion, MidiGroup, U7, U14, Ump};

/// A decoded MIDI-CI message: its [`CiHeader`] plus a typed body. Non-exhaustive:
/// a message kind this codec does not model decodes to an [`Unread`] with
/// [`UnreadReason::UnsupportedMessage`], and one may be added.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CiMessage {
    /// Discovery, the opening handshake advertising identity and capabilities
    /// (M2-101 §5.5). Always to the Broadcast MUID. Its Message Format Version is
    /// the one its `data` has ([`DiscoveryData::output_path_id`]).
    Discovery {
        /// The Device ID.
        device_id: CiDeviceId,
        /// MUID of the sender.
        source: Muid,
        /// Advertised identity and capabilities, and the initiator's Output Path ID.
        data: DiscoveryData,
    },
    /// Reply to Discovery (M2-101 §5.6): the same device body, to the initiator.
    /// Its Message Format Version is the one its `data` has
    /// ([`ReplyData::version_2`]).
    DiscoveryReply {
        /// The Device ID.
        device_id: CiDeviceId,
        /// MUID of the sender.
        source: Muid,
        /// The initiator, whose MUID the Discovery came from.
        destination: Muid,
        /// Advertised identity and capabilities, the echoed Output Path ID and
        /// the Function Block.
        data: ReplyData,
    },
    /// Invalidate MUID: tells a device its MUID collided and it must pick a new
    /// one (M2-101 §5.9). Always to the Broadcast MUID. Carries the target MUID.
    InvalidateMuid {
        /// Addressing preamble.
        header: CiHeader,
        /// The MUID being invalidated: the colliding one, not the sender's.
        target: Muid,
    },
    /// Inquiry: Endpoint (M2-101 §5.7): asks the UMP Endpoint behind a Function
    /// Block for one piece of information. To one device, never broadcast.
    EndpointInquiry {
        /// Addressing preamble.
        header: CiHeader,
        /// The device asked.
        destination: Muid,
        /// What is asked.
        status: EndpointStatus,
    },
    /// Reply to Endpoint (M2-101 §5.8): the Status and the data it names.
    EndpointReply {
        /// Addressing preamble.
        header: CiHeader,
        /// The device that asked.
        destination: Muid,
        /// The answer.
        info: EndpointInfo,
    },
    /// ACK: a positive answer or a notice of activity under way (M2-101 §5.10).
    Ack {
        /// Addressing preamble.
        header: CiHeader,
        /// The device being answered.
        destination: Muid,
        /// What it says.
        ack: StatusMessage<AckStatus>,
    },
    /// NAK: a device rejects a CI message it cannot handle (M2-101 §5.11).
    Nak {
        /// Addressing preamble.
        header: CiHeader,
        /// The device being answered.
        destination: Muid,
        /// Which message was rejected, and why.
        nak: StatusMessage<NakStatus>,
    },
    /// Inquiry: Process Inquiry Capabilities (§9.2): asks which Process Inquiry
    /// features a device supports. To one device, on the Function Block: its Device
    /// ID is `0x7F`.
    ProcessCapabilitiesInquiry {
        /// MUID of the sender.
        source: Muid,
        /// CI message version.
        ci_version: CiVersion,
        /// The device asked.
        destination: Muid,
    },
    /// Reply to Process Inquiry Capabilities (§9.3), on the Function Block.
    ProcessCapabilitiesReply {
        /// MUID of the sender.
        source: Muid,
        /// CI message version.
        ci_version: CiVersion,
        /// The device that asked.
        destination: Muid,
        /// The features supported.
        features: ProcessFeatures,
    },
    /// Inquiry: MIDI Message Report (§9.5): asks a device to report the state of
    /// its parameters as MIDI messages. Its Device ID is the scope's address.
    MessageReportInquiry {
        /// MUID of the sender.
        source: Muid,
        /// CI message version.
        ci_version: CiVersion,
        /// The device asked.
        destination: Muid,
        /// How much to report.
        control: DataControl,
        /// Where, and which kinds of message.
        scope: ReportScope,
    },
    /// Reply to MIDI Message Report (§9.6): begins the report, declaring the kinds
    /// of message the Responder is about to send. Its Device ID is the scope's
    /// address, which is the Inquiry's.
    MessageReportReply {
        /// MUID of the sender.
        source: Muid,
        /// CI message version.
        ci_version: CiVersion,
        /// The device that asked.
        destination: Muid,
        /// What the Responder will report.
        scope: ReportScope,
    },
    /// End of MIDI Message Report (§9.8): the report is complete. Its Device ID, in
    /// the header, is the Inquiry's.
    MessageReportEnd {
        /// Addressing preamble.
        header: CiHeader,
        /// The device that asked.
        destination: Muid,
    },
    /// Profile Inquiry (M2-101 §7.2): asks which Profiles a device supports at
    /// the address in the header. To one device.
    ProfileInquiry {
        /// Addressing preamble; its Device ID is the address asked.
        header: CiHeader,
        /// The device asked.
        destination: Muid,
    },
    /// Reply to Profile Inquiry (§7.3): the Profiles enabled and disabled at the
    /// address in the header.
    ProfileReply {
        /// Addressing preamble; its Device ID is the address described.
        header: CiHeader,
        /// The device that asked.
        destination: Muid,
        /// The two lists.
        profiles: ProfileLists,
    },
    /// Set Profile On (§7.8): enables a Profile at the address of the target. The
    /// preamble's Device ID and `Number Channels Requested` are the target's,
    /// so a Group or Function Block address with a count is not writable.
    SetProfileOn {
        /// MUID of the sender.
        source: Muid,
        /// The Message Format Version, the address and the Channels requested
        /// there: a Version 1 sender has no count field.
        format: ProfileFormat,
        /// The device asked.
        destination: Muid,
        /// The Profile to enable.
        profile: ProfileId,
    },
    /// Set Profile Off (§7.9): disables a Profile at the address in the header.
    SetProfileOff {
        /// Addressing preamble; its Device ID is the address.
        header: CiHeader,
        /// The device asked.
        destination: Muid,
        /// The Profile to disable.
        profile: ProfileId,
    },
    /// Profile Enabled Report (§7.10): a Profile is now enabled. Always sent to the
    /// Broadcast MUID.
    ProfileEnabled {
        /// MUID of the sender.
        source: Muid,
        /// The Message Format Version, the address and `Number Channels
        /// enabled` there: 0 for a Group or Function Block address, and none
        /// for a Version 1 sender, which has no such field.
        format: ProfileFormat,
        /// The Profile.
        profile: ProfileId,
    },
    /// Profile Disabled Report (§7.11): a Profile is now disabled. Always sent to the
    /// Broadcast MUID.
    ProfileDisabled {
        /// MUID of the sender.
        source: Muid,
        /// The Message Format Version, the address and `Number Channels
        /// disabled` there: as [`ProfileEnabled`](Self::ProfileEnabled).
        format: ProfileFormat,
        /// The Profile.
        profile: ProfileId,
    },
    /// Profile Added Report (§7.4): a Profile is newly supported. To the
    /// Broadcast MUID.
    ProfileAdded {
        /// Addressing preamble; its Device ID is the address.
        header: CiHeader,
        /// The Profile.
        profile: ProfileId,
    },
    /// Profile Removed Report (§7.5): a Profile is no longer supported. To the
    /// Broadcast MUID.
    ProfileRemoved {
        /// Addressing preamble; its Device ID is the address.
        header: CiHeader,
        /// The Profile.
        profile: ProfileId,
    },
    /// Profile Details Inquiry (§7.6): asks for a detail of a Profile's
    /// implementation.
    ProfileDetailsInquiry {
        /// Addressing preamble; its Device ID is the address.
        header: CiHeader,
        /// The device asked.
        destination: Muid,
        /// The Profile.
        profile: ProfileId,
        /// What is asked.
        target: InquiryTarget,
    },
    /// Reply to Profile Details Inquiry (§7.7).
    ProfileDetailsReply {
        /// Addressing preamble; its Device ID is the address.
        header: CiHeader,
        /// The device that asked.
        destination: Muid,
        /// The Profile.
        profile: ProfileId,
        /// The target answered, as it was in the Profile Details Inquiry.
        target: InquiryTarget,
        /// The data of that target.
        data: SevenBitData<U14>,
    },
    /// A Property Exchange message (M2-101 §8): the Capabilities pair, or a chunk
    /// of Get, Set or Subscription or of its reply. To one device.
    PropertyExchange {
        /// Addressing preamble; its Device ID is the Function Block (§8.2).
        header: CiHeader,
        /// The device it is for.
        destination: Muid,
        /// The message.
        message: PeCiMessage,
    },
    /// Profile Specific Data (§7.12): data the Profile's specification defines.
    /// To one device or, when the Profile says so, to the Broadcast MUID.
    ProfileSpecificData(ProfileSpecific),
}

impl CiMessage {
    /// The message's preamble.
    #[must_use]
    pub fn header(&self) -> CiHeader {
        match self {
            CiMessage::SetProfileOn { source, format, .. }
            | CiMessage::ProfileEnabled { source, format, .. }
            | CiMessage::ProfileDisabled { source, format, .. } => CiHeader {
                device_id: format.address(),
                ci_version: format.ci_version(),
                source: *source,
            },
            CiMessage::ProcessCapabilitiesInquiry {
                source, ci_version, ..
            }
            | CiMessage::ProcessCapabilitiesReply {
                source, ci_version, ..
            } => CiHeader {
                device_id: CiDeviceId::FunctionBlock,
                ci_version: *ci_version,
                source: *source,
            },
            CiMessage::MessageReportInquiry {
                source,
                ci_version,
                scope,
                ..
            }
            | CiMessage::MessageReportReply {
                source,
                ci_version,
                scope,
                ..
            } => CiHeader {
                device_id: scope.address(),
                ci_version: *ci_version,
                source: *source,
            },
            CiMessage::Discovery {
                device_id,
                source,
                data,
            } => CiHeader {
                device_id: *device_id,
                ci_version: data.ci_version(),
                source: *source,
            },
            CiMessage::DiscoveryReply {
                device_id,
                source,
                data,
                ..
            } => CiHeader {
                device_id: *device_id,
                ci_version: data.ci_version(),
                source: *source,
            },
            CiMessage::InvalidateMuid { header, .. }
            | CiMessage::EndpointInquiry { header, .. }
            | CiMessage::EndpointReply { header, .. }
            | CiMessage::Ack { header, .. }
            | CiMessage::Nak { header, .. }
            | CiMessage::MessageReportEnd { header, .. }
            | CiMessage::ProfileInquiry { header, .. }
            | CiMessage::ProfileReply { header, .. }
            | CiMessage::SetProfileOff { header, .. }
            | CiMessage::ProfileAdded { header, .. }
            | CiMessage::ProfileRemoved { header, .. }
            | CiMessage::ProfileDetailsInquiry { header, .. }
            | CiMessage::ProfileDetailsReply { header, .. }
            | CiMessage::PropertyExchange { header, .. } => *header,
            CiMessage::ProfileSpecificData(specific) => specific.header(),
        }
    }

    /// The Destination MUID: the Broadcast MUID for Discovery, Invalidate MUID and
    /// the Profile reports, the one device for the rest (Profile Specific Data
    /// either).
    #[must_use]
    pub fn destination(&self) -> Destination {
        match self {
            CiMessage::Discovery { .. }
            | CiMessage::InvalidateMuid { .. }
            | CiMessage::ProfileEnabled { .. }
            | CiMessage::ProfileDisabled { .. }
            | CiMessage::ProfileAdded { .. }
            | CiMessage::ProfileRemoved { .. } => Destination::Broadcast,
            CiMessage::ProfileSpecificData(specific) => specific.destination(),
            CiMessage::DiscoveryReply { destination, .. }
            | CiMessage::EndpointInquiry { destination, .. }
            | CiMessage::EndpointReply { destination, .. }
            | CiMessage::Ack { destination, .. }
            | CiMessage::Nak { destination, .. }
            | CiMessage::ProcessCapabilitiesInquiry { destination, .. }
            | CiMessage::ProcessCapabilitiesReply { destination, .. }
            | CiMessage::MessageReportInquiry { destination, .. }
            | CiMessage::MessageReportReply { destination, .. }
            | CiMessage::MessageReportEnd { destination, .. }
            | CiMessage::ProfileInquiry { destination, .. }
            | CiMessage::ProfileReply { destination, .. }
            | CiMessage::SetProfileOn { destination, .. }
            | CiMessage::SetProfileOff { destination, .. }
            | CiMessage::ProfileDetailsInquiry { destination, .. }
            | CiMessage::ProfileDetailsReply { destination, .. }
            | CiMessage::PropertyExchange { destination, .. } => Destination::Muid(*destination),
        }
    }

    /// The message's sub-ID#2.
    #[must_use]
    pub fn sub_id2(&self) -> U7 {
        match self {
            CiMessage::Discovery { .. } => SUB_ID2_DISCOVERY,
            CiMessage::DiscoveryReply { .. } => SUB_ID2_DISCOVERY_REPLY,
            CiMessage::InvalidateMuid { .. } => SUB_ID2_INVALIDATE_MUID,
            CiMessage::EndpointInquiry { .. } => SUB_ID2_ENDPOINT_INQUIRY,
            CiMessage::EndpointReply { .. } => SUB_ID2_ENDPOINT_REPLY,
            CiMessage::Ack { .. } => SUB_ID2_ACK,
            CiMessage::Nak { .. } => SUB_ID2_NAK,
            CiMessage::ProcessCapabilitiesInquiry { .. } => SUB_ID2_PROCESS_CAPABILITIES_INQUIRY,
            CiMessage::ProcessCapabilitiesReply { .. } => SUB_ID2_PROCESS_CAPABILITIES_REPLY,
            CiMessage::MessageReportInquiry { .. } => SUB_ID2_MESSAGE_REPORT_INQUIRY,
            CiMessage::MessageReportReply { .. } => SUB_ID2_MESSAGE_REPORT_REPLY,
            CiMessage::MessageReportEnd { .. } => SUB_ID2_MESSAGE_REPORT_END,
            CiMessage::ProfileInquiry { .. } => SUB_ID2_PROFILE_INQUIRY,
            CiMessage::ProfileReply { .. } => SUB_ID2_PROFILE_REPLY,
            CiMessage::SetProfileOn { .. } => SUB_ID2_SET_PROFILE_ON,
            CiMessage::SetProfileOff { .. } => SUB_ID2_SET_PROFILE_OFF,
            CiMessage::ProfileEnabled { .. } => SUB_ID2_PROFILE_ENABLED,
            CiMessage::ProfileDisabled { .. } => SUB_ID2_PROFILE_DISABLED,
            CiMessage::ProfileAdded { .. } => SUB_ID2_PROFILE_ADDED,
            CiMessage::ProfileRemoved { .. } => SUB_ID2_PROFILE_REMOVED,
            CiMessage::ProfileDetailsInquiry { .. } => SUB_ID2_PROFILE_DETAILS_INQUIRY,
            CiMessage::ProfileDetailsReply { .. } => SUB_ID2_PROFILE_DETAILS_REPLY,
            CiMessage::PropertyExchange { message, .. } => message.sub_id2(),
            CiMessage::ProfileSpecificData { .. } => SUB_ID2_PROFILE_SPECIFIC_DATA,
        }
    }

    /// The CI byte payload: the bytes carried *inside* a SysEx, starting at
    /// `0x7E`, without the `0xF0` and `0xF7` delimiters.
    ///
    /// [`encode_into`](Self::encode_into) writes them into a buffer of the
    /// caller's, and [`packets`](Self::packets) cuts them into UMP packets.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        self.encode_into(&mut out);
        out
    }

    /// Appends the CI byte payload (what [`encode`](Self::encode) returns) to
    /// `out`: a `Vec<u8>`, a `VecDeque`, any collection of bytes. It allocates
    /// nothing itself: into a collection with the room, no allocation is made.
    pub fn encode_into(&self, out: &mut impl Extend<u8>) {
        self.header()
            .encode(self.sub_id2(), self.destination(), out);
        match self {
            CiMessage::Discovery { data, .. } => data.encode_body(out),
            CiMessage::DiscoveryReply { data, .. } => data.encode_body(out),
            CiMessage::InvalidateMuid { target, .. } => out.extend(target.to_le7()),
            CiMessage::EndpointInquiry { status, .. } => out.extend([status.get()]),
            CiMessage::EndpointReply { info, .. } => info.encode_body(out),
            CiMessage::Ack { ack, .. } => ack.encode_body(out),
            CiMessage::Nak { nak, .. } => nak.encode_body(out),
            CiMessage::ProcessCapabilitiesInquiry { .. }
            | CiMessage::MessageReportEnd { .. }
            | CiMessage::ProfileInquiry { .. } => {}
            CiMessage::ProcessCapabilitiesReply { features, .. } => out.extend([features.bits()]),
            CiMessage::MessageReportInquiry { control, scope, .. } => {
                out.extend([control.get()]);
                out.extend(scope.bitmap_bytes());
            }
            CiMessage::MessageReportReply { scope, .. } => out.extend(scope.bitmap_bytes()),
            CiMessage::ProfileReply { profiles, .. } => profiles.encode_body(out),
            CiMessage::SetProfileOn {
                profile, format, ..
            } => format.encode_body(*profile, out),
            // Two reserved bytes (Table 25).
            CiMessage::SetProfileOff { profile, .. } => {
                out.extend(profile.to_bytes());
                out.extend([0, 0]);
            }
            CiMessage::ProfileEnabled {
                profile, format, ..
            }
            | CiMessage::ProfileDisabled {
                profile, format, ..
            } => format.encode_body(*profile, out),
            CiMessage::ProfileAdded { profile, .. } | CiMessage::ProfileRemoved { profile, .. } => {
                out.extend(profile.to_bytes());
            }
            CiMessage::ProfileDetailsInquiry {
                profile, target, ..
            } => {
                out.extend(profile.to_bytes());
                out.extend([target.get().get()]);
            }
            CiMessage::ProfileDetailsReply {
                profile,
                target,
                data,
                ..
            } => {
                out.extend(profile.to_bytes());
                out.extend([target.get().get()]);
                // Table 23: 14-bit length, least significant byte first.
                out.extend(data.wire_len().to_le7());
                out.extend(data.as_bytes().iter().copied());
            }
            CiMessage::PropertyExchange { message, .. } => message.encode_body(out),
            CiMessage::ProfileSpecificData(specific) => {
                let (profile, data) = (specific.profile(), specific.data());
                out.extend(profile.to_bytes());
                // Table 28: a 4-byte length of the Profile Specific Data that follows, LSB first.
                out.extend(data.wire_len().to_le7());
                out.extend(data.as_bytes().iter().copied());
            }
        }
    }

    /// The message as SysEx7 packets on `group` (M2-104 section 7.7), ready to
    /// send on a UMP stream: the payload of [`encode`](Self::encode) cut into a
    /// `Complete`, or a `Start`, `Continue`s and an `End`. It allocates the payload
    /// and the packets, so a thread that must not allocate calls
    /// [`encode_into`](Self::encode_into) on a buffer it reserved; a MIDI 1.0 byte stream frames
    /// [`encode`](Self::encode)'s bytes with `tutti_ump::midi1::frame` instead.
    ///
    /// # Errors
    ///
    /// [`Sysex7Error::NotSevenBit`] when a byte of the encoding is 128 or more,
    /// which no message of this type encodes: a message is never sent short.
    pub fn packets(&self, group: MidiGroup) -> Result<std::vec::IntoIter<Ump>, Sysex7Error> {
        sysex7_packets(group, &self.encode())
    }

    /// Decodes a CI byte payload (as [`encode`](Self::encode) produces, or a
    /// `tutti_ump::sysex::Sysex7Assembler` completed) into a typed message, or into
    /// what could be read of one that is not ([`Decoded`]).
    pub fn decode(bytes: &[u8]) -> Decoded {
        // Not a CI message at all, or too short to hold the preamble: there is
        // no header to keep, and no sender a NAK could be addressed to.
        let Some((preamble, body)) = read::preamble(bytes) else {
            return Decoded::NotCi;
        };
        let read::Preamble {
            device_id,
            sub_id2,
            version,
            source,
            destination,
        } = preamble;
        let unread = |reason| {
            Decoded::Unread(Unread {
                device_id,
                sub_id2,
                version,
                source,
                destination,
                reason,
            })
        };

        // The header first, in the order a reply would have to take it: §5.3's
        // reserved version bits, §5.4's version 0, Table 5's reserved Device IDs.
        let Some(ci_version) = CiVersion::new(version) else {
            return unread(if version == 0 {
                UnreadReason::VersionZero
            } else {
                UnreadReason::ReservedVersionBits
            });
        };
        let Some(device_id) = CiDeviceId::new(device_id) else {
            return unread(UnreadReason::ReservedDeviceId);
        };
        let Some(source) = source else {
            return unread(UnreadReason::BadSource);
        };
        let Some(destination) = destination else {
            return unread(UnreadReason::BadDestination);
        };
        let header = CiHeader {
            device_id,
            ci_version,
            source,
        };

        let Some(sub_id2) = U7::new(sub_id2) else {
            return unread(UnreadReason::UnsupportedMessage);
        };

        // The destination each message is defined with (§3.3.3): `Some(to)` is
        // the one device, `None` the Broadcast MUID.
        let unicast = match destination {
            Destination::Muid(muid) => Some(muid),
            Destination::Broadcast => None,
        };
        // Tables 6, 8, 9, 11 and 12 print the Device ID `7F` for these messages
        // and nothing else (§5.2.1 defers to each message's table), as the
        // Process Inquiry Capabilities pair does: another one is malformed.
        let fixed_to_function_block = matches!(
            (sub_id2, unicast),
            (SUB_ID2_DISCOVERY | SUB_ID2_INVALIDATE_MUID, None)
                | (
                    SUB_ID2_DISCOVERY_REPLY
                        | SUB_ID2_ENDPOINT_INQUIRY
                        | SUB_ID2_ENDPOINT_REPLY
                        | SUB_ID2_PROCESS_CAPABILITIES_INQUIRY
                        | SUB_ID2_PROCESS_CAPABILITIES_REPLY,
                    Some(_)
                )
        );
        if fixed_to_function_block && header.device_id != CiDeviceId::FunctionBlock {
            return unread(UnreadReason::Malformed);
        }
        let message = match (sub_id2, unicast) {
            (SUB_ID2_DISCOVERY, None) => {
                DiscoveryData::decode_body(body).map(|data| CiMessage::Discovery {
                    device_id: header.device_id,
                    source: header.source,
                    data,
                })
            }
            (SUB_ID2_INVALIDATE_MUID, None) => {
                read::target_body(body).map(|target| CiMessage::InvalidateMuid { header, target })
            }
            (SUB_ID2_DISCOVERY_REPLY, Some(destination)) => {
                ReplyData::decode_body(body).map(|data| CiMessage::DiscoveryReply {
                    device_id: header.device_id,
                    source: header.source,
                    destination,
                    data,
                })
            }
            (SUB_ID2_ENDPOINT_INQUIRY, Some(destination)) => {
                match read::endpoint_inquiry_body(body) {
                    None => None,
                    Some(raw) => match EndpointStatus::new(raw) {
                        Some(status) => Some(CiMessage::EndpointInquiry {
                            header,
                            destination,
                            status,
                        }),
                        None => return unread(UnreadReason::ReservedStatus),
                    },
                }
            }
            (SUB_ID2_ENDPOINT_REPLY, Some(destination)) => match read::endpoint_reply_body(body) {
                None => None,
                Some((raw, data)) => match EndpointStatus::new(raw) {
                    Some(EndpointStatus::ProductInstanceId) => ProductInstanceId::from_bytes(data)
                        .map(|id| CiMessage::EndpointReply {
                            header,
                            destination,
                            info: EndpointInfo::ProductInstanceId(id),
                        }),
                    None => return unread(UnreadReason::ReservedStatus),
                },
            },
            (SUB_ID2_PROCESS_CAPABILITIES_INQUIRY, Some(destination)) => {
                Some(CiMessage::ProcessCapabilitiesInquiry {
                    source: header.source,
                    ci_version: header.ci_version,
                    destination,
                })
            }
            (SUB_ID2_PROCESS_CAPABILITIES_REPLY, Some(destination)) => read::features_body(body)
                .map(|features| CiMessage::ProcessCapabilitiesReply {
                    source: header.source,
                    ci_version: header.ci_version,
                    destination,
                    features,
                }),
            (SUB_ID2_MESSAGE_REPORT_INQUIRY, Some(destination)) => {
                read::report_inquiry_body(header.device_id, body).map(|(control, scope)| {
                    CiMessage::MessageReportInquiry {
                        source: header.source,
                        ci_version: header.ci_version,
                        destination,
                        control,
                        scope,
                    }
                })
            }
            (SUB_ID2_MESSAGE_REPORT_REPLY, Some(destination)) => {
                read::report_reply_body(header.device_id, body).map(|scope| {
                    CiMessage::MessageReportReply {
                        source: header.source,
                        ci_version: header.ci_version,
                        destination,
                        scope,
                    }
                })
            }
            (SUB_ID2_MESSAGE_REPORT_END, Some(destination)) => Some(CiMessage::MessageReportEnd {
                header,
                destination,
            }),
            (SUB_ID2_PROFILE_INQUIRY, Some(destination)) => Some(CiMessage::ProfileInquiry {
                header,
                destination,
            }),
            (SUB_ID2_PROFILE_REPLY, Some(destination)) => {
                read::profile_reply_body(body).map(|profiles| CiMessage::ProfileReply {
                    header,
                    destination,
                    profiles,
                })
            }
            (SUB_ID2_SET_PROFILE_ON, Some(destination)) => {
                read::format_body(header, body).map(|(format, profile)| CiMessage::SetProfileOn {
                    source: header.source,
                    format,
                    destination,
                    profile,
                })
            }
            (SUB_ID2_SET_PROFILE_OFF, Some(destination)) => {
                read::profile_body(body).map(|profile| CiMessage::SetProfileOff {
                    header,
                    destination,
                    profile,
                })
            }
            (SUB_ID2_PROFILE_ENABLED, None) => {
                read::format_body(header, body).map(|(format, profile)| CiMessage::ProfileEnabled {
                    source: header.source,
                    format,
                    profile,
                })
            }
            (SUB_ID2_PROFILE_DISABLED, None) => {
                read::format_body(header, body).map(|(format, profile)| {
                    CiMessage::ProfileDisabled {
                        source: header.source,
                        format,
                        profile,
                    }
                })
            }
            (SUB_ID2_PROFILE_ADDED, None) => {
                read::profile_body(body).map(|profile| CiMessage::ProfileAdded { header, profile })
            }
            (SUB_ID2_PROFILE_REMOVED, None) => read::profile_body(body)
                .map(|profile| CiMessage::ProfileRemoved { header, profile }),
            (SUB_ID2_PROFILE_DETAILS_INQUIRY, Some(destination)) => {
                read::details_inquiry_body(body).map(|(profile, target)| {
                    CiMessage::ProfileDetailsInquiry {
                        header,
                        destination,
                        profile,
                        target,
                    }
                })
            }
            (SUB_ID2_PROFILE_DETAILS_REPLY, Some(destination)) => read::details_reply_body(body)
                .map(|(profile, target, data)| CiMessage::ProfileDetailsReply {
                    header,
                    destination,
                    profile,
                    target,
                    data,
                }),
            (SUB_ID2_PROFILE_SPECIFIC_DATA, _) => {
                read::specific_data_body(body).map(|(profile, data)| {
                    CiMessage::ProfileSpecificData(ProfileSpecific::read(
                        header,
                        destination,
                        profile,
                        data,
                    ))
                })
            }
            (id, Some(destination)) if PeCiMessage::is_sub_id2(id) => {
                PeCiMessage::decode(sub_id2, body).map(|message| CiMessage::PropertyExchange {
                    header,
                    destination,
                    message,
                })
            }
            (SUB_ID2_ACK, Some(destination)) => {
                StatusMessage::<AckStatus>::decode_body(body).map(|ack| CiMessage::Ack {
                    header,
                    destination,
                    ack,
                })
            }
            (SUB_ID2_NAK, Some(destination)) => {
                StatusMessage::<NakStatus>::decode_body(body).map(|nak| CiMessage::Nak {
                    header,
                    destination,
                    nak,
                })
            }
            // A message sent to the one kind of destination it is not defined
            // with: Broadcast where it must not be, a device where it must be
            // Broadcast.
            (
                SUB_ID2_DISCOVERY
                | SUB_ID2_INVALIDATE_MUID
                | SUB_ID2_DISCOVERY_REPLY
                | SUB_ID2_ENDPOINT_INQUIRY
                | SUB_ID2_ENDPOINT_REPLY
                | SUB_ID2_ACK
                | SUB_ID2_NAK
                | SUB_ID2_PROCESS_CAPABILITIES_INQUIRY
                | SUB_ID2_PROCESS_CAPABILITIES_REPLY
                | SUB_ID2_MESSAGE_REPORT_INQUIRY
                | SUB_ID2_MESSAGE_REPORT_REPLY
                | SUB_ID2_MESSAGE_REPORT_END
                | SUB_ID2_PROFILE_INQUIRY
                | SUB_ID2_PROFILE_REPLY
                | SUB_ID2_SET_PROFILE_ON
                | SUB_ID2_SET_PROFILE_OFF
                | SUB_ID2_PROFILE_ENABLED
                | SUB_ID2_PROFILE_DISABLED
                | SUB_ID2_PROFILE_ADDED
                | SUB_ID2_PROFILE_REMOVED
                | SUB_ID2_PROFILE_DETAILS_INQUIRY
                | SUB_ID2_PROFILE_DETAILS_REPLY,
                _,
            ) => return unread(UnreadReason::WrongDestination),
            (id, _) if PeCiMessage::is_sub_id2(id) => {
                return unread(UnreadReason::WrongDestination);
            }
            _ => return unread(UnreadReason::UnsupportedMessage),
        };
        match message {
            Some(message) => Decoded::Message(message),
            None => unread(UnreadReason::Malformed),
        }
    }
}
