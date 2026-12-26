//! The MIDI 2.0 Clip File half of [`MidiFile`], against streams of UMP words
//! laid out by hand from M2-116 (the structure rules are about *order*, which
//! only a hand-built stream can get wrong on purpose).

use crate::common;
use crate::common::{encoded, encoded_clip, read_bytes, read_clip};
use tutti_midi_file::{clip, smf};
use tutti_ump::flex;
use tutti_ump::sysex7;

use tutti_midi_ci::profile_configuration as ci_profile;
use tutti_midi_ci::profile_configuration::clip_file;
use tutti_midi_ci::profile_configuration::clip_file::SetProfileOn;
use tutti_midi_ci::profile_configuration::id;
use tutti_midi_file::Clip;
use tutti_midi_file::Smf;
use tutti_midi_file::clip::{ConfigurationHeader, Unsupported};
use tutti_midi_file::smf::header::Division;
use tutti_midi_file::smf::track::Event;
use tutti_midi_file::{MidiFile, Tick, midi_file};
use tutti_midi_testing::{note_off, note_on};
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::{MidiChannel, U7};
use tutti_music::{BarNumber, TimeSignature};
use tutti_ump::flex::{Data, SetTempo, Setup};
use tutti_ump::midi2::ControlValue;
use tutti_ump::midi2::Velocity;
use tutti_ump::stream::Stream;
use tutti_ump::utility::{DeltaClockstamp, Jr, Ticks, TicksPerQuarterNote, Timestamp, Utility};
use tutti_ump::{Address, Group, Message, Ump};
use tutti_units::{Beat, Bpm, Seconds};

mod building;
mod conformance;
mod header;
mod profiles;
mod structure;

const TPQ: u16 = 96;
const DIVISION: TicksPerQuarterNote = TicksPerQuarterNote::new(TPQ).unwrap();
const SMF_DIVISION: Division = Division::per_quarter_note(TPQ);
const MAGIC: &[u8; 8] = b"SMF2CLIP";

fn utility(u: Utility) -> Ump {
    Message::Utility(u).into()
}
fn delta_clockstamp(ticks: u32) -> Ump {
    utility(Utility::DeltaClockstamp(DeltaClockstamp::Ticks(
        Ticks::masked(ticks),
    )))
}
/// A Ticks Per Quarter Note packet, a reserved zero included: a sender cannot
/// name zero, so the packet is built from its words.
fn dctpq(tpq: u16) -> Ump {
    Ump::masked([0x0030_0000 | u32::from(tpq), 0, 0, 0])
}
fn start() -> Ump {
    Message::Stream(Stream::StartOfClip).into()
}
fn end() -> Ump {
    Message::Stream(Stream::EndOfClip).into()
}
fn clip_note_on(note: u8, velocity: u16) -> Ump {
    note_on(MidiChannel::MIN, note, velocity)
}
fn clip_note_off(note: u8) -> Ump {
    note_off(MidiChannel::MIN, note, 0)
}
fn set_tempo(bpm: f64) -> Ump {
    Message::FlexData(
        Group::MIN,
        Data::Setup(Setup::SetTempo(SetTempo::new((6.0e9 / bpm) as u32))),
    )
    .into()
}

/// The bytes of a clip made of exactly `parts`, in order.
fn clip(parts: &[Ump]) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    for ump in parts {
        for w in ump.words() {
            out.extend_from_slice(&w.to_be_bytes());
        }
    }
    out
}

/// A valid clip: DCTPQ, Start of Clip, a note a beat long, End of Clip a beat
/// after it.
fn valid_clip_packets() -> Vec<Ump> {
    vec![
        delta_clockstamp(0),
        dctpq(TPQ),
        delta_clockstamp(0),
        start(),
        delta_clockstamp(0),
        clip_note_on(60, 0xABCD),
        delta_clockstamp(u32::from(TPQ)),
        clip_note_off(60),
        delta_clockstamp(u32::from(TPQ)),
        end(),
    ]
}

/// What reading a clip made of `parts` refused: the index of the packet whose
/// first word is the word the error names, and the rule broken.
fn clip_error(parts: &[Ump]) -> (usize, clip::ParseError) {
    match read_clip(clip(parts)) {
        Err(clip::ReadError::Parse { word, error }) => {
            let mut at = 0;
            let packet = parts
                .iter()
                .position(|ump| {
                    let found = at == word;
                    at += ump.words().len();
                    found
                })
                // A word past the last packet is the end of the stream.
                .or((at == word).then_some(parts.len()))
                .unwrap_or_else(|| panic!("word {word} is inside a packet"));
            (packet, error)
        }
        other => panic!("expected a clip error, got {other:?}"),
    }
}

/// The sequence of `events`, each `(tick, packet)`.
fn sequence(events: Vec<(u64, Ump)>) -> clip::SequenceData {
    events.into_iter().map(|(t, e)| (Tick::new(t), e)).collect()
}

/// Spec: m2-116/3.2.2#1, m2-116/hdr/1, m2-116/hdr/2, m2-116/hdr/3, m2-116/hdr/4, m2-116/hdr/5,
/// m2-116/hdr/6, m2-116/hdr/7, m2-116/hdr/8, m2-116/5#2
#[test]
fn a_clip_reads_at_absolute_ticks() {
    let file = read_clip(clip(&valid_clip_packets())).unwrap();
    assert_eq!(
        midi_file::Kind::from_bytes(&encoded_clip(&file)),
        Some(midi_file::Kind::Clip)
    );
    assert_eq!(file.dctpq(), DIVISION);
    let events = &file.sequence_data().events();
    assert_eq!(events.len(), 2, "structure is not an event");
    assert_eq!(events[0].0, Tick::new(0));
    assert_eq!(events[1].0, Tick::new(96));
    assert_eq!(events[0].1, clip_note_on(60, 0xABCD));
    assert_eq!(events[1].0.to_beats(file.dctpq()), Beat::new(1.0));
    // The clip's length is the delta before End of Clip.
    assert_eq!(file.end_of_clip().to_beats(file.dctpq()), Beat::new(2.0));
    // And a clip's notes keep all 16 bits.
    let notes: Vec<_> = file.sequence_data().notes().collect();
    assert_eq!(notes.len(), 1);
    assert_eq!(
        (notes[0].start, notes[0].end),
        (Tick::new(0), Tick::new(96))
    );
    assert_eq!(notes[0].velocity, Velocity::new(0xABCD));
}

/// **The clip's length is the Delta Clockstamp before End of Clip**, so a clip
/// that ends a bar after its last note is a bar long, and says so after a
/// round trip.
/// Spec: m2-116/7.3#1
#[test]
fn the_clip_length_is_the_delta_before_end_of_clip() {
    let mut parts = valid_clip_packets();
    let n = parts.len();
    parts[n - 2] = delta_clockstamp(4 * u32::from(TPQ));
    let file = read_clip(clip(&parts)).unwrap();
    assert_eq!(file.end_of_clip(), Tick::new(5 * u64::from(TPQ)));
    let again = read_clip(encoded_clip(&file)).unwrap();
    assert_eq!(again, file);
}

/// The lossless round trip: every packet, the Flex messages, a packet no
/// definition covers, and a gap past the 20-bit DCS field (restarted by NOOPs,
/// M2-116 section 3.2.2) all come back.
#[test]
fn a_gap_past_the_dcs_field_round_trips() {
    let gap: u32 = 3 * 0x000F_FFFF + 17; // three restarts and a remainder
    let parts = [
        delta_clockstamp(0),
        dctpq(480),
        delta_clockstamp(0),
        start(),
        delta_clockstamp(0),
        set_tempo(120.0),
        delta_clockstamp(0),
        clip_note_on(60, 1),
        // A DCS is 20 bits: this gap is NOOP restarts, then a count.
        delta_clockstamp(0x000F_FFFF),
        utility(Utility::Noop),
        delta_clockstamp(0x000F_FFFF),
        utility(Utility::Noop),
        delta_clockstamp(0x000F_FFFF),
        utility(Utility::Noop),
        delta_clockstamp(17),
        clip_note_off(60),
        delta_clockstamp(0),
        end(),
    ];
    let file = read_clip(clip(&parts)).unwrap();
    assert_eq!(
        file.sequence_data().events()[2].0,
        Tick::new(u64::from(gap))
    );
    let written = encoded_clip(&file);
    assert_eq!(read_clip(&written).unwrap(), file);
}

#[test]
fn a_packet_no_definition_covers_survives() {
    // Message type 0x6 is reserved: a 32-bit packet nothing decodes.
    let reserved = Ump::masked([0x6001_2345, 0, 0, 0]);
    let mut parts = valid_clip_packets();
    parts.insert(6, reserved);
    parts.insert(6, delta_clockstamp(0));
    let file = read_clip(clip(&parts)).unwrap();
    let kept = file
        .sequence_data()
        .events()
        .iter()
        .any(|(_, e)| *e == reserved);
    assert!(kept, "{:?}", file.sequence_data().events());
    assert_eq!(read_clip(encoded_clip(&file)).unwrap(), file);
}

/// **The tempo map is the Set Tempo messages** (Flex Data, M2-116 section
/// 7.1.1): 120 BPM then 60 from beat 4, beat to seconds exact, and a clip with
/// none plays at the default 120.
/// Spec: m2-116/6.1.1#4
#[test]
fn the_tempo_map_is_the_set_tempo_messages() {
    let q = u32::from(TPQ);
    let file = read_clip(clip(&[
        delta_clockstamp(0),
        dctpq(TPQ),
        delta_clockstamp(0),
        start(),
        delta_clockstamp(0),
        set_tempo(120.0),
        delta_clockstamp(4 * q),
        set_tempo(60.0),
        delta_clockstamp(4 * q),
        end(),
    ]))
    .unwrap();
    let close = |a: Seconds, b: f64| assert!((a.get() - b).abs() < 1e-9, "{a:?} vs {b}");
    close(file.seconds_at(Tick::new(4 * u64::from(q))), 2.0);
    close(file.seconds_at(Tick::new(8 * u64::from(q))), 6.0);
    assert_eq!(
        file.tempo_map().tempo_at(Beat::new(5.0)),
        Bpm::new(60.0).unwrap()
    );
    // The messages are events, kept.
    assert_eq!(file.sequence_data().events().len(), 2);

    let bare = read_clip(clip(&valid_clip_packets())).unwrap();
    assert_eq!(
        bare.tempo_map().constant_tempo(),
        Some(Bpm::new(120.0).unwrap())
    );
}

/// **The meter map is the Set Time Signature messages** (Flex Data, M2-104
/// section 7.5.4; M2-116 section 6.1.2 lets the sequence hold several): 3/4 from
/// the start, then 6/8 at beat 3, the downbeat of bar 2. Bars of 3 quarters
/// are the same length in both signatures, so bar 2 starts at beat 3.
/// Spec: m2-116/6.1.2#4
#[test]
fn the_meter_map_is_the_set_time_signature_messages() {
    let q = u32::from(TPQ);
    let file = read_clip(clip(&[
        delta_clockstamp(0),
        dctpq(TPQ),
        delta_clockstamp(0),
        start(),
        delta_clockstamp(0),
        signature(3, 2),
        delta_clockstamp(3 * q),
        signature(6, 3),
        delta_clockstamp(3 * q),
        end(),
    ]))
    .unwrap();
    let map = file.meter_map();
    assert_eq!(
        map.signature_at(Beat::ZERO),
        TimeSignature::from_numbers(3, 4).unwrap()
    );
    assert_eq!(
        map.signature_at(Beat::new(2.9)),
        TimeSignature::from_numbers(3, 4).unwrap()
    );
    assert_eq!(
        map.signature_at(Beat::new(3.0)),
        TimeSignature::from_numbers(6, 8).unwrap()
    );
    assert_eq!(map.bar_start(BarNumber::new(2)), Beat::new(3.0));
    assert!(file.invalid_time_signatures().is_empty());

    let bare = read_clip(clip(&valid_clip_packets())).unwrap();
    assert_eq!(
        bare.meter_map().signature_at(Beat::ZERO),
        TimeSignature::from_numbers(4, 4).unwrap()
    );
}

/// **A header Set Time Signature is the meter from beat 0** (M2-116 section
/// 6.1.2), as the header's Set Tempo is the tempo from tick 0; one the sequence
/// states at tick 0 replaces it.
/// Spec: m2-116/6.1.2#1
#[test]
fn a_header_set_time_signature_is_the_meter_from_beat_zero() {
    let header = [
        delta_clockstamp(0),
        set_tempo(100.0),
        delta_clockstamp(0),
        time_signature(),
    ];
    let kept = read_clip(clip(&with_header(&header))).unwrap();
    assert_eq!(
        kept.meter_map().signature_at(Beat::ZERO),
        TimeSignature::from_numbers(3, 4).unwrap()
    );

    let mut parts = vec![delta_clockstamp(0), dctpq(TPQ)];
    parts.extend(header);
    parts.extend([
        delta_clockstamp(0),
        start(),
        delta_clockstamp(0),
        signature(6, 3),
        delta_clockstamp(0),
        end(),
    ]);
    let replaced = read_clip(clip(&parts)).unwrap();
    let map = replaced.meter_map();
    assert_eq!(map.changes().len(), 1);
    assert_eq!(
        map.signature_at(Beat::ZERO),
        TimeSignature::from_numbers(6, 8).unwrap()
    );
}

/// A Flex denominator field of 0 is non-standard (M2-104 section 7.5.4): the
/// message makes no meter change and is listed as the wire states it.
#[test]
fn a_flex_time_signature_denominator_of_zero_is_refused() {
    let file = read_clip(clip(&[
        delta_clockstamp(0),
        dctpq(TPQ),
        delta_clockstamp(0),
        start(),
        delta_clockstamp(0),
        signature(3, 0),
        delta_clockstamp(0),
        end(),
    ]))
    .unwrap();
    assert_eq!(
        file.meter_map().signature_at(Beat::ZERO),
        TimeSignature::from_numbers(4, 4).unwrap()
    );
    let refused = file.invalid_time_signatures();
    assert_eq!(refused.len(), 1);
    assert_eq!(
        (
            refused[0].beat,
            refused[0].numerator,
            refused[0].denominator_power
        ),
        (Beat::ZERO, 3, 0)
    );
}

// ---- a clip as bytes (M2-116 sections 5 to 7.3) ----------------------------

/// M2-116 sections 5 to 7.3 as literal bytes, each word big-endian: the file
/// header `SMF2CLIP`, a Delta Clockstamp of 0 and the DCTPQ of 96 (`0x0030_0060`,
/// M2-104 Utility status 3), the Delta Clockstamp that ends the header, Start of
/// Clip (Stream status `0x20`), a Delta Clockstamp of 0 and a MIDI 2.0 Note On,
/// the Delta Clockstamp of 96 that makes the clip a quarter long, and End of
/// Clip (Stream status `0x21`).
/// Spec: m2-116/5, m2-116/6, m2-116/7, m2-116/7.3
#[test]
fn a_clip_of_one_note_is_these_bytes() {
    let sequence = clip::SequenceData::new()
        .push(Tick::new(0), clip_note_on(60, 0xC000))
        .unwrap()
        .end_of_clip_at_least(Tick::new(96));
    let file = Clip::new(DIVISION, ConfigurationHeader::new(), sequence).unwrap();
    let expected: Vec<u8> = b"SMF2CLIP"
        .iter()
        .copied()
        .chain([0x00, 0x40, 0x00, 0x00])
        .chain([0x00, 0x30, 0x00, 0x60])
        .chain([0x00, 0x40, 0x00, 0x00])
        .chain([0xF0, 0x20, 0x00, 0x00])
        .chain([0; 12])
        .chain([0x00, 0x40, 0x00, 0x00])
        .chain([0x40, 0x90, 0x3C, 0x00, 0xC0, 0x00, 0x00, 0x00])
        .chain([0x00, 0x40, 0x00, 0x60])
        .chain([0xF0, 0x21, 0x00, 0x00])
        .chain([0; 12])
        .collect();
    assert_eq!(encoded_clip(&file), expected);
    assert_eq!(read_clip(&expected).unwrap(), file);
}

// ---- shared by the parts above ---------------------------------------------
fn sysex7(status: tutti_ump::Form, data: &[u8]) -> Ump {
    Message::SysEx7(Group::MIN, sysex7::Packet::new(status, data).unwrap()).into()
}

/// A Set Profile On (M2-101 section 7.8) as the packets it is cut into: Universal
/// SysEx `7E <device> 0D 22 <version> <source> <destination> <Profile Id>
/// <channels>`, both MUIDs Broadcast (M2-116 section 6.2). The channels bytes
/// are left out of a Version 1 message.
fn profile_payload(device: u8, version: u8, profile: [u8; 5], channels: &[u8]) -> Vec<Ump> {
    let mut payload = vec![0x7E, device, 0x0D, 0x22, version];
    payload.extend([0x7F; 8]);
    payload.extend(profile);
    payload.extend(channels);
    sysex7::Packets::from_payload(Group::MIN, sysex7::Payload::try_from(&payload[..]).unwrap())
        .collect()
}

fn set_profile_on_for(id: [u8; 5]) -> Vec<Ump> {
    profile_payload(0x7E, 2, id, &[0, 0])
}

/// The General MIDI 2 Function Block Profile (M2-118 section 3.4).
const GM2: [u8; 5] = [0x7E, 0x00, 0x00, 0x01, 0x01];
/// The MPE Profile (M2-120 section 3.2).
const MPE: [u8; 5] = [0x7E, 0x31, 0x00, 0x01, 0x01];

fn mpe_profile() -> id::Id {
    id::Id::from_bytes(MPE).unwrap()
}

/// The General MIDI 2 Function Block Profile (M2-118 Table 4).
fn gm2_function_block_profile() -> id::Id {
    id::Id::from_bytes([0x7E, 0x00, 0x00, 0x01, 0x01]).unwrap()
}

fn set_profile_on() -> Vec<Ump> {
    set_profile_on_for(GM2)
}

/// `parts` one after another.
fn concat(parts: &[&[Ump]]) -> Vec<Ump> {
    parts.concat()
}

fn program_change() -> Ump {
    Message::Midi1ChannelVoice(
        Address::from(MidiChannel::MIN),
        tutti_midi1::channel_voice::Message::ProgramChange(U7::new(5).unwrap()),
    )
    .into()
}

/// A Flex Data Set Time Signature (M2-104 section 7.5.4): the denominator
/// field is the power of two, 2 for a quarter and 3 for an eighth.
fn signature(numerator: u8, denominator: u8) -> Ump {
    Message::FlexData(
        Group::MIN,
        Data::Setup(Setup::SetTimeSignature(flex::SetTimeSignature {
            numerator,
            denominator,
            number_of_32nd_notes: 8,
        })),
    )
    .into()
}

/// 3/4 as a Flex Data Set Time Signature.
fn time_signature() -> Ump {
    signature(3, 2)
}

/// A clip whose header after the DCTPQ is `header` (each behind a DCS of 0
/// unless it is a `dcs`), then Start of Clip, a note and End of Clip.
fn with_header(header: &[Ump]) -> Vec<Ump> {
    let mut parts = vec![delta_clockstamp(0), dctpq(TPQ)];
    parts.extend_from_slice(header);
    parts.extend([
        delta_clockstamp(0),
        start(),
        delta_clockstamp(0),
        clip_note_on(60, 1),
        delta_clockstamp(10),
        clip_note_off(60),
        delta_clockstamp(0),
        end(),
    ]);
    parts
}

/// The packets of a written clip after the file header, in order.
fn packets_of(bytes: &[u8]) -> Vec<Ump> {
    let words: Vec<u32> = bytes[8..]
        .chunks(4)
        .map(|c| u32::from_be_bytes(c.try_into().unwrap()))
        .collect();
    tutti_ump::packets(&words).collect()
}
