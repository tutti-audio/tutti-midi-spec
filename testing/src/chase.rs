//! Compares the chases of two receivers that read the same stream.

use tutti_ump::midi2::ChannelVoice;
use tutti_ump::{Message, Ump};

/// Asserts that `rebuilt` is the chase `history` with only Control Changes more, each in its
/// place among the others: the chase of a receiver whose record says more than another's, at
/// values the test compares apart.
///
/// # Panics
///
/// If `rebuilt` lacks a message of `history`, has one out of order, or has more than a Control
/// Change.
pub fn assert_only_controllers_added(history: &[Ump], rebuilt: &[Ump], what: &str) {
    let mut written = history.iter().peekable();
    for packet in rebuilt {
        if written.next_if_eq(&packet).is_none() {
            assert!(
                matches!(
                    packet.decode(),
                    Ok(Message::Midi2ChannelVoice(
                        _,
                        ChannelVoice::ControlChange { .. }
                    ))
                ),
                "{what}: more than a controller: {packet:?}"
            );
        }
    }
    assert_eq!(
        written.next(),
        None,
        "{what}: the rebuilt chase lacks a message"
    );
}
