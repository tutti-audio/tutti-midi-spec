//! The time code generator, and the MIDI Time Code a device sends (RP-013 pp.31 and 68 to 71).

use core::time::Duration;

use tutti_midi1::system::{Common, Message as System, MessageType};
use tutti_ump::{Group, Instant, Message as UmpMessage, Ump};
use tutti_universal_sysex::machine_control::{
    CommandSuccess, InformationFieldName, UserBitFlags, UserBits, generator, mtc as command,
};
use tutti_universal_sysex::mtc::user_bits::UserBits as MtcUserBits;
use tutti_universal_sysex::mtc::{Generator, Rate, TimeCode};
use tutti_universal_sysex::tutti_units::Seconds;

/// How long a copy/jam source may say nothing before it counts as gone, and a master or MIDI
/// Time Code source before it counts as stopped.
pub(crate) const SOURCE_TIMEOUT: Duration = Duration::from_millis(500);

/// How far ahead of now quarter frames are made.
const AHEAD: Duration = Duration::from_millis(100);

/// The interval of what is sent again and again: Full Messages and user bits.
const INTERVAL: Duration = Duration::from_secs(1);

/// The quarter frames of a set.
const PIECES: u8 = 8;

/// The frames of a second of `rate`: 29.97 for 30 drop frame.
pub(crate) fn frames_per_second(rate: Rate) -> f64 {
    f64::from(rate.frames_per_day()) / 86_400.0
}

/// The name `7F`, which leaves a choice to the device.
fn is_local(name: InformationFieldName) -> bool {
    name == InformationFieldName::RESUME
}

/// The time code generator of a device.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CodeGenerator {
    pub(crate) command: generator::Action,
    pub(crate) set_up: generator::SetUp,
    pub(crate) user_bits: UserBits,
    /// What it last showed, in hundredths of a frame.
    pub(crate) shown: i64,
    /// The time it runs from, in hundredths of a frame, and since when. `None` when stopped.
    running: Option<(i64, Instant)>,
    /// Copy/jam has taken the source's time.
    jammed: bool,
    source_lost: bool,
    pub(crate) frame_sync_lost: bool,
}

impl CodeGenerator {
    const SET_UP: generator::SetUp = generator::SetUp {
        run: generator::RunReference::Standard,
        jam: generator::JamReference::SourceFrameEdges,
        source: InformationFieldName::SELECTED_TIME_CODE,
        mode: generator::JamMode::StopWithSource,
    };

    /// As at power up: stopped, with no user bits.
    pub(crate) const fn new() -> Self {
        Self {
            command: generator::Action::Stop,
            set_up: Self::SET_UP,
            user_bits: UserBits {
                groups: [tutti_midi1::data_types::U4::MIN; 8],
                flags: UserBitFlags {
                    secondary_time_code: false,
                    group_flag_1: false,
                    group_flag_0: false,
                },
            },
            shown: 0,
            running: None,
            jammed: false,
            source_lost: false,
            frame_sync_lost: false,
        }
    }

    /// GENERATOR SET UP as written, with the local choices made. `None` for a source that is not
    /// SELECTED TIME CODE or SELECTED MASTER CODE.
    pub(crate) fn chosen(set_up: generator::SetUp) -> Option<generator::SetUp> {
        let source = match set_up.source {
            name if is_local(name) => Self::SET_UP.source,
            name @ (InformationFieldName::SELECTED_TIME_CODE
            | InformationFieldName::SELECTED_MASTER_CODE) => name,
            _ => return None,
        };
        Some(generator::SetUp {
            run: match set_up.run {
                generator::RunReference::Local => Self::SET_UP.run,
                run => run,
            },
            jam: match set_up.jam {
                generator::JamReference::Local => Self::SET_UP.jam,
                jam => jam,
            },
            source,
            ..set_up
        })
    }

    pub(crate) const fn is_running(&self) -> bool {
        self.running.is_some()
    }

    pub(crate) fn is_jamming(&self) -> bool {
        self.command == generator::Action::CopyJam
    }

    /// Whether the source is one the generator must still be told of.
    pub(crate) fn awaits_source(&self) -> bool {
        self.is_jamming() && self.jammed && !self.source_lost
    }

    /// The frames a second it counts of `rate`, by its frame reference. An external reference is
    /// the device's own to follow: the nominal rate stands for it.
    pub(crate) fn speed(&self, rate: Rate) -> f64 {
        self.set_up
            .run
            .crystal_rate(rate)
            .map_or_else(|| frames_per_second(rate), |rate| rate.get())
    }

    /// The time it shows at `now`, in hundredths of a frame of `rate`, if it runs.
    pub(crate) fn position(&self, rate: Rate, now: Instant) -> Option<i64> {
        let (from, since) = self.running?;
        let elapsed = now.saturating_duration_since(since).as_secs_f64();
        // The cast truncates a count of 0 or more: the hundredth that has begun.
        let run = (elapsed * self.speed(rate) * 100.0 + 0.5) as i64;
        Some((from + run).rem_euclid(i64::from(rate.frames_per_day()) * 100))
    }

    /// Counts on from `hundredths` at `now`.
    pub(crate) fn run_from(&mut self, hundredths: i64, now: Instant) {
        self.shown = hundredths;
        self.running = Some((hundredths, now));
    }

    /// GENERATOR TIME CODE was given `hundredths`.
    pub(crate) fn written(&mut self, hundredths: i64, now: Instant) {
        self.shown = hundredths;
        if self.running.is_some() {
            self.run_from(hundredths, now);
        }
    }

    pub(crate) fn stop(&mut self) {
        self.command = generator::Action::Stop;
        self.running = None;
    }

    pub(crate) fn run(&mut self, now: Instant) {
        self.command = generator::Action::Run;
        self.source_lost = false;
        if self.running.is_none() {
            self.run_from(self.shown, now);
        }
    }

    pub(crate) fn copy_jam(&mut self, now: Instant) {
        self.run(now);
        self.command = generator::Action::CopyJam;
        self.jammed = false;
    }

    /// The copy/jam source shows `hundredths`, moving.
    pub(crate) fn jam(&mut self, hundredths: i64, now: Instant) {
        self.jammed = true;
        self.source_lost = false;
        self.run_from(hundredths, now);
    }

    /// The source stopped or went at `when`: the generator stops with it unless it runs free.
    /// Returns what it then shows, in hundredths of a frame of `rate`, if it stopped.
    pub(crate) fn lose_source(&mut self, rate: Rate, when: Instant) -> Option<i64> {
        if !self.awaits_source() {
            return None;
        }
        self.source_lost = true;
        if self.set_up.mode != generator::JamMode::StopWithSource {
            return None;
        }
        let shown = self.position(rate, when)?;
        self.running = None;
        self.shown = shown;
        Some(shown)
    }

    pub(crate) fn tally(&self) -> generator::Tally {
        let success = if self.is_jamming() && !self.jammed {
            CommandSuccess::InTransition
        } else {
            CommandSuccess::Successful
        };
        generator::Tally {
            command: self.command,
            frame_sync_lost: self.frame_sync_lost,
            source_lost: self.source_lost,
            success,
        }
    }
}

/// What the MIDI Time Code follows: where its source is, and how fast it moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Source {
    /// The seconds of time code since `00:00:00:00`.
    pub(crate) seconds: f64,
    pub(crate) rate: Rate,
    /// The source's speed, 1 for play speed, negative in reverse and 0 standing.
    pub(crate) ratio: f64,
}

impl Source {
    fn time_code(self) -> TimeCode {
        let frames = self.seconds * frames_per_second(self.rate);
        // The cast truncates a count of 0 or more.
        TimeCode::from_frame_count((frames + 1e-6).max(0.0) as u64, self.rate)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Motion {
    Standing,
    Playing,
    Fast,
}

impl Motion {
    fn from_ratio(ratio: f64) -> Self {
        if ratio == 0.0 {
            Self::Standing
        } else if ratio.abs() >= 2.0 {
            Self::Fast
        } else {
            Self::Playing
        }
    }
}

/// Quarter frames of a time that stands still.
#[derive(Clone, Copy, Debug)]
struct Standing {
    time: TimeCode,
    next: Instant,
    until: Instant,
}

/// The MIDI Time Code a device sends.
#[derive(Debug)]
pub(crate) struct TimeCodeOut {
    group: Group,
    pub(crate) set_up: command::SetUp,
    pub(crate) command: command::Action,
    generator: Generator,
    rate: Rate,
    /// The instant and the generator's second it was last told from, and how many of its
    /// seconds pass in one: what the instants of its packets are worked out from.
    anchor: (Instant, f64, f64),
    /// Where the source last was, and its speed: what a jump is told by.
    seen: (Instant, f64, f64),
    /// How far the generator was told to play.
    played_to: f64,
    motion: Motion,
    /// When to tell the generator more.
    due: Option<Instant>,
    standing: Option<Standing>,
    piece: u8,
    user_bits: Option<(MtcUserBits, Instant)>,
}

impl TimeCodeOut {
    const SET_UP: command::SetUp = command::SetUp {
        flags: command::Flags {
            send_while_stopped: false,
            full_messages_stopped: false,
            send_while_fast: false,
            full_messages_fast: false,
            send_user_bits: false,
            mute_response_cable: false,
        },
        source: InformationFieldName::SELECTED_TIME_CODE,
    };

    /// As at power up: off.
    pub(crate) fn new(group: Group) -> Self {
        Self {
            group,
            set_up: Self::SET_UP,
            command: command::Action::Off,
            generator: Generator::new(group, TimeCode::from_frame_count(0, Rate::Fps30)),
            rate: Rate::Fps30,
            anchor: (Instant::from_micros(0), 0.0, 1.0),
            seen: (Instant::from_micros(0), 0.0, 0.0),
            played_to: 0.0,
            motion: Motion::Standing,
            due: None,
            standing: None,
            piece: 0,
            user_bits: None,
        }
    }

    /// MIDI TIME CODE SET UP as written, with the local choice made. `None` for a source that is
    /// no stream of time code.
    pub(crate) fn chosen(set_up: command::SetUp) -> Option<command::SetUp> {
        let source = match set_up.source {
            name if is_local(name) => Self::SET_UP.source,
            name @ (InformationFieldName::SELECTED_TIME_CODE
            | InformationFieldName::SELECTED_MASTER_CODE
            | InformationFieldName::GENERATOR_TIME_CODE
            | InformationFieldName::MIDI_TIME_CODE_INPUT) => name,
            _ => return None,
        };
        Some(command::SetUp { source, ..set_up })
    }

    pub(crate) fn is_following(&self) -> bool {
        self.command == command::Action::Follow
    }

    pub(crate) fn tally(&self) -> command::Tally {
        command::Tally {
            command: self.command,
            success: CommandSuccess::Successful,
        }
    }

    pub(crate) fn off(&mut self) {
        self.command = command::Action::Off;
        self.generator.stop(Seconds::new(self.anchor.1));
        self.standing = None;
        self.due = None;
        self.motion = Motion::Standing;
        self.user_bits = None;
    }

    pub(crate) fn follow(&mut self) {
        self.command = command::Action::Follow;
        self.due = None;
        self.motion = Motion::Standing;
        self.generator.halt();
    }

    /// When [`advance`](Self::advance) next has more to send.
    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.due.filter(|_| self.is_following())
    }

    /// Brings what is sent up to `now`, where `source` is.
    pub(crate) fn advance(&mut self, source: Source, user_bits: UserBits, now: Instant) {
        if !self.is_following() {
            return;
        }
        if source.rate != self.rate {
            self.rate = source.rate;
            let origin = TimeCode::from_frame_count(0, self.rate);
            self.generator = Generator::new(self.group, origin);
            self.due = None;
        }
        let motion = Motion::from_ratio(source.ratio);
        let (at, seconds, ratio) = self.seen;
        let expected = seconds + ratio * now.saturating_duration_since(at).as_secs_f64();
        let frame = 1.0 / frames_per_second(self.rate);
        let jumped = (source.seconds - expected).abs() > frame;
        let changed = motion != self.motion || (motion == Motion::Playing && ratio != source.ratio);
        let waits = self.due.is_some_and(|due| now < due);
        let started = self.due.is_some() || self.standing.is_some();
        if waits && !changed && !jumped {
            return;
        }
        let was = core::mem::replace(&mut self.motion, motion);
        self.seen = (now, source.seconds, source.ratio);
        let flags = self.set_up.flags;
        self.standing = None;
        match motion {
            Motion::Playing => self.play(source, jumped || changed || !started, now),
            Motion::Standing => {
                if was != Motion::Standing {
                    self.generator.stop(Seconds::new(source.seconds));
                }
                self.anchor = (now, source.seconds, 0.0);
                self.due = None;
                if flags.send_while_stopped {
                    if flags.full_messages_stopped {
                        self.generator.locate(Seconds::new(source.seconds));
                        self.due = now.checked_add(INTERVAL);
                    } else if let Some(until) = now.checked_add(AHEAD) {
                        self.standing = Some(Standing {
                            time: source.time_code(),
                            next: now,
                            until,
                        });
                        self.due = Some(until);
                    }
                }
            }
            Motion::Fast => {
                if !flags.send_while_fast {
                    if was != Motion::Fast {
                        self.generator.stop(Seconds::new(source.seconds));
                    }
                    self.anchor = (now, source.seconds, 0.0);
                    self.due = None;
                } else if flags.full_messages_fast {
                    self.anchor = (now, source.seconds, 0.0);
                    self.generator.locate(Seconds::new(source.seconds));
                    self.due = now.checked_add(INTERVAL);
                } else {
                    // A burst of consecutive frames at the nominal rate, from where it is.
                    let span = AHEAD.as_secs_f64();
                    self.anchor = (now, source.seconds, 1.0);
                    self.generator.locate(Seconds::new(source.seconds));
                    self.generator.play(
                        Seconds::new(source.seconds),
                        Seconds::new(source.seconds + span),
                    );
                    self.due = now.checked_add(AHEAD);
                }
            }
        }
        self.send_user_bits(user_bits, now);
    }

    fn play(&mut self, source: Source, anew: bool, now: Instant) {
        let to = source.seconds + source.ratio * AHEAD.as_secs_f64();
        let from = if anew { source.seconds } else { self.played_to };
        self.anchor = (now, source.seconds, source.ratio);
        self.generator.play(Seconds::new(from), Seconds::new(to));
        self.played_to = to;
        self.due = now.checked_add(AHEAD / 2);
    }

    fn send_user_bits(&mut self, user_bits: UserBits, now: Instant) {
        if !self.set_up.flags.send_user_bits {
            return;
        }
        let bits = MtcUserBits {
            groups: user_bits.groups,
            binary_group_flag_j: user_bits.flags.group_flag_1,
            binary_group_flag_i: user_bits.flags.group_flag_0,
        };
        let sent = self
            .user_bits
            .is_some_and(|(sent, at)| sent == bits && now.saturating_duration_since(at) < INTERVAL);
        if !sent {
            self.generator.set_user_bits(bits);
            self.user_bits = Some((bits, now));
        }
    }

    /// The next packet and when it is due.
    pub(crate) fn poll(&mut self) -> Option<(Instant, Ump)> {
        if let Some(due) = self.generator.poll() {
            let (at, seconds, ratio) = self.anchor;
            let ahead = if ratio == 0.0 {
                0.0
            } else {
                ((due.at.get() - seconds) / ratio).max(0.0)
            };
            let at = at.checked_add(Duration::from_secs_f64(ahead)).unwrap_or(at);
            return Some((at, due.packet));
        }
        let standing = self
            .standing
            .as_mut()
            .filter(|standing| standing.next < standing.until)?;
        let cycle = standing.time.quarter_frames();
        let frame = cycle.frame(MessageType::masked(self.piece));
        let message = System::Common(Common::QuarterFrame(frame));
        let packet = Ump::from(UmpMessage::System(self.group, message));
        let at = standing.next;
        let quarter = 1.0 / (4.0 * frames_per_second(self.rate));
        standing.next = at
            .checked_add(Duration::from_secs_f64(quarter))
            .unwrap_or(standing.until);
        self.piece = (self.piece + 1) % PIECES;
        Some((at, packet))
    }
}
