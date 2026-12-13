//! What the network MIDI targets share: a Host and a Client built over fixed figures.

use std::net::SocketAddr;
use std::num::{NonZeroU8, NonZeroU16, NonZeroUsize};
use std::time::Duration;

use tutti_network_midi::tutti_ump::Instant;
use tutti_network_midi::tutti_ump::stream::{EndpointName, ProductInstanceId};
use tutti_network_midi::{
    AuthFailureDelay, AuthThrottle, Client, Credentials, EndpointIdentity, EventCapacity, Fec,
    Host, HostConfig, IdleInterval, IdleIntervalLimit, Nonce, NonceError, PendingTimeout,
    PingInterval, PingTimeout, RepeatInterval, RepeatTimeout, RetransmitBuffer,
    RetransmitRequestDelay, RetransmitRequestLimit, SessionConfig,
};

fn session_config() -> SessionConfig {
    let ms = Duration::from_millis;
    SessionConfig::new(
        PingInterval::new(ms(2_000)).unwrap(),
        PingTimeout::new(ms(6_000)).unwrap(),
        RepeatTimeout::new(ms(5_000)).unwrap(),
        PendingTimeout::new(ms(60_000)).unwrap(),
        IdleIntervalLimit::new(ms(2_000)).unwrap(),
        NonZeroU16::new(256).unwrap(),
        NonZeroUsize::new(8).unwrap(),
    )
    .fec(Some(Fec::new(NonZeroU8::new(2).unwrap())))
    .retransmit(Some(RetransmitBuffer::new(NonZeroUsize::new(256).unwrap())))
    .requests(Some(RetransmitRequestLimit::new(
        NonZeroU8::new(5).unwrap(),
    )))
    .idle_interval(IdleInterval::new(ms(10)).unwrap())
    .retransmit_request_delay(RetransmitRequestDelay::new(ms(10)).unwrap())
    .repeat_interval(RepeatInterval::new(ms(500)).unwrap())
}

fn identity(name: &str, id: &str) -> EndpointIdentity {
    EndpointIdentity::new(
        EndpointName::new(name).unwrap(),
        ProductInstanceId::new(id).unwrap(),
    )
    .unwrap()
}

fn nonce() -> Result<Nonce, NonceError> {
    Ok(Nonce::new(*b"0123456789abcdef").unwrap())
}

/// The address every datagram of a target comes from.
pub const PEER: &str = "127.0.0.1:50000";

/// A Host with a fixed identity, nonce and session figures.
pub fn host() -> Host {
    Host::new(
        HostConfig::new(
            identity("Studio", "HOST-1"),
            NonZeroUsize::new(16).unwrap(),
            EventCapacity::new(NonZeroUsize::new(4096).unwrap()),
            session_config(),
            AuthThrottle::new(
                NonZeroU8::new(5).unwrap(),
                AuthFailureDelay::new(Duration::from_millis(100)).unwrap(),
            ),
        ),
        nonce as fn() -> Result<Nonce, NonceError>,
    )
}

/// A Client that has begun its invitation to the Host at `host_address`.
pub fn client(host_address: SocketAddr, now: Instant) -> Client {
    let mut client = Client::new(
        identity("Laptop", "CLIENT-1"),
        Credentials::default(),
        session_config(),
        host_address,
        EventCapacity::new(NonZeroUsize::new(4096).unwrap()),
        now,
    );
    client.connect(now);
    client
}

/// The datagrams of `input`: each is a length byte and that many bytes.
pub fn datagrams(input: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut rest = input;
    std::iter::from_fn(move || {
        let (&length, tail) = rest.split_first()?;
        let (datagram, tail) = tail.split_at(usize::from(length).min(tail.len()));
        rest = tail;
        Some(datagram)
    })
}
