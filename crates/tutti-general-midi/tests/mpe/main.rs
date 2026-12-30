//! The General MIDI 2 receiver with MPE zones (`tutti_general_midi::mpe`), through its public
//! API, fed MIDI 1.0 as a wire would. Note ids count up from 1 in the order the notes are
//! struck, and channels are given by their MIDI numbers less one: the Lower Zone's Manager
//! Channel is 0.
//!
//! Inert outside `assert_no_alloc`, so every test but the allocation ones runs as usual.

mod chase;
mod expression;
mod join;
mod left_elsewhere;
mod manager;
mod no_alloc;
mod notes;
mod rebuild;
mod replay;
mod routed;
mod rules;
mod stopped;
mod support;
mod table;
mod ump;
mod zones;

#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;
