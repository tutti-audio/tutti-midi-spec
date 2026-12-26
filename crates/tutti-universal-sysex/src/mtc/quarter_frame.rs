//! [`QuarterFrameCycle`], the eight Quarter Frames that send one position (M1 p.53, T-9).

use tutti_midi1::U7;
use tutti_midi1::data_types::U4;
use tutti_midi1::system::{MessageType, QuarterFrame};

/// The eight pieces of a position sent while the tape rolls.
///
/// Each [`QuarterFrame`] message carries four bits of the position, and says which of the eight
/// pieces it is. A receiver collects them one by one.
///
/// # Examples
///
/// Collect the eight frames of a position, and read it back:
///
/// ```
/// use tutti_universal_sysex::mtc::{QuarterFrameCycle, Rate, TimeCode};
///
/// let position = TimeCode::from_frame_count(1234, Rate::Fps25);
/// let mut received = QuarterFrameCycle::ZERO;
/// for frame in position.quarter_frames().frames() {
///     received = received.with(frame);
/// }
/// assert_eq!(TimeCode::from_cycle(received), Some(position));
/// let third = received.frames()[3];
/// assert_eq!(received.frame(third.message_type()), third);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct QuarterFrameCycle(pub(super) [U4; 8]);

impl QuarterFrameCycle {
    /// A cycle with every piece zero.
    pub const ZERO: Self = Self([U4::masked(0); 8]);

    /// Returns the cycle with the four bits of `frame` put in its piece.
    ///
    /// Call it for each Quarter Frame you receive. See [the type's example](Self#examples).
    #[must_use]
    pub const fn with(mut self, frame: QuarterFrame) -> Self {
        self.0[frame.message_type().get() as usize] = frame.nibble();
        self
    }

    /// Returns the Quarter Frame of `piece`.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn frame(&self, piece: MessageType) -> QuarterFrame {
        QuarterFrame::new(piece, self.0[piece.get() as usize])
    }

    /// Returns the eight Quarter Frames, in piece order.
    #[must_use]
    pub const fn frames(&self) -> [QuarterFrame; 8] {
        let mut frames = [QuarterFrame::from_data(U7::MIN); 8];
        let mut piece: u8 = 0;
        while piece < 8 {
            frames[piece as usize] = self.frame(MessageType::masked(piece));
            piece += 1;
        }
        frames
    }
}
