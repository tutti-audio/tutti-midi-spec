//! One MTC Quarter Frame and the cycle of eight that states a position (M1 p.53, T-9).

use tutti_midi1::U7;
use tutti_ump::U4;
use tutti_units::Unit;

use crate::bits::Bits;

/// Which of the eight pieces of an MTC cycle a Quarter Frame carries: `0` to
/// `7`, the three bits above its nibble (M1 p.53).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(bits = 3))]
pub struct QuarterFramePiece(u8);

/// One MTC Quarter Frame (System Common `F1`, data byte `0nnn dddd`): the piece
/// of the cycle it is and the nibble of the time code it carries (M1 p.53). Eight
/// of them in a cycle state one position ([`QuarterFrameCycle`], from [`MtcTimeCode::cycle`](crate::MtcTimeCode::cycle)).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct QuarterFrame {
    /// Which piece of the cycle: `0` is the frames' low nibble, `7` the hours'
    /// high nibble over the rate code.
    pub piece: QuarterFramePiece,
    /// The four bits of time code it carries.
    pub nibble: U4,
}

impl QuarterFrame {
    /// Piece 0 with nibble 0.
    pub const FIRST: Self = Self {
        piece: QuarterFramePiece::masked(0),
        nibble: U4::masked(0),
    };

    /// The Quarter Frame a data byte `0nnn dddd` carries: every seven-bit value
    /// is one.
    #[must_use]
    pub const fn from_data(data: U7) -> Self {
        Self {
            piece: QuarterFramePiece::masked(Bits::of(data).field(4, 3)),
            nibble: U4::masked(Bits::of(data).field(0, 4)),
        }
    }

    /// The data byte of the Quarter Frame, `0nnn dddd`: the inverse of
    /// [`from_data`](Self::from_data).
    #[must_use]
    pub const fn data(self) -> U7 {
        Bits::zero()
            .with_field(4, 3, self.piece.get())
            .with_field(0, 4, self.nibble.get())
            .byte()
    }
}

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
        self.0[frame.piece.get() as usize] = frame.nibble;
        self
    }

    /// The Quarter Frame of `piece`.
    #[must_use]
    pub const fn frame(&self, piece: QuarterFramePiece) -> QuarterFrame {
        QuarterFrame {
            piece,
            nibble: self.0[piece.get() as usize],
        }
    }

    /// The eight Quarter Frames, in piece order.
    #[must_use]
    pub const fn frames(&self) -> [QuarterFrame; 8] {
        let mut frames = [QuarterFrame::FIRST; 8];
        let mut piece: u8 = 0;
        while piece < 8 {
            frames[piece as usize] = self.frame(QuarterFramePiece::masked(piece));
            piece += 1;
        }
        frames
    }
}
