//! Network MIDI 2.0 (M2-124): the wire format, the session machines over a
//! simulated network and discovery. The driver over real sockets is `tutti-midi-network-udp`'s.

mod auth;
mod discovery;
mod props;
mod roles;
mod sessions;
mod sim;
mod wire;
