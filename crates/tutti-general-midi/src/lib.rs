//! Follow General MIDI, the standard that makes a song file sound about right on any synthesizer.
//!
//! A MIDI file says which notes to play and which instrument number to use. General MIDI fixes what
//! those numbers mean, so number 0 is a piano on every device and channel 10 plays drums. A
//! *channel* is one of 16 parts that play side by side, each with its own instrument and settings.
//!
//! This crate has the rules a General MIDI device follows: the starting settings, how each knob
//! changes the sound, and which drum hits cut each other off. It makes no sound, stores no
//! instrument sounds, and reads no files. Your synthesizer does that.
//!
//! The specifications are General MIDI System Level 1 (RP-003) and General MIDI 2 (RP-024, with
//! RP-036, RP-037 and RP-045). Section numbers on these pages are General MIDI 2's.
//!
//! # Quick start
//!
//! A channel as General MIDI 2 starts it:
//!
//! ```
//! use tutti_general_midi::tutti_midi1::MidiChannel;
//! use tutti_general_midi::tutti_units::{Amplitude, Normalized};
//! use tutti_general_midi::{DEFAULT_LEVEL, channel, channel_volume};
//!
//! // Channel 10 plays drums from the start. Code counts channels from 0.
//! let tenth = MidiChannel::new(9).unwrap();
//! assert_eq!(channel::default_role(tenth), channel::Role::Rhythm);
//!
//! // A channel that nothing has changed yet is a little below full volume.
//! assert!(DEFAULT_LEVEL < Normalized::MAX);
//! // Volume and expression both all the way up leave the sound as it is.
//! let full = channel_volume::gain(Normalized::MAX, Normalized::MAX);
//! assert_eq!(full, Amplitude::UNITY);
//! ```
//!
//! # Which part do you need?
//!
//! **What a channel starts with**
//!
//! - `INITIAL_VALUES` (feature `receiver`), which a `ChannelSettings` takes to start a channel.
//! - [`channel`]: whether a channel plays melody or drums (section 2.4).
//!
//! **Turning a knob's value into something you can use.** A knob sends a *Control Change* (CC)
//! message with a number and a value from 0 to 127.
//!
//! - [`channel_volume`] (CC 7) and [`expression`] (CC 11): how loud the channel is.
//! - [`pan`] (CC 10): where the channel sits between the left and right speakers.
//! - [`effect_send`] (CC 91 and 93): how much goes to the reverb and the chorus.
//! - [`portamento_time`] (CC 5): how slowly one note slides to the next.
//! - [`pitch_bend_sensitivity`] and [`modulation_depth_range`]: how far the pitch wheel and the
//!   modulation wheel reach.
//!
//! **Settings of the whole device**
//!
//! - [`reverb`] and [`chorus`]: the two shared effects and their settings (sections 4.4 and 4.5).
//! - [`slot_path`]: the address that a message uses to reach those effects.
//! - [`master`]: the volume and balance of everything together.
//! - [`system_message`]: the reset messages, GM System On and GM System Off (section 4.9).
//!
//! **Settings of one drum or one channel's touch**
//!
//! - [`percussion`]: the drum sounds and their keys, which drum notes end early, and which cut
//!   each other off.
//! - [`program`]: the 128 sounds a program number picks and their 16 groups.
//! - [`key_based_instrument_control`]: volume, pan and effects of a single drum.
//! - [`controller_destination_setting`](tutti_universal_sysex::controller_destination_setting):
//!   what pressing harder on a key changes.
//!
//! **Phones**
//!
//! - [`profile_3gpp`]: the messages and stand-in sounds of Scalable Polyphony MIDI's profile for
//!   3GPP.
//!
//! **A device that reads messages**
//!
//! The `receiver` module, behind the `receiver` feature, reads a stream of messages and keeps all
//! of the above for 16 channels. The `mpe` module, behind the `mpe` feature, does the same for
//! controllers that bend and press each note on its own.
//!
//! # Crate features
//!
//! - `receiver`: the `receiver` module. It needs `alloc`. No message it reads allocates; a
//!   checkpoint, a copy and a chase do.
//! - `mpe`: the `mpe` module, which also turns on `receiver`.
//! - `serde`: saving and loading of [`channel::Role`] and the reverb and chorus settings.
//!
//! The other crates whose types appear here are re-exported, such as [`tutti_units`], so your
//! `Cargo.toml` does not have to list them.
//!
//! The crate is `no_std`. Without its features it allocates nothing.

#![cfg_attr(docsrs, feature(doc_cfg))]
#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]

#[cfg(feature = "receiver")]
extern crate alloc;

#[cfg(feature = "receiver")]
use tutti_midi_receiver::ChannelSettings;
use tutti_midi1::U14;
#[cfg(feature = "receiver")]
use tutti_midi1::control_change::ControllerNumber;
use tutti_units::Normalized;

pub mod channel;
pub mod channel_volume;
pub mod chorus;
pub mod effect_send;
pub mod expression;
pub mod key_based_instrument_control;
pub mod master;
pub mod modulation_depth_range;
#[cfg(feature = "mpe")]
#[cfg_attr(docsrs, doc(cfg(feature = "mpe")))]
pub mod mpe;
pub mod pan;
pub mod percussion;
pub mod pitch_bend_sensitivity;
pub mod portamento_time;
pub mod profile_3gpp;
pub mod program;
#[cfg(feature = "receiver")]
#[cfg_attr(docsrs, doc(cfg(feature = "receiver")))]
pub mod receiver;
pub mod reverb;
pub mod slot_path;
pub mod system_message;

/// The MIDI 1.0 numbers and messages this crate takes, re-exported.
pub use tutti_midi1;

/// The sets of channels a receiver is given and of drum sounds, re-exported.
pub use tutti_midi_set;

/// The MPE zones and note expression the `mpe` module works with, re-exported.
#[cfg(feature = "mpe")]
pub use tutti_mpe;

/// The MIDI 2.0 packets, groups and controller values this crate reads, re-exported.
pub use tutti_ump;

/// The receiver this crate's [`receiver`] is built on, re-exported.
#[cfg(feature = "receiver")]
pub use tutti_midi_receiver;

/// The units this crate's methods take and return, re-exported.
pub use tutti_units;

/// The Universal System Exclusive messages this crate answers, re-exported.
pub use tutti_universal_sysex;

/// The fewest notes a General MIDI 2 device can play at once: 32.
///
/// A synthesizer may play more (section 2.2).
pub const POLYPHONY: usize = 32;

/// What a channel is set to on a General MIDI 2 device before any message arrives.
///
/// Volume is 100, pan is 64 (the centre) and expression is 127. The reverb send is 40 and the
/// chorus send is 0. Pitch Bend reaches 2 semitones (two keys) and the modulation wheel 50
/// cents (half a key). Sections 3.3.4 to 3.3.6, 3.3.19, 3.3.20, 3.4.1 and 3.4.4 give these.
///
/// The values that a [`ChannelSettings`] starts at zero, off or centre are General MIDI 2's
/// defaults too (sections 3.3, 3.6 and 3.7). General MIDI System Level 1 starts with volume 100 and
/// a bend of 2 semitones (RP-003 p.3).
///
/// # Examples
///
/// Start a channel from these values:
///
/// ```
/// use tutti_general_midi::INITIAL_VALUES;
/// use tutti_midi_receiver::ChannelSettings;
/// use tutti_units::Cents;
///
/// let state = INITIAL_VALUES;
/// assert_eq!(state.modulation_depth_range(), Cents::new(50.0));
/// ```
#[cfg(feature = "receiver")]
#[cfg_attr(docsrs, doc(cfg(feature = "receiver")))]
pub const INITIAL_VALUES: ChannelSettings = ChannelSettings::DEFAULT
    .with_midi1(ControllerNumber::CHANNEL_VOLUME, channel_volume::DEFAULT)
    .with_midi1(ControllerNumber::PAN, pan::DEFAULT)
    .with_midi1(ControllerNumber::EXPRESSION, expression::DEFAULT)
    .with_midi1(
        ControllerNumber::EFFECTS_1_DEPTH,
        effect_send::DEFAULT_REVERB,
    )
    .with_midi1(
        ControllerNumber::EFFECTS_3_DEPTH,
        effect_send::DEFAULT_CHORUS,
    )
    .with_pitch_bend_sensitivity(pitch_bend_sensitivity::DEFAULT.range())
    .with_modulation_depth_range(modulation_depth_range::DEFAULT);

/// The loudness of a channel that no message has changed, as a number from 0 to 1.
///
/// It multiplies the default volume by the default expression, each read as a 14-bit value whose
/// low half is zero.
pub const DEFAULT_LEVEL: Normalized = Normalized::clamped(
    (channel_volume::DEFAULT.get() as f64 * 128.0 / U14::MAX.get() as f64)
        * (expression::DEFAULT.get() as f64 * 128.0 / U14::MAX.get() as f64),
);

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

#[cfg(test)]
mod tests;
