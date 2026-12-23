//! What does `to_clip` cost on a lyric of many openers that nothing closes?
//!
//! Each is timed at two sizes. The time of a linear scan doubles with the size; one that starts
//! over at each opener takes four times as long.

use std::hint::black_box;

use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
use tutti_midi_file::smf::meta::{self, TextEvent, TextType};
use tutti_midi_file::smf::track::{Event, Track};
use tutti_midi_file::{Smf, Tick};

/// A file of one lyric event, `opener` repeated to `len` bytes.
fn file(opener: &str, len: usize) -> Smf {
    let lyric = meta::Event::Text(TextEvent {
        text_type: TextType::Lyric,
        bytes: opener.repeat(len / opener.len()).into_bytes().into(),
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
            let smf = file(opener, len);
            g.throughput(Throughput::Bytes(len as u64));
            g.bench_with_input(BenchmarkId::new(name, len), &smf, |b, smf| {
                b.iter(|| black_box(smf).to_clip());
            });
        }
    }
    g.finish();
}

criterion_group!(benches, lyrics);
criterion_main!(benches);
