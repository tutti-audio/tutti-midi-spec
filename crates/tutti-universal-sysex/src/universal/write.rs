//! The Universal System Exclusive writer: an [`Addressed`] message as the
//! payload bytes [`read()`](fn@super::read) reads back.
//!
//! The Machine Control bytes are `machine_control::Sequence<machine_control::Command>::payload`;
//! the rest is written here, field for field the grammar of the reader. The payload is held inline, so writing one allocates
//! nothing.

use crate::tuning;
use tutti_midi1::{U7, U14, data_types::U21};

use tutti_midi1::device_inquiry::IdentityReply;

use crate::bits::count_byte;

use super::{Addressed, Class, NonRealTime, RealTime, Universal, class_of};
use crate::tuning::{KeyChanges, MAX_KEY_CHANGES};
use crate::{device_control, general_information, gm, mtc};

/// The longest payload [`Addressed::payload`] writes: a Single Note Tuning
/// Change of [`MAX_KEY_CHANGES`] changes with a bank (`7F dev 08 07 bank prog
/// ll` and four bytes a change), the longest message of the grammar.
pub const MAX_PAYLOAD: usize = 7 + 4 * MAX_KEY_CHANGES;

/// The bytes every payload starts with: `7F <device ID>`.
pub(crate) const ADDRESS: usize = 2;

/// How many `item`-byte entries follow a header of `header` bytes (after [`ADDRESS`]) in the longest payload: the
/// bound of a list the specification leaves open, which no message can pass because it would not
/// fit the payload.
pub(crate) const fn items_fitting(header: usize, item: usize) -> usize {
    (MAX_PAYLOAD - ADDRESS - header) / item
}

/// The payload of one Universal message: the bytes between `F0` and `F7`, held
/// inline.
///
/// Specification: M1 p.34, the bytes between `F0` and `F7`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Payload {
    buf: [U7; MAX_PAYLOAD],
    len: usize,
}

impl Payload {
    /// The bytes, each seven-bit by type:
    /// [`sysex7::Packets::part`](tutti_ump::sysex7::Packets::part) packs them as they are.
    #[must_use]
    pub fn as_slice(&self) -> &[U7] {
        &self.buf[..self.len]
    }

    pub(crate) fn new() -> Self {
        Self {
            buf: [U7::new(0).unwrap(); MAX_PAYLOAD],
            len: 0,
        }
    }

    // The callers write at most `MAX_PAYLOAD` bytes, the longest message.
    /// The bytes written so far.
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    pub(crate) fn put_u7(&mut self, value: U7) {
        self.buf[self.len] = value;
        self.len += 1;
    }

    /// Replaces the bytes from `at` on with `values`, which lie within what is written.
    pub(crate) fn overwrite(&mut self, at: usize, values: &[U7]) {
        self.buf[at..at + values.len()].copy_from_slice(values);
    }

    /// Data bytes of the grammar, written as literals: `U7::new` refuses an
    /// eight-bit one.
    pub(crate) fn put_all<const N: usize>(&mut self, bytes: [u8; N]) {
        for byte in bytes {
            self.put_u7(U7::new(byte).unwrap());
        }
    }

    pub(crate) fn put_u7s(&mut self, values: impl IntoIterator<Item = U7>) {
        for value in values {
            self.put_u7(value);
        }
    }

    /// A 14-bit value, least significant byte first (M1 p.40, p.57).
    pub(crate) fn put_u14_lsb_first(&mut self, value: U14) {
        self.put_u7(value.lsb());
        self.put_u7(value.msb());
    }

    /// A 14-bit value, most significant byte first, as MTS sends its fractions.
    pub(crate) fn put_u14_msb_first(&mut self, value: U14) {
        self.put_u7(value.msb());
        self.put_u7(value.lsb());
    }

    fn put_frequency(&mut self, word: tuning::FrequencyData) {
        self.put_u7(word.semitone());
        self.put_u14_msb_first(word.fraction());
    }

    fn put_name(&mut self, name: &tuning::Name) {
        self.put_u7s(name.bytes().iter().copied());
    }

    fn put_offsets_one_byte(&mut self, offsets: &tuning::Offsets<U7>) {
        self.put_u7s(offsets.0.iter().copied());
    }

    fn put_offsets_two_byte(&mut self, offsets: &tuning::Offsets<U14>) {
        for word in &offsets.0 {
            self.put_u14_msb_first(*word);
        }
    }

    /// The channels of Scale/Octave Tuning as `ff gg hh`: 15 and 16, then 8 to 14, then 1 to 7.
    fn put_channel_mask(&mut self, channels: &tutti_midi_set::Set<tutti_midi1::MidiChannel>) {
        self.put_all(U21::masked(u32::from(channels.bits())).to_be_bytes());
    }

    /// The checksum a dump ends with: the XOR of every byte before it, masked
    /// to seven bits (the reader checks the same).
    pub(crate) fn put_checksum(&mut self) {
        let sum = self.as_slice().iter().fold(0, |acc, b| acc ^ b.get());
        self.put_u7(U7::masked(sum));
    }

    /// The checksum a MIDI Visual Control data set ends with: the byte that makes the bytes
    /// from `from` on and itself sum to zero in their low seven bits (RP-050 section 2.3.2).
    pub(crate) fn put_address_sum(&mut self, from: usize) {
        let total: u32 = self.buf[from..self.len]
            .iter()
            .map(|byte| u32::from(byte.get()))
            .sum();
        let check = (128 - total % 128) % 128;
        self.put_u7(U7::masked(u8::try_from(check).unwrap_or(0)));
    }

    fn put_identity(&mut self, identity: &IdentityReply) {
        let [a, b, c] = identity.manufacturer.to_bytes();
        if identity.manufacturer.is_extended() {
            self.put_u7s([a, b, c]);
        } else {
            self.put_u7(a);
        }
        self.put_u14_lsb_first(identity.family_code);
        self.put_u14_lsb_first(identity.family_member_code);
        self.put_u7s(identity.software_revision_level.get());
    }

    fn put_tuning_non_real_time(&mut self, message: &tuning::NonRealTime) {
        use tuning::NonRealTime as N;
        match message {
            N::BulkTuningDumpRequest { program } => {
                self.put_all([0x08, 0x00]);
                self.put_u7(*program);
            }
            N::BulkDumpReply {
                program,
                name,
                table,
            } => {
                self.put_all([0x08, 0x01]);
                self.put_u7(*program);
                self.put_key_dump(name, table);
            }
            N::BulkTuningDumpRequestBank { bank, program } => {
                self.put_all([0x08, 0x03]);
                self.put_u7s([*bank, *program]);
            }
            N::KeyBasedTuningDump {
                bank,
                program,
                name,
                table,
            } => {
                self.put_all([0x08, 0x04]);
                self.put_u7s([*bank, *program]);
                self.put_key_dump(name, table);
            }
            N::ScaleOctaveTuningDump1Byte {
                bank,
                program,
                name,
                offsets,
            } => {
                self.put_all([0x08, 0x05]);
                self.put_u7s([*bank, *program]);
                self.put_name(name);
                self.put_offsets_one_byte(offsets);
                self.put_checksum();
            }
            N::ScaleOctaveTuningDump2Byte {
                bank,
                program,
                name,
                offsets,
            } => {
                self.put_all([0x08, 0x06]);
                self.put_u7s([*bank, *program]);
                self.put_name(name);
                self.put_offsets_two_byte(offsets);
                self.put_checksum();
            }
            N::SingleNoteTuningChangeWithBank(change) => self.put_change_with_bank(change),
            N::ScaleOctaveTuning1Byte(tuning) => {
                self.put_all([0x08, 0x08]);
                self.put_channel_mask(&tuning.channels);
                self.put_offsets_one_byte(&tuning.offsets);
            }
            N::ScaleOctaveTuning2Byte(tuning) => {
                self.put_all([0x08, 0x09]);
                self.put_channel_mask(&tuning.channels);
                self.put_offsets_two_byte(&tuning.offsets);
            }
        }
    }

    fn put_tuning_real_time(&mut self, message: &tuning::RealTime) {
        use tuning::RealTime as R;
        match message {
            R::NoteChange { program, changes } => {
                self.put_all([0x08, 0x02]);
                self.put_u7(*program);
                self.put_key_changes(changes);
            }
            R::SingleNoteTuningChangeWithBank(change) => self.put_change_with_bank(change),
            R::ScaleOctaveTuning1Byte(tuning) => {
                self.put_all([0x08, 0x08]);
                self.put_channel_mask(&tuning.channels);
                self.put_offsets_one_byte(&tuning.offsets);
            }
            R::ScaleOctaveTuning2Byte(tuning) => {
                self.put_all([0x08, 0x09]);
                self.put_channel_mask(&tuning.channels);
                self.put_offsets_two_byte(&tuning.offsets);
            }
        }
    }

    /// The name, the 128 words and the checksum of a key dump.
    fn put_key_dump(&mut self, name: &tuning::Name, table: &tuning::KeyTable) {
        self.put_name(name);
        for word in table.words() {
            self.put_frequency(*word);
        }
        self.put_checksum();
    }

    fn put_change_with_bank(&mut self, change: &tuning::SingleNoteTuningChangeBank) {
        self.put_all([0x08, 0x07]);
        self.put_u7s([change.bank, change.program]);
        self.put_key_changes(&change.changes);
    }

    /// The count and the changes of a Single Note Tuning Change.
    fn put_key_changes(&mut self, changes: &KeyChanges) {
        // At most `MAX_KEY_CHANGES` (127), a data byte.
        self.put_u7(count_byte(changes.as_slice().len()));
        for change in changes.as_slice() {
            self.put_u7(U7::masked(change.key.get()));
            self.put_frequency(change.frequency);
        }
    }
}

impl core::ops::Deref for Payload {
    type Target = [U7];

    fn deref(&self) -> &[U7] {
        self.as_slice()
    }
}

impl Addressed {
    /// Returns the message as bytes, without the `0xF0` and `0xF7` that frame a System Exclusive
    /// message: the inverse of [`read()`](fn@super::read). Send it as UMP packets with
    /// [`sysex7::Packets::from_payload`](tutti_ump::sysex7::Packets::from_payload).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U14;
    /// use tutti_universal_sysex::universal::RealTime;
    /// use tutti_universal_sysex::{Addressed, Recipient, Universal, device_control};
    ///
    /// let master_volume = Addressed {
    ///     device_id: Recipient::AllCall,
    ///     message: Universal::RealTime(RealTime::DeviceControl(
    ///         device_control::Message::MasterVolume(U14::new(0x3FFF).unwrap()),
    ///     )),
    /// };
    /// let bytes: Vec<u8> = master_volume.payload().iter().map(|byte| byte.get()).collect();
    /// assert_eq!(bytes, [0x7F, 0x7F, 0x04, 0x01, 0x7F, 0x7F]);
    /// ```
    pub fn payload(&self) -> Payload {
        let mut out = Payload::new();
        let device = self.device_id.device_byte();
        let header = |out: &mut Payload, class: Class| {
            out.put_u7s([class_of(class).to_bytes()[0], device]);
        };
        match &self.message {
            Universal::NonRealTime(message) => {
                header(&mut out, Class::NonRealTime);
                out.put_non_real_time(message);
            }
            Universal::RealTime(RealTime::MachineControl(commands)) => {
                out.put_u7s(
                    commands
                        .payload(self.device_id)
                        .as_bytes()
                        .iter()
                        .copied()
                        .map(U7::masked),
                );
            }
            Universal::RealTime(message) => {
                header(&mut out, Class::RealTime);
                out.put_real_time(message);
            }
        }
        out
    }
}

impl Payload {
    /// The sub-IDs and body of a Non-Real Time message.
    fn put_non_real_time(&mut self, message: &NonRealTime) {
        match message {
            NonRealTime::GeneralInformation(general_information::Message::IdentityRequest) => {
                self.put_all([0x06, 0x01]);
            }
            NonRealTime::GeneralInformation(general_information::Message::IdentityReply(
                identity,
            )) => {
                self.put_all([0x06, 0x02]);
                self.put_identity(identity);
            }
            NonRealTime::GeneralMidi(mode) => self.put_all([
                0x09,
                match mode {
                    gm::Mode::SystemOn => 0x01,
                    gm::Mode::SystemOff => 0x02,
                    gm::Mode::Level2SystemOn => 0x03,
                },
            ]),
            NonRealTime::MidiTuningStandard(message) => self.put_tuning_non_real_time(message),
            NonRealTime::SampleDump(message) => self.put_sample_dump(message),
            NonRealTime::MidiTimeCode(message) => self.put_mtc_set_up(message),
            NonRealTime::FileDump(message) => self.put_file_dump(message),
            NonRealTime::Dls(message) => self.put_dls(*message),
            NonRealTime::FileReference(message) => self.put_file_reference(message),
            NonRealTime::VisualControl(message) => self.put_visual_control(message),
        }
    }

    /// The sub-IDs and body of a Real Time message other than Machine Control.
    fn put_real_time(&mut self, message: &RealTime) {
        match message {
            RealTime::MidiTimeCode(mtc::Message::FullMessage(time)) => {
                self.put_all([0x01, 0x01]);
                let timecode = time.timecode();
                self.put_u7s([
                    time.hours_byte(),
                    U7::masked(timecode.minutes()),
                    U7::masked(timecode.seconds()),
                    U7::masked(timecode.frames()),
                ]);
            }
            RealTime::MidiTimeCode(mtc::Message::UserBits(bits)) => self.put_mtc_user_bits(bits),
            RealTime::DeviceControl(message) => match message {
                device_control::Message::MasterVolume(value) => {
                    self.put_all([0x04, 0x01]);
                    self.put_u14_lsb_first(*value);
                }
                device_control::Message::MasterBalance(value) => {
                    self.put_all([0x04, 0x02]);
                    self.put_u14_lsb_first(*value);
                }
                device_control::Message::MasterFineTuning(value) => {
                    self.put_all([0x04, 0x03]);
                    self.put_u14_lsb_first(*value);
                }
                device_control::Message::MasterCoarseTuning(msb) => {
                    self.put_all([0x04, 0x04, 0x00, msb.get()]);
                }
                device_control::Message::GlobalParameterControl(message) => {
                    self.put_global_parameter(message);
                }
            },
            RealTime::MidiTuningStandard(message) => self.put_tuning_real_time(message),
            RealTime::ShowControl(message) => self.put_show_control(message),
            RealTime::NotationInformation(message) => self.put_notation(message),
            RealTime::MidiCueing(message) => self.put_mtc_cueing(message),
            RealTime::ControllerDestinationSetting(message) => {
                self.put_controller_destination(message)
            }
            RealTime::KeyBasedInstrumentControl(message) => self.put_key_based(message),
            RealTime::ScalablePolyphony(message) => self.put_scalable_polyphony(message),
            RealTime::MobilePhoneControl(message) => self.put_mobile_phone(message),
            // Written by `Addressed::payload`, which names no class byte of its own for it.
            RealTime::MachineControl(_) => {}
        }
    }
}

#[cfg(test)]
mod tests;
