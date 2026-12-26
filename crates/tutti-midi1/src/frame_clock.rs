//! [`FrameClock`]: the instants of an audio stream's frames.

use tutti_units::{Frame, SampleRate};

use crate::Instant;

/// Turns the frames of an audio stream into [`Instant`]s, and back.
///
/// A *frame* is one sample for each channel. Frame 0 is instant 0. Where messages are timed by
/// frame and a rule by instant, such as the silence of Active Sensing or the gap after a Start,
/// use one clock for both.
///
/// # Examples
///
/// At 48 kHz, frame 48 000 is one second in:
///
/// ```
/// use tutti_midi1::{FrameClock, Instant};
/// use tutti_units::{Frame, SampleRate};
///
/// let clock = FrameClock::new(SampleRate::HZ_48000);
/// assert_eq!(clock.instant(Frame::new(48_000)), Instant::from_micros(1_000_000));
/// assert_eq!(clock.frame(Instant::from_micros(1_000_000)), Frame::new(48_000));
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameClock {
    sample_rate: SampleRate,
}

impl FrameClock {
    /// Creates the clock of a stream at `sample_rate`.
    ///
    /// See [`FrameClock`] for an example.
    #[must_use]
    pub const fn new(sample_rate: SampleRate) -> Self {
        Self { sample_rate }
    }

    /// Returns the time of `frame`, rounded down to a whole microsecond.
    ///
    /// See [`FrameClock`] for an example.
    #[must_use]
    pub fn instant(self, frame: Frame) -> Instant {
        Instant::from_micros((frame.get() as f64 * 1e6 / self.sample_rate.get()) as u64)
    }

    /// Returns the first frame whose [`instant`](Self::instant) is `at` or later: where to do
    /// what is due at `at`.
    ///
    /// See [`FrameClock`] for an example.
    #[must_use]
    pub fn frame(self, at: Instant) -> Frame {
        // `as` rounds toward zero, so this is at or before the frame wanted.
        let mut frame = Frame::new((at.as_micros() as f64 * self.sample_rate.get() / 1e6) as u64);
        while self.instant(frame) < at {
            frame = Frame::new(frame.get() + 1);
        }
        frame
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// At 44.1 kHz a millisecond is 44.1 frames, so what is due then is done on frame 45.
    #[test]
    fn a_time_between_frames_is_done_on_the_next() {
        let clock = FrameClock::new(SampleRate::HZ_44100);
        assert_eq!(clock.frame(Instant::from_micros(1_000)), Frame::new(45));
        assert_eq!(clock.instant(Frame::new(44)), Instant::from_micros(997));
        assert_eq!(clock.frame(Instant::from_micros(997)), Frame::new(44));
        assert_eq!(clock.frame(Instant::from_micros(0)), Frame::new(0));
    }
}
