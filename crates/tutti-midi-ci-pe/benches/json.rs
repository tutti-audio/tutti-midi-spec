//! What does reading Property Data cost on an object of many properties?
//!
//! It is timed at two sizes. The time of a reader that finds a repeated name in a set grows a
//! little faster than the size; one that compares each name with all before it takes sixteen
//! times as long for four times as many.

use std::hint::black_box;

use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use tutti_midi_ci_pe::header::Json;

/// An object of `members` properties, every name its own.
fn object(members: usize) -> Vec<u8> {
    let properties: Vec<String> = (0..members).map(|i| format!("\"p{i:06}\":1")).collect();
    format!("{{{}}}", properties.join(",")).into_bytes()
}

fn read(c: &mut Criterion) {
    let mut g = c.benchmark_group("property_data_object");
    for members in [4 << 10, 16 << 10] {
        let text = object(members);
        g.throughput(Throughput::Bytes(text.len() as u64));
        g.bench_with_input(BenchmarkId::from_parameter(members), &text, |b, text| {
            b.iter(|| Json::try_from(black_box(text.as_slice())));
        });
    }
    g.finish();
}

criterion_group!(benches, read);
criterion_main!(benches);
