//! The allocation count the docs promise: `message::Message::encode_into` into a reserved buffer
//! allocates nothing. A counting allocator counts what the thread under test allocates, so the
//! tests of this binary do not disturb one another.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use tutti_midi_ci::profile_configuration;

use tutti_midi_ci::{Muid, header::Header, message};

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

// SAFETY: every call forwards to `System` unchanged; the count is a thread-local `Cell` that
// needs no allocation to touch.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = ALLOCATIONS.try_with(|n| n.set(n.get() + 1));
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let _ = ALLOCATIONS.try_with(|n| n.set(n.get() + 1));
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// How many allocations `work` makes on this thread.
fn allocations_in<T>(work: impl FnOnce() -> T) -> (T, usize) {
    let before = ALLOCATIONS.with(Cell::get);
    let out = work();
    (out, ALLOCATIONS.with(Cell::get) - before)
}

/// The documented promise of `message::Message::encode_into`: into a collection with the room, it
/// allocates nothing.
#[test]
fn a_message_encoded_into_a_reserved_buffer_allocates_nothing() {
    let message = message::Message::ProfileConfiguration(profile_configuration::Message::Inquiry(
        profile_configuration::Inquiry {
            header: Header::new(Muid::new(0x0100_0002).unwrap()),
            destination: Muid::new(0x0100_0001).unwrap(),
        },
    ));
    let mut out = Vec::with_capacity(64);
    let ((), allocations) = allocations_in(|| message.encode_into(&mut out));
    assert_eq!(allocations, 0);
    // M2-101 §5.2.1: the preamble is 13 bytes and the inquiry adds none.
    assert_eq!(out.len(), 13);
    assert!(out.iter().all(|&b| b < 0x80));
}
