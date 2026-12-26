//! A chase and its returns in pieces, for a player that has not the time to write them whole in
//! one call.

use tutti_midi_set::Set;
use tutti_universal_sysex::tuning::Capacity;

use super::touched::Number;
use super::*;

/// One part of a [`Receiver::chase`] or of its returns, written on its own with
/// [`Receiver::chase_piece`] or [`Receiver::chase_return_piece`].
///
/// A *chase* is the set of messages that brings another device up to date.
///
/// # Examples
///
/// ```
/// use tutti_general_midi::receiver::Piece;
///
/// let piece = Piece::Tuning { bank: tutti_midi1::U7::MIN, program: tutti_midi1::U7::MIN };
/// assert_ne!(piece, Piece::System);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Piece {
    /// The start: in a chase the General MIDI System message. In the returns, GM System Off, the reverb
    /// and chorus settings and the Master settings.
    System,
    /// One tuning program: at most the 68 system packets of a Key-Based Tuning Dump (`08 04`), or none
    /// if there is nothing to write.
    Tuning {
        /// Its tuning bank.
        bank: U7,
        /// Its tuning program.
        program: U7,
    },
    /// The rest: in a chase, everything after the System message and tuning programs; in the returns,
    /// the Scale/Octave offsets and the channels.
    Settings,
}

/// The pieces of one chase or one return, in order.
///
/// [`Receiver::chase_pieces`] and [`Receiver::chase_return_pieces`] make it. It borrows nothing, so
/// you can keep it between calls.
#[derive(Clone, Debug)]
pub struct Pieces {
    first: Option<Piece>,
    /// The tuning programs yet to come, each as its bank times `per_bank` plus its program.
    programs: core::ops::Range<u32>,
    per_bank: u32,
    /// The banks and the programs that are of the returns; a chase takes every one.
    only: Option<(Set<Number>, Set<Number>)>,
    last: [Option<Piece>; 3],
}

impl Pieces {
    /// The pieces of a chase. Program 0 of bank 0 comes with the others only when
    /// `store_first`, and else after the System message.
    pub(super) fn of_chase(capacity: Capacity, store_first: bool) -> Self {
        let again = (!store_first).then_some(Piece::Tuning {
            bank: U7::MIN,
            program: U7::MIN,
        });
        Self {
            first: None,
            programs: u32::from(!store_first)..every_program(capacity),
            per_bank: u32::from(capacity.programs().get()),
            only: None,
            last: [Some(Piece::System), again, Some(Piece::Settings)],
        }
    }

    /// The pieces that return the programs of `banks` and `programs`.
    pub(super) fn of_returns(
        capacity: Capacity,
        banks: Set<Number>,
        programs: Set<Number>,
    ) -> Self {
        Self {
            first: Some(Piece::System),
            programs: 0..every_program(capacity),
            per_bank: u32::from(capacity.programs().get()),
            only: Some((banks, programs)),
            last: [Some(Piece::Settings), None, None],
        }
    }
}

/// The number of tuning programs a receiver with room for `capacity` keeps.
fn every_program(capacity: Capacity) -> u32 {
    u32::from(capacity.banks().get()) * u32::from(capacity.programs().get())
}

impl Iterator for Pieces {
    type Item = Piece;

    fn next(&mut self) -> Option<Piece> {
        if let Some(piece) = self.first.take() {
            return Some(piece);
        }
        for index in &mut self.programs {
            let number = |number: u32| u8::try_from(number).ok().and_then(U7::new);
            let (Some(bank), Some(program)) =
                (number(index / self.per_bank), number(index % self.per_bank))
            else {
                continue;
            };
            if self.only.is_none_or(|(banks, programs)| {
                banks.contains(Number(bank.get())) && programs.contains(Number(program.get()))
            }) {
                return Some(Piece::Tuning { bank, program });
            }
        }
        self.last.iter_mut().find_map(Option::take)
    }
}
