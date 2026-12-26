//! The count of failed logins that a Host keeps across Sessions (M2-124 sections 6.7 and 6.8).

use alloc::vec::Vec;
use core::net::IpAddr;
use core::num::NonZeroU8;
use core::time::Duration;
use tutti_ump::Instant;

use crate::config::AuthThrottle;

/// The secret a login tries: the place of its user in the Host's list, or 0 for the shared
/// secret. `None` is a username the list does not have.
pub(crate) type Account = Option<usize>;

/// The failures of one address, or of all the addresses the table has no room for.
#[derive(Clone, Copy, Debug)]
struct Record {
    failures: u8,
    /// The one account every failure tried. `None` once they differ or name no user.
    account: Account,
    /// No login is checked before this.
    delayed_until: Instant,
    /// The record counts for nothing from this on.
    expires: Instant,
}

impl Record {
    fn live(&self, now: Instant) -> bool {
        now < self.expires
    }
}

/// Which logins a Host checks, and how long it delays each failure.
///
/// The count is kept by IP address. The port is left out because a sender picks a new one at no
/// cost. A UDP source address can be forged, but a login is only checked against the CryptoNonce
/// sent to that address, so guessing needs the replies: a forger that cannot read them can only
/// delay the address it names, by no more than the longest delay per failure.
///
/// The table never drops a record that has not expired, so filling it from other addresses
/// clears no count. While it is full, every address without a record shares one.
#[derive(Debug)]
pub(crate) struct LoginGuard {
    throttle: AuthThrottle,
    /// At most `throttle.tracked_peers` records; allocated once.
    peers: Vec<(IpAddr, Record)>,
    /// The record shared by the addresses that found the table full.
    others: Option<Record>,
}

impl LoginGuard {
    pub(crate) fn new(throttle: AuthThrottle) -> Self {
        Self {
            throttle,
            peers: Vec::with_capacity(usize::from(throttle.tracked_peers.get())),
            others: None,
        }
    }

    /// The failures that end an Invitation.
    pub(crate) fn max_failures(&self) -> NonZeroU8 {
        self.throttle.max_failures
    }

    fn is_full(&self, now: Instant) -> bool {
        self.peers.len() >= usize::from(self.throttle.tracked_peers.get())
            && self.peers.iter().all(|(_, record)| record.live(now))
    }

    fn position(&self, peer: IpAddr) -> Option<usize> {
        let peer = peer.to_canonical();
        self.peers.iter().position(|&(address, _)| address == peer)
    }

    /// Whether a login from `peer` must go unchecked at `now`.
    pub(crate) fn is_delayed(&self, peer: IpAddr, now: Instant) -> bool {
        let record = match self.position(peer) {
            Some(at) => Some(self.peers[at].1),
            None if self.is_full(now) => self.others,
            None => None,
        };
        record.is_some_and(|record| now < record.delayed_until)
    }

    /// Counts a failed login and returns how long its reply is delayed, with the count.
    pub(crate) fn fail(&mut self, peer: IpAddr, account: Account, now: Instant) -> (u8, Duration) {
        let at = self.position(peer);
        let previous = match at {
            Some(at) => Some(self.peers[at].1),
            None if self.is_full(now) => self.others,
            None => None,
        }
        .filter(|record| record.live(now));
        let failures = previous.map_or(1, |record| record.failures.saturating_add(1));
        let delay = self.throttle.delay(failures);
        let record = Record {
            failures,
            account: match previous {
                Some(record) if record.account != account => None,
                _ => account,
            },
            delayed_until: now + delay,
            expires: now + delay + self.throttle.forget_after.get(),
        };
        match at {
            Some(at) => self.peers[at].1 = record,
            None if self.is_full(now) => self.others = Some(record),
            None => {
                let entry = (peer.to_canonical(), record);
                if self.peers.len() < usize::from(self.throttle.tracked_peers.get()) {
                    self.peers.push(entry);
                } else if let Some(free) = self.peers.iter_mut().find(|(_, r)| !r.live(now)) {
                    *free = entry;
                }
            }
        }
        (failures, delay)
    }

    /// Clears the count of `peer` after a login to `account`, if every failure it counts tried
    /// that account. A login to one account says nothing about guesses at another, and the shared
    /// record is nobody's to clear.
    pub(crate) fn succeed(&mut self, peer: IpAddr, account: Account) {
        if let Some(at) = self.position(peer)
            && account.is_some()
            && self.peers[at].1.account == account
        {
            self.peers.swap_remove(at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AuthFailureDelay, AuthFailureLifetime};
    use core::num::NonZeroU16;

    const fn millis(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// 100 ms doubling to at most 1 s, forgotten 10 s after the delay, room for two addresses.
    fn guard() -> LoginGuard {
        LoginGuard::new(
            AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE)
                .max_delay(AuthFailureDelay::new(millis(1_000)).unwrap())
                .forget_after(AuthFailureLifetime::new(millis(10_000)).unwrap())
                .tracked_peers(NonZeroU16::new(2).unwrap()),
        )
    }

    fn ip(last: u8) -> IpAddr {
        IpAddr::from([10, 0, 0, last])
    }

    fn at(ms: u64) -> Instant {
        Instant::from_micros(ms * 1_000)
    }

    /// A full table keeps its records, so nothing another address does clears a count, and
    /// it does not grow. The addresses without a record share one delay.
    #[test]
    fn a_full_table_keeps_its_counts_and_shares_one_delay_among_the_rest() {
        let mut guard = guard();
        let room = guard.peers.capacity();
        assert_eq!(guard.fail(ip(1), Some(0), at(0)), (1, millis(100)));
        assert_eq!(guard.fail(ip(2), Some(0), at(0)), (1, millis(100)));
        for n in 0..50 {
            let (failures, _) = guard.fail(ip(100 + n), Some(0), at(u64::from(n)));
            assert_eq!(failures, n + 1, "the shared count");
        }
        assert_eq!(guard.peers.len(), 2);
        assert_eq!(guard.peers.capacity(), room);
        // An address with no record waits with the others; one with a record does not.
        assert!(guard.is_delayed(ip(3), at(500)));
        assert!(!guard.is_delayed(ip(1), at(500)));
        assert_eq!(guard.fail(ip(1), Some(0), at(500)), (2, millis(200)));
    }

    /// The shared delay stops at the longest one, so the rest are not shut out for ever, and an
    /// expired record makes room again.
    #[test]
    fn records_expire_and_free_the_table() {
        let mut guard = guard();
        guard.fail(ip(1), Some(0), at(0));
        guard.fail(ip(2), Some(0), at(0));
        for _ in 0..20 {
            guard.fail(ip(9), Some(0), at(0));
        }
        assert!(guard.is_delayed(ip(3), at(999)));
        assert!(!guard.is_delayed(ip(3), at(1_000)), "the longest delay");
        // The first two expire 100 ms + 10 s after their failure.
        assert_eq!(guard.fail(ip(3), Some(0), at(10_099)).0, 21);
        assert_eq!(guard.fail(ip(4), Some(0), at(10_100)).0, 1);
        assert_eq!(guard.peers.len(), 2);
    }

    #[test]
    fn a_count_expires_the_chosen_time_after_its_delay() {
        let mut guard = guard();
        guard.fail(ip(1), Some(0), at(0));
        assert_eq!(guard.fail(ip(1), Some(0), at(10_099)).0, 2);
        // 200 ms of delay, then 10 s.
        assert_eq!(guard.fail(ip(1), Some(0), at(20_299)).0, 1);
    }

    #[test]
    fn only_a_login_to_the_account_that_was_tried_clears_the_count() {
        let mut guard = guard();
        guard.fail(ip(1), Some(0), at(0));
        guard.succeed(ip(1), Some(1));
        assert!(guard.is_delayed(ip(1), at(0)), "another account");
        guard.succeed(ip(1), Some(0));
        assert!(!guard.is_delayed(ip(1), at(0)));
        // Guesses at account 0, then a deliberate failure and a login as account 1.
        guard.fail(ip(1), Some(0), at(0));
        guard.fail(ip(1), Some(1), at(100));
        guard.succeed(ip(1), Some(1));
        assert_eq!(guard.fail(ip(1), Some(0), at(300)).0, 3);
        // An unknown username is no account of anyone.
        guard.fail(ip(2), None, at(0));
        guard.succeed(ip(2), None);
        assert!(guard.is_delayed(ip(2), at(0)));
    }

    /// An IPv4 address and its IPv6-mapped form are one peer.
    #[test]
    fn a_mapped_address_is_its_ipv4_address() {
        let mut guard = guard();
        guard.fail(ip(1), Some(0), at(0));
        let mapped = IpAddr::V6(core::net::Ipv4Addr::new(10, 0, 0, 1).to_ipv6_mapped());
        assert!(guard.is_delayed(mapped, at(0)));
    }
}
