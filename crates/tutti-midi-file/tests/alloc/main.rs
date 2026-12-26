//! How the memory a conversion allocates grows with its input. A counting allocator counts the
//! bytes the thread under test asks for, so the tests of this binary do not disturb one another.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
use tutti_midi_file::smf::meta::{self, TextEvent, TextType};
use tutti_midi_file::smf::track::{Event, Track};
use tutti_midi_file::{Smf, Tick};

thread_local! {
    static BYTES: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

// SAFETY: every call forwards to `System` unchanged; the count is a thread-local `Cell` that
// needs no allocation to touch.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = BYTES.try_with(|n| n.set(n.get() + layout.size()));
        // SAFETY: the caller meets `GlobalAlloc::alloc`'s contract, which is `System`'s.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr` came from this allocator, so from `System`, with this `layout`.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let _ = BYTES.try_with(|n| n.set(n.get() + new_size));
        // SAFETY: `ptr` came from `System` with this `layout`, and the caller keeps `new_size` valid.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The bytes allocated converting a file whose one lyric event is `opener` repeated `count`
/// times.
fn allocated_converting(opener: &str, count: usize) -> usize {
    let lyric = meta::Event::Text(TextEvent {
        text_type: TextType::Lyric,
        bytes: opener.repeat(count).into_bytes().into(),
    });
    let track: Track = [(Tick::new(0), Event::Meta(lyric))].into_iter().collect();
    let smf = Smf::new(
        Division::per_quarter_note(480),
        Format::Format0(FirstTrack::new(track)),
    )
    .unwrap();
    let before = BYTES.with(Cell::get);
    let output = smf.to_clip().unwrap();
    let allocated = BYTES.with(Cell::get) - before;
    drop(output);
    allocated
}

/// A lyric of `{@` that no `}` closes is read once, not once from each `{@` in it: twice the
/// text allocates about twice the bytes, and a scan that starts over at each opener would
/// allocate four times as many for the tag names it gathers.
///
/// An unclosed `[` allocates nothing as it is scanned, so no count shows it: the `lyrics` bench
/// times it.
#[test]
fn an_unclosed_code_set_tag_allocates_in_proportion_to_the_lyric() {
    let once = allocated_converting("{@", 4096);
    let twice = allocated_converting("{@", 8192);
    assert!(twice < 3 * once, "{once} bytes, then {twice}");
}
