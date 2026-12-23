//! What does `to_clip` cost on a lyric of many openers that nothing closes, or of many Ruby
//! parts after many spaces?
//!
//! Each is timed at two sizes. The time of a linear scan doubles with the size; one that starts
//! over at each opener takes four times as long.

use std::hint::black_box;

use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
use tutti_midi_file::smf::meta::{self, TextEvent, TextType};
use tutti_midi_file::smf::track::{Event, Track};
use tutti_midi_file::{Smf, Tick};

/// `opener` repeated to `len` bytes.
fn repeated(opener: &str, len: usize) -> String {
    opener.repeat(len / opener.len())
}

/// A file of one lyric event, `text`.
fn file(text: String) -> Smf {
    let lyric = meta::Event::Text(TextEvent {
        text_type: TextType::Lyric,
        bytes: text.into_bytes().into(),
    });
    let track: Track = [(Tick::new(0), Event::Meta(lyric))].into_iter().collect();
    Smf::new(
        Division::per_quarter_note(480),
        Format::Format0(FirstTrack::new(track)),
    )
    .expect("one lyric event makes a file")
}

fn lyrics(c: &mut Criterion) {
    let mut g = c.benchmark_group("to_clip_unclosed");
    for (name, opener) in [("code_set", "{@"), ("ruby", "[")] {
        for len in [16 << 10, 64 << 10] {
            let smf = file(repeated(opener, len));
            g.throughput(Throughput::Bytes(len as u64));
            g.bench_with_input(BenchmarkId::new(name, len), &smf, |b, smf| {
                b.iter(|| black_box(smf).to_clip());
            });
        }
    }
    g.finish();

    // Half spaces, then Ruby parts: each part asks whether any text came before it.
    let mut g = c.benchmark_group("to_clip_ruby_after_spaces");
    for len in [16 << 10, 64 << 10] {
        let smf = file(repeated(" ", len / 2) + &repeated("[x]", len / 2));
        g.throughput(Throughput::Bytes(len as u64));
        g.bench_with_input(BenchmarkId::from_parameter(len), &smf, |b, smf| {
            b.iter(|| black_box(smf).to_clip());
        });
    }
    g.finish();
}

criterion_group!(benches, lyrics);
criterion_main!(benches);
