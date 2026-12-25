//! A chase and its returns written a piece at a time.

use tutti_general_midi::receiver::{Piece, Pieces, Touched};
use tutti_ump::Ump;
use tutti_universal_sysex::tuning::NonRealTime;

use super::checkpoint::apply;
use super::protocol::{SEEDS, chase, dump, history, small};
use super::returns::touched;
use super::*;

/// The packets of each piece of `pieces`.
fn each(pieces: Pieces, write: impl Fn(Piece, &mut Vec<Ump>)) -> Vec<(Piece, Vec<Ump>)> {
    pieces
        .map(|piece| {
            let mut packets = Vec::new();
            write(piece, &mut packets);
            (piece, packets)
        })
        .collect()
}

fn chase_by_piece(receiver: &Receiver<u32>) -> Vec<(Piece, Vec<Ump>)> {
    each(receiver.chase_pieces(), |piece, packets| {
        receiver.chase_piece(piece, |ump| packets.push(ump));
    })
}

fn returns_by_piece(receiver: &Receiver<u32>, touched: &Touched) -> Vec<(Piece, Vec<Ump>)> {
    each(receiver.chase_return_pieces(touched), |piece, packets| {
        receiver.chase_return_piece(touched, piece, |ump| packets.push(ump));
    })
}

fn together(pieces: &[(Piece, Vec<Ump>)]) -> Vec<Ump> {
    pieces
        .iter()
        .flat_map(|(_, packets)| packets)
        .copied()
        .collect()
}

/// The tuning program each message in `packets` stores into, `None` for a message that stores
/// into none. Every message in them is whole.
fn stored(packets: &[Ump]) -> Vec<Option<(u8, u8)>> {
    let mut reader = universal::Reader::new(Group::MIN, DeviceId::DEFAULT);
    let stored = packets
        .iter()
        .filter_map(|&ump| match reader.push(ump) {
            Some(universal::Received::Message(heard)) => Some(match heard.message {
                Universal::NonRealTime(universal::NonRealTime::MidiTuningStandard(
                    NonRealTime::KeyBasedTuningDump { bank, program, .. },
                )) => Some((bank.get(), program.get())),
                Universal::NonRealTime(universal::NonRealTime::MidiTuningStandard(
                    NonRealTime::SingleNoteTuningChangeWithBank(change),
                )) => Some((change.bank.get(), change.program.get())),
                _ => None,
            }),
            _ => None,
        })
        .collect();
    assert!(!reader.is_receiving());
    stored
}

/// A Tuning piece holds at most one message, of its own program and no longer than a dump, and
/// no other piece stores into a program.
fn assert_apart(pieces: &[(Piece, Vec<Ump>)]) {
    for (piece, packets) in pieces {
        match *piece {
            Piece::Tuning { bank, program } => {
                assert!(packets.len() <= 68, "{piece:?}: {}", packets.len());
                let stored = stored(packets);
                assert!(
                    stored.is_empty() || stored == [Some((bank.get(), program.get()))],
                    "{piece:?} {stored:?}"
                );
            }
            Piece::System | Piece::Settings => {
                assert!(stored(packets).iter().all(Option::is_none), "{piece:?}");
            }
        }
    }
}

#[test]
fn the_pieces_together_are_the_whole_chase_and_returns() {
    for config in [config(), own_mode(true), two_rhythm_channels(false)].map(small) {
        for (seed, midi1) in (0..SEEDS).flat_map(|seed| [(seed, false), (seed, true)]) {
            let steps = history(seed, midi1);
            let touched = touched(&steps);
            for split in (0..=steps.len()).step_by(61) {
                let mut position = Receiver::new(Group::MIN, config);
                for (id, step) in (0..).zip(&steps[..split]) {
                    apply(&mut position, step, id);
                }
                let pieces = chase_by_piece(&position);
                assert_apart(&pieces);
                assert_eq!(together(&pieces), chase(&position));

                let pieces = returns_by_piece(&position, &touched);
                assert_apart(&pieces);
                let mut whole = Vec::new();
                position.chase_returns(&touched, |ump| whole.push(ump));
                assert_eq!(together(&pieces), whole);
            }
        }
    }
}

fn tuning(bank: u8, program: u8) -> Piece {
    Piece::Tuning {
        bank: u7(bank),
        program: u7(program),
    }
}

/// Two banks of three programs, `(0, 0)` apart.
const AFTER_FIRST: [(u8, u8); 5] = [(0, 1), (0, 2), (1, 0), (1, 1), (1, 2)];

#[test]
fn a_chase_takes_the_programs_in_order_and_program_0_where_the_system_message_leaves_it() {
    let mut rig = Rig::new(small(config()));
    let others = || AFTER_FIRST.map(|(bank, program)| tuning(bank, program));
    let after: Vec<Piece> = others()
        .into_iter()
        .chain([Piece::System, tuning(0, 0), Piece::Settings])
        .collect();
    assert_eq!(rig.receiver.chase_pieces().collect::<Vec<_>>(), after);

    // Equal temperament, which a store into program 0 of bank 0 ends: every program comes
    // first.
    rig.universal(ALL, general_midi(gm::Mode::Level2SystemOn));
    let before: Vec<Piece> = [tuning(0, 0)]
        .into_iter()
        .chain(others())
        .chain([Piece::System, Piece::Settings])
        .collect();
    assert_eq!(rig.receiver.chase_pieces().collect::<Vec<_>>(), before);
}

#[test]
fn one_piece_is_one_programs_tuning() {
    let mut rig = Rig::new(small(config()));
    rig.universal(ALL, dump(u7(1), u7(2), 5, true));
    rig.universal(ALL, dump(u7(0), u7(1), 9, false));
    let piece = |bank, program| {
        let mut packets = Vec::new();
        rig.receiver
            .chase_piece(tuning(bank, program), |ump| packets.push(ump));
        packets
    };
    // A dump with its name is 407 bytes; three keys without one are a shorter change.
    assert_eq!(piece(1, 2).len(), 68);
    assert_eq!(stored(&piece(1, 2)), [Some((1, 2))]);
    assert_eq!(piece(0, 1).len(), 4);
    assert_eq!(stored(&piece(0, 1)), [Some((0, 1))]);
    // A program as a fresh receiver has it, and one there is no room for.
    assert_eq!(piece(1, 1), []);
    assert_eq!(piece(5, 0), []);
}

#[test]
fn the_returns_have_a_piece_for_each_touched_program() {
    let rig = Rig::new(small(config()));
    let mut touched = Touched::default();
    for (bank, program) in [(1, 2), (0, 0), (9, 0)] {
        let message = dump(u7(bank), u7(program), 0, false);
        touched.record_universal(
            DeviceId::DEFAULT,
            &Addressed {
                device_id: ALL,
                message,
            },
        );
    }
    // Banks and programs are recorded apart, and bank 9 has no room.
    assert_eq!(
        rig.receiver
            .chase_return_pieces(&touched)
            .collect::<Vec<_>>(),
        [
            Piece::System,
            tuning(0, 0),
            tuning(0, 2),
            tuning(1, 0),
            tuning(1, 2),
            Piece::Settings,
        ]
    );
    let piece = |bank, program| {
        let mut packets = Vec::new();
        rig.receiver
            .chase_return_piece(&touched, tuning(bank, program), |ump| packets.push(ump));
        packets
    };
    assert_eq!(stored(&piece(1, 2)), [Some((1, 2))]);
    // Not touched.
    assert_eq!(piece(1, 1), []);
}
