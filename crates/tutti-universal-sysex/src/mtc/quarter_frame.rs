//! The cycle of eight Quarter Frames that states a position (M1 p.53, T-9).

use tutti_midi1::U7;
use tutti_midi1::system::{QuarterFrame, QuarterFramePiece};
use tutti_ump::U4;

/// The eight nibbles of one MTC cycle, indexed by piece (M1 p.53, T-9). A [`QuarterFrame`] of it takes its piece from the index, so a
/// frame never names a piece other than the nibble's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct QuarterFrameCycle(pub(super) [U4; 8]);

impl QuarterFrameCycle {
    /// A cycle of eight zero nibbles.
    pub const ZERO: Self = Self([U4::masked(0); 8]);

    /// The cycle with the nibble of `frame` set at its piece: the step a receiver takes
    /// for each Quarter Frame it reads.
    #[must_use]
    pub const fn with(mut self, frame: QuarterFrame) -> Self {
        self.0[frame.piece().get() as usize] = U4::masked(frame.nibble().get());
        self
    }

    /// The Quarter Frame of `piece`.
    #[must_use]
    pub const fn frame(&self, piece: QuarterFramePiece) -> QuarterFrame {
        let nibble = self.0[piece.get() as usize].get();
        QuarterFrame::from_data(U7::masked(piece.get() << 4 | nibble))
    }

    /// The eight Quarter Frames, in piece order.
    #[must_use]
    pub const fn frames(&self) -> [QuarterFrame; 8] {
        let mut frames = [QuarterFrame::from_data(U7::MIN); 8];
        let mut piece: u8 = 0;
        while piece < 8 {
            frames[piece as usize] = self.frame(QuarterFramePiece::masked(piece));
            piece += 1;
        }
        frames
    }
}
