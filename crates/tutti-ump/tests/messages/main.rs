//! Messages and their fields, in four groups: the codec against the spec's words
//! and tables, the translation between MIDI 1.0 and MIDI 2.0 values, the checked
//! field and address types, and the Flex setup messages.

/// Inert outside `assert_no_alloc`, so every test here may also gate a
/// closure on allocating nothing.
#[global_allocator]
static ADDRESS: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

mod common;

// The codec: spec words and tables, round trips, reserved values.
mod by_value;
mod constructors;
mod no_alloc;
mod properties;
mod reserved;
mod spec_tables;
mod spec_words;

// MIDI 1.0 and MIDI 2.0 value translation.
mod message_type;
mod midi1_bytes;
mod midi2_translator;
mod to_midi2;
mod translation;
mod translator_no_alloc;
mod translator_properties;

// The checked fields and addresses.
mod bipolar;
mod fields;
mod normalized;
mod serde;
mod slot;
mod switch_rule;
mod value_types;
mod velocity;

// The Flex setup messages.
mod flex_meter;
mod flex_setup;

// MIDI 1.0 rules the crate states once.
mod channel_effect;
mod mono_mode;
mod note_start_end;
mod release;

// Appendix C: when a Sender owes Per-Note Management.
mod per_note_management;
