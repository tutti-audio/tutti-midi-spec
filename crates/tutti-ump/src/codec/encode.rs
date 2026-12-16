//! `From<Message> for Ump`: a message to its canonical words, reserved bits
//! zero. The mirror of `decode.rs`.

use crate::flex::{self, Setup};
use crate::flex::{
    Alteration, ChordPitch, ChordType, Data, Note, SetChordName, SetKeySignature, SharpsFlats,
};
use crate::function_block;
use crate::function_block::{GroupsSpanned, Midi1Bandwidth};
use crate::midi2;
use crate::mixed_data_set::{Packet, Payload};
use crate::stream;
use crate::stream::{EndpointDiscovery, FunctionBlockDiscovery, FunctionBlockNamePacket, Stream};
use crate::sysex7;
use crate::sysex8;

use crate::Form;
use crate::discovery::Protocols;
use crate::midi2::{Attribute, RegisteredPerNoteController};
use crate::reserved::MaybeReserved;
use crate::stream::Protocol;
use crate::utility::{DeltaClockstamp, Jr, Utility};
use crate::{Address, Group, Message, Ump};
use core::num::NonZeroU16;
use tutti_midi1::U7;
use tutti_midi1::system::{self, Common, RealTime};

impl From<Stream> for Ump {
    fn from(stream: Stream) -> Ump {
        Message::Stream(stream).into()
    }
}

/// Encodes a message as its packet.
///
/// Reserved bits are written as zero, and a [`reserved::MaybeReserved::Reserved`](crate::reserved::MaybeReserved::Reserved)
/// value is written back as it was read, so `Ump::from(ump.decode().unwrap()) == ump` for any packet that
/// decodes and whose reserved bits are zero.
///
/// # Examples
///
/// ```
/// use tutti_ump::midi2::Velocity;
/// use tutti_ump::midi1::{MidiChannel, channel_voice::NoteNumber};
/// use tutti_ump::midi2::ChannelVoice;
/// use tutti_ump::{Message, Ump};
///
/// let note_on = Message::midi2(
///     MidiChannel::MIN,
///     ChannelVoice::note_on(NoteNumber::new(60).unwrap(), Velocity::new(0x8000)),
/// );
/// let packet = Ump::from(note_on);
/// assert_eq!(packet.words(), [0x4090_3C00, 0x8000_0000]);
/// ```
impl From<Message> for Ump {
    fn from(message: Message) -> Ump {
        let w = match message {
            Message::Utility(u) => [utility(u), 0, 0, 0],
            Message::System(g, s) => [system(g, s), 0, 0, 0],
            Message::Midi1ChannelVoice(a, v) => [voice1(a, v), 0, 0, 0],
            Message::SysEx7(g, p) => sysex7(g, p),
            Message::Midi2ChannelVoice(a, v) => voice2(a, v),
            Message::SysEx8(g, p) => sysex8(g, p),
            Message::MixedDataSet(g, p) => mixed_data(g, p),
            Message::FlexData(g, f) => flex(g, f),
            Message::Stream(s) => stream(s),
        };
        Ump::masked(w)
    }
}

fn head(mt: u32, group: Group) -> u32 {
    (mt << 28) | (u32::from(group.get()) << 24)
}

fn address(mt: u32, a: Address, opcode: u32) -> u32 {
    head(mt, a.group) | (opcode << 20) | (u32::from(a.channel.get()) << 16)
}

fn u7(v: U7) -> u32 {
    u32::from(v.get())
}

/// The packet whose first word is `head` and whose bytes from byte `at` on are
/// `bytes`, most significant first: the words are big-endian.
fn pack<const N: usize>(head: u32, at: usize, bytes: [u8; N]) -> [u32; 4] {
    let mut all = [0u8; 16];
    all[at..at + N].copy_from_slice(&bytes);
    let mut w = [0u32; 4];
    for (word, chunk) in w.iter_mut().zip(all.as_chunks::<4>().0) {
        *word = u32::from_be_bytes(*chunk);
    }
    w[0] |= head;
    w
}

// ---- Utility ---------------------------------------------------------------

fn utility(u: Utility) -> u32 {
    match u {
        Utility::Noop => 0,
        Utility::Jr(Jr::Clock(t)) => (0x1 << 20) | u32::from(t.get()),
        Utility::Jr(Jr::Timestamp(t)) => (0x2 << 20) | u32::from(t.get()),
        Utility::DeltaClockstamp(DeltaClockstamp::TicksPerQuarterNote(n)) => {
            (0x3 << 20) | u32::from(n.get())
        }
        Utility::DeltaClockstamp(DeltaClockstamp::ReservedTicksPerQuarterNote(r)) => {
            (0x3 << 20) | u32::from(r.get())
        }
        Utility::DeltaClockstamp(DeltaClockstamp::Ticks(t)) => (0x4 << 20) | t.get(),
    }
}

// ---- System ----------------------------------------------------------------

fn system(g: Group, s: system::Message) -> u32 {
    let h = head(0x1, g);
    match s {
        system::Message::Common(Common::QuarterFrame(frame)) => {
            h | (0xF1 << 16) | (u7(frame.data()) << 8)
        }
        system::Message::Common(Common::SongPositionPointer(p)) => {
            h | (0xF2 << 16) | (u7(p.lsb()) << 8) | u7(p.msb())
        }
        system::Message::Common(Common::SongSelect(d)) => h | (0xF3 << 16) | (u7(d) << 8),
        system::Message::Common(Common::TuneRequest) => h | (0xF6 << 16),
        system::Message::RealTime(RealTime::TimingClock) => h | (0xF8 << 16),
        system::Message::RealTime(RealTime::Start) => h | (0xFA << 16),
        system::Message::RealTime(RealTime::Continue) => h | (0xFB << 16),
        system::Message::RealTime(RealTime::Stop) => h | (0xFC << 16),
        system::Message::RealTime(RealTime::ActiveSensing) => h | (0xFE << 16),
        system::Message::RealTime(RealTime::Reset) => h | (0xFF << 16),
    }
}

// ---- MIDI 1.0 channel voice ------------------------------------------------

fn voice1(a: Address, v: tutti_midi1::channel_voice::Message) -> u32 {
    let (opcode, d1, d2) = match v {
        tutti_midi1::channel_voice::Message::NoteOff { note, velocity } => {
            (0x8, u32::from(note.get()), u7(velocity))
        }
        tutti_midi1::channel_voice::Message::NoteOn { note, velocity } => {
            (0x9, u32::from(note.get()), u7(velocity))
        }
        tutti_midi1::channel_voice::Message::PolyphonicKeyPressure { note, pressure } => {
            (0xA, u32::from(note.get()), u7(pressure))
        }
        tutti_midi1::channel_voice::Message::ControlChange { controller, value } => {
            (0xB, u32::from(controller.get()), u7(value))
        }
        tutti_midi1::channel_voice::Message::ProgramChange(p) => (0xC, u7(p), 0),
        tutti_midi1::channel_voice::Message::ChannelPressure(p) => (0xD, u7(p), 0),
        tutti_midi1::channel_voice::Message::PitchBend(b) => (0xE, u7(b.lsb()), u7(b.msb())),
    };
    address(0x2, a, opcode) | (d1 << 8) | d2
}

// ---- System Exclusive ------------------------------------------------------

fn sysex7(g: Group, p: sysex7::Packet) -> [u32; 4] {
    let mut b = [0u8; 6];
    b[..p.bytes().len()].copy_from_slice(p.bytes());
    let n = p.bytes().len() as u32;
    pack(head(0x3, g) | (p.form().bits() << 20) | (n << 16), 2, b)
}

fn sysex8(g: Group, p: sysex8::Packet) -> [u32; 4] {
    let h = head(0x5, g);
    if p.is_abort() {
        return [
            h | (0x3 << 20) | (0xF << 16) | (u32::from(p.stream_id().get()) << 8),
            0,
            0,
            0,
        ];
    }
    let mut b = [0u8; 13];
    b[..p.bytes().len()].copy_from_slice(p.bytes());
    // `# of bytes` counts the stream id.
    let n = p.bytes().len() as u32 + 1;
    pack(
        h | (p.form().bits() << 20) | (n << 16) | (u32::from(p.stream_id().get()) << 8),
        3,
        b,
    )
}

fn mixed_data(g: Group, p: Packet) -> [u32; 4] {
    let h = head(0x5, g);
    match p {
        Packet::Header(m) => [
            h | (0x8 << 20)
                | (u32::from(m.mds_id.get()) << 16)
                | u32::from(m.number_of_valid_bytes.get()),
            (u32::from(m.chunks.map_or(0, NonZeroU16::get)) << 16)
                | u32::from(m.number_of_this_chunk.map_or(0, NonZeroU16::get)),
            (u32::from(m.manufacturer_id.get()) << 16) | u32::from(m.device_id),
            (u32::from(m.sub_id_1) << 16) | u32::from(m.sub_id_2),
        ],
        Packet::Payload(Payload { mds_id, bytes }) => {
            pack(h | (0x9 << 20) | (u32::from(mds_id.get()) << 16), 2, bytes)
        }
    }
}

// ---- MIDI 2.0 channel voice ------------------------------------------------

fn attribute(a: Attribute) -> (u32, u32) {
    let (kind, data) = a.wire_parts();
    (u32::from(kind), u32::from(data))
}

fn voice2(a: Address, v: midi2::ChannelVoice) -> [u32; 4] {
    // (opcode, byte 3, byte 4, data word)
    let (opcode, b3, b4, data) = match v {
        midi2::ChannelVoice::RegisteredPerNoteController {
            note,
            controller,
            value,
        } => (
            0x0,
            u32::from(note.get()),
            u32::from(controller.raw(RegisteredPerNoteController::number)),
            value.get(),
        ),
        midi2::ChannelVoice::AssignablePerNoteController {
            note,
            controller,
            value,
        } => (
            0x1,
            u32::from(note.get()),
            u32::from(controller),
            value.get(),
        ),
        midi2::ChannelVoice::RegisteredController { controller, value } => (
            0x2,
            u7(controller.bank()),
            u7(controller.index()),
            value.get(),
        ),
        midi2::ChannelVoice::AssignableController { controller, value } => (
            0x3,
            u7(controller.bank()),
            u7(controller.index()),
            value.get(),
        ),
        midi2::ChannelVoice::RelativeRegisteredController { controller, data } => (
            0x4,
            u7(controller.bank()),
            u7(controller.index()),
            data as u32,
        ),
        midi2::ChannelVoice::RelativeAssignableController { controller, data } => (
            0x5,
            u7(controller.bank()),
            u7(controller.index()),
            data as u32,
        ),
        midi2::ChannelVoice::PerNotePitchBend { note, value } => {
            (0x6, u32::from(note.get()), 0, value.get())
        }
        midi2::ChannelVoice::NoteOff {
            note,
            velocity,
            attribute: at,
        } => {
            let (kind, d) = attribute(at);
            (
                0x8,
                u32::from(note.get()),
                kind,
                (u32::from(velocity.get()) << 16) | d,
            )
        }
        midi2::ChannelVoice::NoteOn {
            note,
            velocity,
            attribute: at,
        } => {
            let (kind, d) = attribute(at);
            (
                0x9,
                u32::from(note.get()),
                kind,
                (u32::from(velocity.get()) << 16) | d,
            )
        }
        midi2::ChannelVoice::PolyPressure { note, value } => {
            (0xA, u32::from(note.get()), 0, value.get())
        }
        midi2::ChannelVoice::ControlChange { controller, value } => {
            (0xB, u32::from(controller.get()), 0, value.get())
        }
        midi2::ChannelVoice::ProgramChange { program, bank } => {
            let (valid, msb, lsb) = match bank {
                Some(b) => (1, u7(b.msb), u7(b.lsb)),
                None => (0, 0, 0),
            };
            (0xC, 0, valid, (u7(program) << 24) | (msb << 8) | lsb)
        }
        midi2::ChannelVoice::ChannelPressure(value) => (0xD, 0, 0, value.get()),
        midi2::ChannelVoice::PitchBend(value) => (0xE, 0, 0, value.get()),
        midi2::ChannelVoice::PerNoteManagement { note, management } => (
            0xF,
            u32::from(note.get()),
            (u32::from(management.detaches()) << 1) | u32::from(management.resets()),
            0,
        ),
    };
    [address(0x4, a, opcode) | (b3 << 8) | b4, data, 0, 0]
}

// ---- Flex Data -------------------------------------------------------------

fn flex_head(g: Group, f: Form, address: flex::Address, bank: u32, status: u32) -> u32 {
    let (addr, channel) = match address {
        flex::Address::Channel(c) => (0, u32::from(c.get())),
        flex::Address::Group => (1, 0),
        flex::Address::Reserved(r) => (u32::from(r.get()) & 0x3, 0),
    };
    head(0xD, g) | (f.bits() << 22) | (addr << 20) | (channel << 16) | (bank << 8) | status
}

fn note_field(l: Option<MaybeReserved<Note>>) -> u32 {
    l.map_or(0, |l| u32::from(l.raw(u8::from)) & 0xf)
}

fn sharps_flats_field(a: MaybeReserved<SharpsFlats>) -> u32 {
    u32::from(a.raw(u8::from)) & 0xf
}

fn alteration(a: Alteration) -> u32 {
    let kind = u32::from(a.alteration_type.raw(u8::from)) & 0xf;
    (kind << 4) | u32::from(a.degree.get())
}

fn key_signature(k: SetKeySignature) -> u32 {
    let sharps_flats = k.sharps_flats.map_or(0x8, |s| (s.get() as u32) & 0xf);
    (sharps_flats << 28) | (note_field(k.tonic) << 24)
}

fn chord_name(c: SetChordName) -> [u32; 4] {
    let (bass_acc, bass_note) = match c.bass.pitch {
        None => (0x8, 0),
        Some(ChordPitch {
            sharps_flats: a,
            note: l,
        }) => (sharps_flats_field(a), note_field(Some(l))),
    };
    [
        0,
        (sharps_flats_field(c.tonic_sharps_flats) << 28)
            | (note_field(c.chord_tonic_note) << 24)
            | (u32::from(c.chord_type.raw(ChordType::get)) << 16)
            | (alteration(c.alterations[0]) << 8)
            | alteration(c.alterations[1]),
        (alteration(c.alterations[2]) << 24) | (alteration(c.alterations[3]) << 16),
        (bass_acc << 28)
            | (bass_note << 24)
            | (u32::from(c.bass.chord_type.raw(ChordType::get)) << 16)
            | (alteration(c.bass.alterations[0]) << 8)
            | alteration(c.bass.alterations[1]),
    ]
}

fn flex(g: Group, f: Data) -> [u32; 4] {
    let complete = |address, bank, status| flex_head(g, Form::Complete, address, bank, status);
    match f {
        Data::Setup(Setup::SetTempo(t)) => [complete(flex::Address::Group, 0, 0x00), t.get(), 0, 0],
        Data::Setup(Setup::SetTimeSignature(t)) => pack(
            complete(flex::Address::Group, 0, 0x01),
            4,
            [t.numerator, t.denominator, t.number_of_32nd_notes],
        ),
        Data::Setup(Setup::SetMetronome(m)) => {
            let [a, b, c] = m.accents.parts();
            pack(
                complete(flex::Address::Group, 0, 0x02),
                4,
                [
                    m.clocks_per_click,
                    a,
                    b,
                    c,
                    m.subdivision_clicks_1,
                    m.subdivision_clicks_2,
                ],
            )
        }
        Data::Setup(Setup::SetKeySignature(a, k)) => [complete(a, 0, 0x05), key_signature(k), 0, 0],
        Data::Setup(Setup::SetChordName(a, c)) => {
            let mut w = chord_name(c);
            w[0] = complete(a, 0, 0x06);
            w
        }
        Data::MetadataText(p) => pack(
            flex_head(g, p.form, p.address, 1, u32::from(p.status.code())),
            4,
            p.bytes,
        ),
        Data::PerformanceText(p) => pack(
            flex_head(g, p.form, p.address, 2, u32::from(p.status.code())),
            4,
            p.bytes,
        ),
    }
}

// ---- UMP Stream ------------------------------------------------------------

fn stream_head(f: Form, status: u32) -> u32 {
    (0xF << 28) | (f.bits() << 26) | (status << 16)
}

fn stream_config(c: stream::Configuration) -> u32 {
    let protocol = u32::from(c.protocol.raw(u8::from));
    (protocol << 8) | (u32::from(c.rx_jr) << 1) | u32::from(c.tx_jr)
}

fn stream(s: Stream) -> [u32; 4] {
    let done = Form::Complete;
    match s {
        Stream::EndpointDiscovery(EndpointDiscovery { version, filter }) => [
            stream_head(done, 0x00) | (u32::from(version.major) << 8) | u32::from(version.minor),
            u32::from(filter.endpoint_info)
                | (u32::from(filter.device_identity) << 1)
                | (u32::from(filter.endpoint_name) << 2)
                | (u32::from(filter.product_instance_id) << 3)
                | (u32::from(filter.stream_configuration) << 4),
            0,
            0,
        ],
        Stream::EndpointInfo(e) => [
            stream_head(done, 0x01)
                | (u32::from(e.version.major) << 8)
                | u32::from(e.version.minor),
            (u32::from(e.static_function_blocks) << 31)
                | (u32::from(e.number_of_function_blocks.raw(function_block::Count::get)) << 24)
                | (u32::from(supports(e.protocols, Protocol::Midi2)) << 9)
                | (u32::from(supports(e.protocols, Protocol::Midi1)) << 8)
                | (u32::from(e.rx_jr) << 1)
                | u32::from(e.tx_jr),
            0,
            0,
        ],
        Stream::DeviceIdentity(d) => [
            stream_head(done, 0x02),
            {
                let [a, b, c] = d.manufacturer.to_bytes();
                (u7(a) << 16) | (u7(b) << 8) | u7(c)
            },
            (u7(d.family_code.lsb()) << 24)
                | (u7(d.family_code.msb()) << 16)
                | (u7(d.family_member_code.lsb()) << 8)
                | u7(d.family_member_code.msb()),
            (u7(d.software_revision_level.get()[0]) << 24)
                | (u7(d.software_revision_level.get()[1]) << 16)
                | (u7(d.software_revision_level.get()[2]) << 8)
                | u7(d.software_revision_level.get()[3]),
        ],
        Stream::EndpointName(stream::Packet { form: f, bytes: b }) => {
            pack(stream_head(f, 0x03), 2, b)
        }
        Stream::ProductInstanceId(stream::Packet { form: f, bytes: b }) => {
            pack(stream_head(f, 0x04), 2, b)
        }
        Stream::ConfigurationRequest(c) => [stream_head(done, 0x05) | stream_config(c), 0, 0, 0],
        Stream::ConfigurationNotification(c) => {
            [stream_head(done, 0x06) | stream_config(c), 0, 0, 0]
        }
        Stream::FunctionBlockDiscovery(FunctionBlockDiscovery { block, filter }) => {
            let block = u32::from(block.raw(u8::from));
            [
                stream_head(done, 0x10)
                    | (block << 8)
                    | (u32::from(filter.name) << 1)
                    | u32::from(filter.info),
                0,
                0,
                0,
            ]
        }
        Stream::FunctionBlockInfo(i) => {
            let direction = u32::from(i.direction.raw(u8::from)) & 0x3;
            let user_interface_hint = u32::from(u8::from(i.user_interface_hint));
            let midi1 = u32::from(Midi1Bandwidth::raw(i.midi1)) & 0x3;
            [
                stream_head(done, 0x11)
                    | (u32::from(i.active) << 15)
                    | ((u32::from(i.number.raw(function_block::Number::get)) & 0x7f) << 8)
                    | (user_interface_hint << 4)
                    | (midi1 << 2)
                    | direction,
                (u32::from(i.first_group.raw(Group::get)) << 24)
                    | (u32::from(i.groups_spanned.raw(GroupsSpanned::get)) << 16)
                    | (u32::from(crate::function_block::ci_version::raw(i.midi_ci_version)) << 8)
                    | u32::from(i.max_sysex8_streams.get()),
                0,
                0,
            ]
        }
        Stream::FunctionBlockName(FunctionBlockNamePacket { block, form, bytes }) => pack(
            stream_head(form, 0x12) | (u32::from(block.raw(function_block::Number::get)) << 8),
            3,
            bytes,
        ),
        Stream::StartOfClip => [stream_head(done, 0x20), 0, 0, 0],
        Stream::EndOfClip => [stream_head(done, 0x21), 0, 0, 0],
    }
}

/// Whether `protocols` (the `M1` and `M2` bits of an Endpoint Info) holds `protocol`.
fn supports(protocols: Option<Protocols>, protocol: Protocol) -> bool {
    protocols.is_some_and(|protocols| protocols.contains(protocol))
}
