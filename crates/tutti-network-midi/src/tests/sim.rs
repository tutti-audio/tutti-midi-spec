//! A simulated network between a Client and a Host: UDP packets cross only when
//! the test lets them, and the test owns the clock.

use std::net::SocketAddr;
use std::num::{NonZeroU8, NonZeroU16, NonZeroUsize};
use std::time::Duration;
use tutti_ump::Instant;

use crate::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
use crate::config::{
    AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval,
    PingTimeout, RepeatDelay, RepeatTimeout, RetransmitRequestDelay,
};
use crate::udp_payload::Commands;
use crate::ump_data::{Fec, IdleInterval, RetransmitBuffer, RetransmitRequestLimit};
use crate::{Client, Command, EndpointIdentity, Event, Host, HostConfig, SessionConfig, Transmit};
use tutti_ump::Ump;
use tutti_ump::stream::{EndpointName, ProductInstanceId};

/// The session figures the tests run under: two forward error correction
/// repeats, a 256-command retransmit buffer, five Retransmit Requests per gap,
/// a Ping after two silent seconds and a Session lost after six.
pub(crate) fn session_config() -> SessionConfig {
    session_config_with(2_000, 256, 8)
}

/// The figures of [`session_config`], with the idle interval limit (ms), the out-of-order
/// window and the outstanding Pings chosen.
pub(crate) fn session_config_with(
    idle_interval_limit_ms: u64,
    out_of_order_window: u16,
    outstanding_pings: usize,
) -> SessionConfig {
    let ms = Duration::from_millis;
    SessionConfig::new(
        PingInterval::new(ms(2_000)).unwrap(),
        PingTimeout::new(ms(6_000)).unwrap(),
        RepeatTimeout::new(ms(5_000)).unwrap(),
        PendingTimeout::new(ms(60_000)).unwrap(),
        IdleIntervalLimit::new(ms(idle_interval_limit_ms)).unwrap(),
        NonZeroU16::new(out_of_order_window).unwrap(),
        NonZeroUsize::new(outstanding_pings).unwrap(),
    )
    .fec(Some(Fec::new(NonZeroU8::new(2).unwrap())))
    .retransmit_buffer(Some(RetransmitBuffer::new(NonZeroUsize::new(256).unwrap())))
    .retransmit_request_limit(Some(RetransmitRequestLimit::new(
        NonZeroU8::new(5).unwrap(),
    )))
    .idle_interval(IdleInterval::new(Duration::from_millis(10)).unwrap())
    .retransmit_request_delay(RetransmitRequestDelay::new(ms(10)).unwrap())
    .repeat_delay(RepeatDelay::new(ms(500)).unwrap())
}

/// The events a test endpoint holds for its application.
pub(crate) fn max_queued_events() -> EventCapacity {
    EventCapacity::new(NonZeroUsize::new(4096).unwrap())
}

/// A Host that accepts every Invitation, serves 16 Clients and slows a Client
/// that fails authentication from 100 ms, doubling, until the fifth failure.
pub(crate) fn host_config(identity: EndpointIdentity) -> HostConfig {
    host_config_admitting(identity, Admission::Open)
}

/// [`host_config`] with the Host admitting Clients as `admission` says.
pub(crate) fn host_config_admitting(
    identity: EndpointIdentity,
    admission: Admission,
) -> HostConfig {
    HostConfig::new(
        identity,
        admission,
        NonZeroUsize::new(16).unwrap(),
        max_queued_events(),
        session_config(),
        AuthThrottle::new(
            NonZeroU8::new(5).unwrap(),
            AuthFailureDelay::new(Duration::from_millis(100)).unwrap(),
        ),
    )
}

pub(crate) fn identity(name: &str, id: &str) -> EndpointIdentity {
    EndpointIdentity::new(
        EndpointName::new(name).unwrap(),
        ProductInstanceId::new(id).unwrap(),
    )
    .unwrap()
}

pub(crate) fn host_addr() -> SocketAddr {
    "10.0.0.1:5673".parse().unwrap()
}

pub(crate) fn client_addr() -> SocketAddr {
    "10.0.0.2:50000".parse().unwrap()
}

/// A nonce the tests know: the same every time.
pub(crate) fn fixed_nonce() -> CryptoNonce {
    CryptoNonce::new(*b"0123456789abcdef").unwrap()
}

/// The nonce source of a Host that issues [`fixed_nonce`] every time.
pub(crate) fn fixed_nonce_source() -> Result<CryptoNonce, CryptoNonceError> {
    Ok(fixed_nonce())
}

/// The type of a Host's nonce source in these tests.
pub(crate) type NonceFn = fn() -> Result<CryptoNonce, CryptoNonceError>;

/// A Host that issues [`fixed_nonce`] every time.
pub(crate) fn host_of(config: HostConfig) -> Host {
    Host::new(config, fixed_nonce_source as NonceFn)
}

pub(crate) fn note_on(note: u8) -> Ump {
    Ump::masked([0x4090_0000 | (u32::from(note) << 8), 0x8000_0000, 0, 0])
}

/// What the network does to a UDP packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Delivery {
    Deliver,
    Drop,
    Twice,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Direction {
    ClientToHost,
    HostToClient,
}

/// Decides what becomes of each UDP packet.
type DeliveryRule = Box<dyn FnMut(Direction, &[u8]) -> Delivery>;

pub(crate) struct Sim {
    pub now: Instant,
    pub host: Host,
    pub client: Client,
    /// Every UDP packet that was sent, in order, whatever became of it.
    pub log: Vec<(Direction, Vec<u8>)>,
    pub client_events: Vec<Event>,
    pub host_events: Vec<Event>,
    delivery: DeliveryRule,
}

impl Sim {
    pub(crate) fn new(host: HostConfig, credentials: Credentials, client: SessionConfig) -> Self {
        Self::with_nonces(host, credentials, client, fixed_nonce_source)
    }

    pub(crate) fn with_nonces(
        host: HostConfig,
        credentials: Credentials,
        client: SessionConfig,
        nonces: NonceFn,
    ) -> Self {
        let now = Instant::from_micros(0);
        Self {
            now,
            host: Host::new(host, nonces),
            client: Client::new(
                identity("Laptop", "CLIENT-1"),
                credentials,
                client,
                host_addr(),
                max_queued_events(),
                now,
            ),
            log: Vec::new(),
            client_events: Vec::new(),
            host_events: Vec::new(),
            delivery: Box::new(|_, _| Delivery::Deliver),
        }
    }

    pub(crate) fn open() -> Self {
        Self::new(
            host_config(identity("Studio", "HOST-1")),
            Credentials::default(),
            session_config(),
        )
    }

    pub(crate) fn set_delivery(
        &mut self,
        delivery: impl FnMut(Direction, &[u8]) -> Delivery + 'static,
    ) {
        self.delivery = Box::new(delivery);
    }

    /// Moves UDP packets both ways until none is queued, then collects events.
    pub(crate) fn flush(&mut self) {
        loop {
            let mut moved = false;
            while let Some(t) = self.client.next_transmit() {
                moved = true;
                self.cross(Direction::ClientToHost, t);
            }
            while let Some(t) = self.host.next_transmit() {
                moved = true;
                self.cross(Direction::HostToClient, t);
            }
            if !moved {
                break;
            }
        }
        while let Some(e) = self.client.next_event() {
            self.client_events.push(e);
        }
        while let Some(e) = self.host.next_event() {
            self.host_events.push(e);
        }
    }

    fn cross(&mut self, dir: Direction, t: Transmit) {
        self.log.push((dir, t.udp_packet.clone()));
        let copies = match (self.delivery)(dir, &t.udp_packet) {
            Delivery::Deliver => 1,
            Delivery::Drop => 0,
            Delivery::Twice => 2,
        };
        for _ in 0..copies {
            match dir {
                Direction::ClientToHost => {
                    self.host
                        .on_udp_packet(client_addr(), &t.udp_packet, self.now);
                }
                Direction::HostToClient => {
                    self.client
                        .on_udp_packet(host_addr(), &t.udp_packet, self.now);
                }
            }
        }
    }

    /// Advances the clock to `by` later, running both endpoints' timeouts at
    /// each deadline on the way, so no due work is skipped.
    pub(crate) fn advance(&mut self, by: Duration) {
        let end = self.now + by;
        for _ in 0..1_000_000 {
            let next = [self.client.deadline(), self.host.deadline()]
                .into_iter()
                .flatten()
                .min()
                .filter(|&t| t <= end);
            let Some(at) = next else { break };
            self.now = at.max(self.now);
            self.client.on_timeout(self.now);
            self.host.on_timeout(self.now);
            self.flush();
        }
        assert!(self.now <= end, "advance ran away");
        self.now = end;
    }

    pub(crate) fn connect(&mut self) {
        self.client.connect(self.now);
        self.flush();
    }

    /// The commands of every logged UDP packet in one direction.
    pub(crate) fn commands(&self, dir: Direction) -> Vec<Command> {
        self.log
            .iter()
            .filter(|(d, _)| *d == dir)
            .flat_map(|(_, bytes)| Commands::new(bytes).unwrap().map(|c| c.unwrap()))
            .collect()
    }

    /// The UMPs a side received, in order.
    pub(crate) fn umps(events: &[Event]) -> Vec<Ump> {
        events
            .iter()
            .filter_map(|e| match e {
                Event::Ump { packet, .. } => Some(*packet),
                _ => None,
            })
            .collect()
    }
}
