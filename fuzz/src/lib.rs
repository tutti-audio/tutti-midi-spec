//! What the network MIDI targets share: a Host and a Client built over fixed figures.

use std::net::SocketAddr;
use std::time::Duration;

use tutti_network_midi::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
use tutti_network_midi::config::{EventCapacity, RepeatDelay, RetransmitRequestDelay};
use tutti_network_midi::tutti_ump::Instant;
use tutti_network_midi::ump_data::{Fec, IdleInterval, RetransmitBuffer, RetransmitRequestLimit};
use tutti_network_midi::{Client, EndpointIdentity, Host, HostConfig, SessionConfig};

fn session_config() -> SessionConfig {
    let millis = Duration::from_millis;
    SessionConfig::default()
        .fec(Some(Fec::new(2).unwrap()))
        .retransmit_buffer(Some(RetransmitBuffer::new(256).unwrap()))
        .retransmit_request_limit(Some(RetransmitRequestLimit::new(5).unwrap()))
        .idle_interval(IdleInterval::new(millis(10)).unwrap())
        .retransmit_request_delay(RetransmitRequestDelay::new(millis(10)).unwrap())
        .repeat_delay(RepeatDelay::new(millis(500)).unwrap())
}

fn identity(name: &str, id: &str) -> EndpointIdentity {
    EndpointIdentity::new(name, id).unwrap()
}

fn nonce() -> Result<CryptoNonce, CryptoNonceError> {
    Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap())
}

/// The address every UDP packet of a target comes from.
pub const PEER: &str = "127.0.0.1:50000";

/// A Host with a fixed identity, nonce and session figures.
pub fn host() -> Host {
    Host::new(
        HostConfig::new(identity("Studio", "HOST-1"), Admission::Open).session(session_config()),
        nonce as fn() -> Result<CryptoNonce, CryptoNonceError>,
    )
}

/// A Client that has begun its invitation to the Host at `host_address`.
pub fn client(host_address: SocketAddr, now: Instant) -> Client {
    let mut client = Client::new(
        identity("Laptop", "CLIENT-1"),
        Credentials::default(),
        session_config(),
        host_address,
        EventCapacity::new(4096).unwrap(),
        now,
    );
    client.connect(now);
    client
}

/// The UDP packets of `input`: each is a length byte and that many bytes.
pub fn udp_packets(input: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut rest = input;
    std::iter::from_fn(move || {
        let (&length, tail) = rest.split_first()?;
        let (udp_packet, tail) = tail.split_at(usize::from(length).min(tail.len()));
        rest = tail;
        Some(udp_packet)
    })
}
