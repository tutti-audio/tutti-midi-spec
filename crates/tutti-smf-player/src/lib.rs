//! Plays a Standard MIDI File to a MIDI output by the clock.
//!
//! A [`Player`] is for a control or a MIDI thread, never the audio thread. A host that has a
//! transport and plays on the audio thread wants `ClipPlayer` of tutti-nodes instead, fed a
//! `ClipTimeline` made from the file: a `Player` keeps its own time and has no pause, locate or
//! loop region.
//!
//! It does no input or output and reads no clock. It says when its next packets are
//! [due](Player::deadline); call [`on_timeout`](Player::on_timeout) then, and send what it
//! writes, in order. The packets are the file's: MIDI 1.0 channel voice and System Exclusive
//! (SysEx7), on one Group.
//!
//! # Examples
//!
//! A file of one quarter note, played on a clock the example makes up. An app sleeps until each
//! deadline and reads its own clock.
//!
//! ```
//! use tutti_smf_player::{Config, Player};
//! use tutti_smf_player::tutti_midi_file::Smf;
//! use tutti_smf_player::tutti_ump::Instant;
//!
//! // A header and one track: middle C for 480 ticks, at 480 ticks a quarter note.
//! let bytes = [
//!     b'M', b'T', b'h', b'd', 0, 0, 0, 6, 0, 0, 0, 1, 0x01, 0xE0, //
//!     b'M', b'T', b'r', b'k', 0, 0, 0, 13, //
//!     0x00, 0x90, 60, 100, 0x83, 0x60, 0x80, 60, 64, 0x00, 0xFF, 0x2F, 0x00,
//! ];
//! let file = Smf::from_bytes(&bytes)?;
//! let sequence = file.sequences().next().ok_or("an empty file")?;
//! let mut player = Player::new(sequence, Config::new());
//!
//! let mut now = Instant::from_micros(0);
//! let mut sent = Vec::new();
//! player.start(now);
//! while let Some(due) = player.deadline() {
//!     now = now.max(due);
//!     player.on_timeout(now, &mut sent);
//! }
//! assert!(player.is_finished());
//! // Note On, Note Off, then All Notes Off and All Sound Off on the channel used.
//! assert_eq!(sent.len(), 4);
//! // The end is half a second in, at 120 beats a minute.
//! assert_eq!(now, Instant::from_micros(500_000));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # Time
//!
//! Every time comes from an event's position from the start of the file, through the file's tempo
//! map, so no error adds up over a performance or its repeats.
//!
//! A call that comes late writes everything that is due by then, at most to the end of one repeat;
//! [`deadline`](Player::deadline) is then still in the past. What is written and its order do not
//! depend on when the calls come.
//!
//! A file timed in SMPTE frames has no tempo map. Its events are sent at their times, and a
//! [`Beat`](tutti_units::Beat) of such a file is half a second.
//!
//! # Starting anywhere, and repeating
//!
//! The player keeps what the file has said up to each point and what it has sent. Where the two
//! differ, on a [start in the middle](Player::start_at), a repeat or a channel that is unmuted, it
//! first sends the Program Changes and values that bring the target up to date, without any note.
//! System Exclusive that no [receiver](tutti_universal_sysex::receiver::Receiver) keeps, such as a
//! maker's own dump, is not state and is not sent again.
//!
//! # Scalable Polyphony
//!
//! With a [polyphony](Config::with_polyphony), a Maximum Instantaneous Polyphony message in the
//! file mutes the channels the instrument has no voices for (SP-MIDI), as the player then does:
//! nothing of a muted channel is sent, and a channel that had notes when it was muted is sent All
//! Sound Off. Among events due together, System Exclusive goes first, then the percussion
//! channels 10 and 11.
//!
//! # Allocation
//!
//! [`new`](Player::new) and [`from_gm_lite`](Player::from_gm_lite) allocate: the events and their
//! times (the file is not borrowed afterwards), what the file has said, what was sent, and room
//! for one System Exclusive message of 528 bytes (a longer one is sent on and not kept). Nothing
//! else does; the collection the packets go to grows as it does.

#![no_std]
#![cfg_attr(docsrs, feature(doc_cfg))]

extern crate alloc;

mod config;
mod player;
mod record;
mod score;

pub use config::Config;
pub use player::{PastEnd, Player};

pub use tutti_midi_file;
pub use tutti_ump;
pub use tutti_units;
pub use tutti_universal_sysex;
