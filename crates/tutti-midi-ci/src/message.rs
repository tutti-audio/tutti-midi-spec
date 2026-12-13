//! The MIDI-CI message and its codec (M2-101 §5).

use crate::CiPayload;
use crate::read;
use crate::{
    AckStatus, CiDeviceId, CiHeader, Decoded, Destination, DiscoveryData, EndpointInfo,
    EndpointStatus, NakStatus, PeCiMessage, ProfileSpecificData, ReplyData, SUB_ID2_ACK,
    SUB_ID2_DISCOVERY, SUB_ID2_DISCOVERY_REPLY, SUB_ID2_ENDPOINT_INQUIRY, SUB_ID2_ENDPOINT_REPLY,
    SUB_ID2_INVALIDATE_MUID, SUB_ID2_MESSAGE_REPORT_END, SUB_ID2_MESSAGE_REPORT_INQUIRY,
    SUB_ID2_MESSAGE_REPORT_REPLY, SUB_ID2_NAK, SUB_ID2_PROCESS_CAPABILITIES_INQUIRY,
    SUB_ID2_PROCESS_CAPABILITIES_REPLY, SUB_ID2_PROFILE_ADDED, SUB_ID2_PROFILE_DETAILS_INQUIRY,
    SUB_ID2_PROFILE_DETAILS_REPLY, SUB_ID2_PROFILE_DISABLED, SUB_ID2_PROFILE_ENABLED,
    SUB_ID2_PROFILE_INQUIRY, SUB_ID2_PROFILE_REMOVED, SUB_ID2_PROFILE_REPLY,
    SUB_ID2_PROFILE_SPECIFIC_DATA, SUB_ID2_SET_PROFILE_OFF, SUB_ID2_SET_PROFILE_ON, StatusMessage,
    Unread, UnreadReason,
};
use crate::{management, process_inquiry, profile_configuration, property_exchange};
use tutti_ump::stream::ProductInstanceId;
use tutti_ump::sysex7;

use tutti_midi1::U7;
use tutti_ump::function_block::CiVersion;

/// A decoded MIDI-CI message: one of the four categories of M2-101 Table 4, each
/// holding a struct for every row of its table. Non-exhaustive: a message kind this
/// codec does not model decodes to an [`Unread`] with
/// [`UnreadReason::UnsupportedMessage`], and one may be added.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CiMessage {
    /// Management Messages, `0x70` to `0x7F`: Discovery, Invalidate MUID, Endpoint, ACK
    /// and NAK.
    Management(management::Message),
    /// Profile Configuration Messages, `0x20` to `0x2F`.
    ProfileConfiguration(profile_configuration::Message),
    /// A Property Exchange message, `0x30` to `0x3F` (M2-101 §8): the Capabilities pair,
    /// or a chunk of Get, Set or Subscription or of its reply. To one device.
    PropertyExchange(property_exchange::Message),
    /// Process Inquiry Messages, `0x40` to `0x4F`.
    ProcessInquiry(process_inquiry::Message),
}

impl CiMessage {
    /// The message's preamble.
    #[must_use]
    pub fn header(&self) -> CiHeader {
        match self {
            CiMessage::ProfileConfiguration(profile_configuration::Message::SetProfileOn(
                profile_configuration::SetProfileOn { source, format, .. },
            ))
            | CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileEnabled(
                profile_configuration::ProfileEnabled { source, format, .. },
            ))
            | CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileDisabled(
                profile_configuration::ProfileDisabled { source, format, .. },
            )) => CiHeader {
                device_id: format.address(),
                ci_version: format.ci_version(),
                source: *source,
            },
            CiMessage::ProcessInquiry(process_inquiry::Message::CapabilitiesInquiry(
                process_inquiry::CapabilitiesInquiry {
                    source, ci_version, ..
                },
            ))
            | CiMessage::ProcessInquiry(process_inquiry::Message::CapabilitiesReply(
                process_inquiry::CapabilitiesReply {
                    source, ci_version, ..
                },
            )) => CiHeader {
                device_id: CiDeviceId::FunctionBlock,
                ci_version: *ci_version,
                source: *source,
            },
            CiMessage::ProcessInquiry(process_inquiry::Message::MessageReportInquiry(
                process_inquiry::MessageReportInquiry {
                    source,
                    ci_version,
                    scope,
                    ..
                },
            ))
            | CiMessage::ProcessInquiry(process_inquiry::Message::MessageReportReply(
                process_inquiry::MessageReportReply {
                    source,
                    ci_version,
                    scope,
                    ..
                },
            )) => CiHeader {
                device_id: scope.address(),
                ci_version: *ci_version,
                source: *source,
            },
            CiMessage::Management(management::Message::Discovery(management::Discovery {
                device_id,
                source,
                data,
            })) => CiHeader {
                device_id: *device_id,
                ci_version: data.ci_version(),
                source: *source,
            },
            CiMessage::Management(management::Message::DiscoveryReply(
                management::DiscoveryReply {
                    device_id,
                    source,
                    data,
                    ..
                },
            )) => CiHeader {
                device_id: *device_id,
                ci_version: data.ci_version(),
                source: *source,
            },
            CiMessage::Management(management::Message::InvalidateMuid(
                management::InvalidateMuid { header, .. },
            ))
            | CiMessage::Management(management::Message::EndpointInquiry(
                management::EndpointInquiry { header, .. },
            ))
            | CiMessage::Management(management::Message::EndpointReply(
                management::EndpointReply { header, .. },
            ))
            | CiMessage::Management(management::Message::Ack(management::Ack { header, .. }))
            | CiMessage::Management(management::Message::Nak(management::Nak { header, .. }))
            | CiMessage::ProcessInquiry(process_inquiry::Message::MessageReportEnd(
                process_inquiry::MessageReportEnd { header, .. },
            ))
            | CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileInquiry(
                profile_configuration::ProfileInquiry { header, .. },
            ))
            | CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileReply(
                profile_configuration::ProfileReply { header, .. },
            ))
            | CiMessage::ProfileConfiguration(profile_configuration::Message::SetProfileOff(
                profile_configuration::SetProfileOff { header, .. },
            ))
            | CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileAdded(
                profile_configuration::ProfileAdded { header, .. },
            ))
            | CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileRemoved(
                profile_configuration::ProfileRemoved { header, .. },
            ))
            | CiMessage::ProfileConfiguration(
                profile_configuration::Message::ProfileDetailsInquiry(
                    profile_configuration::ProfileDetailsInquiry { header, .. },
                ),
            )
            | CiMessage::ProfileConfiguration(
                profile_configuration::Message::ProfileDetailsReply(
                    profile_configuration::ProfileDetailsReply { header, .. },
                ),
            )
            | CiMessage::PropertyExchange(property_exchange::Message { header, .. }) => *header,
            CiMessage::ProfileConfiguration(
                profile_configuration::Message::ProfileSpecificData(specific),
            ) => specific.header(),
        }
    }

    /// The Destination MUID: the Broadcast MUID for Discovery, Invalidate MUID and
    /// the Profile reports, the one device for the rest (Profile Specific Data
    /// either).
    #[must_use]
    pub fn destination(&self) -> Destination {
        match self {
            CiMessage::Management(management::Message::Discovery(management::Discovery {
                ..
            }))
            | CiMessage::Management(management::Message::InvalidateMuid(
                management::InvalidateMuid { .. },
            ))
            | CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileEnabled(
                profile_configuration::ProfileEnabled { .. },
            ))
            | CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileDisabled(
                profile_configuration::ProfileDisabled { .. },
            ))
            | CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileAdded(
                profile_configuration::ProfileAdded { .. },
            ))
            | CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileRemoved(
                profile_configuration::ProfileRemoved { .. },
            )) => Destination::Broadcast,
            CiMessage::ProfileConfiguration(
                profile_configuration::Message::ProfileSpecificData(specific),
            ) => specific.destination(),
            CiMessage::Management(management::Message::DiscoveryReply(
                management::DiscoveryReply { destination, .. },
            ))
            | CiMessage::Management(management::Message::EndpointInquiry(
                management::EndpointInquiry { destination, .. },
            ))
            | CiMessage::Management(management::Message::EndpointReply(
                management::EndpointReply { destination, .. },
            ))
            | CiMessage::Management(management::Message::Ack(management::Ack {
                destination,
                ..
            }))
            | CiMessage::Management(management::Message::Nak(management::Nak {
                destination,
                ..
            }))
            | CiMessage::ProcessInquiry(process_inquiry::Message::CapabilitiesInquiry(
                process_inquiry::CapabilitiesInquiry { destination, .. },
            ))
            | CiMessage::ProcessInquiry(process_inquiry::Message::CapabilitiesReply(
                process_inquiry::CapabilitiesReply { destination, .. },
            ))
            | CiMessage::ProcessInquiry(process_inquiry::Message::MessageReportInquiry(
                process_inquiry::MessageReportInquiry { destination, .. },
            ))
            | CiMessage::ProcessInquiry(process_inquiry::Message::MessageReportReply(
                process_inquiry::MessageReportReply { destination, .. },
            ))
            | CiMessage::ProcessInquiry(process_inquiry::Message::MessageReportEnd(
                process_inquiry::MessageReportEnd { destination, .. },
            ))
            | CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileInquiry(
                profile_configuration::ProfileInquiry { destination, .. },
            ))
            | CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileReply(
                profile_configuration::ProfileReply { destination, .. },
            ))
            | CiMessage::ProfileConfiguration(profile_configuration::Message::SetProfileOn(
                profile_configuration::SetProfileOn { destination, .. },
            ))
            | CiMessage::ProfileConfiguration(profile_configuration::Message::SetProfileOff(
                profile_configuration::SetProfileOff { destination, .. },
            ))
            | CiMessage::ProfileConfiguration(
                profile_configuration::Message::ProfileDetailsInquiry(
                    profile_configuration::ProfileDetailsInquiry { destination, .. },
                ),
            )
            | CiMessage::ProfileConfiguration(
                profile_configuration::Message::ProfileDetailsReply(
                    profile_configuration::ProfileDetailsReply { destination, .. },
                ),
            )
            | CiMessage::PropertyExchange(property_exchange::Message { destination, .. }) => {
                Destination::Muid(*destination)
            }
        }
    }

    /// The message's sub-ID#2.
    #[must_use]
    pub fn sub_id2(&self) -> U7 {
        match self {
            CiMessage::Management(management::Message::Discovery(management::Discovery {
                ..
            })) => SUB_ID2_DISCOVERY,
            CiMessage::Management(management::Message::DiscoveryReply(
                management::DiscoveryReply { .. },
            )) => SUB_ID2_DISCOVERY_REPLY,
            CiMessage::Management(management::Message::InvalidateMuid(
                management::InvalidateMuid { .. },
            )) => SUB_ID2_INVALIDATE_MUID,
            CiMessage::Management(management::Message::EndpointInquiry(
                management::EndpointInquiry { .. },
            )) => SUB_ID2_ENDPOINT_INQUIRY,
            CiMessage::Management(management::Message::EndpointReply(
                management::EndpointReply { .. },
            )) => SUB_ID2_ENDPOINT_REPLY,
            CiMessage::Management(management::Message::Ack(management::Ack { .. })) => SUB_ID2_ACK,
            CiMessage::Management(management::Message::Nak(management::Nak { .. })) => SUB_ID2_NAK,
            CiMessage::ProcessInquiry(process_inquiry::Message::CapabilitiesInquiry(
                process_inquiry::CapabilitiesInquiry { .. },
            )) => SUB_ID2_PROCESS_CAPABILITIES_INQUIRY,
            CiMessage::ProcessInquiry(process_inquiry::Message::CapabilitiesReply(
                process_inquiry::CapabilitiesReply { .. },
            )) => SUB_ID2_PROCESS_CAPABILITIES_REPLY,
            CiMessage::ProcessInquiry(process_inquiry::Message::MessageReportInquiry(
                process_inquiry::MessageReportInquiry { .. },
            )) => SUB_ID2_MESSAGE_REPORT_INQUIRY,
            CiMessage::ProcessInquiry(process_inquiry::Message::MessageReportReply(
                process_inquiry::MessageReportReply { .. },
            )) => SUB_ID2_MESSAGE_REPORT_REPLY,
            CiMessage::ProcessInquiry(process_inquiry::Message::MessageReportEnd(
                process_inquiry::MessageReportEnd { .. },
            )) => SUB_ID2_MESSAGE_REPORT_END,
            CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileInquiry(
                profile_configuration::ProfileInquiry { .. },
            )) => SUB_ID2_PROFILE_INQUIRY,
            CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileReply(
                profile_configuration::ProfileReply { .. },
            )) => SUB_ID2_PROFILE_REPLY,
            CiMessage::ProfileConfiguration(profile_configuration::Message::SetProfileOn(
                profile_configuration::SetProfileOn { .. },
            )) => SUB_ID2_SET_PROFILE_ON,
            CiMessage::ProfileConfiguration(profile_configuration::Message::SetProfileOff(
                profile_configuration::SetProfileOff { .. },
            )) => SUB_ID2_SET_PROFILE_OFF,
            CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileEnabled(
                profile_configuration::ProfileEnabled { .. },
            )) => SUB_ID2_PROFILE_ENABLED,
            CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileDisabled(
                profile_configuration::ProfileDisabled { .. },
            )) => SUB_ID2_PROFILE_DISABLED,
            CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileAdded(
                profile_configuration::ProfileAdded { .. },
            )) => SUB_ID2_PROFILE_ADDED,
            CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileRemoved(
                profile_configuration::ProfileRemoved { .. },
            )) => SUB_ID2_PROFILE_REMOVED,
            CiMessage::ProfileConfiguration(
                profile_configuration::Message::ProfileDetailsInquiry(
                    profile_configuration::ProfileDetailsInquiry { .. },
                ),
            ) => SUB_ID2_PROFILE_DETAILS_INQUIRY,
            CiMessage::ProfileConfiguration(
                profile_configuration::Message::ProfileDetailsReply(
                    profile_configuration::ProfileDetailsReply { .. },
                ),
            ) => SUB_ID2_PROFILE_DETAILS_REPLY,
            CiMessage::PropertyExchange(property_exchange::Message { message, .. }) => {
                message.sub_id2()
            }
            CiMessage::ProfileConfiguration(
                profile_configuration::Message::ProfileSpecificData(_),
            ) => SUB_ID2_PROFILE_SPECIFIC_DATA,
        }
    }

    /// The CI payload: the bytes carried *inside* a SysEx, starting at
    /// `0x7E`, without the `0xF0` and `0xF7` delimiters, seven-bit by type.
    ///
    /// [`CiPayload::packets`] cuts them into UMP packets without allocating, and
    /// [`encode_into`](Self::encode_into) writes them into a buffer of the
    /// caller's.
    #[must_use]
    pub fn encode(&self) -> CiPayload {
        let mut out = Vec::new();
        self.encode_into(&mut out);
        CiPayload::new(out)
    }

    /// Appends the bytes of the CI payload (what [`encode`](Self::encode) holds, each below 128)
    /// to `out`: a `Vec<u8>`, a `VecDeque`, any collection of bytes. It allocates
    /// nothing itself: into a collection with the room, no allocation is made.
    pub fn encode_into(&self, out: &mut impl Extend<u8>) {
        self.header()
            .encode(self.sub_id2(), self.destination(), out);
        match self {
            CiMessage::Management(management::Message::Discovery(management::Discovery {
                data,
                ..
            })) => data.encode_body(out),
            CiMessage::Management(management::Message::DiscoveryReply(
                management::DiscoveryReply { data, .. },
            )) => data.encode_body(out),
            CiMessage::Management(management::Message::InvalidateMuid(
                management::InvalidateMuid { target, .. },
            )) => out.extend(target.to_le7()),
            CiMessage::Management(management::Message::EndpointInquiry(
                management::EndpointInquiry { status, .. },
            )) => out.extend([status.get()]),
            CiMessage::Management(management::Message::EndpointReply(
                management::EndpointReply { info, .. },
            )) => info.encode_body(out),
            CiMessage::Management(management::Message::Ack(management::Ack { ack, .. })) => {
                ack.encode_body(out)
            }
            CiMessage::Management(management::Message::Nak(management::Nak { nak, .. })) => {
                nak.encode_body(out)
            }
            CiMessage::ProcessInquiry(process_inquiry::Message::CapabilitiesInquiry(
                process_inquiry::CapabilitiesInquiry { .. },
            ))
            | CiMessage::ProcessInquiry(process_inquiry::Message::MessageReportEnd(
                process_inquiry::MessageReportEnd { .. },
            ))
            | CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileInquiry(
                profile_configuration::ProfileInquiry { .. },
            )) => {}
            CiMessage::ProcessInquiry(process_inquiry::Message::CapabilitiesReply(
                process_inquiry::CapabilitiesReply { features, .. },
            )) => out.extend([features.bits()]),
            CiMessage::ProcessInquiry(process_inquiry::Message::MessageReportInquiry(
                process_inquiry::MessageReportInquiry { control, scope, .. },
            )) => {
                out.extend([control.get()]);
                out.extend(scope.bitmap_bytes());
            }
            CiMessage::ProcessInquiry(process_inquiry::Message::MessageReportReply(
                process_inquiry::MessageReportReply { scope, .. },
            )) => out.extend(scope.bitmap_bytes()),
            CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileReply(
                profile_configuration::ProfileReply { profiles, .. },
            )) => profiles.encode_body(out),
            CiMessage::ProfileConfiguration(profile_configuration::Message::SetProfileOn(
                profile_configuration::SetProfileOn {
                    profile, format, ..
                },
            )) => format.encode_body(*profile, out),
            // Two reserved bytes (Table 25).
            CiMessage::ProfileConfiguration(profile_configuration::Message::SetProfileOff(
                profile_configuration::SetProfileOff { profile, .. },
            )) => {
                out.extend(profile.to_bytes());
                out.extend([0, 0]);
            }
            CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileEnabled(
                profile_configuration::ProfileEnabled {
                    profile, format, ..
                },
            ))
            | CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileDisabled(
                profile_configuration::ProfileDisabled {
                    profile, format, ..
                },
            )) => format.encode_body(*profile, out),
            CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileAdded(
                profile_configuration::ProfileAdded { profile, .. },
            ))
            | CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileRemoved(
                profile_configuration::ProfileRemoved { profile, .. },
            )) => {
                out.extend(profile.to_bytes());
            }
            CiMessage::ProfileConfiguration(
                profile_configuration::Message::ProfileDetailsInquiry(
                    profile_configuration::ProfileDetailsInquiry {
                        profile, target, ..
                    },
                ),
            ) => {
                out.extend(profile.to_bytes());
                out.extend([target.get().get()]);
            }
            CiMessage::ProfileConfiguration(
                profile_configuration::Message::ProfileDetailsReply(
                    profile_configuration::ProfileDetailsReply {
                        profile,
                        target,
                        data,
                        ..
                    },
                ),
            ) => {
                out.extend(profile.to_bytes());
                out.extend([target.get().get()]);
                // Table 23: 14-bit length, least significant byte first.
                out.extend(data.wire_len().to_le7());
                out.extend(data.as_bytes().iter().copied());
            }
            CiMessage::PropertyExchange(property_exchange::Message { message, .. }) => {
                message.encode_body(out)
            }
            CiMessage::ProfileConfiguration(
                profile_configuration::Message::ProfileSpecificData(specific),
            ) => {
                let (profile, data) = (specific.profile(), specific.data());
                out.extend(profile.to_bytes());
                // Table 28: a 4-byte length of the Profile Specific Data that follows, LSB first.
                out.extend(data.wire_len().to_le7());
                out.extend(data.as_bytes().iter().copied());
            }
        }
    }

    /// Decodes a CI byte payload (as [`encode`](Self::encode) produces, or a
    /// `tutti_ump::sysex7::Assembler` completed) into a typed message, or into
    /// what could be read of one that is not ([`Decoded`]).
    pub fn decode(payload: sysex7::Payload<'_>) -> Decoded {
        // Not a CI message at all, or too short to hold the preamble: there is
        // no header to keep, and no sender a NAK could be addressed to.
        let Some((preamble, body)) = read::preamble(payload) else {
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
            (SUB_ID2_DISCOVERY, None) => DiscoveryData::decode_body(body).map(|data| {
                CiMessage::Management(management::Message::Discovery(management::Discovery {
                    device_id: header.device_id,
                    source: header.source,
                    data,
                }))
            }),
            (SUB_ID2_INVALIDATE_MUID, None) => read::target_body(body).map(|target| {
                CiMessage::Management(management::Message::InvalidateMuid(
                    management::InvalidateMuid { header, target },
                ))
            }),
            (SUB_ID2_DISCOVERY_REPLY, Some(destination)) => {
                ReplyData::decode_body(body).map(|data| {
                    CiMessage::Management(management::Message::DiscoveryReply(
                        management::DiscoveryReply {
                            device_id: header.device_id,
                            source: header.source,
                            destination,
                            data,
                        },
                    ))
                })
            }
            (SUB_ID2_ENDPOINT_INQUIRY, Some(destination)) => {
                match read::endpoint_inquiry_body(body) {
                    None => None,
                    Some(raw) => match EndpointStatus::new(raw) {
                        Some(status) => Some(CiMessage::Management(
                            management::Message::EndpointInquiry(management::EndpointInquiry {
                                header,
                                destination,
                                status,
                            }),
                        )),
                        None => return unread(UnreadReason::ReservedStatus),
                    },
                }
            }
            (SUB_ID2_ENDPOINT_REPLY, Some(destination)) => match read::endpoint_reply_body(body) {
                None => None,
                Some((raw, data)) => match EndpointStatus::new(raw) {
                    Some(EndpointStatus::ProductInstanceId) => {
                        ProductInstanceId::from_bytes(data).ok().map(|id| {
                            CiMessage::Management(management::Message::EndpointReply(
                                management::EndpointReply {
                                    header,
                                    destination,
                                    info: EndpointInfo::ProductInstanceId(id),
                                },
                            ))
                        })
                    }
                    None => return unread(UnreadReason::ReservedStatus),
                },
            },
            (SUB_ID2_PROCESS_CAPABILITIES_INQUIRY, Some(destination)) => Some(
                CiMessage::ProcessInquiry(process_inquiry::Message::CapabilitiesInquiry(
                    process_inquiry::CapabilitiesInquiry {
                        source: header.source,
                        ci_version: header.ci_version,
                        destination,
                    },
                )),
            ),
            (SUB_ID2_PROCESS_CAPABILITIES_REPLY, Some(destination)) => read::features_body(body)
                .map(|features| {
                    CiMessage::ProcessInquiry(process_inquiry::Message::CapabilitiesReply(
                        process_inquiry::CapabilitiesReply {
                            source: header.source,
                            ci_version: header.ci_version,
                            destination,
                            features,
                        },
                    ))
                }),
            (SUB_ID2_MESSAGE_REPORT_INQUIRY, Some(destination)) => {
                read::report_inquiry_body(header.device_id, body).map(|(control, scope)| {
                    CiMessage::ProcessInquiry(process_inquiry::Message::MessageReportInquiry(
                        process_inquiry::MessageReportInquiry {
                            source: header.source,
                            ci_version: header.ci_version,
                            destination,
                            control,
                            scope,
                        },
                    ))
                })
            }
            (SUB_ID2_MESSAGE_REPORT_REPLY, Some(destination)) => {
                read::report_reply_body(header.device_id, body).map(|scope| {
                    CiMessage::ProcessInquiry(process_inquiry::Message::MessageReportReply(
                        process_inquiry::MessageReportReply {
                            source: header.source,
                            ci_version: header.ci_version,
                            destination,
                            scope,
                        },
                    ))
                })
            }
            (SUB_ID2_MESSAGE_REPORT_END, Some(destination)) => Some(CiMessage::ProcessInquiry(
                process_inquiry::Message::MessageReportEnd(process_inquiry::MessageReportEnd {
                    header,
                    destination,
                }),
            )),
            (SUB_ID2_PROFILE_INQUIRY, Some(destination)) => Some(CiMessage::ProfileConfiguration(
                profile_configuration::Message::ProfileInquiry(
                    profile_configuration::ProfileInquiry {
                        header,
                        destination,
                    },
                ),
            )),
            (SUB_ID2_PROFILE_REPLY, Some(destination)) => {
                read::profile_reply_body(body).map(|profiles| {
                    CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileReply(
                        profile_configuration::ProfileReply {
                            header,
                            destination,
                            profiles,
                        },
                    ))
                })
            }
            (SUB_ID2_SET_PROFILE_ON, Some(destination)) => {
                read::format_body(header, body).map(|(format, profile)| {
                    CiMessage::ProfileConfiguration(profile_configuration::Message::SetProfileOn(
                        profile_configuration::SetProfileOn {
                            source: header.source,
                            format,
                            destination,
                            profile,
                        },
                    ))
                })
            }
            (SUB_ID2_SET_PROFILE_OFF, Some(destination)) => {
                read::profile_body(body).map(|profile| {
                    CiMessage::ProfileConfiguration(profile_configuration::Message::SetProfileOff(
                        profile_configuration::SetProfileOff {
                            header,
                            destination,
                            profile,
                        },
                    ))
                })
            }
            (SUB_ID2_PROFILE_ENABLED, None) => {
                read::format_body(header, body).map(|(format, profile)| {
                    CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileEnabled(
                        profile_configuration::ProfileEnabled {
                            source: header.source,
                            format,
                            profile,
                        },
                    ))
                })
            }
            (SUB_ID2_PROFILE_DISABLED, None) => {
                read::format_body(header, body).map(|(format, profile)| {
                    CiMessage::ProfileConfiguration(
                        profile_configuration::Message::ProfileDisabled(
                            profile_configuration::ProfileDisabled {
                                source: header.source,
                                format,
                                profile,
                            },
                        ),
                    )
                })
            }
            (SUB_ID2_PROFILE_ADDED, None) => read::profile_body(body).map(|profile| {
                CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileAdded(
                    profile_configuration::ProfileAdded { header, profile },
                ))
            }),
            (SUB_ID2_PROFILE_REMOVED, None) => read::profile_body(body).map(|profile| {
                CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileRemoved(
                    profile_configuration::ProfileRemoved { header, profile },
                ))
            }),
            (SUB_ID2_PROFILE_DETAILS_INQUIRY, Some(destination)) => {
                read::details_inquiry_body(body).map(|(profile, target)| {
                    CiMessage::ProfileConfiguration(
                        profile_configuration::Message::ProfileDetailsInquiry(
                            profile_configuration::ProfileDetailsInquiry {
                                header,
                                destination,
                                profile,
                                target,
                            },
                        ),
                    )
                })
            }
            (SUB_ID2_PROFILE_DETAILS_REPLY, Some(destination)) => read::details_reply_body(body)
                .map(|(profile, target, data)| {
                    CiMessage::ProfileConfiguration(
                        profile_configuration::Message::ProfileDetailsReply(
                            profile_configuration::ProfileDetailsReply {
                                header,
                                destination,
                                profile,
                                target,
                                data,
                            },
                        ),
                    )
                }),
            (SUB_ID2_PROFILE_SPECIFIC_DATA, _) => {
                read::specific_data_body(body).map(|(profile, data)| {
                    CiMessage::ProfileConfiguration(
                        profile_configuration::Message::ProfileSpecificData(
                            ProfileSpecificData::read(header, destination, profile, data),
                        ),
                    )
                })
            }
            (id, Some(destination)) if PeCiMessage::is_sub_id2(id) => {
                PeCiMessage::decode(sub_id2, body).map(|message| {
                    CiMessage::PropertyExchange(property_exchange::Message {
                        header,
                        destination,
                        message,
                    })
                })
            }
            (SUB_ID2_ACK, Some(destination)) => {
                StatusMessage::<AckStatus>::decode_body(body).map(|ack| {
                    CiMessage::Management(management::Message::Ack(management::Ack {
                        header,
                        destination,
                        ack,
                    }))
                })
            }
            (SUB_ID2_NAK, Some(destination)) => {
                StatusMessage::<NakStatus>::decode_body(body).map(|nak| {
                    CiMessage::Management(management::Message::Nak(management::Nak {
                        header,
                        destination,
                        nak,
                    }))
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
