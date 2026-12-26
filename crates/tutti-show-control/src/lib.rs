//! The controlled device of MIDI Show Control: the end that runs cues of light, sound or stage
//! machinery when it is told to, by the plain commands or by two-phase commit.
//!
//! A *controller* sends commands such as GO, STOP and LOAD; a [`CueDevice`] knows the cues the
//! application gave it, works out which of them a command means, and asks the application to act
//! with an [`Output`]. The application does what a cue does, and says when it has ended.
//!
//! The specification is RP-002. The messages themselves are read and written by
//! `tutti-universal-sysex`.
//!
//! A [`CommitDevice`] is the controlled device of the other command set, [two-phase
//! commit](#two-phase-commit), and a [`CommitController`] the controller of that set. The plain
//! commands need no controller here: an application writes them as messages.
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
//! Two-phase commit adds checks and finds errors, and replaces none of the above. A COMPLETE or
//! a CANCELLED is the word of a program.
//!
//! # Using it
//!
//! Give the device its cues, then each received message, and take its [`Output`]s until there
//! are none:
//!
//! ```
//! use tutti_show_control::{Config, CueDevice, CueKind, Output};
//! use tutti_ump::{Instant, sysex7};
//! use tutti_universal_sysex::show_control::{CommandFormat, Cue};
//! use tutti_universal_sysex::{DeviceId, read};
//!
//! let config = Config::new(DeviceId::new(1).unwrap(), CommandFormat::Lighting);
//! let mut device = CueDevice::new(config);
//! let cue = Cue::new("7")?;
//! device.add_cue(cue, CueKind::Manual)?;
//! // GO, to device 1, lighting.
//! let bytes = [0xF0, 0x7F, 0x01, 0x02, 0x01, 0x01, 0xF7];
//! let message = read(sysex7::Message::try_from(&bytes[..])?);
//! device.receive(&message, Instant::from_micros(0))?;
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
//! # Auto Follow cues and clocks
//!
//! An [`AutoFollow`](CueKind::AutoFollow) cue has a Go Time, and each cue list a clock, at zero
//! and not counting at first. START_CLOCK and its kin act on the clocks; the app wakes the
//! device at [`deadline`](CueDevice::deadline) and gives it what its MIDI Time Code follower
//! reports, with [`follow_time_code`](CueDevice::follow_time_code).
//!
//! These are readings of RP-002, which names the clock and the Go Time and does not say how they
//! meet:
//!
//! - A clock that reaches the Go Time of a cue in an open list, counting or chasing, starts the
//!   cue, once.
//! - A clock that is moved past a Go Time starts nothing: SET_CLOCK, ZERO_CLOCK, GO/JAM_CLOCK,
//!   the start of a chase and a jump of the time code move it. A jump is every place the
//!   follower reports but a [`Reading`](tutti_universal_sysex::mtc::Event::Reading) of a running
//!   source, the start of one anywhere but where a Full Message cued it among them.
//! - A clock that is moved back arms the cues ahead of it again. A reading that wavers back does
//!   not.
//! - A time passed while the list or path is closed, or between ALL_OFF and RESTORE, starts
//!   nothing later.
//! - GO/JAM_CLOCK naming a Manual cue starts it and leaves the clock as it is.
//! - Times are compared as lengths of real time from `00:00:00:00`.
//!
//! # Commands a `CueDevice` does not act on
//!
//! The two-phase commit commands change nothing: one device takes one of the two sets (RP-002
//! section 6.3). RESET leaves a closed list or path closed, which
//! RP-002 leaves to the maker.
//!
//! What the device does not support it drops from a command (RP-002 section 3.1): the list and
//! path of a device without cue lists, the path of one without cue paths, and the subsections of a
//! number past the most it takes.
//!
//! # Two-phase commit
//!
//! A controller asks a device to make a cue ready with STANDBY, and tells it to run it with
//! GO_2PC; CANCEL calls either off. A [`CommitDevice`] keeps those exchanges, asks the
//! application about each cue with a [`CommitOutput`], and answers with STANDING_BY, COMPLETE,
//! CANCELLED or ABORT. It knows no cues: the application refuses one it does not have, and checks
//! the cue data values it uses.
//!
//! It keeps [`exchange_capacity`](Config::with_exchange_capacity) exchanges, 64 unless said, and
//! answers in the format of the request, to [`controller`](Config::with_controller).
//!
//! These are readings of RP-002 where it is silent or says two things:
//!
//! - A STANDBY the application does not answer in two seconds, less
//!   [a margin](Config::with_answer_margin), is answered ABORT "unknown".
//! - A cue past the maximum time of its STANDING_BY is reported to the application and nothing
//!   is sent: the controller's own timeout covers it. A maximum time of zero states none, and
//!   counts as two seconds.
//! - A STANDBY takes the place of an earlier one of the cue. One for a running cue is answered
//!   ABORT "cue out of sequence".
//! - A CANCEL the application does not decide in time is not answered: no disposition is made
//!   up.
//! - A CANCEL is answered ABORT for a bad checksum only (section 5), though the table of
//!   section 6.7 also allows "unknown".
//! - While the operator overrides, messages are not acted on and are all answered: STANDBY and
//!   GO_2PC with "manual override in progress" (section 6.4.5; the table of section 6.7 gives it
//!   to GO_2PC alone), CANCEL with CANCELLED. The override forgets every exchange, so that a
//!   later [`completed`](CommitDevice::completed) of one is refused.
//! - A cue that ends before its CANCEL is decided gets CANCELLED "completing" and then COMPLETE.
//! - A checksum is sent low byte first, as section 5 lays the messages out. What RP-002 leaves
//!   open is the order inside each two-byte value the sum is made of (section 6.5): the low byte
//!   is taken first there too. No other implementation has confirmed it, and a device that pairs
//!   the bytes the other way computes another sum, so that each refuses the other's messages.
//!
//! ## The controller
//!
//! A [`CommitController`] sends STANDBY, GO_2PC and CANCEL, matches each answer to its message
//! by sequence number, and gives up after two seconds for STANDING_BY and CANCELLED, and after
//! 125% of the stated maximum time, from the GO_2PC, for COMPLETE (RP-002 section 6.4.2). It
//! cancels nothing by itself after an ABORT, since some call for no recovery (section 6.4.3):
//! [`cancel_all`](CommitController::cancel_all) does, when the application says.
//!
//! These are readings of RP-002:
//!
//! - An answer that arrives when its time has just run out, two seconds or 125% to the
//!   microsecond, is late.
//! - An answer is matched by its sequence number and by nothing else, not its command format.
//! - A maximum time of zero states none, and counts as two seconds, without the 25%.
//! - A retry sends the same content with a new sequence number (sections 6.4.4 and 6.6). A
//!   GO_2PC is sent again only after the device's ABORT of it. After a timeout, a bad checksum or
//!   an answer naming another cue, the cue may be running, and section 6.4.4 leaves it to the
//!   operator: [`cancel`](CommitController::cancel) it, or send a new
//!   [`standby`](CommitController::standby).
//! - An answer whose checksum does not hold fails the cue its sequence number names (section
//!   6.5). The number may itself be the damaged part; one that names none is counted, and the
//!   times cover it.
//! - An answer names no sender (section 2.2), so a request goes to one device and never to a
//!   group.
//! - [`resynchronise`](CommitController::resynchronise) sends each STANDBY again once its cue
//!   is CANCELLED, not before.
//! - Two cues of one number with other data values are not run at once (section 6.8): the
//!   second GO_2PC is refused.
//!
//! A failed cue is kept for a retry or a CANCEL until a full controller needs its room for a new
//! STANDBY. A controller keeps at most 8191, however many the [`Config`] asks, since each may
//! have two of the 16,383 sequence numbers pending.

#![no_std]

extern crate alloc;

mod bounded;
mod clock;
mod commit;
mod config;
mod controller;
mod device;

pub use commit::{CommitDevice, CommitError, CommitOutput, ExchangeId};
pub use config::{Config, GroupId};
pub use controller::{CommitController, ControllerError, ControllerOutput, Failure, RequestId};
pub use device::{AddCueError, CueDevice, CueKind, NoSuchCue, NotActive, Output, QueueFull};
