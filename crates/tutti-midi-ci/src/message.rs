//! The MIDI-CI message and its codec (M2-101 §5).

use crate::payload::Payload;
use crate::read;
use crate::{
    AckStatus, Decoded, Destination, DiscoveryData, EndpointInfo, EndpointStatus, NakStatus,
    ReplyData, SUB_ID2_ACK, SUB_ID2_DISCOVERY, SUB_ID2_DISCOVERY_REPLY, SUB_ID2_ENDPOINT_INQUIRY,
    SUB_ID2_ENDPOINT_REPLY, SUB_ID2_INVALIDATE_MUID, SUB_ID2_MESSAGE_REPORT_END,
    SUB_ID2_MESSAGE_REPORT_INQUIRY, SUB_ID2_MESSAGE_REPORT_REPLY, SUB_ID2_NAK,
    SUB_ID2_PROCESS_CAPABILITIES_INQUIRY, SUB_ID2_PROCESS_CAPABILITIES_REPLY,
    SUB_ID2_PROFILE_ADDED, SUB_ID2_PROFILE_DETAILS_INQUIRY, SUB_ID2_PROFILE_DETAILS_REPLY,
    SUB_ID2_PROFILE_DISABLED, SUB_ID2_PROFILE_ENABLED, SUB_ID2_PROFILE_INQUIRY,
    SUB_ID2_PROFILE_REMOVED, SUB_ID2_PROFILE_REPLY, SUB_ID2_PROFILE_SPECIFIC_DATA,
    SUB_ID2_SET_PROFILE_OFF, SUB_ID2_SET_PROFILE_ON, StatusMessage, Unread, UnreadReason,
    header::{DeviceId, Header},
    profile::SpecificData,
};
use crate::{management, process_inquiry, profile, profile_configuration, property_exchange};
use tutti_ump::stream::ProductInstanceId;
use tutti_ump::sysex7;

use tutti_midi1::U7;
use tutti_ump::function_block::MidiCiVersion;

/// A decoded MIDI-CI message: one of the four categories of M2-101 Table 4, each
/// holding a struct for every row of its table. Non-exhaustive: a message kind this
/// codec does not model decodes to an [`Unread`] with
/// [`UnreadReason::UnsupportedMessage`], and one may be added.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Message {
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

impl Message {
    /// The message's preamble.
    #[must_use]
    pub fn header(&self) -> Header {
        match self {
            Message::ProcessInquiry(process_inquiry::Message::MessageReportInquiry(message)) => {
                message.header()
            }
            Message::ProcessInquiry(process_inquiry::Message::MessageReportReply(message)) => {
                message.header()
            }
            Message::Management(management::Message::Discovery(management::Discovery {
                header,
                ..
            }))
            | Message::Management(management::Message::DiscoveryReply(
                management::DiscoveryReply { header, .. },
            ))
            | Message::ProcessInquiry(process_inquiry::Message::CapabilitiesInquiry(
                process_inquiry::CapabilitiesInquiry { header, .. },
            ))
            | Message::ProcessInquiry(process_inquiry::Message::CapabilitiesReply(
                process_inquiry::CapabilitiesReply { header, .. },
            ))
            | Message::ProfileConfiguration(profile_configuration::Message::SetProfileOn(
                profile_configuration::SetProfileOn { header, .. },
            ))
            | Message::ProfileConfiguration(profile_configuration::Message::EnabledReport(
                profile_configuration::EnabledReport { header, .. },
            ))
            | Message::ProfileConfiguration(profile_configuration::Message::DisabledReport(
                profile_configuration::DisabledReport { header, .. },
            ))
            | Message::Management(management::Message::InvalidateMuid(
                management::InvalidateMuid { header, .. },
            ))
            | Message::Management(management::Message::EndpointInquiry(
                management::EndpointInquiry { header, .. },
            ))
            | Message::Management(management::Message::EndpointReply(
                management::EndpointReply { header, .. },
            ))
            | Message::Management(management::Message::Ack(management::Ack { header, .. }))
            | Message::Management(management::Message::Nak(management::Nak { header, .. }))
            | Message::ProcessInquiry(process_inquiry::Message::MessageReportEnd(
                process_inquiry::MessageReportEnd { header, .. },
            ))
            | Message::ProfileConfiguration(profile_configuration::Message::Inquiry(
                profile_configuration::Inquiry { header, .. },
            ))
            | Message::ProfileConfiguration(profile_configuration::Message::Reply(
                profile_configuration::Reply { header, .. },
            ))
            | Message::ProfileConfiguration(profile_configuration::Message::SetProfileOff(
                profile_configuration::SetProfileOff { header, .. },
            ))
            | Message::ProfileConfiguration(profile_configuration::Message::AddedReport(
                profile_configuration::AddedReport { header, .. },
            ))
            | Message::ProfileConfiguration(profile_configuration::Message::RemovedReport(
                profile_configuration::RemovedReport { header, .. },
            ))
            | Message::ProfileConfiguration(profile_configuration::Message::DetailsInquiry(
                profile_configuration::DetailsInquiry { header, .. },
            ))
            | Message::ProfileConfiguration(profile_configuration::Message::DetailsReply(
                profile_configuration::DetailsReply { header, .. },
            )) => *header,
            Message::PropertyExchange(message) => message.header(),
            Message::ProfileConfiguration(profile_configuration::Message::SpecificData(
                specific,
            )) => specific.header(),
        }
    }

    /// The Destination MUID: the Broadcast MUID for Discovery, Invalidate MUID and
    /// the Profile reports, the one device for the rest (Profile Specific Data
    /// either).
    #[must_use]
    pub fn destination(&self) -> Destination {
        match self {
            Message::Management(management::Message::Discovery(management::Discovery {
                ..
            }))
            | Message::Management(management::Message::InvalidateMuid(
                management::InvalidateMuid { .. },
            ))
            | Message::ProfileConfiguration(profile_configuration::Message::EnabledReport(
                profile_configuration::EnabledReport { .. },
            ))
            | Message::ProfileConfiguration(profile_configuration::Message::DisabledReport(
                profile_configuration::DisabledReport { .. },
            ))
            | Message::ProfileConfiguration(profile_configuration::Message::AddedReport(
                profile_configuration::AddedReport { .. },
            ))
            | Message::ProfileConfiguration(profile_configuration::Message::RemovedReport(
                profile_configuration::RemovedReport { .. },
            )) => Destination::Broadcast,
            Message::ProfileConfiguration(profile_configuration::Message::SpecificData(
                specific,
            )) => specific.destination(),
            Message::Management(management::Message::DiscoveryReply(
                management::DiscoveryReply { destination, .. },
            ))
            | Message::Management(management::Message::EndpointInquiry(
                management::EndpointInquiry { destination, .. },
            ))
            | Message::Management(management::Message::EndpointReply(
                management::EndpointReply { destination, .. },
            ))
            | Message::Management(management::Message::Ack(management::Ack {
                destination, ..
            }))
            | Message::Management(management::Message::Nak(management::Nak {
                destination, ..
            }))
            | Message::ProcessInquiry(process_inquiry::Message::CapabilitiesInquiry(
                process_inquiry::CapabilitiesInquiry { destination, .. },
            ))
            | Message::ProcessInquiry(process_inquiry::Message::CapabilitiesReply(
                process_inquiry::CapabilitiesReply { destination, .. },
            ))
            | Message::ProcessInquiry(process_inquiry::Message::MessageReportInquiry(
                process_inquiry::MessageReportInquiry { destination, .. },
            ))
            | Message::ProcessInquiry(process_inquiry::Message::MessageReportReply(
                process_inquiry::MessageReportReply { destination, .. },
            ))
            | Message::ProcessInquiry(process_inquiry::Message::MessageReportEnd(
                process_inquiry::MessageReportEnd { destination, .. },
            ))
            | Message::ProfileConfiguration(profile_configuration::Message::Inquiry(
                profile_configuration::Inquiry { destination, .. },
            ))
            | Message::ProfileConfiguration(profile_configuration::Message::Reply(
                profile_configuration::Reply { destination, .. },
            ))
            | Message::ProfileConfiguration(profile_configuration::Message::SetProfileOn(
                profile_configuration::SetProfileOn { destination, .. },
            ))
            | Message::ProfileConfiguration(profile_configuration::Message::SetProfileOff(
                profile_configuration::SetProfileOff { destination, .. },
            ))
            | Message::ProfileConfiguration(profile_configuration::Message::DetailsInquiry(
                profile_configuration::DetailsInquiry { destination, .. },
            ))
            | Message::ProfileConfiguration(profile_configuration::Message::DetailsReply(
                profile_configuration::DetailsReply { destination, .. },
            )) => Destination::Muid(*destination),
            Message::PropertyExchange(message) => Destination::Muid(message.destination()),
        }
    }

    /// The message's sub-ID#2.
    #[must_use]
    pub fn sub_id2(&self) -> U7 {
        match self {
            Message::Management(management::Message::Discovery(management::Discovery {
                ..
            })) => SUB_ID2_DISCOVERY,
            Message::Management(management::Message::DiscoveryReply(
                management::DiscoveryReply { .. },
            )) => SUB_ID2_DISCOVERY_REPLY,
            Message::Management(management::Message::InvalidateMuid(
                management::InvalidateMuid { .. },
            )) => SUB_ID2_INVALIDATE_MUID,
            Message::Management(management::Message::EndpointInquiry(
                management::EndpointInquiry { .. },
            )) => SUB_ID2_ENDPOINT_INQUIRY,
            Message::Management(management::Message::EndpointReply(
                management::EndpointReply { .. },
            )) => SUB_ID2_ENDPOINT_REPLY,
            Message::Management(management::Message::Ack(management::Ack { .. })) => SUB_ID2_ACK,
            Message::Management(management::Message::Nak(management::Nak { .. })) => SUB_ID2_NAK,
            Message::ProcessInquiry(process_inquiry::Message::CapabilitiesInquiry(
                process_inquiry::CapabilitiesInquiry { .. },
            )) => SUB_ID2_PROCESS_CAPABILITIES_INQUIRY,
            Message::ProcessInquiry(process_inquiry::Message::CapabilitiesReply(
                process_inquiry::CapabilitiesReply { .. },
            )) => SUB_ID2_PROCESS_CAPABILITIES_REPLY,
            Message::ProcessInquiry(process_inquiry::Message::MessageReportInquiry(
                process_inquiry::MessageReportInquiry { .. },
            )) => SUB_ID2_MESSAGE_REPORT_INQUIRY,
            Message::ProcessInquiry(process_inquiry::Message::MessageReportReply(
                process_inquiry::MessageReportReply { .. },
            )) => SUB_ID2_MESSAGE_REPORT_REPLY,
            Message::ProcessInquiry(process_inquiry::Message::MessageReportEnd(
                process_inquiry::MessageReportEnd { .. },
            )) => SUB_ID2_MESSAGE_REPORT_END,
            Message::ProfileConfiguration(profile_configuration::Message::Inquiry(
                profile_configuration::Inquiry { .. },
            )) => SUB_ID2_PROFILE_INQUIRY,
            Message::ProfileConfiguration(profile_configuration::Message::Reply(
                profile_configuration::Reply { .. },
            )) => SUB_ID2_PROFILE_REPLY,
            Message::ProfileConfiguration(profile_configuration::Message::SetProfileOn(
                profile_configuration::SetProfileOn { .. },
            )) => SUB_ID2_SET_PROFILE_ON,
            Message::ProfileConfiguration(profile_configuration::Message::SetProfileOff(
                profile_configuration::SetProfileOff { .. },
            )) => SUB_ID2_SET_PROFILE_OFF,
            Message::ProfileConfiguration(profile_configuration::Message::EnabledReport(
                profile_configuration::EnabledReport { .. },
            )) => SUB_ID2_PROFILE_ENABLED,
            Message::ProfileConfiguration(profile_configuration::Message::DisabledReport(
                profile_configuration::DisabledReport { .. },
            )) => SUB_ID2_PROFILE_DISABLED,
            Message::ProfileConfiguration(profile_configuration::Message::AddedReport(
                profile_configuration::AddedReport { .. },
            )) => SUB_ID2_PROFILE_ADDED,
            Message::ProfileConfiguration(profile_configuration::Message::RemovedReport(
                profile_configuration::RemovedReport { .. },
            )) => SUB_ID2_PROFILE_REMOVED,
            Message::ProfileConfiguration(profile_configuration::Message::DetailsInquiry(
                profile_configuration::DetailsInquiry { .. },
            )) => SUB_ID2_PROFILE_DETAILS_INQUIRY,
            Message::ProfileConfiguration(profile_configuration::Message::DetailsReply(
                profile_configuration::DetailsReply { .. },
            )) => SUB_ID2_PROFILE_DETAILS_REPLY,
            Message::PropertyExchange(message) => message.sub_id2(),
            Message::ProfileConfiguration(profile_configuration::Message::SpecificData(_)) => {
                SUB_ID2_PROFILE_SPECIFIC_DATA
            }
        }
    }

    /// Encodes the message as the bytes carried inside a System Exclusive message:
    /// they start at `0x7E` and leave out the `0xF0` and `0xF7` delimiters.
    ///
    /// [`Payload::packets`] cuts the bytes into UMP packets without allocating, and
    /// [`encode_into`](Self::encode_into) writes them into a buffer of your own.
    /// [`decode`](Self::decode) reads them back.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci::header::Header;
    /// use tutti_midi_ci::management::{Message as Management, Nak};
    /// use tutti_midi_ci::message::Message;
    /// use tutti_midi_ci::{Decoded, MessageText, Muid, NakStatus, StatusMessage};
    /// use tutti_midi1::U7;
    ///
    /// let message = Message::Management(Management::Nak(Nak {
    ///     header: Header::new(Muid::new(0x0100_0001).unwrap()),
    ///     destination: Muid::new(0x0200_0002).unwrap(),
    ///     nak: StatusMessage::new(U7::new(0x34).unwrap(), NakStatus::MessageNotSupported),
    /// }));
    ///
    /// let bytes = message.encode();
    /// // A MIDI-CI payload starts with Universal Non-Real Time (`7E`), a Device ID and
    /// // sub-ID#1 `0D`, then the sub-ID#2 of a NAK, `7F`.
    /// assert_eq!(bytes[..4], [0x7E, 0x7F, 0x0D, 0x7F]);
    /// // Decoding the payload gives the message back.
    /// assert_eq!(Message::decode(bytes.payload()), Decoded::Message(message));
    /// ```
    #[must_use]
    pub fn encode(&self) -> Payload {
        let mut out = Vec::new();
        self.encode_into(&mut out);
        Payload::new(out)
    }

    /// Appends the bytes of the CI payload (what [`encode`](Self::encode) holds, each below 128)
    /// to `out`: a `Vec<u8>`, a `VecDeque`, any collection of bytes. It allocates
    /// nothing itself: into a collection with the room, no allocation is made.
    pub fn encode_into(&self, out: &mut impl Extend<u8>) {
        self.header()
            .encode(self.sub_id2(), self.destination(), out);
        match self {
            Message::Management(management::Message::Discovery(management::Discovery {
                data,
                ..
            })) => data.encode_body(out),
            Message::Management(management::Message::DiscoveryReply(
                management::DiscoveryReply { data, .. },
            )) => data.encode_body(out),
            Message::Management(management::Message::InvalidateMuid(
                management::InvalidateMuid { target, .. },
            )) => out.extend(target.to_le_bytes()),
            Message::Management(management::Message::EndpointInquiry(
                management::EndpointInquiry { status, .. },
            )) => out.extend([status.get()]),
            Message::Management(management::Message::EndpointReply(
                management::EndpointReply { info, .. },
            )) => info.encode_body(out),
            Message::Management(management::Message::Ack(management::Ack { ack, .. })) => {
                ack.encode_body(out)
            }
            Message::Management(management::Message::Nak(management::Nak { nak, .. })) => {
                nak.encode_body(out)
            }
            Message::ProcessInquiry(process_inquiry::Message::CapabilitiesInquiry(
                process_inquiry::CapabilitiesInquiry { .. },
            ))
            | Message::ProcessInquiry(process_inquiry::Message::MessageReportEnd(
                process_inquiry::MessageReportEnd { .. },
            ))
            | Message::ProfileConfiguration(profile_configuration::Message::Inquiry(
                profile_configuration::Inquiry { .. },
            )) => {}
            Message::ProcessInquiry(process_inquiry::Message::CapabilitiesReply(
                process_inquiry::CapabilitiesReply { features, .. },
            )) => out.extend([features.bits()]),
            Message::ProcessInquiry(process_inquiry::Message::MessageReportInquiry(
                process_inquiry::MessageReportInquiry { control, scope, .. },
            )) => {
                out.extend([control.get()]);
                out.extend(scope.bitmap_bytes());
            }
            Message::ProcessInquiry(process_inquiry::Message::MessageReportReply(
                process_inquiry::MessageReportReply { scope, .. },
            )) => out.extend(scope.bitmap_bytes()),
            Message::ProfileConfiguration(profile_configuration::Message::Reply(
                profile_configuration::Reply { profiles, .. },
            )) => profiles.encode_body(out),
            Message::ProfileConfiguration(profile_configuration::Message::SetProfileOn(
                profile_configuration::SetProfileOn {
                    header,
                    profile,
                    channels,
                    ..
                },
            )) => profile::encode_counted_body(
                header.device_id,
                header.ci_version,
                *profile,
                *channels,
                out,
            ),
            // Two reserved bytes (Table 25).
            Message::ProfileConfiguration(profile_configuration::Message::SetProfileOff(
                profile_configuration::SetProfileOff { profile, .. },
            )) => {
                out.extend(profile.to_bytes());
                out.extend([0, 0]);
            }
            Message::ProfileConfiguration(profile_configuration::Message::EnabledReport(
                profile_configuration::EnabledReport {
                    header,
                    profile,
                    channels,
                },
            ))
            | Message::ProfileConfiguration(profile_configuration::Message::DisabledReport(
                profile_configuration::DisabledReport {
                    header,
                    profile,
                    channels,
                },
            )) => profile::encode_counted_body(
                header.device_id,
                header.ci_version,
                *profile,
                *channels,
                out,
            ),
            Message::ProfileConfiguration(profile_configuration::Message::AddedReport(
                profile_configuration::AddedReport { profile, .. },
            ))
            | Message::ProfileConfiguration(profile_configuration::Message::RemovedReport(
                profile_configuration::RemovedReport { profile, .. },
            )) => {
                out.extend(profile.to_bytes());
            }
            Message::ProfileConfiguration(profile_configuration::Message::DetailsInquiry(
                profile_configuration::DetailsInquiry {
                    profile, target, ..
                },
            )) => {
                out.extend(profile.to_bytes());
                out.extend([target.get().get()]);
            }
            Message::ProfileConfiguration(profile_configuration::Message::DetailsReply(
                profile_configuration::DetailsReply {
                    profile,
                    target,
                    data,
                    ..
                },
            )) => {
                out.extend(profile.to_bytes());
                out.extend([target.get().get()]);
                // Table 23: 14-bit length, least significant byte first.
                out.extend(data.wire_len().to_le_bytes());
                out.extend(data.as_bytes().iter().copied());
            }
            Message::PropertyExchange(message) => message.encode_body(out),
            Message::ProfileConfiguration(profile_configuration::Message::SpecificData(
                specific,
            )) => {
                let (profile, data) = (specific.profile(), specific.data());
                out.extend(profile.to_bytes());
                // Table 28: a 4-byte length of the Profile Specific Data that follows, LSB first.
                out.extend(data.wire_len().to_le_bytes());
                out.extend(data.as_bytes().iter().copied());
            }
        }
    }

    /// Decodes the payload of a System Exclusive message into a MIDI-CI message.
    ///
    /// `payload` is what [`encode`](Self::encode) produces, or what a
    /// `tutti_ump::sysex7::Assembler` completed. Returns [`Decoded::NotCi`] if the
    /// payload is not a MIDI-CI message, and [`Decoded::Unread`] if it is one this crate
    /// cannot read; the [`Unread`] keeps the sender and the reason, so you can
    /// reply with a NAK ([`Unread::nak`](crate::Unread::nak)). It never panics.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci::Decoded;
    /// use tutti_midi_ci::message::Message;
    /// use tutti_ump::sysex7::Payload;
    ///
    /// // Bytes that do not start with `7E <id> 0D` are not MIDI-CI.
    /// let payload = Payload::try_from(&[0x7E, 0x7F, 0x06, 0x01][..]).unwrap();
    /// assert_eq!(Message::decode(payload), Decoded::NotCi);
    /// ```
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
        let Some(ci_version) = MidiCiVersion::new(version) else {
            return unread(if version == 0 {
                UnreadReason::VersionZero
            } else {
                UnreadReason::ReservedVersionBits
            });
        };
        let Some(device_id) = DeviceId::new(device_id) else {
            return unread(UnreadReason::ReservedDeviceId);
        };
        let Some(source) = source else {
            return unread(UnreadReason::BadSource);
        };
        let Some(destination) = destination else {
            return unread(UnreadReason::BadDestination);
        };
        let header = Header {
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
        if fixed_to_function_block && header.device_id != DeviceId::FunctionBlock {
            return unread(UnreadReason::Malformed);
        }
        let message = match (sub_id2, unicast) {
            (SUB_ID2_DISCOVERY, None) => DiscoveryData::decode_body(body).map(|data| {
                Message::Management(management::Message::Discovery(management::Discovery {
                    header,
                    data,
                }))
            }),
            (SUB_ID2_INVALIDATE_MUID, None) => read::target_body(body).map(|target| {
                Message::Management(management::Message::InvalidateMuid(
                    management::InvalidateMuid { header, target },
                ))
            }),
            (SUB_ID2_DISCOVERY_REPLY, Some(destination)) => {
                ReplyData::decode_body(body).map(|data| {
                    Message::Management(management::Message::DiscoveryReply(
                        management::DiscoveryReply {
                            header,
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
                        Some(status) => Some(Message::Management(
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
                            Message::Management(management::Message::EndpointReply(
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
                Message::ProcessInquiry(process_inquiry::Message::CapabilitiesInquiry(
                    process_inquiry::CapabilitiesInquiry {
                        header,
                        destination,
                    },
                )),
            ),
            (SUB_ID2_PROCESS_CAPABILITIES_REPLY, Some(destination)) => read::features_body(body)
                .map(|features| {
                    Message::ProcessInquiry(process_inquiry::Message::CapabilitiesReply(
                        process_inquiry::CapabilitiesReply {
                            header,
                            destination,
                            features,
                        },
                    ))
                }),
            (SUB_ID2_MESSAGE_REPORT_INQUIRY, Some(destination)) => {
                read::report_inquiry_body(header.device_id, body).map(|(control, scope)| {
                    Message::ProcessInquiry(process_inquiry::Message::MessageReportInquiry(
                        process_inquiry::MessageReportInquiry {
                            ci_version: header.ci_version,
                            source: header.source,
                            destination,
                            control,
                            scope,
                        },
                    ))
                })
            }
            (SUB_ID2_MESSAGE_REPORT_REPLY, Some(destination)) => {
                read::report_reply_body(header.device_id, body).map(|scope| {
                    Message::ProcessInquiry(process_inquiry::Message::MessageReportReply(
                        process_inquiry::MessageReportReply {
                            ci_version: header.ci_version,
                            source: header.source,
                            destination,
                            scope,
                        },
                    ))
                })
            }
            (SUB_ID2_MESSAGE_REPORT_END, Some(destination)) => Some(Message::ProcessInquiry(
                process_inquiry::Message::MessageReportEnd(process_inquiry::MessageReportEnd {
                    header,
                    destination,
                }),
            )),
            (SUB_ID2_PROFILE_INQUIRY, Some(destination)) => Some(Message::ProfileConfiguration(
                profile_configuration::Message::Inquiry(profile_configuration::Inquiry {
                    header,
                    destination,
                }),
            )),
            (SUB_ID2_PROFILE_REPLY, Some(destination)) => {
                read::profile_reply_body(body).map(|profiles| {
                    Message::ProfileConfiguration(profile_configuration::Message::Reply(
                        profile_configuration::Reply {
                            header,
                            destination,
                            profiles,
                        },
                    ))
                })
            }
            (SUB_ID2_SET_PROFILE_ON, Some(destination)) => {
                read::counted_body(header, body).map(|(channels, profile)| {
                    Message::ProfileConfiguration(profile_configuration::Message::SetProfileOn(
                        profile_configuration::SetProfileOn {
                            header,
                            destination,
                            profile,
                            channels,
                        },
                    ))
                })
            }
            (SUB_ID2_SET_PROFILE_OFF, Some(destination)) => {
                read::profile_body(body).map(|profile| {
                    Message::ProfileConfiguration(profile_configuration::Message::SetProfileOff(
                        profile_configuration::SetProfileOff {
                            header,
                            destination,
                            profile,
                        },
                    ))
                })
            }
            (SUB_ID2_PROFILE_ENABLED, None) => {
                read::counted_body(header, body).map(|(channels, profile)| {
                    Message::ProfileConfiguration(profile_configuration::Message::EnabledReport(
                        profile_configuration::EnabledReport {
                            header,
                            profile,
                            channels,
                        },
                    ))
                })
            }
            (SUB_ID2_PROFILE_DISABLED, None) => {
                read::counted_body(header, body).map(|(channels, profile)| {
                    Message::ProfileConfiguration(profile_configuration::Message::DisabledReport(
                        profile_configuration::DisabledReport {
                            header,
                            profile,
                            channels,
                        },
                    ))
                })
            }
            (SUB_ID2_PROFILE_ADDED, None) => read::profile_body(body).map(|profile| {
                Message::ProfileConfiguration(profile_configuration::Message::AddedReport(
                    profile_configuration::AddedReport { header, profile },
                ))
            }),
            (SUB_ID2_PROFILE_REMOVED, None) => read::profile_body(body).map(|profile| {
                Message::ProfileConfiguration(profile_configuration::Message::RemovedReport(
                    profile_configuration::RemovedReport { header, profile },
                ))
            }),
            (SUB_ID2_PROFILE_DETAILS_INQUIRY, Some(destination)) => {
                read::details_inquiry_body(body).map(|(profile, target)| {
                    Message::ProfileConfiguration(profile_configuration::Message::DetailsInquiry(
                        profile_configuration::DetailsInquiry {
                            header,
                            destination,
                            profile,
                            target,
                        },
                    ))
                })
            }
            (SUB_ID2_PROFILE_DETAILS_REPLY, Some(destination)) => read::details_reply_body(body)
                .map(|(profile, target, data)| {
                    Message::ProfileConfiguration(profile_configuration::Message::DetailsReply(
                        profile_configuration::DetailsReply {
                            header,
                            destination,
                            profile,
                            target,
                            data,
                        },
                    ))
                }),
            (SUB_ID2_PROFILE_SPECIFIC_DATA, _) => {
                read::specific_data_body(body).map(|(profile, data)| {
                    Message::ProfileConfiguration(profile_configuration::Message::SpecificData(
                        SpecificData::read(header, destination, profile, data),
                    ))
                })
            }
            (id, Some(destination)) if property_exchange::Message::is_sub_id2(id) => {
                property_exchange::Message::decode(header, destination, sub_id2, body)
                    .map(Message::PropertyExchange)
            }
            (SUB_ID2_ACK, Some(destination)) => {
                StatusMessage::<AckStatus>::decode_body(body).map(|ack| {
                    Message::Management(management::Message::Ack(management::Ack {
                        header,
                        destination,
                        ack,
                    }))
                })
            }
            (SUB_ID2_NAK, Some(destination)) => {
                StatusMessage::<NakStatus>::decode_body(body).map(|nak| {
                    Message::Management(management::Message::Nak(management::Nak {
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
            (id, _) if property_exchange::Message::is_sub_id2(id) => {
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
