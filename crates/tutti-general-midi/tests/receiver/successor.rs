//! A fresh receiver given a chase and the parser state of the MIDI 1.0 input reads what follows
//! as the one that read everything does, over seeded streams in either Protocol.

use super::checkpoint::{apply, end_notes};
use super::protocol::{SEEDS, chase, feed, history, small};
use super::*;

/// A successor given the chase and the parser state at a split reads what follows as the one
/// that read everything does: their chases agree packet for packet afterwards.
fn a_successor_reads_on(midi1: bool) {
    for seed in 0..SEEDS {
        let steps = history(seed, midi1);
        // A step's id is its place, so every id is below the count.
        let ids = u32::try_from(steps.len()).unwrap();
        for split in (40..steps.len() - 60).step_by(37) {
            let mut full = {
                let mut full = Receiver::new(Group::MIN, small(config()));
                for (id, step) in (0..).zip(&steps[..split]) {
                    apply(&mut full, step, id);
                }
                full
            };
            end_notes(&mut full, ids);
            let mut successor = Receiver::new(Group::MIN, small(config()));
            feed(&mut successor, &chase(&full), midi1);
            successor.restore_parser_state(&full.parser_state());
            for (id, step) in (0..).zip(&steps).skip(split).take(60) {
                apply(&mut successor, step, id);
                apply(&mut full, step, id);
            }
            end_notes(&mut successor, ids);
            end_notes(&mut full, ids);
            assert_eq!(
                chase(&successor),
                chase(&full),
                "MIDI 1.0 {midi1}, seed {seed}, at {split}"
            );
        }
    }
}

#[test]
fn a_successor_with_the_parser_state_reads_on_in_midi2() {
    a_successor_reads_on(false);
}

#[test]
fn a_successor_with_the_parser_state_reads_on_in_midi1() {
    a_successor_reads_on(true);
}
