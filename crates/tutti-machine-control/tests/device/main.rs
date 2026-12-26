//! The Controlled Device, driven with the bytes of RP-013.

mod alloc;
mod errors;
mod generator;
mod groups;
mod handshake;
mod identity;
mod motion;
mod record;
mod registers;
mod rig;
mod stored;
mod updates;

#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;
