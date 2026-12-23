//! The MPE 1.1 receiver (M1-100) through its public API.

mod mpe11;
mod no_alloc;
mod state;
mod support;

/// Inert outside `assert_no_alloc`, so every test here runs as usual.
#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;
