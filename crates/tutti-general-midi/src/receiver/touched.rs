//! [`Touched`]: the settings a stream of messages sets, and what returns them.
//!
//! A [`chase`](Receiver::chase) writes what differs from a fresh receiver, so it brings a fresh
//! receiver to a status, not one that has been told more. A player that goes back in what it
//! plays returns what it may have set first ([`Receiver::chase_returns`]) and then chases.

use core::ops::BitOrAssign;

use tutti_midi_set::Slot;
use tutti_midi1::parameter_number::Nrpn;
use tutti_ump::controller_state::ControllerState;
use tutti_ump::midi2::BendValue;
use tutti_ump::per_note::sensitivity_data;
use tutti_ump::soundfont_nrpn;
use tutti_universal_sysex::gm;
use tutti_universal_sysex::tuning::{KeyChanges, KeyTable, Name, NonRealTime, RealTime};

use super::*;

/// The controller that takes over a Channel's Control Change routing when the routing is
/// returned: Control Change 3, which MIDI 1.0 leaves undefined. A Channel routes one controller
/// at a time (CA-022), and a routed controller does its destinations' work alone, so a routing
/// is undone by moving it to a controller with no work of its own.
const UNROUTED: controller_destination_setting::ControllerNumber =
    controller_destination_setting::ControllerNumber::new(3).unwrap();

/// The registered parameters a chase carries.
const REGISTERED: [Rpn; 7] = [
    Rpn::PITCH_BEND_SENSITIVITY,
    Rpn::CHANNEL_FINE_TUNING,
    Rpn::CHANNEL_COARSE_TUNING,
    Rpn::TUNING_PROGRAM_SELECT,
    Rpn::TUNING_BANK_SELECT,
    Rpn::MODULATION_DEPTH_RANGE,
    Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND,
];

/// A controller number, a generator's index or a place in [`REGISTERED`]: a number under 128.
#[derive(Clone, Copy, Debug)]
pub(super) struct Number(pub(super) u8);

impl Slot for Number {
    type Bits = u128;

    const SLOTS: u128 = u128::MAX;

    fn position(self) -> u8 {
        self.0
    }

    fn from_position(position: u8) -> Option<Self> {
        (position < 128).then_some(Self(position))
    }
}

/// What one Channel's messages set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
struct Channel {
    /// The Control Changes, by number, both halves of an MSB and LSB pair.
    controllers: Set<Number>,
    /// SoundFont's generators (Assignable Controllers 120/0 to 120/99), by index.
    generators: Set<Number>,
    /// The parameters of [`REGISTERED`], by their place in it.
    registered: Set<Number>,
    /// The program, which a Program Change sets and Key-Based Instrument Control goes with.
    program: bool,
    pressure: bool,
    bend: bool,
    omni: bool,
    mono: bool,
    /// Whether Channel Pressure was routed.
    pressure_route: bool,
    /// Whether a Control Change was routed.
    control_route: bool,
}

/// Which of the Master settings: the volume and balance of each ID, `[all-call, own]`, and the
/// two tunings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) struct MasterSettings {
    pub(super) volume: [bool; 2],
    pub(super) balance: [bool; 2],
    pub(super) fine: bool,
    pub(super) coarse: bool,
}

impl MasterSettings {
    /// Those of `master` that are not at their defaults.
    pub(super) fn changed(master: &Master) -> Self {
        let start = Master::new();
        Self {
            volume: [0, 1].map(|slot| master.volumes()[slot] != start.volumes()[slot]),
            balance: [0, 1].map(|slot| master.balances()[slot] != start.balances()[slot]),
            fine: master.fine_tuning() != start.fine_tuning(),
            coarse: master.coarse_tuning() != start.coarse_tuning(),
        }
    }
}

/// The tuning programs, keys and Scale/Octave offsets that messages set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
struct Tunings {
    /// The banks and the programs stored into: each pair of one of each is returned.
    banks: Set<Number>,
    programs: Set<Number>,
    /// The keys a Single Note Tuning Change named.
    keys: Set<Number>,
    /// Whether a dump stored a program, and its name with it.
    dumped: bool,
    /// The Channels a Scale/Octave Tuning named.
    octaves: Set<MidiChannel>,
}

impl Tunings {
    fn store(&mut self, bank: U7, program: U7) {
        self.banks.insert(Number(bank.get()));
        self.programs.insert(Number(program.get()));
    }

    fn dump(&mut self, bank: U7, program: U7) {
        self.store(bank, program);
        self.dumped = true;
    }

    fn change(&mut self, bank: U7, program: U7, changes: &KeyChanges) {
        self.store(bank, program);
        for change in changes.as_slice() {
            self.keys.insert(Number(change.key.get()));
        }
    }

    fn real_time(&mut self, message: &RealTime) {
        match message {
            // The form with no bank byte is for bank 0.
            RealTime::NoteChange { program, changes } => self.change(U7::MIN, *program, changes),
            RealTime::SingleNoteTuningChangeWithBank(change) => {
                self.change(change.bank, change.program, &change.changes);
            }
            RealTime::ScaleOctaveTuning1Byte(tuning) => {
                self.octaves = self.octaves.union(tuning.channels);
            }
            RealTime::ScaleOctaveTuning2Byte(tuning) => {
                self.octaves = self.octaves.union(tuning.channels);
            }
        }
    }

    fn non_real_time(&mut self, message: &NonRealTime) {
        match message {
            NonRealTime::BulkTuningDumpRequest { .. }
            | NonRealTime::BulkTuningDumpRequestBank { .. } => {}
            NonRealTime::BulkDumpReply { program, .. } => self.dump(U7::MIN, *program),
            NonRealTime::KeyBasedTuningDump { bank, program, .. }
            | NonRealTime::ScaleOctaveTuningDump1Byte { bank, program, .. }
            | NonRealTime::ScaleOctaveTuningDump2Byte { bank, program, .. } => {
                self.dump(*bank, *program);
            }
            NonRealTime::SingleNoteTuningChangeWithBank(change) => {
                self.change(change.bank, change.program, &change.changes);
            }
            NonRealTime::ScaleOctaveTuning1Byte(tuning) => {
                self.octaves = self.octaves.union(tuning.channels);
            }
            NonRealTime::ScaleOctaveTuning2Byte(tuning) => {
                self.octaves = self.octaves.union(tuning.channels);
            }
        }
    }
}

/// The settings that messages have set, of those that a [`chase`](Receiver::chase) can tell.
///
/// It only grows. Fill it with [`record`](Self::record) and
/// [`record_universal`](Self::record_universal), from the messages a receiver is given, and join
/// two with `|=`. Per-note values are not in it, since no chase tells them.
///
/// # Examples
///
/// ```
/// use tutti_general_midi::receiver::Touched;
/// use tutti_midi1::{MidiChannel, U7};
/// use tutti_ump::midi2::ChannelVoice;
///
/// let mut touched = Touched::default();
/// let change = ChannelVoice::ProgramChange { program: U7::MIN, bank: None };
/// touched.record(MidiChannel::new(0).unwrap(), &change);
/// assert_ne!(touched, Touched::default());
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Touched {
    channels: [Channel; CHANNELS],
    /// A GM System message.
    status: bool,
    reverb: bool,
    chorus: bool,
    master: MasterSettings,
    tunings: Tunings,
}

impl Touched {
    /// Records what `message` on `channel` sets.
    ///
    /// A MIDI 1.0 message is recorded as what [`Receiver::translate`] turns it into.
    ///
    /// # Examples
    ///
    /// See the example on [`Touched`].
    pub fn record(&mut self, channel: MidiChannel, message: &ChannelVoice) {
        let told = &mut self.channels[channel.index()];
        match *message {
            ChannelVoice::ControlChange { controller, .. } => told.control(controller),
            ChannelVoice::ChannelPressure(_) => told.pressure = true,
            ChannelVoice::PitchBend(_) => told.bend = true,
            ChannelVoice::ProgramChange { .. } => told.program = true,
            ChannelVoice::RegisteredController { controller, .. }
            | ChannelVoice::RelativeRegisteredController { controller, .. } => {
                if let Some((place, _)) = (0..).zip(REGISTERED).find(|&(_, rpn)| rpn == controller)
                {
                    told.registered.insert(Number(place));
                }
            }
            ChannelVoice::AssignableController { controller, .. }
            | ChannelVoice::RelativeAssignableController { controller, .. } => {
                let index = controller.index().get();
                if controller.bank() == soundfont_nrpn::BANK
                    && usize::from(index) < soundfont_nrpn::GENERATORS
                {
                    told.generators.insert(Number(index));
                }
            }
            _ => {}
        }
    }

    /// Records what the system message `heard` sets on the device `device`.
    ///
    /// `device` is the [`Config::device`] of the receiver it is for. A message to another device
    /// sets nothing there.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::receiver::Touched;
    /// use tutti_universal_sysex::universal::NonRealTime;
    /// use tutti_universal_sysex::{Addressed, DeviceId, Recipient, Universal, gm};
    ///
    /// let system_on = Addressed {
    ///     device_id: Recipient::AllCall,
    ///     message: Universal::NonRealTime(NonRealTime::GeneralMidi(gm::Mode::Level2SystemOn)),
    /// };
    /// let mut touched = Touched::default();
    /// touched.record_universal(DeviceId::DEFAULT, &system_on);
    /// assert_ne!(touched, Touched::default());
    /// ```
    pub fn record_universal(&mut self, device: DeviceId, heard: &Addressed) {
        let id = match heard.device_id {
            Recipient::AllCall => 0,
            Recipient::Device(to) if to == device => 1,
            Recipient::Device(_) => return,
        };
        match &heard.message {
            Universal::NonRealTime(universal::NonRealTime::GeneralMidi(_)) => self.status = true,
            Universal::RealTime(universal::RealTime::DeviceControl(
                device_control::Message::GlobalParameterControl(message),
            )) => {
                self.reverb |= message.slot_path == slot_path::reverb();
                self.chorus |= message.slot_path == slot_path::chorus();
            }
            Universal::NonRealTime(universal::NonRealTime::MidiTuningStandard(message)) => {
                self.tunings.non_real_time(message);
            }
            Universal::RealTime(universal::RealTime::MidiTuningStandard(message)) => {
                self.tunings.real_time(message);
            }
            Universal::RealTime(universal::RealTime::DeviceControl(message)) => match message {
                device_control::Message::MasterVolume(_) => self.master.volume[id] = true,
                device_control::Message::MasterBalance(_) => self.master.balance[id] = true,
                device_control::Message::MasterFineTuning(_) => self.master.fine = true,
                device_control::Message::MasterCoarseTuning(_) => self.master.coarse = true,
                device_control::Message::GlobalParameterControl(_) => {}
            },
            Universal::RealTime(universal::RealTime::ControllerDestinationSetting(message)) => {
                let told = &mut self.channels[message.channel.index()];
                match message.source {
                    ControlSource::ChannelPressure => told.pressure_route = true,
                    ControlSource::ControlChange(_) => told.control_route = true,
                    ControlSource::PolyKeyPressure => {}
                }
            }
            Universal::RealTime(universal::RealTime::KeyBasedInstrumentControl(message)) => {
                self.channels[message.channel.index()].program = true;
            }
            _ => {}
        }
    }
}

impl Channel {
    fn control(&mut self, controller: ControllerNumber) {
        let number = controller.get();
        match controller {
            ControllerNumber::OMNI_MODE_OFF | ControllerNumber::OMNI_MODE_ON => self.omni = true,
            ControllerNumber::MONO_MODE_ON | ControllerNumber::POLY_MODE_ON => self.mono = true,
            // Bank Select waits for a Program Change; Data Entry and the parameter selects set
            // what they select; Portamento Control and the velocity prefix are of one note; the
            // other Channel Mode messages end notes or reset.
            _ if matches!(number, 0 | 6 | 32 | 38 | 84 | 88 | 96..=101 | 120..) => {}
            _ => {
                self.controllers.insert(Number(number));
                if number < 32 && controller.lsb().is_some() {
                    self.controllers.insert(Number(number + 32));
                } else if (32..64).contains(&number) {
                    self.controllers.insert(Number(number - 32));
                }
            }
        }
    }
}

impl BitOrAssign for Touched {
    fn bitor_assign(&mut self, other: Self) {
        for (told, more) in self.channels.iter_mut().zip(other.channels) {
            told.controllers = told.controllers.union(more.controllers);
            told.generators = told.generators.union(more.generators);
            told.registered = told.registered.union(more.registered);
            told.program |= more.program;
            told.pressure |= more.pressure;
            told.bend |= more.bend;
            told.omni |= more.omni;
            told.mono |= more.mono;
            told.pressure_route |= more.pressure_route;
            told.control_route |= more.control_route;
        }
        self.status |= other.status;
        self.reverb |= other.reverb;
        self.chorus |= other.chorus;
        for (told, more) in self.master.volume.iter_mut().zip(other.master.volume) {
            *told |= more;
        }
        for (told, more) in self.master.balance.iter_mut().zip(other.master.balance) {
            *told |= more;
        }
        self.master.fine |= other.master.fine;
        self.master.coarse |= other.master.coarse;
        let (told, more) = (&mut self.tunings, other.tunings);
        told.banks = told.banks.union(more.banks);
        told.programs = told.programs.union(more.programs);
        told.keys = told.keys.union(more.keys);
        told.dumped |= more.dumped;
        told.octaves = told.octaves.union(more.octaves);
    }
}

impl<Id: Copy + Eq + core::fmt::Debug> Receiver<Id> {
    /// Returns the most packets [`chase_returns`](Self::chase_returns) writes for a receiver with
    /// room for `tuning`.
    ///
    /// It counts a tuning dump of every program and one Scale/Octave Tuning message. Per channel it
    /// counts two Program Changes, two mode messages, 128 Control Changes, Channel Pressure and the
    /// wheel, the numbered settings, the generators and two routings. Then come the System Off, the
    /// effects and the Master settings.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::receiver::Receiver;
    /// use tutti_universal_sysex::tuning::Capacity;
    ///
    /// assert!(Receiver::<u32>::chase_return_messages(Capacity::DEFAULT) > 0);
    /// ```
    #[must_use]
    pub const fn chase_return_messages(tuning: Capacity) -> usize {
        CHANNELS * (2 + 2 + 128 + 2 + REGISTERED.len() + soundfont_nrpn::GENERATORS + ROUTE_PACKETS)
            + tuning::return_packets(tuning)
            + EFFECT_PACKETS
            + MASTER_PACKETS
            + 1
    }

    /// Writes messages that return the settings in `touched` to a fresh receiver's values.
    ///
    /// Give them to a receiver that was told nothing outside `touched`, and then a
    /// [`chase`](Self::chase): it then matches a fresh receiver given the chase alone. Feed them as
    /// a chase is fed. At most [`chase_return_messages`](Self::chase_return_messages) packets are
    /// written, whatever this receiver has been told.
    ///
    /// Where a GM System message was touched, the messages start with GM System Off (section
    /// 4.9.3), which returns a device to its own mode. A routed Control Change is returned by
    /// routing Control Change 3, which has no job of its own, to nothing. A Program Change returns
    /// a channel's drum settings.
    ///
    /// A touched tuning program returns to equal temperament, and to a blank name where a dump was
    /// touched. So a receiver given other tables with [`set_table`](Self::set_table) loses them.
    /// Programs and banks are recorded apart, so every pair of a touched bank and program is
    /// returned.
    ///
    /// # Examples
    ///
    /// With nothing touched, nothing is written:
    ///
    /// ```
    /// use tutti_general_midi::receiver::Touched;
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_ump::Group;
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    ///
    /// let receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let mut packets = 0;
    /// receiver.chase_returns(&Touched::default(), |_| packets += 1);
    /// assert_eq!(packets, 0);
    /// ```
    pub fn chase_returns(&self, touched: &Touched, mut emit: impl FnMut(Ump)) {
        for piece in self.chase_return_pieces(touched) {
            self.chase_return_piece(touched, piece, &mut emit);
        }
    }

    /// Returns the pieces of [`chase_returns`](Self::chase_returns), to write it over several
    /// calls.
    ///
    /// [`chase_return_piece`](Self::chase_return_piece) of each, in order, writes the same packets.
    /// There is a [`Piece::Tuning`] for each touched program.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::receiver::Touched;
    /// use tutti_midi1::U7;
    /// # use core::num::NonZeroUsize;
    /// # use tutti_general_midi::receiver::{Config, Receiver};
    /// # use tutti_midi1::MidiChannel;
    /// # use tutti_midi1::channel_voice::NoteNumber;
    /// # use tutti_ump::Group;
    /// # use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice, Velocity};
    /// # use tutti_units::Semitones;
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let config = Config::new(NonZeroUsize::new(64).unwrap(), Semitones::new(48.0), Capacity::DEFAULT);
    /// let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    /// let piano = MidiChannel::new(0).unwrap();
    /// # let note = |key: u8| ChannelVoice::NoteOn { note: NoteNumber::new(key).unwrap(), velocity: Velocity::new(0x8000), attribute: Attribute::NoAttributeData };
    ///
    /// let mut touched = Touched::default();
    /// touched.record(piano, &ChannelVoice::ProgramChange { program: U7::MIN, bank: None });
    /// let mut whole = Vec::new();
    /// receiver.chase_returns(&touched, |packet| whole.push(packet));
    /// let mut parts = Vec::new();
    /// for piece in receiver.chase_return_pieces(&touched) {
    ///     receiver.chase_return_piece(&touched, piece, |packet| parts.push(packet));
    /// }
    /// assert_eq!(parts, whole);
    /// ```
    #[must_use]
    pub fn chase_return_pieces(&self, touched: &Touched) -> Pieces {
        let tunings = &touched.tunings;
        Pieces::of_returns(self.config.tuning, tunings.banks, tunings.programs)
    }

    /// Writes one `piece` of the returns of `touched`.
    ///
    /// A [`Piece::Tuning`] returns that program, at most 68 packets, and writes nothing if
    /// `touched` does not name it.
    ///
    /// # Examples
    ///
    /// See the example on [`chase_return_pieces`](Self::chase_return_pieces).
    pub fn chase_return_piece(&self, touched: &Touched, piece: Piece, mut emit: impl FnMut(Ump)) {
        match piece {
            Piece::System => self.return_system(touched, &mut emit),
            Piece::Tuning { bank, program } => {
                self.return_tuning(&touched.tunings, bank, program, &mut emit);
            }
            Piece::Settings => self.return_settings(touched, &mut emit),
        }
    }

    fn return_system(&self, touched: &Touched, emit: &mut impl FnMut(Ump)) {
        if touched.status {
            let off = universal::NonRealTime::GeneralMidi(gm::Mode::SystemOff);
            self.chase_universal(Universal::NonRealTime(off), emit);
        }
        if touched.reverb {
            let start = reverb::Parameters::default();
            let parameters = [
                Some((reverb::TYPE, start.reverb_type.number())),
                Some((reverb::TIME, start.time)),
            ];
            self.chase_parameters(slot_path::reverb(), parameters, emit);
        }
        if touched.chorus {
            let start = chorus::Parameters::default();
            let parameters = [
                Some((chorus::TYPE, start.chorus_type.number())),
                Some((chorus::MOD_RATE, start.mod_rate)),
                Some((chorus::MOD_DEPTH, start.mod_depth)),
                Some((chorus::FEEDBACK, start.feedback)),
                Some((chorus::SEND_TO_REVERB, start.send_to_reverb)),
            ];
            self.chase_parameters(slot_path::chorus(), parameters, emit);
        }
        // After the System Off, which returns only what the All Call ID set.
        self.chase_master(&Master::new(), touched.master, emit);
    }

    fn return_settings(&self, touched: &Touched, emit: &mut impl FnMut(Ump)) {
        if !touched.tunings.octaves.is_empty() {
            self.chase_no_octaves(touched.tunings.octaves, emit);
        }
        for channel in MidiChannel::all() {
            let told = &touched.channels[channel.index()];
            if *told != Channel::default() {
                self.return_channel(channel, told, emit);
            }
        }
    }

    fn return_tuning(&self, told: &Tunings, bank: U7, program: U7, emit: &mut impl FnMut(Ump)) {
        let capacity = self.config.tuning;
        if !told.banks.contains(Number(bank.get()))
            || !told.programs.contains(Number(program.get()))
            || bank.get() >= capacity.banks().get()
            || program.get() >= capacity.programs().get()
        {
            return;
        }
        let table = KeyTable::equal_temperament();
        let name = told.dumped.then_some(Name::BLANK);
        let keys = told.keys.iter().filter_map(|key| NoteNumber::new(key.0));
        self.chase_keys_of_program(bank, program, name, keys, &table, emit);
    }

    fn return_channel(&self, channel: MidiChannel, told: &Channel, emit: &mut impl FnMut(Ump)) {
        let mode = self.config.mode();
        let rhythm = mode.rhythm_channels.contains(channel);
        let switchable = self.config.switchable_channels.contains(channel);
        let address = Address {
            group: self.group,
            channel,
        };
        let send = |emit: &mut dyn FnMut(Ump), voice: ChannelVoice| {
            emit(Message::Midi2ChannelVoice(address, voice).into());
        };
        // A Rhythm Channel does not respond to all that a Melody Channel takes, so a Channel that
        // can be one is one while it is returned.
        if told.program && (switchable || !rhythm) {
            emit(self.program_message(channel, Role::Melody, Selected::INITIAL));
        }
        // Every Channel is a Basic Channel with Omni off (section 2.5).
        if told.omni {
            let off = ControllerNumber::OMNI_MODE_OFF;
            send(emit, ChannelVoice::control_change(off, U7::MIN.into()));
        }
        if told.mono {
            let (controller, value) = if mode.mono && !rhythm {
                (
                    ControllerNumber::MONO_MODE_ON,
                    const { U7::new(1).unwrap() },
                )
            } else {
                (ControllerNumber::POLY_MODE_ON, U7::MIN)
            };
            send(emit, ChannelVoice::control_change(controller, value.into()));
        }
        // Before the controllers, whose positions a routing resets.
        for (routed, source) in [
            (told.pressure_route, ControlSource::ChannelPressure),
            (told.control_route, ControlSource::ControlChange(UNROUTED)),
        ] {
            if routed {
                let message = controller_destination_setting::Message::new(source, channel);
                let message = universal::RealTime::ControllerDestinationSetting(message);
                self.chase_universal(Universal::RealTime(message), emit);
            }
        }
        let positions = initial_positions(mode.initial_values);
        let fresh = ControllerState::new(mode.initial_values);
        for controller in (0..=127).filter_map(ControllerNumber::new) {
            let number = controller.get();
            if !told.controllers.contains(Number(number)) {
                continue;
            }
            let value = positions
                .get(usize::from(number))
                .copied()
                .unwrap_or_else(|| fresh.controller(controller));
            // An MSB of a pair goes as 7 bits: its LSB follows.
            let value = if number < 32 && controller.lsb().is_some() {
                ControlValue::from(value.to_u7())
            } else {
                value
            };
            send(emit, ChannelVoice::control_change(controller, value));
        }
        if told.pressure {
            send(emit, ChannelVoice::ChannelPressure(ControlValue::MIN));
        }
        if told.bend {
            send(emit, ChannelVoice::PitchBend(BendValue::CENTER));
        }
        for (place, rpn) in (0..).zip(REGISTERED) {
            let value = if rpn == Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND {
                Some(sensitivity_data(self.config.per_note_bend_range))
            } else {
                fresh.registered_data(rpn).map(ControlValue::from)
            };
            if told.registered.contains(Number(place))
                && let Some(value) = value
            {
                let voice = ChannelVoice::RegisteredController {
                    controller: rpn,
                    value,
                };
                send(emit, voice);
            }
        }
        for index in told.generators.iter() {
            if let Some(number) = U7::new(index.0) {
                let voice = ChannelVoice::AssignableController {
                    controller: Nrpn::new(soundfont_nrpn::BANK, number),
                    value: ControlValue::CENTER,
                };
                send(emit, voice);
            }
        }
        if told.program && rhythm {
            emit(self.program_message(channel, Role::Rhythm, Selected::INITIAL));
        }
    }
}
