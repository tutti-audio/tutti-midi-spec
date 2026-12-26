//! Segmentation (RP-013 p.5, COMMAND SEGMENT p.40, RESPONSE SEGMENT p.73): a string of commands or
//! fields longer than one message goes out as [`Segment`]s and is joined again by a
//! [`Reassembler`].

use core::fmt;
use core::marker::PhantomData;

use tutti_midi1::U7;

use super::command::Command;
use super::command_string::Commands;
use super::field::{InformationField, Segment, SegmentCount, SegmentPlace};
use super::values::{SEGMENT_BYTES, SegmentBytes};
use super::{BytesError, Item};

/// The most segments a string has: the count in each segment counts down from 63.
pub const MAX_SEGMENTS: usize = 64;

/// The most bytes of a string that goes in segments.
pub const MAX_SEGMENTED: usize = MAX_SEGMENTS * SEGMENT_BYTES;

/// An iterator that cuts a long string of command or field bytes into [`Segment`]s.
///
/// One message holds only 48 bytes. Each segment says whether it is the first and how many follow.
///
/// # Examples
///
/// A hundred bytes of PLAY become three messages, of 45, 45 and 10 bytes:
///
/// ```
/// use tutti_universal_sysex::Recipient;
/// use tutti_midi1::U7;
/// use tutti_universal_sysex::machine_control::{Command, Segments, Sequence};
///
/// let string = [U7::new(0x02).unwrap(); 100];
/// let mut ids = Vec::new();
/// for segment in Segments::new(&string).unwrap() {
///     let mut commands = Sequence::<Command>::new();
///     commands.push(&Command::CommandSegment(segment)).unwrap();
///     ids.push(commands.payload(Recipient::AllCall).as_bytes()[5]);
/// }
/// // Bit 6 marks the first. The rest of each byte counts down.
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
    /// Creates the segments of `string`: [`SEGMENT_BYTES`] bytes each, the last holding the rest.
    ///
    /// An empty string has none.
    ///
    /// # Errors
    ///
    /// Returns [`BytesError::TooLong`] if `string` is longer than [`MAX_SEGMENTED`] bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::{BytesError, MAX_SEGMENTED, Segments};
    /// use tutti_midi1::U7;
    ///
    /// assert_eq!(Segments::new(&[U7::MIN; 46]).unwrap().len(), 2);
    /// assert_eq!(Segments::new(&[]).unwrap().len(), 0);
    /// let too_long = [U7::MIN; MAX_SEGMENTED + 1];
    /// assert_eq!(
    ///     Segments::new(&too_long).unwrap_err(),
    ///     BytesError::TooLong { max: MAX_SEGMENTED },
    /// );
    /// ```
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

/// Why a segment does not fit the string being joined, or why the finished string is not valid.
///
/// The string in progress is cancelled. A segment that does not fit is the "Segmentation Error" of
/// COMMAND ERROR, [`ErrorKind::Segmentation`](super::ErrorKind::Segmentation) (RP-013 p.40 c and
/// d).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum SegmentError {
    /// A later segment came with no first segment before it.
    #[error("a later segment arrived with no first segment")]
    MissingFirst,
    /// A first segment came while a string was in progress.
    ///
    /// That string is cancelled and this segment is not kept. [`push`](Reassembler::push) it again
    /// to start its string.
    #[error("a first segment arrived inside a string")]
    FirstInsideString,
    /// A later segment's count is not the next one down.
    #[error("segment {} arrived where {} was due", got.get(), expected.get())]
    OutOfOrder {
        /// The count the next segment had to carry.
        expected: SegmentCount,
        /// The count it carried.
        got: SegmentCount,
    },
    /// The finished string of fields is not a whole number of well-formed fields.
    ///
    /// For commands, the returned [`Commands`] says which ones are in error.
    #[error("the segments do not make a whole number of well-formed items")]
    Malformed,
}

/// A list of commands or fields that may be longer than one message, borrowed from its bytes.
///
/// It is what a [`Reassembler`] of fields returns. It is checked when created, so iterating it
/// cannot fail.
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::machine_control::{Command, Text};
/// use tutti_midi1::U7;
///
/// let plays = [U7::new(0x02).unwrap(); 100];
/// let text = Text::<Command>::new(&plays).unwrap();
/// assert_eq!(text.iter().count(), 100);
/// // A LOCATE (44) with no count after it is not a whole command.
/// assert!(Text::<Command>::new(&[U7::new(0x44).unwrap()]).is_none());
/// ```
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
    /// Creates the list from `bytes`, or returns `None` if they are not a whole number of
    /// well-formed items.
    ///
    /// See [the type's example](Self#examples).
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

    /// Returns an iterator over the items, in order.
    #[must_use]
    pub fn iter(&self) -> super::Items<'a, T> {
        super::Items::over(bytemuck::cast_slice(self.bytes))
    }

    /// Returns the bytes.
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

/// Joins the segments of a long string back together (RP-013 p.40).
///
/// [`push`](Reassembler::push) each segment as it arrives. The last one returns the whole string:
/// its [`Commands`], or a [`Text`] of fields, borrowed until the next call.
///
/// # Examples
///
/// A hundred PLAY commands, sent as three segments:
///
/// ```
/// use tutti_universal_sysex::machine_control::{Command, Reassembler, Segments};
/// use tutti_midi1::U7;
///
/// let string = [U7::new(0x02).unwrap(); 100];
/// let mut reassembler = Reassembler::<Command>::new();
/// let mut done = None;
/// for segment in Segments::new(&string).unwrap() {
///     // `None` until the last segment.
///     done = reassembler.push(segment).unwrap().map(|commands| commands.count());
/// }
/// assert_eq!(done, Some(100));
/// ```
///
/// # When a string is dropped
///
/// A segment is accepted only if it is a first segment with no string in progress, or if its count
/// is one below that of the segment before. Any other segment cancels the string in progress.
///
/// A message that is not a segment also ends a string, unless it is WAIT or RESUME, which leave
/// it as it is (RP-013 pp.40 and 73). [`push_message`](Self::push_message) applies this rule to
/// a message of any kind.
///
/// # Memory
///
/// The longest string is stored inline, so a `Reassembler` is large and allocates nothing.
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
    /// Creates a reassembler with no string in progress.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            bytes: [U7::MIN; MAX_SEGMENTED],
            len: 0,
            due: None,
            item: PhantomData,
        }
    }

    /// Returns `true` if a first segment has arrived and the last has not.
    #[must_use]
    pub fn is_in_progress(&self) -> bool {
        self.due.is_some()
    }

    /// Drops the string in progress, if any.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::{Command, Reassembler, SegmentError, Segments};
    /// use tutti_midi1::U7;
    ///
    /// let string = [U7::new(0x02).unwrap(); 100];
    /// let mut segments = Segments::new(&string).unwrap();
    /// let mut reassembler = Reassembler::<Command>::new();
    /// assert!(reassembler.push(segments.next().unwrap()).unwrap().is_none());
    /// assert!(reassembler.is_in_progress());
    ///
    /// reassembler.cancel(); // another kind of message arrived
    /// let late = reassembler.push(segments.next().unwrap()).map(|done| done.is_some());
    /// assert_eq!(late, Err(SegmentError::MissingFirst));
    /// ```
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
    /// Takes the commands of one received message and returns those to carry out now.
    ///
    /// A message that is no segment gives its own commands. It ends a string in progress, unless
    /// it is WAIT or RESUME. A segment gives `None` until it is the last, and then the whole
    /// string.
    ///
    /// Pass [`Sequence::commands`](super::Sequence::commands) for a good message, or
    /// [`CommandString::iter`](super::CommandString::iter) for one with errors.
    ///
    /// Specification: RP-013 p.40.
    ///
    /// # Errors
    ///
    /// Returns a [`SegmentError`] for a segment that does not fit the string, which is dropped.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::{Command, Reassembler, Segments, Sequence};
    /// use tutti_midi1::U7;
    ///
    /// let string = [U7::new(0x02).unwrap(); 60];
    /// let first = Segments::new(&string).unwrap().next().unwrap();
    /// let mut segment = Sequence::<Command>::new();
    /// segment.push(&Command::CommandSegment(first))?;
    /// let mut reassembler = Reassembler::<Command>::new();
    /// assert!(reassembler.push_message(segment.commands())?.is_none());
    ///
    /// // A STOP in between is carried out, and the string is dropped.
    /// let stop = Sequence::stop();
    /// let now = reassembler.push_message(stop.commands())?.map(|commands| commands.count());
    /// assert_eq!(now, Some(1));
    /// assert!(!reassembler.is_in_progress());
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn push_message<'a>(
        &'a mut self,
        message: Commands<'a>,
    ) -> Result<Option<Commands<'a>>, SegmentError> {
        match message.clone().next() {
            Some(Ok(Command::CommandSegment(segment))) => self.push(segment),
            Some(Ok(Command::Wait | Command::Resume)) => Ok(Some(message)),
            _ => {
                self.cancel();
                Ok(Some(message))
            }
        }
    }

    /// Adds `segment` to the string.
    ///
    /// Returns `Ok(None)` while the string is incomplete. With the last segment it returns the
    /// commands and errors, the same as if they had arrived in one message (RP-013 p.40).
    ///
    /// # Errors
    ///
    /// Returns a [`SegmentError`] if the segment does not fit; the string in progress is cancelled.
    ///
    /// # Examples
    ///
    /// The [type's example](Reassembler#examples) joins a string of commands.
    pub fn push(&mut self, segment: Segment) -> Result<Option<Commands<'_>>, SegmentError> {
        let last = self.take_in(segment)?;
        Ok(last.then(|| Commands::over(bytemuck::cast_slice(&self.bytes[..self.len]))))
    }
}

impl Reassembler<InformationField> {
    /// Adds `segment` to the string.
    ///
    /// Returns `Ok(None)` while the string is incomplete, and the fields with the last segment.
    ///
    /// # Errors
    ///
    /// Returns a [`SegmentError`] if the segment does not fit, or if the finished string is not a
    /// whole number of well-formed fields. The string in progress is cancelled.
    ///
    /// # Examples
    ///
    /// A response of one short segment:
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::{
    ///     InformationField, Reassembler, Segments, Sequence,
    /// };
    ///
    /// let mut fields = Sequence::<InformationField>::new();
    /// fields.push(&InformationField::Wait).unwrap();
    /// let segment = Segments::new(fields.as_slice()).unwrap().next().unwrap();
    ///
    /// let mut reassembler = Reassembler::<InformationField>::new();
    /// let text = reassembler.push(segment).unwrap().unwrap();
    /// assert_eq!(text.iter().collect::<Vec<_>>(), [InformationField::Wait]);
    /// ```
    pub fn push(
        &mut self,
        segment: Segment,
    ) -> Result<Option<Text<'_, InformationField>>, SegmentError> {
        if !self.take_in(segment)? {
            return Ok(None);
        }
        let string = Text::<InformationField>::new(&self.bytes[..self.len])
            .filter(|fields| !fields.iter().any(|field| field.is_write_only()));
        if string.is_none() {
            self.len = 0;
            return Err(SegmentError::Malformed);
        }
        Ok(string)
    }
}
