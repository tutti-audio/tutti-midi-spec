//! `MetricalView::to_clip`: a Standard MIDI File as a MIDI 2.0 Clip File, each
//! mapping checked against figures written out from the specifications (SMF
//! 1.0 section 3.3 for the meta events, M2-116 section 3.3, 7.1.1, 7.1.2 and
//! Appendix B for what replaces them, M2-104 section 7.5 for the Flex fields).
//!
//! The round trip (`the_clip_round_trips_through_its_bytes`) is a property of
//! the codec the conversion feeds; it is pinned by the clip codec's own
//! tests in `clip_model.rs`, and here it checks that the Flex and SysEx7
//! packets the conversion makes survive them.

use crate::common::{self, note, shared, track};
use crate::common::{encoded_clip, read_bytes, read_clip};
use crate::support::{Division, RawEvent, build_smf};
use core::num::NonZeroU8;
use tutti_midi_file::{
    ClipFile, DropReason, Layout, Lead, LeadTrack, LyricChange, Meta, MicrosPerQuarter,
    OtherMetaKind, SmfDivision, SmfEvent, SmfPart, SmpteFractionalFrames, SmpteOffset,
    StandardMidiFile, TextKind, Tick, Track,
};
use tutti_music::{SmpteFrameRate, SmpteTimecode};
use tutti_ump::flex;
use tutti_ump::flex::{
    BarAccents, Data, KeySignature, Letter, Metronome, SetTempo, SetTimeSignature, Setup,
    SharpsFlats,
};

use tutti_midi1::MidiChannel;
use tutti_midi1::sysex::ManufacturerId;
use tutti_ump::reserved::Field;
use tutti_ump::stream::Stream;
use tutti_ump::sysex7::Form;
use tutti_ump::unicode::BoundedTextError;
use tutti_ump::utility::{DeltaClockstamp, Utility};
use tutti_ump::{Message, MidiGroup, Ump, packets};
use tutti_units::{Beat, Seconds};

mod grid;
mod mapping;
mod reported;

const TPQ: u16 = 480;
const SMF_DIVISION: SmfDivision = SmfDivision::per_quarter(TPQ);

fn meta(m: Meta) -> SmfEvent {
    SmfEvent::Meta(m)
}

fn text(kind: TextKind, s: &str) -> SmfEvent {
    meta(Meta::text(kind, s))
}

fn flex(f: Data) -> Ump {
    Message::FlexData(MidiGroup::MIN, f).into()
}

fn format0(events: Vec<(u64, SmfEvent)>) -> StandardMidiFile {
    crate::common::format0(SMF_DIVISION, track(events)).unwrap()
}

fn format0_track(track: Track) -> StandardMidiFile {
    crate::common::format0(SMF_DIVISION, track).unwrap()
}

fn format0_lead(lead: LeadTrack) -> StandardMidiFile {
    StandardMidiFile::new(SMF_DIVISION, Layout::Format0(lead)).unwrap()
}

/// The packet of an SMF event that is a message.
fn packet(event: SmfEvent) -> Ump {
    match event {
        SmfEvent::Channel { channel, message } => Ump::from(Message::midi1(channel, message)),
        _ => unreachable!("the event is a channel message"),
    }
}

/// The message of a clip packet, `None` for one no definition covers.
fn message(ump: &Ump) -> Option<Message> {
    ump.decode().ok()
}

fn events_of(file: &ClipFile) -> &[(Tick, Ump)] {
    file.sequence().events()
}

const DEFAULT_TEMPO: SetTempo = SetTempo::new(50_000_000);

fn signature_events(n: u8, d: u8, bb: u8, cc: u8) -> [Ump; 2] {
    [
        flex(Data::Setup(Setup::SetTimeSignature(SetTimeSignature {
            numerator: n,
            denominator: d,
            thirty_seconds: bb,
        }))),
        // M2-104 section 7.5.5: an undivided bar's Bar Accent Part 1 is
        // the number of beats in the bar, the other two zero; a
        // Subdivision Clicks value of 0 means none.
        flex(Data::Setup(Setup::SetMetronome(Metronome {
            clocks_per_click: cc,
            accents: BarAccents::Undivided(NonZeroU8::new(n).unwrap()),
            subdivision_1: 0,
            subdivision_2: 0,
        }))),
    ]
}

/// The Flex text of each packet, with its place in the message.
fn flex_texts(file: &ClipFile) -> Vec<(flex::Status, Form, Vec<u8>)> {
    events_of(file)
        .iter()
        .filter_map(|(_, e)| match message(e) {
            Some(Message::FlexData(_, data)) => {
                data.text().map(|p| (p.status, p.form, p.bytes.to_vec()))
            }
            _ => None,
        })
        .collect()
}
