//! The controlled device of MIDI Show Control: the end that runs cues of light, sound or stage
//! machinery when it is told to.
//!
//! A *controller* sends commands such as GO, STOP and LOAD; a [`CueDevice`] knows the cues the
//! application gave it, works out which of them a command means, and asks the application to act
//! with an [`Output`]. The application does what a cue does, and says when it has ended.
//!
//! The specification is RP-002. The messages themselves are read and written by
//! `tutti-universal-sysex`.
//!
//! # Safety
//!
//! **This is no safety system.** A message says what is wanted if all conditions are right for
//! it; it does not say that they are.
//!
//! Where people or property can be harmed, emergency stops, deadman switches, confirmation
//! controls, automatic sensors, a properly designed safety system and trained people are
//! required, whatever this crate reports. Nothing here replaces any of them, and nothing this
//! crate keeps is proof that anything moved or stopped (RP-002 section 4.1).
//!
//! # Using it
//!
//! Give the device its cues, then each received message, and take its [`Output`]s until there
//! are none:
//!
//! ```
//! use tutti_show_control::{Config, CueDevice, Output};
//! use tutti_ump::sysex7;
//! use tutti_universal_sysex::show_control::{CommandFormat, Cue};
//! use tutti_universal_sysex::{DeviceId, read};
//!
//! let config = Config::new(DeviceId::new(1).unwrap(), CommandFormat::Lighting);
//! let mut device = CueDevice::new(config);
//! let cue = Cue::new("7")?;
//! device.add_cue(cue)?;
//! // GO, to device 1, lighting.
//! let bytes = [0xF0, 0x7F, 0x01, 0x02, 0x01, 0x01, 0xF7];
//! device.receive(&read(sysex7::Message::try_from(&bytes[..])?))?;
//! assert_eq!(device.poll(), Some(Output::Start { cue, duration: None }));
//! assert_eq!(device.poll(), None);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # Which messages are for the device
//!
//! A message is for the device when both its device ID and its command format are (RP-002
//! section 2.2). The device ID is the device's own, one of its groups, or the all-call; the
//! format is one of the device's, or all-types.
//!
//! # Lists, paths and cue numbers
//!
//! A cue has a number, may be in a cue list, and a cue in a list may be on a cue path. A command
//! that names no path means the base path: the cues with no path, or the one the [`Config`]
//! names. A command that names no list means every list that is open.
//!
//! # Standby
//!
//! Each list has one cue in standby, at first its first. A GO with no number starts it, and the
//! standby moves on; with several lists, the lowest number in standby goes, in every list where
//! it is that. STANDBY_+ and its kin move the standby, and ask for the cue to be loaded.
//!
//! Without a list, STANDBY_+ and its kin move the lists whose own next cue is the closest, not
//! every list that has a cue of that number, which could move a list backwards. This is a
//! reading of RP-002 section 5.
//!
//! # Closed lists and paths
//!
//! No command that names a cue, a list or a path reaches a closed one, and nor does a GO or a
//! GO_OFF with no number. A STOP with no number halts every running cue, in a closed list or
//! path too, and a RESUME with no number goes on with them: RP-002 section 5 has STOP halt all
//! running transitions, and CLOSE put a list out of the reach of other commands, and where cues
//! move machinery the reading that stops is taken.
//!
//! Cues are in the order of
//! [`CueField::cmp_numbers`](tutti_universal_sysex::show_control::CueField::cmp_numbers).
//!
//! # Commands the device does not act on
//!
//! The clock commands, GO/JAM_CLOCK among them, and the two-phase commit commands change
//! nothing. RESET leaves a closed list or path closed, which RP-002 leaves to the maker.
//!
//! What the device does not support it drops from a command (RP-002 section 3.1): the list and
//! path of a device without cue lists, the path of one without cue paths, and the subsections of a
//! number past the most it takes.

#![no_std]

extern crate alloc;

mod bounded;
mod config;
mod device;

pub use config::{Config, GroupId};
pub use device::{AddCueError, CueDevice, NoSuchCue, NotActive, Output, QueueFull};
