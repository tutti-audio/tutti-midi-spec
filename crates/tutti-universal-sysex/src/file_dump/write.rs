//! The File Dump writer: a [`Message`] as the bytes after the Non-Real Time header, the
//! inverse of the reader field for field.

use super::group;
use super::{DataPacket, Header, Message, Name, Request, Type};
use crate::universal;
use tutti_midi1::U7;

use crate::bits::count_byte;

impl universal::Payload {
    /// `07 <sub-ID#2> ...`, and for a data packet its checksum.
    pub(crate) fn put_file_dump(&mut self, message: &Message) {
        self.put_all([0x07]);
        match message {
            Message::Header(header) => self.put_file_header(header),
            Message::DataPacket(packet) => self.put_file_packet(packet),
            Message::Request(request) => self.put_file_request(request),
        }
    }

    fn put_file_header(&mut self, header: &Header) {
        self.put_all([0x01]);
        self.put_u7(U7::masked(header.source.get()));
        self.put_file_type(header.file_type);
        self.put_all(header.length.to_le_bytes());
        self.put_file_name(&header.name);
    }

    fn put_file_request(&mut self, request: &Request) {
        self.put_all([0x03]);
        self.put_u7(U7::masked(request.source.get()));
        self.put_file_type(request.file_type);
        self.put_file_name(&request.name);
    }

    fn put_file_type(&mut self, file_type: Type) {
        self.put_u7s(file_type.bytes());
    }

    fn put_file_name(&mut self, name: &Name) {
        self.put_u7s(name.as_bytes().iter().copied().map(U7::masked));
    }

    /// `02 kk cc <encoded> chksm`: the stored bytes in groups of seven, each sent as a byte of
    /// sign bits (the first byte's in bit 6) and the seven low bits of each.
    fn put_file_packet(&mut self, packet: &DataPacket) {
        self.put_all([0x02]);
        self.put_u7(packet.number());
        let encoded: usize = packet.data().chunks(7).map(|group| group.len() + 1).sum();
        // At most 128 encoded bytes, a data byte after the subtraction of one.
        self.put_u7(count_byte(encoded - 1));
        for group in packet.data().chunks(7) {
            self.put_u7(group::signs(group));
            self.put_u7s(group.iter().map(|byte| U7::masked(*byte)));
        }
        self.put_checksum();
    }
}
