//! Which controls an output has away from rest, on every channel.

use alloc::boxed::Box;
use alloc::vec;

use tutti_midi1::control_change::{ControllerNumber, SWITCH_CONTROLLERS};
use tutti_midi1::reset_all_controllers as reset;
use tutti_midi1::system::{self, RealTime};
use tutti_midi1::{MidiChannel, U7, channel_voice};

use crate::midi2::{BendValue, ChannelVoice, ControlValue};
use crate::note_message::SUSTAINING_PEDALS;
use crate::{Address, Group, Message, Ump};

const GROUPS: usize = 16;
pub(super) const CHANNELS: usize = 16;

/// The controllers followed: those of Reset All Controllers and the Legato Footswitch (68).
///
/// RP-015 names the pedals 64 to 67 and neither 68 nor Hold 2 (69): both fall to its rule for
/// any other controller, which a device sets to 0 or documents what it does instead.
/// [`reset::SET`] has Hold 2 under that rule, as a pedal that may keep a note sounding, and not
/// the footswitch, which keeps none. A record follows it all the same, to lift it for a source
/// that is gone.
const FOLLOWED: [ControllerNumber; reset::SET.len() + 1] = {
    let mut followed = [ControllerNumber::LEGATO_FOOTSWITCH; reset::SET.len() + 1];
    let mut at = 0;
    while at < reset::SET.len() {
        followed[at] = reset::SET[at];
        at += 1;
    }
    followed
};

/// The controls followed: those controllers, the wheel and the pressure.
const CONTROLS: usize = FOLLOWED.len() + 2;
const BEND: usize = FOLLOWED.len();
const PRESSURE: usize = BEND + 1;
const EVERY_CONTROL: u32 = (1 << CONTROLS) - 1;

/// The pedals that keep sounds going.
const SUSTAINING: u32 = bits(&SUSTAINING_PEDALS);

/// Every pedal and switch.
const SWITCHES: u32 = bits(&SWITCH_CONTROLLERS);

/// Which controls are put back to rest.
#[derive(Clone, Copy, Debug)]
pub(super) enum ControlsToRest {
    /// The pedals that may keep a note sounding: for a stream that goes on, where notes must end.
    SustainingPedals,
    /// Every pedal and switch: for a source that is gone.
    Switches,
    /// Every control followed.
    All,
}

impl ControlsToRest {
    /// The bit of each, as [`Controls`] keeps them.
    const fn bits(self) -> u32 {
        match self {
            Self::SustainingPedals => SUSTAINING,
            Self::Switches => SWITCHES,
            Self::All => EVERY_CONTROL,
        }
    }
}

/// What a sender counts on a receiver to put back on a Reset All Controllers: the wheel, the
/// pressure and the controllers RP-015 names ([`reset::NAMED`]). Hold 2 is only under its rule
/// for any other controller, which a device may document otherwise.
const RESET_BY_121: u32 = bits(&reset::NAMED) | 1 << BEND | 1 << PRESSURE;

/// The bits of `numbers` in [`FOLLOWED`].
const fn bits(numbers: &[ControllerNumber]) -> u32 {
    let mut bits = 0;
    let mut i = 0;
    while i < FOLLOWED.len() {
        let mut named = 0;
        while named < numbers.len() {
            if FOLLOWED[i].get() == numbers[named].get() {
                bits |= 1 << i;
            }
            named += 1;
        }
        i += 1;
    }
    bits
}

/// For each channel of each Group, a bit for each control away from rest, and 16 bits up one
/// for each that was moved in the MIDI 2.0 Protocol.
#[derive(Clone, Debug)]
pub(super) struct Controls {
    bits: Box<[u32]>,
    /// For each channel, a bit for each control the output is to be sent at rest, having
    /// refused it: a control away from rest that nothing has moved since.
    waiting: Box<[u16]>,
    /// How many bits of `waiting` are set.
    waits: usize,
}

impl Controls {
    pub(super) fn new() -> Self {
        Self {
            bits: vec![0; GROUPS * CHANNELS].into_boxed_slice(),
            waiting: vec![0; GROUPS * CHANNELS].into_boxed_slice(),
            waits: 0,
        }
    }

    /// How many controls wait to be put back.
    pub(super) const fn waits(&self) -> usize {
        self.waits
    }

    /// How many messages [`for_each_lift`](Self::for_each_lift) gives now.
    pub(super) fn lifts(&self, which: ControlsToRest) -> usize {
        let lifted = which.bits();
        let away = self.bits.iter().map(|&bits| (bits & lifted).count_ones());
        away.sum::<u32>() as usize
    }

    /// The most messages that put controls back.
    pub(super) const fn max_releases(which: ControlsToRest) -> usize {
        GROUPS * CHANNELS * which.bits().count_ones() as usize
    }

    /// Gives `emit` what puts the controls back, and changes nothing.
    pub(super) fn for_each_lift(&self, which: ControlsToRest, emit: &mut dyn FnMut(Ump) -> bool) {
        for (index, &bits) in self.bits.iter().enumerate() {
            for control in 0..CONTROLS {
                if bits & which.bits() & (1 << control) != 0 {
                    emit(rest_message(index, control, bits));
                }
            }
        }
    }

    /// Puts back the controls of the channels `of` names. Each one `emit` takes is moved no
    /// longer, and each one it refuses waits.
    pub(super) fn restore(
        &mut self,
        selected: impl Fn(Address) -> bool,
        which: ControlsToRest,
        emit: &mut dyn FnMut(Ump) -> bool,
    ) {
        for index in 0..self.bits.len() {
            if self.bits[index] == 0 || !selected(address_from_index(index)) {
                continue;
            }
            for control in 0..CONTROLS {
                if self.bits[index] & which.bits() & (1 << control) != 0 {
                    self.put_back(index, control, emit);
                }
            }
        }
    }

    /// Offers each control that waits.
    #[inline]
    pub(super) fn flush(&mut self, emit: &mut dyn FnMut(Ump) -> bool) {
        // As a rule none does, and each packet sent asks.
        if self.waits != 0 {
            self.flush_waiting(emit);
        }
    }

    #[cold]
    fn flush_waiting(&mut self, emit: &mut dyn FnMut(Ump) -> bool) {
        for index in 0..self.waiting.len() {
            if self.waiting[index] == 0 {
                continue;
            }
            for control in 0..CONTROLS {
                if self.waiting[index] & (1 << control) != 0 {
                    self.put_back(index, control, emit);
                }
            }
        }
    }

    /// Offers the message that puts one control back, and keeps it waiting if `emit` refuses.
    fn put_back(&mut self, index: usize, control: usize, emit: &mut dyn FnMut(Ump) -> bool) {
        if emit(rest_message(index, control, self.bits[index])) {
            self.bits[index] &= !(1 << control);
            self.stop_waiting(index, 1 << control);
        } else {
            self.wait(index, 1 << control);
        }
    }

    /// Makes every control of `group` that is away from rest wait, for an output that refused
    /// the message that would have put them back.
    pub(super) fn owe(&mut self, group: Group) {
        let start = group.index() * CHANNELS;
        for index in start..start + CHANNELS {
            // The low 16 bits are the controls away from rest.
            self.wait(index, self.bits[index] as u16);
        }
    }

    fn wait(&mut self, index: usize, controls: u16) {
        self.waits += (controls & !self.waiting[index]).count_ones() as usize;
        self.waiting[index] |= controls;
    }

    fn stop_waiting(&mut self, index: usize, controls: u16) {
        self.waits -= (controls & self.waiting[index]).count_ones() as usize;
        self.waiting[index] &= !controls;
    }

    /// Makes each pedal that may keep a note sounding, and that `message` would have lifted,
    /// wait, for an output that refused it.
    pub(super) fn refused_lift(&mut self, message: &Message) {
        let (to, controls) = match *message {
            Message::Midi1ChannelVoice(
                to,
                channel_voice::Message::ControlChange { controller, value },
            ) => (to, lifted_by(controller, value.get() >= 64)),
            Message::Midi2ChannelVoice(to, ChannelVoice::ControlChange { controller, value }) => {
                (to, lifted_by(controller, value.get() >= 1 << 31))
            }
            Message::System(group, system::Message::RealTime(RealTime::Reset)) => {
                let start = group.index() * CHANNELS;
                for index in start..start + CHANNELS {
                    self.wait(index, (self.bits[index] & SUSTAINING) as u16);
                }
                return;
            }
            _ => return,
        };
        let index = index_from_address(to);
        self.wait(index, (self.bits[index] & controls & SUSTAINING) as u16);
    }

    /// Notes what `packet`, which the output took, moved.
    pub(super) fn track(&mut self, packet: Ump) {
        let Ok(message) = packet.decode() else {
            return;
        };
        match message {
            Message::Midi1ChannelVoice(to, voice) => match voice {
                channel_voice::Message::ControlChange { controller, value } => {
                    let away = if is_switch(controller) {
                        value.get() >= 64
                    } else {
                        value != resting_value(controller)
                    };
                    self.track_controller(to, controller, away, false);
                }
                channel_voice::Message::PitchBend(bend) => {
                    self.set_control(to, BEND, bend != reset::PITCH_BEND, false);
                }
                channel_voice::Message::ChannelPressure(value) => {
                    self.set_control(to, PRESSURE, value != reset::CHANNEL_PRESSURE, false);
                }
                _ => {}
            },
            Message::Midi2ChannelVoice(to, voice) => match voice {
                ChannelVoice::ControlChange { controller, value } => {
                    let away = if is_switch(controller) {
                        value.get() >= 1 << 31
                    } else {
                        value != ControlValue::from(resting_value(controller))
                    };
                    self.track_controller(to, controller, away, true);
                }
                ChannelVoice::PitchBend(bend) => {
                    self.set_control(to, BEND, bend != BendValue::CENTER, true);
                }
                ChannelVoice::ChannelPressure(value) => {
                    self.set_control(to, PRESSURE, value != ControlValue::MIN, true);
                }
                _ => {}
            },
            Message::System(group, system::Message::RealTime(RealTime::Reset)) => {
                self.forget(group);
            }
            _ => {}
        }
    }

    pub(super) fn forget(&mut self, group: Group) {
        let start = group.index() * CHANNELS;
        for index in start..start + CHANNELS {
            self.bits[index] = 0;
            self.stop_waiting(index, u16::MAX);
        }
    }

    fn track_controller(&mut self, to: Address, number: ControllerNumber, away: bool, midi2: bool) {
        if number == ControllerNumber::RESET_ALL_CONTROLLERS {
            let index = index_from_address(to);
            self.bits[index] &= !RESET_BY_121;
            self.stop_waiting(index, RESET_BY_121 as u16);
        } else if let Some(control) = FOLLOWED.iter().position(|&followed| followed == number) {
            self.set_control(to, control, away, midi2);
        }
    }

    /// Notes a control the source moved: it is no longer waiting to be put back.
    fn set_control(&mut self, to: Address, control: usize, away: bool, midi2: bool) {
        let index = index_from_address(to);
        if self.waits != 0 {
            self.stop_waiting(index, 1 << control);
        }
        let bits = &mut self.bits[index];
        *bits &= !((1 << control) | (1 << (control + 16)));
        if away {
            *bits |= (1 << control) | (u32::from(midi2) << (control + 16));
        }
    }
}

/// A pedal or switch, which is on from the middle of its range.
fn is_switch(number: ControllerNumber) -> bool {
    (ControllerNumber::DAMPER_PEDAL..=ControllerNumber::HOLD_2).contains(&number)
}

/// The bits of the controls that a Control Change `number` takes to rest, where `on` says
/// whether its value is in the upper half.
fn lifted_by(number: ControllerNumber, on: bool) -> u32 {
    if number == ControllerNumber::RESET_ALL_CONTROLLERS {
        RESET_BY_121
    } else if is_switch(number) && !on {
        bits(&[number])
    } else {
        0
    }
}

fn resting_value(number: ControllerNumber) -> U7 {
    reset::controller_value(number).unwrap_or(U7::MIN)
}

fn index_from_address(address: Address) -> usize {
    address.group.index() * CHANNELS + address.channel.index()
}

fn address_from_index(index: usize) -> Address {
    // Both are below 16, since `index` is below the 256 channels.
    Address {
        group: Group::new((index / CHANNELS) as u8).unwrap_or(Group::MIN),
        channel: MidiChannel::new((index % CHANNELS) as u8).unwrap_or(MidiChannel::MIN),
    }
}

/// The message that puts control `control` of channel `index` back to rest.
fn rest_message(index: usize, control: usize, bits: u32) -> Ump {
    let address = address_from_index(index);
    let midi2 = bits & (1 << (control + 16)) != 0;
    let message = match FOLLOWED.get(control) {
        Some(&number) => {
            let value = resting_value(number);
            if midi2 {
                Message::midi2(
                    address,
                    ChannelVoice::control_change(number, ControlValue::from(value)),
                )
            } else {
                Message::midi1(
                    address,
                    channel_voice::Message::control_change(number, value),
                )
            }
        }
        None if control == BEND => {
            if midi2 {
                Message::midi2(address, ChannelVoice::PitchBend(BendValue::CENTER))
            } else {
                Message::midi1(
                    address,
                    channel_voice::Message::PitchBend(reset::PITCH_BEND),
                )
            }
        }
        None => {
            if midi2 {
                Message::midi2(address, ChannelVoice::ChannelPressure(ControlValue::MIN))
            } else {
                Message::midi1(
                    address,
                    channel_voice::Message::ChannelPressure(reset::CHANNEL_PRESSURE),
                )
            }
        }
    };
    Ump::from(message)
}
