//! Segmentation (RP-013 p.5, COMMAND SEGMENT p.40, RESPONSE SEGMENT p.73): a
//! string of commands or fields longer than one message goes out as
//! [`Segment`]s, and arrives through an [`Reassembler`].

use core::fmt;
use core::marker::PhantomData;

use tutti_midi1::U7;

use super::command::Command;
use super::command_string::Commands;
use super::field::{InformationField, Segment, SegmentCount, SegmentPlace};
use super::values::{SEGMENT_BYTES, SegmentBytes};
use super::{BytesError, Item};

/// The most segments a string has: the identification byte counts down from 63.
pub const MAX_SEGMENTS: usize = 64;

/// The longest string that goes in segments.
pub const MAX_SEGMENTED: usize = MAX_SEGMENTS * SEGMENT_BYTES;

/// The segments of one string, first to last: each [`Segment`] names its
/// place and how many segments follow it.
///
/// ```
/// use tutti_universal_sysex::Recipient;
/// use tutti_midi1::U7;
/// use tutti_universal_sysex::machine_control::{Command, Segments, Sequence};
///
/// // 100 bytes of PLAY: 45, 45 and 10 of them, counting down from 2.
/// let string = [U7::new(0x02).unwrap(); 100];
/// let mut ids = Vec::new();
/// for segment in Segments::new(&string).unwrap() {
///     let mut commands = Sequence::<Command>::new();
///     commands.push(&Command::CommandSegment(segment)).unwrap();
///     ids.push(commands.payload(Recipient::AllCall).as_bytes()[5]);
/// }
/// assert_eq!(ids, [0x42, 0x01, 0x00]);
/// ```
///
/// Specification: RP-013 section "Segmentation" (p.5).
#[derive(Clone, Debug)]
pub struct Segments<'a> {
    rest: &'a [U7],
    /// The segments still to yield, this one included.
    left: usize,
    first: bool,
}

impl<'a> Segments<'a> {
    /// The segments of `string`: [`SEGMENT_BYTES`] bytes each, the last
    /// holding the rest. An empty string has none.
    ///
    /// # Errors
    ///
    /// [`BytesError::TooLong`] for a string over [`MAX_SEGMENTED`] bytes.
    pub fn new(string: &'a [U7]) -> Result<Self, BytesError> {
        if string.len() > MAX_SEGMENTED {
            return Err(BytesError::TooLong { max: MAX_SEGMENTED });
        }
        Ok(Self {
            rest: string,
            left: string.len().div_ceil(SEGMENT_BYTES),
            first: true,
        })
    }
}

impl Iterator for Segments<'_> {
    type Item = Segment;

    fn next(&mut self) -> Option<Segment> {
        if self.left == 0 {
            return None;
        }
        let (now, rest) = self.rest.split_at(self.rest.len().min(SEGMENT_BYTES));
        self.rest = rest;
        self.left -= 1;
        let place = if core::mem::take(&mut self.first) {
            SegmentPlace::First
        } else {
            SegmentPlace::Later
        };
        // `new` checked the string: at most 63 segments follow and every
        // segment's bytes are short, so each step is `Some`; a
        // string that were not would end the iterator here.
        let remaining = SegmentCount::new(u8::try_from(self.left).ok()?)?;
        let bytes = SegmentBytes::new(now)?;
        Some(Segment::new(place, remaining, bytes))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.left, Some(self.left))
    }
}

impl ExactSizeIterator for Segments<'_> {}

impl core::iter::FusedIterator for Segments<'_> {}

/// Why a segment did not belong to the string in progress (RP-013 p.40 c and
/// d, the "Segmentation Error" of COMMAND ERROR,
/// [`ErrorKind::Segmentation`](super::ErrorKind::Segmentation)), or why a
/// finished string is not commands. The string in progress is cancelled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum SegmentError {
    /// A later segment came with no first one before it.
    #[error("a later segment arrived with no first segment")]
    MissingFirst,
    /// A first segment came while a string was in progress. The string is
    /// cancelled and the segment is not taken in: [`push`](Reassembler::push)
    /// it again to start its string.
    #[error("a first segment arrived inside a string")]
    FirstInsideString,
    /// A later segment's count is not the one that follows the last.
    #[error("segment {} arrived where {} was due", got.get(), expected.get())]
    OutOfOrder {
        /// The count the next segment had to carry.
        expected: SegmentCount,
        /// The count it carried.
        got: SegmentCount,
    },
    /// The string of fields is complete but is not a whole number of well-formed
    /// fields. A string of commands says which are in error instead
    /// ([`Commands`]).
    #[error("the segments do not make a whole number of well-formed items")]
    Malformed,
}

/// A string of `T` kept as its bytes: the whole of a reassembled message,
/// validated, longer than one message holds. [`iter`](Self::iter) cannot fail.
///
/// Specification: RP-013 section "Segmentation" (p.5).
pub struct Text<'a, T> {
    bytes: &'a [U7],
    item: PhantomData<fn() -> T>,
}

impl<T> Clone for Text<'_, T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Text<'_, T> {}

impl<T> fmt::Debug for Text<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Text")
            .field("len", &self.bytes.len())
            .finish()
    }
}

impl<'a, T: Item> Text<'a, T> {
    /// `bytes` as a string of `T`, or `None` when it is not a whole number of
    /// well-formed items.
    #[must_use]
    pub fn new(bytes: &'a [U7]) -> Option<Self> {
        let mut rest = bytemuck::cast_slice(bytes);
        while !rest.is_empty() {
            T::parse(&mut rest).ok()?;
        }
        Some(Self {
            bytes,
            item: PhantomData,
        })
    }

    /// The items, in order.
    #[must_use]
    pub fn iter(&self) -> super::Items<'a, T> {
        super::Items::over(bytemuck::cast_slice(self.bytes))
    }

    /// The data bytes.
    #[must_use]
    pub const fn as_slice(&self) -> &'a [U7] {
        self.bytes
    }
}

impl<'a, T: Item> IntoIterator for Text<'a, T> {
    type Item = T;
    type IntoIter = super::Items<'a, T>;

    fn into_iter(self) -> super::Items<'a, T> {
        self.iter()
    }
}

/// Puts the segments of a string back together (RP-013 p.40).
///
/// A segment is taken in only when it is the first, or the one the last
/// leaves due: its count is one below the last's. The last (count `0`)
/// completes the string, which comes back as its [`Commands`] or as a [`Text`]
/// of fields and is valid until the next call. Any segment that does not belong cancels the
/// string in progress, as does [`cancel`](Self::cancel), which a message that
/// is not a segment calls. A reassembler holds the longest string inline
/// and allocates nothing.
///
/// ```
/// use tutti_universal_sysex::machine_control::{Command, Reassembler, Segments};
/// use tutti_midi1::U7;
///
/// let string = [U7::new(0x02).unwrap(); 100]; // a hundred PLAYs
/// let mut reassembler = Reassembler::<Command>::new();
/// let mut done = None;
/// for segment in Segments::new(&string).unwrap() {
///     done = reassembler.push(segment).unwrap().map(|commands| commands.count());
/// }
/// assert_eq!(done, Some(100));
/// ```
#[derive(Debug)]
pub struct Reassembler<T> {
    /// The string so far: `len` bytes of room for [`MAX_SEGMENTED`], which a string of
    /// at most [`MAX_SEGMENTS`] segments of at most [`SEGMENT_BYTES`] bytes fills at
    /// most.
    bytes: [U7; MAX_SEGMENTED],
    len: usize,
    /// The count the next later segment must carry, while a string is in progress.
    due: Option<SegmentCount>,
    item: PhantomData<fn() -> T>,
}

impl<T: Item> Default for Reassembler<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Item> Reassembler<T> {
    /// A reassembler with no string in progress.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            bytes: [U7::MIN; MAX_SEGMENTED],
            len: 0,
            due: None,
            item: PhantomData,
        }
    }

    /// Whether a string is in progress.
    #[must_use]
    pub fn is_in_progress(&self) -> bool {
        self.due.is_some()
    }

    /// Drops the string in progress, if any.
    pub fn cancel(&mut self) {
        self.due = None;
        self.len = 0;
    }

    /// Takes in `segment` and says whether it was the last.
    fn take_in(&mut self, segment: Segment) -> Result<bool, SegmentError> {
        let wrong = match (segment.place(), self.due) {
            (SegmentPlace::First, None) => None,
            (SegmentPlace::First, Some(_)) => Some(SegmentError::FirstInsideString),
            (SegmentPlace::Later, None) => Some(SegmentError::MissingFirst),
            (SegmentPlace::Later, Some(expected)) if segment.remaining() != expected => {
                Some(SegmentError::OutOfOrder {
                    expected,
                    got: segment.remaining(),
                })
            }
            (SegmentPlace::Later, Some(_)) => None,
        };
        if let Some(error) = wrong {
            self.cancel();
            return Err(error);
        }
        if segment.place() == SegmentPlace::First {
            self.len = 0;
        }
        // At most `MAX_SEGMENTS` segments are taken in: the first leaves due a count of
        // at most 63, each later one the count below it.
        let segment_bytes = segment.bytes().as_slice();
        let end = self.len + segment_bytes.len();
        self.bytes[self.len..end].copy_from_slice(segment_bytes);
        self.len = end;
        if let Some(due) = segment.remaining().get().checked_sub(1) {
            self.due = SegmentCount::new(due);
            return Ok(false);
        }
        self.due = None;
        Ok(true)
    }
}

impl Reassembler<Command> {
    /// Takes in `segment`: `Ok(None)` while the string is incomplete, and with the
    /// last the string's commands and errors, which are those of the one message
    /// it stands for (RP-013 p.40).
    ///
    /// # Errors
    ///
    /// [`SegmentError`] when the segment does not belong; the string in progress
    /// is cancelled.
    pub fn push(&mut self, segment: Segment) -> Result<Option<Commands<'_>>, SegmentError> {
        let last = self.take_in(segment)?;
        Ok(last.then(|| Commands::over(bytemuck::cast_slice(&self.bytes[..self.len]))))
    }
}

impl Reassembler<InformationField> {
    /// Takes in `segment`: `Ok(None)` while the string is incomplete, and the
    /// string with the last.
    ///
    /// # Errors
    ///
    /// [`SegmentError`] when the segment does not belong, or the finished
    /// string is not whole; the string in progress is cancelled.
    pub fn push(
        &mut self,
        segment: Segment,
    ) -> Result<Option<Text<'_, InformationField>>, SegmentError> {
        if !self.take_in(segment)? {
            return Ok(None);
        }
        let string = Text::new(&self.bytes[..self.len]);
        if string.is_none() {
            self.len = 0;
            return Err(SegmentError::Malformed);
        }
        Ok(string)
    }
}
