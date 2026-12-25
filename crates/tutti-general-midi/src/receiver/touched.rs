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
use tutti_ump::soundfont_nrpn;
use tutti_universal_sysex::gm;

use super::*;

/// The controller that takes over a Channel's Control Change routing when the routing is
/// returned: Control Change 3, which MIDI 1.0 leaves undefined. A Channel routes one controller
/// at a time (CA-022), and a routed controller does its destinations' work alone, so a routing
/// is undone by moving it to a controller with no work of its own.
const UNROUTED: controller_destination_setting::ControllerNumber =
    controller_destination_setting::ControllerNumber::new(3).unwrap();

/// The registered parameters a chase carries.
const REGISTERED: [Rpn; 6] = [
    Rpn::PITCH_BEND_SENSITIVITY,
    Rpn::CHANNEL_FINE_TUNING,
    Rpn::CHANNEL_COARSE_TUNING,
    Rpn::TUNING_PROGRAM_SELECT,
    Rpn::TUNING_BANK_SELECT,
    Rpn::MODULATION_DEPTH_RANGE,
];

/// A controller number, a generator's index or a place in [`REGISTERED`]: a number under 128.
#[derive(Clone, Copy, Debug)]
struct Number(u8);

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

/// The settings that messages set, of those a [`chase`](Receiver::chase) can tell: a small value
/// that only grows, built by [`record`](Self::record) and
/// [`record_universal`](Self::record_universal) from the messages a receiver is given, and joined
/// with `|=`.
///
/// The key tunings and per-note values are not in it: no chase tells them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Touched {
    channels: [Channel; CHANNELS],
    /// A GM System message.
    status: bool,
    reverb: bool,
    chorus: bool,
    master: MasterSettings,
}

impl Touched {
    /// Records what `message` on `channel` sets. A Channel Voice message of MIDI 1.0 is recorded
    /// as what [`Receiver::translate`] makes of it.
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

    /// Records what the Universal System Exclusive message `heard` sets, at the ID it was sent
    /// to.
    pub fn record_universal(&mut self, heard: &Addressed) {
        let id = match heard.device_id {
            Recipient::AllCall => 0,
            Recipient::Device(_) => 1,
        };
        match &heard.message {
            Universal::NonRealTime(universal::NonRealTime::GeneralMidi(_)) => self.status = true,
            Universal::RealTime(universal::RealTime::DeviceControl(
                device_control::Message::GlobalParameterControl(message),
            )) => {
                self.reverb |= message.slot_path == slot_path::reverb();
                self.chorus |= message.slot_path == slot_path::chorus();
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
    }
}

impl<Id: Copy + Eq + core::fmt::Debug> Receiver<Id> {
    /// The most messages [`chase_returns`](Self::chase_returns) writes: for each Channel two
    /// Program Changes, two mode messages, 128 Control Changes, Channel Pressure and the wheel,
    /// the registered parameters, the generators and two routings; and the System Off, the
    /// effects and the Master settings.
    pub const CHASE_RETURN_MESSAGES: usize = CHANNELS
        * (2 + 2 + 128 + 2 + REGISTERED.len() + soundfont_nrpn::GENERATORS + ROUTE_PACKETS)
        + EFFECT_PACKETS
        + MASTER_PACKETS
        + 1;

    /// Writes what returns the settings `touched` names to what a fresh receiver of this
    /// configuration has, whatever this one has been told: given to a receiver that was told no
    /// setting outside `touched`, and then a [`chase`](Self::chase), it leaves that receiver as a
    /// fresh one given the chase alone. It is fed as a chase is, at most
    /// [`CHASE_RETURN_MESSAGES`](Self::CHASE_RETURN_MESSAGES).
    ///
    /// Where a GM System message was touched it starts with GM System Off (section 4.9.3), which
    /// returns a device to its own mode. A routed Control Change is returned by routing Control
    /// Change 3, which has no work, to nothing. A Program Change returns a Channel's Key-Based
    /// Instrument Controls.
    pub fn chase_returns(&self, touched: &Touched, mut emit: impl FnMut(Ump)) {
        if touched.status {
            let off = universal::NonRealTime::GeneralMidi(gm::Mode::SystemOff);
            self.chase_universal(Universal::NonRealTime(off), &mut emit);
        }
        if touched.reverb {
            let start = reverb::Parameters::default();
            let parameters = [
                Some((reverb::TYPE, start.reverb_type.number())),
                Some((reverb::TIME, start.time)),
            ];
            self.chase_parameters(slot_path::reverb(), parameters, &mut emit);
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
            self.chase_parameters(slot_path::chorus(), parameters, &mut emit);
        }
        // After the System Off, which returns only what the All Call ID set.
        self.chase_master(&Master::new(), touched.master, &mut emit);
        for channel in MidiChannel::all() {
            let told = &touched.channels[channel.index()];
            if *told != Channel::default() {
                self.return_channel(channel, told, &mut emit);
            }
        }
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
            if told.registered.contains(Number(place))
                && let Some(data) = fresh.registered_data(rpn)
            {
                let value = ControlValue::from(data);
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
