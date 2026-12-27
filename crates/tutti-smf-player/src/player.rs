use core::num::NonZeroUsize;
use core::ops::ControlFlow;
use core::time::Duration;

use tutti_midi_file::smf::Sequence;
use tutti_midi_file::smf::gm_lite;
use tutti_midi_file::smf::timeline::Dropped;
use tutti_midi_file::smf::track::Event;
use tutti_midi_receiver::{ChannelSettings, Config as VoiceConfig};
use tutti_midi_set::Set;
use tutti_midi1::channel_voice::Message as Voice;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::{MidiChannel, U7, receiver as midi1};
use tutti_ump::stream::Protocol;
use tutti_ump::{Address, Instant, Message, Ump};
use tutti_units::{Beat, Losses};
use tutti_universal_sysex::receiver::{ChaseCursor, Config as ReceiverConfig, Receiver};
use tutti_universal_sysex::scalable_polyphony::{MipTable, MipValue};
use tutti_universal_sysex::tuning::Capacity;
use tutti_universal_sysex::universal::{NonRealTime, Reader, RealTime, Received};
use tutti_universal_sysex::{DeviceId, Universal};

use crate::Config;
use crate::record::Record;
use crate::score::{Score, duration, system_on};

/// The time left after a System On before anything else (RP-033 section 5.3.3).
const RESET_TIME: Duration = Duration::from_millis(125);

/// The notes at once of a channel's state, which the player needs only to read the file as the
/// target does.
const NOTES: NonZeroUsize = NonZeroUsize::new(128).unwrap();

/// Plays a file to a MIDI output by the clock. See the [crate docs](crate).
///
/// # Examples
///
/// Starting over, and stopping:
///
/// ```
/// use tutti_smf_player::{Config, Player};
/// use tutti_smf_player::tutti_midi_file::{Smf, Tick};
/// use tutti_smf_player::tutti_midi_file::smf::header::{Division, FirstTrack, Format};
/// use tutti_smf_player::tutti_midi_file::smf::track::Track;
/// use tutti_smf_player::tutti_ump::Instant;
///
/// let track = Track::new().end_of_track_at_least(Tick::new(480));
/// let format = Format::Format0(FirstTrack::new(track));
/// let file = Smf::new(Division::per_quarter_note(480), format)?;
/// let sequence = file.sequences().next().ok_or("an empty file")?;
/// let mut player = Player::new(sequence, Config::new().with_repeat(true));
///
/// let mut sent = Vec::new();
/// player.start(Instant::from_micros(0));
/// player.on_timeout(Instant::from_micros(0), &mut sent);
/// assert_eq!(player.deadline(), Some(Instant::from_micros(500_000)));
/// player.stop(&mut sent);
/// assert_eq!(player.deadline(), None);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug)]
pub struct Player {
    score: Score,
    config: Config,
    /// The packet a performance begins with, where System On is asked for.
    system_on: Option<Ump>,
    /// The packets before this one are a Set-Up Bar, which a repeat does not send again.
    music: usize,
    /// Where the music begins: the end of the Set-Up Bar, or the start of the file.
    music_from: Beat,
    /// What the file has said up to here, sent or not.
    said: Receiver<u32>,
    reader: Reader,
    record: Record,
    table: Option<MipTable>,
    /// The channels sent anything, and those sent a note, since they were last silenced.
    used: Set<MidiChannel>,
    noted: Set<MidiChannel>,
    note_id: u32,
    state: State,
}

#[derive(Clone, Copy, Debug)]
enum State {
    Idle,
    Playing(Playing),
    Finished,
}

/// Where a performance is. Positions are seconds of the file; a repeat begins again at the end
/// of the Set-Up Bar.
#[derive(Clone, Copy, Debug)]
struct Playing {
    /// When `start` was called.
    begins: Instant,
    /// Nothing of this performance is out yet.
    opening: bool,
    /// The chase before the first packet is still to do.
    chase: bool,
    /// When `first` is played.
    origin: Instant,
    /// Where the performance began.
    first: f64,
    /// How many times it has started over.
    lap: u32,
    next: usize,
}

/// A position past the End of Track.
///
/// # Examples
///
/// ```
/// use tutti_smf_player::PastEnd;
/// use tutti_smf_player::tutti_units::Beat;
///
/// let error = PastEnd { end: Beat::new(4.0) };
/// assert!(error.to_string().contains("End of Track"));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, thiserror::Error)]
#[error("the position is past the End of Track, at beat {}", .end.get())]
pub struct PastEnd {
    /// The End of Track.
    pub end: Beat,
}

impl Player {
    /// Creates a player of `sequence`. It allocates, and does not borrow the file afterwards.
    #[must_use]
    pub fn new(sequence: Sequence<'_>, config: Config) -> Self {
        Self::build(sequence, config, Beat::new(0.0))
    }

    /// Creates a player of a General MIDI Lite file, played as RP-033 section 5.3 says.
    ///
    /// Every performance begins with General MIDI 1 System On, whatever
    /// [`with_system_on`](Config::with_system_on) says. After 125 ms the rest of the Set-Up Bar
    /// is sent at once, and the music begins at its own tempo. A repeat sends no System On: it
    /// puts back what the music had moved from what the bar set, and goes on with bar 2.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_smf_player::{Config, Player};
    /// use tutti_smf_player::tutti_midi_file::smf::gm_lite;
    /// use tutti_smf_player::tutti_ump::Instant;
    ///
    /// # let bytes = [
    /// #     b'M', b'T', b'h', b'd', 0, 0, 0, 6, 0, 0, 0, 1, 0x01, 0xE0,
    /// #     b'M', b'T', b'r', b'k', 0, 0, 0, 13,
    /// #     0x00, 0x90, 60, 100, 0x83, 0x60, 0x80, 60, 64, 0x00, 0xFF, 0x2F, 0x00,
    /// # ];
    /// let file = gm_lite::File::from_bytes(&bytes)?;
    /// let mut player = Player::from_gm_lite(&file, Config::new());
    /// let mut sent = Vec::new();
    /// player.start(Instant::from_micros(0));
    /// player.on_timeout(Instant::from_micros(0), &mut sent);
    /// // System On, then nothing for 125 ms.
    /// assert_eq!(sent.len(), 1);
    /// assert_eq!(player.deadline(), Some(Instant::from_micros(125_000)));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn from_gm_lite(file: &gm_lite::File, config: Config) -> Self {
        let sequence = file.sequence();
        let bar_end = file
            .set_up_bar()
            .map_or(Beat::new(0.0), |bar| Score::beat_of(sequence, bar.end()));
        Self::build(sequence, config.with_system_on(true), bar_end)
    }

    fn build(sequence: Sequence<'_>, config: Config, music_from: Beat) -> Self {
        let group = config.group;
        let mut score = Score::new(sequence, group);
        let system_on = system_on(group).filter(|_| config.system_on);
        // A System On at the file's first tick is the one a performance begins with.
        if system_on.is_some() {
            let opens = |event: &crate::score::Timed| {
                event.beat == Beat::new(0.0) && Some(event.ump) == system_on
            };
            if score.events.iter().any(opens) {
                let mut events = core::mem::take(&mut score.events).into_vec();
                events.retain(|event| !opens(event));
                score.events = events.into_boxed_slice();
            }
        }
        let music = score.first_at(music_from);
        let voices = VoiceConfig::new(midi1::Config::new(NOTES), ChannelSettings::DEFAULT);
        let receiver = ReceiverConfig::new(voices, Capacity::DEFAULT);
        Self {
            score,
            config,
            system_on,
            music,
            music_from,
            said: Receiver::new(group, receiver),
            reader: Reader::new(group, DeviceId::DEFAULT),
            record: Record::new(receiver, group),
            table: None,
            used: Set::EMPTY,
            noted: Set::EMPTY,
            note_id: 0,
            state: State::Idle,
        }
    }

    /// Starts a performance from the beginning, at `now`. The first packets are written by
    /// [`on_timeout`](Self::on_timeout).
    ///
    /// While one is playing, it ends it first: that call of `on_timeout` begins with All Notes
    /// Off and All Sound Off on each channel used.
    pub fn start(&mut self, now: Instant) {
        self.begin(now, Beat::new(0.0));
    }

    /// Starts a performance at `position`, at `now`, as [`start`](Self::start) does.
    ///
    /// The Program Changes and values in force at `position` are sent first, then the packets
    /// from there. Left out: the notes that began before it, and System Exclusive that is not
    /// state, such as a maker's own dump. A position in a Set-Up Bar starts from the beginning.
    ///
    /// # Errors
    ///
    /// [`PastEnd`] if `position` is past the End of Track. Nothing changes.
    pub fn start_at(&mut self, position: Beat, now: Instant) -> Result<(), PastEnd> {
        if position > self.score.end {
            return Err(PastEnd {
                end: self.score.end,
            });
        }
        self.begin(now, position);
        Ok(())
    }

    fn begin(&mut self, now: Instant, position: Beat) {
        let middle = position > self.music_from;
        let next = if middle {
            self.score.first_at(position)
        } else {
            0
        };
        self.forget();
        for index in 0..next {
            if let Some(event) = self.score.events.get(index).copied() {
                self.hear(event.ump, false);
            }
        }
        let first = self
            .score
            .seconds(if middle { position } else { self.music_from });
        self.state = State::Playing(Playing {
            begins: now,
            opening: true,
            chase: true,
            origin: now,
            first,
            lap: 0,
            next,
        });
    }

    /// When to call [`on_timeout`](Self::on_timeout) next, or `None` when nothing is playing.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        let State::Playing(playing) = self.state else {
            return None;
        };
        Some(if playing.opening {
            playing.begins
        } else if playing.chase {
            playing.origin
        } else {
            let at = self.score.events.get(playing.next).map(|event| event.at);
            self.instant(&playing, at.unwrap_or_else(|| self.end_at()))
        })
    }

    /// Writes to `out` what is due at `now`, in order.
    ///
    /// Before the [deadline](Self::deadline) it writes nothing.
    pub fn on_timeout(&mut self, now: Instant, out: &mut impl Extend<Ump>) {
        let State::Playing(mut playing) = self.state else {
            return;
        };
        if playing.opening {
            if now < playing.begins {
                return;
            }
            self.silence(out);
            playing.opening = false;
            playing.origin = playing.begins;
            if let Some(packet) = self.system_on {
                self.record.sent.reset();
                out.extend([packet]);
                // Counted from when it is sent, however late that is.
                playing.origin = later(now, RESET_TIME);
            }
        }
        let mut repeated = false;
        loop {
            if playing.chase {
                if now < playing.origin {
                    break;
                }
                self.follow_mutes(out);
                self.chase(out);
                playing.chase = false;
            }
            if let Some(&event) = self.score.events.get(playing.next) {
                if now < self.instant(&playing, event.at) {
                    break;
                }
                playing.next += self.send_together(playing.next, out);
                continue;
            }
            if now < self.instant(&playing, self.end_at()) {
                break;
            }
            let length = self.end_at() - self.score.seconds(self.music_from);
            if !self.config.repeat || length <= 0.0 {
                self.silence(out);
                self.state = State::Finished;
                return;
            }
            if repeated {
                break;
            }
            repeated = true;
            playing.lap = playing.lap.saturating_add(1);
            playing.next = self.music;
            self.forget();
            for index in 0..self.music {
                if let Some(event) = self.score.events.get(index).copied() {
                    self.hear(event.ump, false);
                }
            }
            // The lap before has ended, so the chase is due now.
            self.follow_mutes(out);
            self.chase(out);
        }
        self.state = State::Playing(playing);
    }

    /// Ends the performance, writing All Notes Off and All Sound Off on each channel used
    /// (RP-033 section 5.1.3). Nothing is written when nothing is playing.
    pub fn stop(&mut self, out: &mut impl Extend<Ump>) {
        if let State::Playing(_) = self.state {
            self.silence(out);
            self.state = State::Finished;
        }
    }

    /// Returns `true` once a performance has ended, by the End of Track or by
    /// [`stop`](Self::stop), until the next start.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        matches!(self.state, State::Finished)
    }

    /// Sets the notes at once the instrument sounds, or with `None` that no channel is muted. See
    /// [`Config::with_polyphony`].
    ///
    /// While playing, it writes at once what follows: All Sound Off on a channel it mutes that
    /// had notes, and the values of a channel it unmutes.
    pub fn set_polyphony(&mut self, polyphony: Option<MipValue>, out: &mut impl Extend<Ump>) {
        self.config.polyphony = polyphony;
        if let State::Playing(playing) = self.state
            && !playing.opening
            && !playing.chase
        {
            self.follow_mutes(out);
        }
    }

    /// Returns the events of the file that have no packet and are never sent.
    #[must_use]
    pub fn not_sent(&self) -> &[(Beat, Event, Dropped)] {
        &self.score.not_sent
    }

    /// Returns the values of the file the player had no room to keep, which it sends where they
    /// are and cannot send again.
    #[must_use]
    pub fn losses(&self) -> Losses {
        self.said.losses() + self.reader.losses()
    }

    fn end_at(&self) -> f64 {
        self.score.seconds(self.score.end)
    }

    /// When the position `at` of the file is played in this lap. What is before the lap's first
    /// position, the rest of a Set-Up Bar, is played with it.
    fn instant(&self, playing: &Playing, at: f64) -> Instant {
        let music = self.score.seconds(self.music_from);
        let (passed, from) = match playing.lap.checked_sub(1) {
            None => (0.0, playing.first),
            Some(whole) => {
                let length = self.end_at() - music;
                let first = self.end_at() - playing.first;
                (first + f64::from(whole) * length, music)
            }
        };
        later(playing.origin, duration(passed + (at - from).max(0.0)))
    }

    /// Starts what the file has said over.
    fn forget(&mut self) {
        self.said.reset();
        self.table = None;
    }

    /// Reads a packet of the file into what it has said, and returns the message it completes.
    /// With `sent`, a Universal System Exclusive message goes into the record too: the packet
    /// is one the target is sent.
    fn hear(&mut self, ump: Ump, sent: bool) -> Said {
        match ump.decode() {
            Ok(Message::Midi1ChannelVoice(Address { channel, .. }, voice)) => {
                if let Some(message) = self.said.translate(channel, voice) {
                    self.note_id = self.note_id.wrapping_add(1);
                    self.said
                        .receive(channel, message, self.note_id, |mut keys| {
                            keys.next().map(|key| key.id)
                        });
                }
                Said::Voice(channel, voice)
            }
            Ok(Message::SysEx7(..)) => {
                let Some(Received::Message(heard)) = self.reader.push(ump) else {
                    return Said::Other;
                };
                if let Universal::NonRealTime(NonRealTime::GeneralMidi(_)) = heard.message {
                    self.forget();
                    if sent {
                        self.record.sent.reset();
                    }
                } else {
                    let _ = self.said.receive_universal(heard);
                    if let Universal::RealTime(RealTime::ScalablePolyphony(table)) = heard.message {
                        self.table = Some(table);
                    }
                    if sent {
                        self.record.sent.record_sent_universal(&heard);
                    }
                }
                Said::Universal
            }
            _ => Said::Other,
        }
    }

    /// Sends the packet of the file, unless its channel is muted.
    fn send(&mut self, ump: Ump, out: &mut impl Extend<Ump>) {
        match self.hear(ump, true) {
            Said::Voice(channel, voice) => {
                if self.record.muted.contains(channel) {
                    return;
                }
                if let Some(message) = self.record.sent.translate(channel, voice) {
                    self.record.sent.record_sent(channel, message);
                }
                self.used.insert(channel);
                if matches!(voice, Voice::NoteOn { velocity, .. } if velocity != U7::MIN) {
                    self.noted.insert(channel);
                }
                out.extend([ump]);
            }
            Said::Universal => {
                out.extend([ump]);
                self.follow_mutes(out);
            }
            Said::Other => out.extend([ump]),
        }
    }

    /// Sends the packets at the position of packet `from`, and returns how many there are. While
    /// a polyphony is set, System Exclusive goes first, then the percussion channels
    /// (SP-MIDI section 2.3.1).
    fn send_together(&mut self, from: usize, out: &mut impl Extend<Ump>) -> usize {
        let Some(beat) = self.score.events.get(from).map(|event| event.beat) else {
            return 0;
        };
        let count = self
            .score
            .events
            .iter()
            .skip(from)
            .take_while(|event| event.beat == beat)
            .count();
        let ranked = self.config.polyphony.is_some();
        for pass in 0..if ranked { 3 } else { 1 } {
            for index in from..from + count {
                if let Some(event) = self.score.events.get(index).copied()
                    && (!ranked || rank(event.ump) == pass)
                {
                    self.send(event.ump, out);
                }
            }
        }
        count
    }

    /// Brings the muted channels up to the table and the polyphony: a channel newly muted that
    /// had notes is silenced, and one newly unmuted is brought up to date.
    fn follow_mutes(&mut self, out: &mut impl Extend<Ump>) {
        let muted: Set<MidiChannel> = match (self.config.polyphony, self.table) {
            (Some(polyphony), Some(table)) => MidiChannel::all()
                .filter(|&channel| table.is_muted(channel, polyphony))
                .collect(),
            _ => Set::EMPTY,
        };
        let before = core::mem::replace(&mut self.record.muted, muted);
        for channel in MidiChannel::all() {
            if muted.contains(channel) && !before.contains(channel) && self.noted.contains(channel)
            {
                out.extend([self.control(channel, ControllerNumber::ALL_SOUND_OFF)]);
                self.noted.remove(channel);
            }
        }
        if MidiChannel::all().any(|channel| before.contains(channel) && !muted.contains(channel)) {
            self.chase(out);
        }
    }

    /// Writes what the file has said that the target was not sent.
    fn chase(&mut self, out: &mut impl Extend<Ump>) {
        let mut cursor = ChaseCursor::new(Protocol::Midi1).with_group(self.config.group);
        let used = &mut self.used;
        let done = self.said.chase_paced(&mut self.record, &mut cursor, |ump| {
            if let Ok(Message::Midi1ChannelVoice(address, _)) = ump.decode() {
                used.insert(address.channel);
            }
            out.extend([ump]);
            ControlFlow::Continue(())
        });
        // The record was made with this receiver's room.
        debug_assert!(done.is_ok());
    }

    /// All Notes Off and All Sound Off on each channel used and not muted.
    fn silence(&mut self, out: &mut impl Extend<Ump>) {
        for channel in MidiChannel::all() {
            if self.used.contains(channel) && !self.record.muted.contains(channel) {
                out.extend([
                    self.control(channel, ControllerNumber::ALL_NOTES_OFF),
                    self.control(channel, ControllerNumber::ALL_SOUND_OFF),
                ]);
            }
        }
        self.used = Set::EMPTY;
        self.noted = Set::EMPTY;
    }

    fn control(&self, channel: MidiChannel, controller: ControllerNumber) -> Ump {
        let address = Address {
            group: self.config.group,
            channel,
        };
        Message::midi1(address, Voice::control_change(controller, U7::MIN)).into()
    }
}

/// A packet of the file, read.
enum Said {
    Voice(MidiChannel, Voice),
    Universal,
    /// Part of a System Exclusive message that is not yet whole, or not a Universal one.
    Other,
}

/// The order among packets due together: System Exclusive, the percussion channels 10 and 11,
/// the rest.
fn rank(ump: Ump) -> u8 {
    match ump.decode() {
        Ok(Message::Midi1ChannelVoice(address, _)) => match address.channel.get() {
            9 | 10 => 1,
            _ => 2,
        },
        _ => 0,
    }
}

fn later(instant: Instant, span: Duration) -> Instant {
    instant
        .checked_add(span)
        .unwrap_or(Instant::from_micros(u64::MAX))
}
