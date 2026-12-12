//! Messages and their fields, in four groups: the codec against the spec's words
//! and tables, the translation between MIDI 1.0 and MIDI 2.0 values, the checked
//! field and address types, and the Flex setup messages.

/// Inert outside `assert_no_alloc`, so every test here may also gate a
/// closure on allocating nothing.
#[global_allocator]
static A: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

mod common;

// The codec: spec words and tables, round trips, reserved values.
mod by_value;
mod constructors;
mod no_alloc;
mod note_key_event;
mod properties;
mod reserved;
mod spec_tables;
mod spec_words;

// MIDI 1.0 and MIDI 2.0 value translation.
mod translation;

// The checked fields and addresses.
mod bipolar;
mod fields;
mod normalized;
mod note_number_pitch;
mod note_velocity;
mod serde;
mod value_types;

// The Flex setup messages.
mod flex_meter;
mod flex_setup;
