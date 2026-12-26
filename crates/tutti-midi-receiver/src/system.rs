//! What the System Common messages told: the state of the device that is of no channel.

use tutti_midi1::U7;
use tutti_midi1::U14;
use tutti_midi1::system::{Common, QuarterFrame};

/// The last time code, song position and song select a receiver was told.
///
/// They say where another sequencer is, and the transport and the sync source own them. So
/// a chase writes none of them ([`Receiver::chase`](crate::Receiver::chase)); they are kept for
/// a MIDI Message Report (M2-101 9.5), which tells an Initiator what the device has.
///
/// # Examples
///
/// ```
/// use tutti_midi_receiver::System;
/// use tutti_midi_receiver::midi1::{U7, U14, system::Common};
/// # use tutti_midi_receiver::{Config, Receiver};
/// # use tutti_ump::Group;
///
/// # use core::num::NonZeroUsize;
/// # use tutti_midi_receiver::{ChannelSettings, midi1::receiver as midi1};
/// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
/// # let config = Config::new(notes, ChannelSettings::DEFAULT);
/// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
/// assert_eq!(receiver.system(), System::default());
/// receiver.receive_system(Common::SongSelect(U7::new(3).unwrap()));
/// receiver.receive_system(Common::SongPositionPointer(U14::new(96).unwrap()));
///
/// assert_eq!(receiver.system().song_select, U7::new(3));
/// assert_eq!(receiver.system().song_position, U14::new(96));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct System {
    /// The time code its quarter frames make.
    pub time_code: TimeCode,
    /// The last Song Position Pointer, in MIDI Beats (six clocks each).
    pub song_position: Option<U14>,
    /// The last Song Select.
    pub song_select: Option<U7>,
}

impl System {
    /// Takes one System Common message. A Tune Request changes nothing that is kept.
    pub(crate) fn receive(&mut self, message: Common) {
        match message {
            Common::QuarterFrame(frame) => {
                self.time_code.frames[usize::from(frame.message_type().get())] = Some(frame);
            }
            Common::SongPositionPointer(position) => self.song_position = Some(position),
            Common::SongSelect(song) => self.song_select = Some(song),
            Common::TuneRequest => {}
        }
    }
}

/// The last quarter frame of each of the eight pieces of a time code.
///
/// # Examples
///
/// ```
/// use tutti_midi_receiver::midi1::{data_types::U4, system::{Common, MessageType, QuarterFrame}};
/// # use tutti_midi_receiver::{Config, Receiver};
/// # use tutti_ump::Group;
///
/// # use core::num::NonZeroUsize;
/// # use tutti_midi_receiver::{ChannelSettings, midi1::receiver as midi1};
/// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
/// # let config = Config::new(notes, ChannelSettings::DEFAULT);
/// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
/// let frame = |piece| {
///     QuarterFrame::new(MessageType::new(piece).unwrap(), U4::new(1).unwrap())
/// };
/// for piece in 0..7 {
///     receiver.receive_system(Common::QuarterFrame(frame(piece)));
/// }
/// // One piece has not arrived, so there is no position yet.
/// assert_eq!(receiver.system().time_code.quarter_frames(), None);
///
/// receiver.receive_system(Common::QuarterFrame(frame(7)));
/// assert_eq!(receiver.system().time_code.quarter_frames().unwrap()[7], frame(7));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TimeCode {
    frames: [Option<QuarterFrame>; 8],
}

impl TimeCode {
    /// Returns the eight quarter frames in the order of their Message Types, once each has
    /// arrived.
    #[must_use]
    pub fn quarter_frames(&self) -> Option<[QuarterFrame; 8]> {
        let [a, b, c, d, e, f, g, h] = self.frames;
        Some([a?, b?, c?, d?, e?, f?, g?, h?])
    }
}
