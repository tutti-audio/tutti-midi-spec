//! The Sample Dump writer: a [`Message`] as the bytes after the Non-Real Time header, the
//! inverse of the reader field for field.

use crate::universal;
use tutti_midi1::{
    U7, U14,
    data_types::{DataBytes, U21},
};

use super::{
    DataPacket, ExtendedHeader, ExtendedLoopPointTransmission, Header, LoopPointTransmission,
    LoopPointsRequest, LoopTarget, Message, Name, Text,
};
use crate::bits::count_byte;

impl universal::Payload {
    /// The message and, for a data packet, its checksum.
    pub(crate) fn put_sample_dump(&mut self, message: &Message) {
        match message {
            Message::DumpHeader(header) => self.put_dump_header(header),
            Message::DataPacket(packet) => self.put_data_packet(packet),
            Message::DumpRequest(sample) => {
                self.put_all([0x03]);
                self.put_u14_lsb_first(*sample);
            }
            Message::Handshake(handshake) => {
                self.put_u7(U7::masked(handshake.flag.get()));
                self.put_u7(handshake.packet);
            }
            Message::LoopPointTransmission(point) => self.put_loop_point(point),
            Message::LoopPointsRequest(request) => self.put_loop_request(0x02, request),
            Message::Name(name) => self.put_name_transmission(name),
            Message::NameRequest(sample) => {
                self.put_all([0x05, 0x04]);
                self.put_u14_lsb_first(*sample);
            }
            Message::ExtendedHeader(header) => self.put_extended_header(header),
            Message::ExtendedLoopPoint(point) => self.put_extended_loop_point(point),
            Message::ExtendedLoopRequest(request) => self.put_loop_request(0x07, request),
        }
    }

    /// `value` as `count` data bytes, least significant first.
    fn put_le(&mut self, value: u64, count: usize) {
        // The bits of `value` past `count` septets are dropped.
        let width = u8::try_from(count).unwrap_or(DataBytes::MAX_WIDTH);
        for byte in DataBytes::masked(value, width)
            .into_iter()
            .flat_map(DataBytes::to_le_bytes)
        {
            self.put_u7(byte);
        }
    }

    /// `value` as three data bytes, least significant first (M1 p.36).
    fn put_u21(&mut self, value: u32) {
        self.put_all(U21::masked(value).to_le_bytes());
    }

    fn put_target(&mut self, target: LoopTarget) {
        let raw = match target {
            LoopTarget::Loop(number) => U14::masked(number.get()),
            LoopTarget::All => U14::MAX,
        };
        self.put_u14_lsb_first(raw);
    }

    fn put_dump_header(&mut self, header: &Header) {
        self.put_all([0x01]);
        self.put_u14_lsb_first(header.sample);
        self.put_u7(U7::masked(header.format.get()));
        self.put_u21(header.period.get());
        self.put_u21(header.length.get());
        self.put_u21(header.loop_start.get());
        self.put_u21(header.loop_end.get());
        self.put_u7(U7::masked(header.loop_type.to_raw()));
    }

    /// `02 kk <120 bytes>` and the XOR of the bytes of the message before the checksum.
    fn put_data_packet(&mut self, packet: &DataPacket) {
        self.put_all([0x02]);
        self.put_u7(packet.number);
        self.put_u7s(packet.data);
        self.put_checksum();
    }

    fn put_loop_point(&mut self, point: &LoopPointTransmission) {
        self.put_all([0x05, 0x01]);
        self.put_u14_lsb_first(point.sample);
        self.put_target(point.target);
        self.put_u7(U7::masked(point.loop_type.to_raw()));
        self.put_u21(point.start.get());
        self.put_u21(point.end.get());
    }

    fn put_loop_request(&mut self, sub: u8, request: &LoopPointsRequest) {
        self.put_all([0x05, sub]);
        self.put_u14_lsb_first(request.sample);
        self.put_target(request.target);
    }

    fn put_text(&mut self, text: &Text) {
        // At most 127 bytes, a data byte.
        self.put_u7(count_byte(text.as_slice().len()));
        self.put_u7s(text.as_slice().iter().copied());
    }

    fn put_name_transmission(&mut self, name: &Name) {
        self.put_all([0x05, 0x03]);
        self.put_u14_lsb_first(name.sample);
        self.put_text(&name.language_tag);
        self.put_text(&name.name);
    }

    fn put_extended_header(&mut self, header: &ExtendedHeader) {
        self.put_all([0x05, 0x05]);
        self.put_u14_lsb_first(header.sample);
        self.put_u7(U7::masked(header.format.get()));
        self.put_le(u64::from(header.rate.integer.get()), 4);
        self.put_le(u64::from(header.rate.fraction.get()), 4);
        self.put_le(header.length.get(), 5);
        self.put_le(header.loop_start.get(), 5);
        self.put_le(header.loop_end.get(), 5);
        self.put_u7(U7::masked(header.loop_type.get()));
        self.put_u7(U7::masked(header.channels.get()));
    }

    fn put_extended_loop_point(&mut self, point: &ExtendedLoopPointTransmission) {
        self.put_all([0x05, 0x06]);
        self.put_u14_lsb_first(point.sample);
        self.put_target(point.target);
        self.put_u7(U7::masked(point.loop_type.get()));
        self.put_le(point.start.get(), 5);
        self.put_le(point.end.get(), 5);
    }
}
