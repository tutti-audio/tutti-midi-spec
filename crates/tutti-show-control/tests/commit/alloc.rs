//! Nothing allocates after [`CommitDevice::new`].

use assert_no_alloc::assert_no_alloc;
use tutti_universal_sysex::show_control::Disposition;

use crate::rig::*;

#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

#[test]
fn an_exchange_from_standby_to_complete_allocates_nothing() {
    let mut device = device();
    let messages = [
        message(standby(1, "1")),
        message(go(2, "1")),
        message(cancel(3, "1")),
        damaged(standby(4, "1")),
    ];
    let mut outputs = 0;
    assert_no_alloc(|| {
        for round in 0..100u64 {
            let now = at(round * 10_000);
            for message in &messages {
                device.receive(message, now).unwrap();
                while let Some(output) = device.poll() {
                    outputs += 1;
                    if let tutti_show_control::CommitOutput::Ready { exchange, .. } = output {
                        device.ready(exchange, secs(5), now).unwrap();
                    }
                    if let tutti_show_control::CommitOutput::Cancel { exchange } = output {
                        device
                            .cancelled(exchange, Disposition::Completing, now)
                            .unwrap();
                        device.completed(exchange, now).unwrap();
                    }
                }
            }
            device.on_timeout(at(round * 10_000 + 9000));
            let _ = device.deadline();
            device.begin_override(now).unwrap();
            device.end_override();
        }
    });
    // Ready, STANDING_BY, Go, Cancel, CANCELLED, COMPLETE and the ABORT, each round.
    assert_eq!(outputs, 700);
}
