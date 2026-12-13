//! Streams of packets, in five groups: SysEx 7 and 8, Mixed Data Sets, Flex Data
//! text, Stream text, and the cutting of packet and byte streams.

/// Inert outside `assert_no_alloc`, so every test here may also gate a
/// closure on allocating nothing.
#[global_allocator]
static A: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

mod common;

// System Exclusive 7 and 8.
mod sysex;
mod sysex8;
mod sysex8_stream_ids;
mod sysex_assembler;
mod sysex_packets;

// Mixed Data Sets and the 128-bit no-alloc check.
mod data128_no_alloc;
mod mixed_data;

// Flex Data text.
mod flex_lyrics;
mod flex_text;
mod flex_text_assembler;

// UMP Stream text.
mod text_no_alloc;
mod text_packets;

// The UMP Endpoint: its replies, its changes and its reader.
mod endpoint_build;
mod endpoint_capabilities;
mod endpoint_no_alloc;
mod endpoint_reader;
mod endpoint_responder;
mod endpoint_serde;

// The initiating side of Endpoint Discovery, and the resend schedule it shares.
mod initiator;
mod schedule;

// Cutting packet and byte streams into messages.
mod message_spans;
mod midi1_stream;
mod packets;
