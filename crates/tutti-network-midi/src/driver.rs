//! [`Endpoint`]: what a program that carries UDP packets does with a [`Client`] and a [`Host`]
//! alike.

use core::net::SocketAddr;

use tutti_ump::Instant;
use tutti_units::Losses;

use crate::{Arrival, Client, Host, Transmit};

/// What a program that carries UDP packets does with a [`Client`] and a [`Host`] alike.
///
/// Such a program hands each received packet to [`on_udp_packet`](Self::on_udp_packet), calls
/// [`on_timeout`](Self::on_timeout) once [`deadline`](Self::deadline) has passed, sends what
/// [`next_transmit`](Self::next_transmit) gives and reads [`next_event`](Self::next_event). To
/// end, it calls [`power_down`](Self::power_down) and goes on until [`is_idle`](Self::is_idle).
///
/// Sending MIDI is not here: a Client sends to its Host ([`Client::send`]) and a Host to a peer
/// it names ([`Host::send`]).
///
/// Each method is also a method of [`Client`] and of [`Host`].
///
/// # Examples
///
/// One function that sends what either of the two has queued:
///
/// ```
/// use tutti_network_midi::{Endpoint, Transmit};
///
/// fn flush(endpoint: &mut impl Endpoint, mut send: impl FnMut(Transmit)) {
///     while let Some(transmit) = endpoint.next_transmit() {
///         send(transmit);
///     }
/// }
/// ```
pub trait Endpoint {
    /// Handles the UDP packet `udp_packet`, received from `from` at `now`.
    fn on_udp_packet(&mut self, from: SocketAddr, udp_packet: &[u8], now: Instant);

    /// Lets time pass to `now`, for repeats and timeouts.
    fn on_timeout(&mut self, now: Instant);

    /// Returns the next UDP packet to send, or `None` if none is queued.
    fn next_transmit(&mut self) -> Option<Transmit>;

    /// Returns the oldest queued event, or `None` if none is queued.
    fn next_event(&mut self) -> Option<Arrival>;

    /// Returns what has been lost since the endpoint was made.
    fn losses(&self) -> Losses;

    /// Returns when [`on_timeout`](Self::on_timeout) next has work, or `None` if nothing is
    /// waiting.
    fn deadline(&self) -> Option<Instant>;

    /// Ends every connection with a Bye whose reason is Power Down (M2-124 section 6.16), for a
    /// device that is about to go away.
    fn power_down(&mut self, now: Instant);

    /// Returns whether there is no connection, no invitation and no unanswered Bye.
    fn is_idle(&self) -> bool;
}

impl Endpoint for Client {
    fn on_udp_packet(&mut self, from: SocketAddr, udp_packet: &[u8], now: Instant) {
        Client::on_udp_packet(self, from, udp_packet, now);
    }

    fn on_timeout(&mut self, now: Instant) {
        Client::on_timeout(self, now);
    }

    fn next_transmit(&mut self) -> Option<Transmit> {
        Client::next_transmit(self)
    }

    fn next_event(&mut self) -> Option<Arrival> {
        Client::next_event(self)
    }

    fn losses(&self) -> Losses {
        Client::losses(self)
    }

    fn deadline(&self) -> Option<Instant> {
        Client::deadline(self)
    }

    fn power_down(&mut self, now: Instant) {
        Client::power_down(self, now);
    }

    fn is_idle(&self) -> bool {
        Client::is_idle(self)
    }
}

impl Endpoint for Host {
    fn on_udp_packet(&mut self, from: SocketAddr, udp_packet: &[u8], now: Instant) {
        Host::on_udp_packet(self, from, udp_packet, now);
    }

    fn on_timeout(&mut self, now: Instant) {
        Host::on_timeout(self, now);
    }

    fn next_transmit(&mut self) -> Option<Transmit> {
        Host::next_transmit(self)
    }

    fn next_event(&mut self) -> Option<Arrival> {
        Host::next_event(self)
    }

    fn losses(&self) -> Losses {
        Host::losses(self)
    }

    fn deadline(&self) -> Option<Instant> {
        Host::deadline(self)
    }

    fn power_down(&mut self, now: Instant) {
        Host::power_down(self, now);
    }

    fn is_idle(&self) -> bool {
        Host::is_idle(self)
    }
}
