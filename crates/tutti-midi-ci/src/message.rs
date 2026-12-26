//! [`Message`]: any MIDI-CI message, and turning it into bytes and back.
//!
//! [`Message::encode`] makes the bytes and [`Message::decode`] reads them. The type keeps no state
//! and sends nothing.

use crate::discovery::{DiscoveryData, ReplyData};
use crate::header::{Destination, DeviceId, Header};
use crate::management::{self, StatusMessage, endpoint};
use crate::profile_configuration::{self, SpecificData};
use crate::{ack, nak, process_inquiry, property_exchange, read};
use alloc::vec::Vec;
use tutti_midi1::U7;
use tutti_ump::function_block::MidiCiVersion;
use tutti_ump::stream::ProductInstanceId;
use tutti_ump::sysex7;

mod decoded;
mod payload;
mod preamble;

pub(crate) use decoded::nak_message;
pub use decoded::{Decoded, NotUnderstood, Reason};
pub use payload::Payload;
pub use preamble::{MESSAGE_FORMAT_VERSION, SUB_ID_1, is_property_exchange, is_set_profile_on};
pub(crate) use preamble::{class_of, encode_preamble, is_universal_non_real_time};

/// Any MIDI-CI message, in one of four groups (M2-101 Table 4).
///
/// A message kind this crate does not know decodes to a [`NotUnderstood`] with
/// [`Reason::MessageNotSupported`]. More kinds may be added.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::Muid;
/// use tutti_midi_ci::header::Header;
/// use tutti_midi_ci::management::InvalidateMuid;
/// use tutti_midi_ci::message::{Decoded, Message};
///
/// let gone = InvalidateMuid {
///     header: Header::new(Muid::new(0x42).unwrap()),
///     target: Muid::new(0x43).unwrap(),
/// };
/// let message = Message::Management(gone.into());
/// assert_eq!(Message::decode(message.encode().payload()), Decoded::Message(message));
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Message {
    /// Discovery, Invalidate MUID, Endpoint, ACK and NAK (sub-ID#2 `0x70` to `0x7F`).
    Management(management::Message),
    /// Listing and switching Profiles (`0x20` to `0x2F`).
    ProfileConfiguration(profile_configuration::Message),
    /// Reading and changing settings (`0x30` to `0x3F`, M2-101 §8). Goes to one device.
    PropertyExchange(property_exchange::Message),
    /// Asking for the current state (`0x40` to `0x4F`).
    ProcessInquiry(process_inquiry::Message),
}

impl Message {
    /// Returns the sender's details: Device ID, version and MUID.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci::Muid;
    /// use tutti_midi_ci::header::{Destination, Header};
    /// use tutti_midi_ci::management::InvalidateMuid;
    /// use tutti_midi_ci::message::Message;
    ///
    /// let me = Muid::new(0x42).unwrap();
    /// let message = Message::Management(
    ///     InvalidateMuid { header: Header::new(me), target: me }.into(),
    /// );
    /// assert_eq!(message.header().source, me);
    /// // Invalidate MUID goes to everybody.
    /// assert_eq!(message.destination(), Destination::Broadcast);
    /// assert_eq!(message.sub_id2().get(), 0x7E);
    /// ```
    #[must_use]
    pub fn header(&self) -> Header {
        match self {
            Message::ProcessInquiry(process_inquiry::Message::MidiMessageReportInquiry(
                message,
            )) => message.header(),
            Message::ProcessInquiry(process_inquiry::Message::MidiMessageReportReply(message)) => {
                message.header()
            }
            Message::Management(management::Message::Discovery(management::Discovery {
                header,
                ..
            }))
            | Message::Management(management::Message::ReplyToDiscovery(
                management::ReplyToDiscovery { header, .. },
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
            | Message::Management(management::Message::ReplyToEndpointInformation(
                management::ReplyToEndpointInformation { header, .. },
            ))
            | Message::Management(management::Message::Ack(management::Ack { header, .. }))
            | Message::Management(management::Message::Nak(management::Nak { header, .. }))
            | Message::ProcessInquiry(process_inquiry::Message::EndOfMidiMessageReport(
                process_inquiry::EndOfMidiMessageReport { header, .. },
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

    /// Returns who the message is for: everybody for Discovery, Invalidate MUID and the Profile
    /// reports, one device for the rest.
    ///
    /// See [`header`](Self::header) for an example.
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
            Message::Management(management::Message::ReplyToDiscovery(
                management::ReplyToDiscovery { destination, .. },
            ))
            | Message::Management(management::Message::EndpointInquiry(
                management::EndpointInquiry { destination, .. },
            ))
            | Message::Management(management::Message::ReplyToEndpointInformation(
                management::ReplyToEndpointInformation { destination, .. },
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
            | Message::ProcessInquiry(process_inquiry::Message::MidiMessageReportInquiry(
                process_inquiry::MidiMessageReportInquiry { destination, .. },
            ))
            | Message::ProcessInquiry(process_inquiry::Message::MidiMessageReportReply(
                process_inquiry::MidiMessageReportReply { destination, .. },
            ))
            | Message::ProcessInquiry(process_inquiry::Message::EndOfMidiMessageReport(
                process_inquiry::EndOfMidiMessageReport { destination, .. },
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

    /// Returns the message's sub-ID#2, the byte that says which kind of message it is.
    #[must_use]
    pub fn sub_id2(&self) -> U7 {
        match self {
            Message::Management(management::Message::Discovery(management::Discovery {
                ..
            })) => management::Discovery::SUB_ID_2,
            Message::Management(management::Message::ReplyToDiscovery(
                management::ReplyToDiscovery { .. },
            )) => management::ReplyToDiscovery::SUB_ID_2,
            Message::Management(management::Message::InvalidateMuid(
                management::InvalidateMuid { .. },
            )) => management::InvalidateMuid::SUB_ID_2,
            Message::Management(management::Message::EndpointInquiry(
                management::EndpointInquiry { .. },
            )) => management::EndpointInquiry::SUB_ID_2,
            Message::Management(management::Message::ReplyToEndpointInformation(
                management::ReplyToEndpointInformation { .. },
            )) => management::ReplyToEndpointInformation::SUB_ID_2,
            Message::Management(management::Message::Ack(management::Ack { .. })) => {
                management::Ack::SUB_ID_2
            }
            Message::Management(management::Message::Nak(management::Nak { .. })) => {
                management::Nak::SUB_ID_2
            }
            Message::ProcessInquiry(process_inquiry::Message::CapabilitiesInquiry(
                process_inquiry::CapabilitiesInquiry { .. },
            )) => process_inquiry::CapabilitiesInquiry::SUB_ID_2,
            Message::ProcessInquiry(process_inquiry::Message::CapabilitiesReply(
                process_inquiry::CapabilitiesReply { .. },
            )) => process_inquiry::CapabilitiesReply::SUB_ID_2,
            Message::ProcessInquiry(process_inquiry::Message::MidiMessageReportInquiry(
                process_inquiry::MidiMessageReportInquiry { .. },
            )) => process_inquiry::MidiMessageReportInquiry::SUB_ID_2,
            Message::ProcessInquiry(process_inquiry::Message::MidiMessageReportReply(
                process_inquiry::MidiMessageReportReply { .. },
            )) => process_inquiry::MidiMessageReportReply::SUB_ID_2,
            Message::ProcessInquiry(process_inquiry::Message::EndOfMidiMessageReport(
                process_inquiry::EndOfMidiMessageReport { .. },
            )) => process_inquiry::EndOfMidiMessageReport::SUB_ID_2,
            Message::ProfileConfiguration(profile_configuration::Message::Inquiry(
                profile_configuration::Inquiry { .. },
            )) => profile_configuration::Inquiry::SUB_ID_2,
            Message::ProfileConfiguration(profile_configuration::Message::Reply(
                profile_configuration::Reply { .. },
            )) => profile_configuration::Reply::SUB_ID_2,
            Message::ProfileConfiguration(profile_configuration::Message::SetProfileOn(
                profile_configuration::SetProfileOn { .. },
            )) => profile_configuration::SetProfileOn::SUB_ID_2,
            Message::ProfileConfiguration(profile_configuration::Message::SetProfileOff(
                profile_configuration::SetProfileOff { .. },
            )) => profile_configuration::SetProfileOff::SUB_ID_2,
            Message::ProfileConfiguration(profile_configuration::Message::EnabledReport(
                profile_configuration::EnabledReport { .. },
            )) => profile_configuration::EnabledReport::SUB_ID_2,
            Message::ProfileConfiguration(profile_configuration::Message::DisabledReport(
                profile_configuration::DisabledReport { .. },
            )) => profile_configuration::DisabledReport::SUB_ID_2,
            Message::ProfileConfiguration(profile_configuration::Message::AddedReport(
                profile_configuration::AddedReport { .. },
            )) => profile_configuration::AddedReport::SUB_ID_2,
            Message::ProfileConfiguration(profile_configuration::Message::RemovedReport(
                profile_configuration::RemovedReport { .. },
            )) => profile_configuration::RemovedReport::SUB_ID_2,
            Message::ProfileConfiguration(profile_configuration::Message::DetailsInquiry(
                profile_configuration::DetailsInquiry { .. },
            )) => profile_configuration::DetailsInquiry::SUB_ID_2,
            Message::ProfileConfiguration(profile_configuration::Message::DetailsReply(
                profile_configuration::DetailsReply { .. },
            )) => profile_configuration::DetailsReply::SUB_ID_2,
            Message::PropertyExchange(message) => message.sub_id2(),
            Message::ProfileConfiguration(profile_configuration::Message::SpecificData(_)) => {
                profile_configuration::SpecificData::SUB_ID_2
            }
        }
    }

    /// Returns the message as bytes, to carry inside a System Exclusive message. They start at `0x7E`
    /// and leave out the `0xF0` and `0xF7` around it.
    ///
    /// [`Payload::packets`] cuts the bytes into MIDI 2.0 packets.
    /// [`encode_into`](Self::encode_into) writes them into a buffer of your own.
    ///
    /// # Examples
    ///
    /// A refusal, written and read back:
    ///
    /// ```
    /// use tutti_midi_ci::Muid;
    /// use tutti_midi_ci::header::Header;
    /// use tutti_midi_ci::management::{Message as Management, Nak, StatusMessage};
    /// use tutti_midi_ci::message::{Decoded, Message};
    /// use tutti_midi_ci::nak;
    /// use tutti_midi1::U7;
    ///
    /// let message = Message::Management(Management::Nak(Nak {
    ///     header: Header::new(Muid::new(0x0100_0001).unwrap()),
    ///     destination: Muid::new(0x0200_0002).unwrap(),
    ///     nak: StatusMessage::new(U7::new(0x34).unwrap(), nak::Status::MessageNotSupported),
    /// }));
    ///
    /// let bytes = message.encode();
    /// // `7E`, the Device ID, `0D` (MIDI-CI), then `7F`, which means NAK.
    /// assert_eq!(bytes.as_bytes()[..4], [0x7E, 0x7F, 0x0D, 0x7F]);
    /// assert_eq!(Message::decode(bytes.payload()), Decoded::Message(message));
    /// ```
    #[must_use]
    pub fn encode(&self) -> Payload {
        let mut out = Vec::new();
        self.encode_into(&mut out);
        Payload::new(out)
    }

    /// Appends the bytes of [`encode`](Self::encode) to `out`, any collection of bytes.
    ///
    /// It allocates nothing itself, so a collection with room to spare is never grown.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci::Muid;
    /// use tutti_midi_ci::header::Header;
    /// use tutti_midi_ci::management::InvalidateMuid;
    /// use tutti_midi_ci::message::Message;
    ///
    /// let me = Muid::new(0x42).unwrap();
    /// let message = Message::Management(
    ///     InvalidateMuid { header: Header::new(me), target: me }.into(),
    /// );
    /// let mut buffer = Vec::with_capacity(64);
    /// message.encode_into(&mut buffer);
    /// assert_eq!(buffer, message.encode().as_bytes());
    /// ```
    pub fn encode_into(&self, out: &mut impl Extend<u8>) {
        self.header()
            .encode(self.sub_id2(), self.destination(), out);
        match self {
            Message::Management(management::Message::Discovery(management::Discovery {
                data,
                ..
            })) => data.encode_body(out),
            Message::Management(management::Message::ReplyToDiscovery(
                management::ReplyToDiscovery { data, .. },
            )) => data.encode_body(out),
            Message::Management(management::Message::InvalidateMuid(
                management::InvalidateMuid { target, .. },
            )) => out.extend(target.to_le_bytes()),
            Message::Management(management::Message::EndpointInquiry(
                management::EndpointInquiry { status, .. },
            )) => out.extend([status.get()]),
            Message::Management(management::Message::ReplyToEndpointInformation(
                management::ReplyToEndpointInformation {
                    information_data: info,
                    ..
                },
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
            | Message::ProcessInquiry(process_inquiry::Message::EndOfMidiMessageReport(
                process_inquiry::EndOfMidiMessageReport { .. },
            ))
            | Message::ProfileConfiguration(profile_configuration::Message::Inquiry(
                profile_configuration::Inquiry { .. },
            )) => {}
            Message::ProcessInquiry(process_inquiry::Message::CapabilitiesReply(
                process_inquiry::CapabilitiesReply {
                    supported_features: features,
                    ..
                },
            )) => out.extend([features.bits()]),
            Message::ProcessInquiry(process_inquiry::Message::MidiMessageReportInquiry(
                process_inquiry::MidiMessageReportInquiry {
                    message_data_control: control,
                    scope,
                    ..
                },
            )) => {
                out.extend([control.get()]);
                out.extend(scope.bitmap_bytes());
            }
            Message::ProcessInquiry(process_inquiry::Message::MidiMessageReportReply(
                process_inquiry::MidiMessageReportReply { scope, .. },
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
            )) => profile_configuration::encode_counted_body(
                header.device_id,
                header.message_format_version,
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
            )) => profile_configuration::encode_counted_body(
                header.device_id,
                header.message_format_version,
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

    /// Reads the bytes of one System Exclusive message.
    ///
    /// `payload` is what [`encode`](Self::encode) makes, or what
    /// `tutti_ump::sysex7::Assembler` has collected. It never panics.
    ///
    /// A message that is not MIDI-CI gives [`Decoded::NotCi`]. One this crate cannot read gives
    /// [`Decoded::NotUnderstood`], which says why and lets you send a refusal
    /// ([`NotUnderstood::nak`](NotUnderstood::nak)).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci::message::{Decoded, Message};
    /// use tutti_ump::sysex7::Payload;
    ///
    /// // An identity request is System Exclusive, but not MIDI-CI.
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
            Decoded::NotUnderstood(NotUnderstood {
                device_id,
                sub_id2,
                message_format_version: version,
                source,
                destination,
                reason,
            })
        };

        // The header first, in the order a reply would have to take it: §5.3's
        // reserved version bits, §5.4's version 0, Table 5's reserved Device IDs.
        let Some(message_format_version) = MidiCiVersion::new(version) else {
            return unread(if version == 0 {
                Reason::DeprecatedVersion
            } else {
                Reason::ReservedVersionBits
            });
        };
        let Some(device_id) = DeviceId::new(device_id) else {
            return unread(Reason::ReservedDeviceId);
        };
        let Some(source) = source else {
            return unread(Reason::InvalidSourceMuid);
        };
        let Some(destination) = destination else {
            return unread(Reason::InvalidDestinationMuid);
        };
        let header = Header {
            device_id,
            message_format_version,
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
            (
                management::Discovery::SUB_ID_2 | management::InvalidateMuid::SUB_ID_2,
                None
            ) | (
                management::ReplyToDiscovery::SUB_ID_2
                    | management::EndpointInquiry::SUB_ID_2
                    | management::ReplyToEndpointInformation::SUB_ID_2
                    | process_inquiry::CapabilitiesInquiry::SUB_ID_2
                    | process_inquiry::CapabilitiesReply::SUB_ID_2,
                Some(_)
            )
        );
        if fixed_to_function_block && header.device_id != DeviceId::FunctionBlock {
            return unread(Reason::Malformed);
        }
        let message = match (sub_id2, unicast) {
            (management::Discovery::SUB_ID_2, None) => {
                DiscoveryData::decode_body(body).map(|data| {
                    Message::Management(management::Message::Discovery(management::Discovery {
                        header,
                        data,
                    }))
                })
            }
            (management::InvalidateMuid::SUB_ID_2, None) => read::target_body(body).map(|target| {
                Message::Management(management::Message::InvalidateMuid(
                    management::InvalidateMuid { header, target },
                ))
            }),
            (management::ReplyToDiscovery::SUB_ID_2, Some(destination)) => {
                ReplyData::decode_body(body).map(|data| {
                    Message::Management(management::Message::ReplyToDiscovery(
                        management::ReplyToDiscovery {
                            header,
                            destination,
                            data,
                        },
                    ))
                })
            }
            (management::EndpointInquiry::SUB_ID_2, Some(destination)) => {
                match read::endpoint_inquiry_body(body) {
                    None => None,
                    Some(raw) => match endpoint::Status::new(raw) {
                        Some(status) => Some(Message::Management(
                            management::Message::EndpointInquiry(management::EndpointInquiry {
                                header,
                                destination,
                                status,
                            }),
                        )),
                        None => return unread(Reason::ReservedStatus),
                    },
                }
            }
            (management::ReplyToEndpointInformation::SUB_ID_2, Some(destination)) => {
                match read::endpoint_reply_body(body) {
                    None => None,
                    Some((raw, data)) => match endpoint::Status::new(raw) {
                        Some(endpoint::Status::ProductInstanceId) => {
                            ProductInstanceId::from_bytes(data).ok().map(|id| {
                                Message::Management(
                                    management::Message::ReplyToEndpointInformation(
                                        management::ReplyToEndpointInformation {
                                            header,
                                            destination,
                                            information_data:
                                                endpoint::Information::ProductInstanceId(id),
                                        },
                                    ),
                                )
                            })
                        }
                        None => return unread(Reason::ReservedStatus),
                    },
                }
            }
            (process_inquiry::CapabilitiesInquiry::SUB_ID_2, Some(destination)) => Some(
                Message::ProcessInquiry(process_inquiry::Message::CapabilitiesInquiry(
                    process_inquiry::CapabilitiesInquiry {
                        header,
                        destination,
                    },
                )),
            ),
            (process_inquiry::CapabilitiesReply::SUB_ID_2, Some(destination)) => {
                read::features_body(body).map(|features| {
                    Message::ProcessInquiry(process_inquiry::Message::CapabilitiesReply(
                        process_inquiry::CapabilitiesReply {
                            header,
                            destination,
                            supported_features: features,
                        },
                    ))
                })
            }
            (process_inquiry::MidiMessageReportInquiry::SUB_ID_2, Some(destination)) => {
                read::report_inquiry_body(header.device_id, body).map(|(control, scope)| {
                    Message::ProcessInquiry(process_inquiry::Message::MidiMessageReportInquiry(
                        process_inquiry::MidiMessageReportInquiry {
                            message_format_version: header.message_format_version,
                            source: header.source,
                            destination,
                            message_data_control: control,
                            scope,
                        },
                    ))
                })
            }
            (process_inquiry::MidiMessageReportReply::SUB_ID_2, Some(destination)) => {
                read::report_reply_body(header.device_id, body).map(|scope| {
                    Message::ProcessInquiry(process_inquiry::Message::MidiMessageReportReply(
                        process_inquiry::MidiMessageReportReply {
                            message_format_version: header.message_format_version,
                            source: header.source,
                            destination,
                            scope,
                        },
                    ))
                })
            }
            (process_inquiry::EndOfMidiMessageReport::SUB_ID_2, Some(destination)) => Some(
                Message::ProcessInquiry(process_inquiry::Message::EndOfMidiMessageReport(
                    process_inquiry::EndOfMidiMessageReport {
                        header,
                        destination,
                    },
                )),
            ),
            (profile_configuration::Inquiry::SUB_ID_2, Some(destination)) => {
                Some(Message::ProfileConfiguration(
                    profile_configuration::Message::Inquiry(profile_configuration::Inquiry {
                        header,
                        destination,
                    }),
                ))
            }
            (profile_configuration::Reply::SUB_ID_2, Some(destination)) => {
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
            (profile_configuration::SetProfileOn::SUB_ID_2, Some(destination)) => {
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
            (profile_configuration::SetProfileOff::SUB_ID_2, Some(destination)) => {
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
            (profile_configuration::EnabledReport::SUB_ID_2, None) => {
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
            (profile_configuration::DisabledReport::SUB_ID_2, None) => {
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
            (profile_configuration::AddedReport::SUB_ID_2, None) => {
                read::profile_body(body).map(|profile| {
                    Message::ProfileConfiguration(profile_configuration::Message::AddedReport(
                        profile_configuration::AddedReport { header, profile },
                    ))
                })
            }
            (profile_configuration::RemovedReport::SUB_ID_2, None) => {
                read::profile_body(body).map(|profile| {
                    Message::ProfileConfiguration(profile_configuration::Message::RemovedReport(
                        profile_configuration::RemovedReport { header, profile },
                    ))
                })
            }
            (profile_configuration::DetailsInquiry::SUB_ID_2, Some(destination)) => {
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
            (profile_configuration::DetailsReply::SUB_ID_2, Some(destination)) => {
                read::details_reply_body(body).map(|(profile, target, data)| {
                    Message::ProfileConfiguration(profile_configuration::Message::DetailsReply(
                        profile_configuration::DetailsReply {
                            header,
                            destination,
                            profile,
                            target,
                            data,
                        },
                    ))
                })
            }
            (profile_configuration::SpecificData::SUB_ID_2, _) => read::specific_data_body(body)
                .map(|(profile, data)| {
                    Message::ProfileConfiguration(profile_configuration::Message::SpecificData(
                        SpecificData::new_unchecked(header, destination, profile, data),
                    ))
                }),
            (id, Some(destination)) if property_exchange::Message::is_sub_id2(id) => {
                property_exchange::Message::decode(header, destination, sub_id2, body)
                    .map(Message::PropertyExchange)
            }
            (management::Ack::SUB_ID_2, Some(destination)) => {
                StatusMessage::<ack::Status>::decode_body(body).map(|ack| {
                    Message::Management(management::Message::Ack(management::Ack {
                        header,
                        destination,
                        ack,
                    }))
                })
            }
            (management::Nak::SUB_ID_2, Some(destination)) => {
                StatusMessage::<nak::Status>::decode_body(body).map(|nak| {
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
                management::Discovery::SUB_ID_2
                | management::InvalidateMuid::SUB_ID_2
                | management::ReplyToDiscovery::SUB_ID_2
                | management::EndpointInquiry::SUB_ID_2
                | management::ReplyToEndpointInformation::SUB_ID_2
                | management::Ack::SUB_ID_2
                | management::Nak::SUB_ID_2
                | process_inquiry::CapabilitiesInquiry::SUB_ID_2
                | process_inquiry::CapabilitiesReply::SUB_ID_2
                | process_inquiry::MidiMessageReportInquiry::SUB_ID_2
                | process_inquiry::MidiMessageReportReply::SUB_ID_2
                | process_inquiry::EndOfMidiMessageReport::SUB_ID_2
                | profile_configuration::Inquiry::SUB_ID_2
                | profile_configuration::Reply::SUB_ID_2
                | profile_configuration::SetProfileOn::SUB_ID_2
                | profile_configuration::SetProfileOff::SUB_ID_2
                | profile_configuration::EnabledReport::SUB_ID_2
                | profile_configuration::DisabledReport::SUB_ID_2
                | profile_configuration::AddedReport::SUB_ID_2
                | profile_configuration::RemovedReport::SUB_ID_2
                | profile_configuration::DetailsInquiry::SUB_ID_2
                | profile_configuration::DetailsReply::SUB_ID_2,
                _,
            ) => return unread(Reason::WrongDestination),
            (id, _) if property_exchange::Message::is_sub_id2(id) => {
                return unread(Reason::WrongDestination);
            }
            _ => return unread(Reason::MessageNotSupported),
        };
        match message {
            Some(message) => Decoded::Message(message),
            None => unread(Reason::Malformed),
        }
    }
}
