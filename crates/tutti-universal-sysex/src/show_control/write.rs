//! The Show Control writer: a [`Message`] as the bytes after the Real Time header, the
//! inverse of the reader field for field.

use crate::universal;
use tutti_midi1::U7;

use super::{Checksum, Command, Cue, CueField, Message};

impl universal::Payload {
    /// `02 <command_format> <command> <data>`, after the header `7F <device_ID>`. A two-phase
    /// commit message's checksum is computed once the rest is written.
    pub(crate) fn put_show_control(&mut self, message: &Message) {
        let start = self.as_slice().len();
        self.put_all([0x02]);
        self.put_u7(U7::masked(message.format.get()));
        match &message.command {
            Command::Go(cue) => self.put_command(0x01, cue.as_ref()),
            Command::Stop(cue) => self.put_command(0x02, cue.as_ref()),
            Command::Resume(cue) => self.put_command(0x03, cue.as_ref()),
            Command::TimedGo { time, cue } => {
                self.put_all([0x04]);
                self.put_time(time.to_wire());
                self.put_optional_cue(cue.as_ref());
            }
            Command::Load(cue) => {
                self.put_all([0x05]);
                self.put_cue(cue);
            }
            Command::Set {
                control,
                value,
                time,
            } => {
                self.put_all([0x06]);
                self.put_u14_lsb_first(*control);
                self.put_u14_lsb_first(*value);
                if let Some(time) = time {
                    self.put_time(time.to_wire());
                }
            }
            Command::Fire(number) => {
                self.put_all([0x07]);
                self.put_u7(*number);
            }
            Command::AllOff => self.put_all([0x08]),
            Command::Restore => self.put_all([0x09]),
            Command::Reset => self.put_all([0x0A]),
            Command::GoOff(cue) => self.put_command(0x0B, cue.as_ref()),
            Command::GoJamClock(cue) => self.put_command(0x10, cue.as_ref()),
            Command::StandbyPlus(list) => self.put_list_command(0x11, list.as_ref()),
            Command::StandbyMinus(list) => self.put_list_command(0x12, list.as_ref()),
            Command::SequencePlus(list) => self.put_list_command(0x13, list.as_ref()),
            Command::SequenceMinus(list) => self.put_list_command(0x14, list.as_ref()),
            Command::StartClock(list) => self.put_list_command(0x15, list.as_ref()),
            Command::StopClock(list) => self.put_list_command(0x16, list.as_ref()),
            Command::ZeroClock(list) => self.put_list_command(0x17, list.as_ref()),
            Command::SetClock { time, list } => {
                self.put_all([0x18]);
                self.put_time(time.to_wire());
                self.put_optional_field(list.as_ref());
            }
            Command::MtcChaseOn(list) => self.put_list_command(0x19, list.as_ref()),
            Command::MtcChaseOff(list) => self.put_list_command(0x1A, list.as_ref()),
            Command::OpenCueList(list) => self.put_list_command(0x1B, Some(list)),
            Command::CloseCueList(list) => self.put_list_command(0x1C, Some(list)),
            Command::OpenCuePath(path) => self.put_list_command(0x1D, Some(path)),
            Command::CloseCuePath(path) => self.put_list_command(0x1E, Some(path)),
            Command::Standby {
                sequence,
                data,
                cue,
            } => {
                self.put_all([0x20]);
                self.put_u7s([U7::MIN; 2]);
                self.put_u14_lsb_first(sequence.to_u14());
                self.put_u7s(*data);
                self.put_cue(cue);
            }
            Command::StandingBy {
                sequence,
                max_time,
                cue,
            } => {
                self.put_all([0x21]);
                self.put_u7s([U7::MIN; 2]);
                self.put_u14_lsb_first(sequence.to_u14());
                self.put_time(max_time.to_wire());
                self.put_optional_cue(cue.as_ref());
            }
            Command::Go2pc {
                sequence,
                data,
                cue,
            } => {
                self.put_all([0x22]);
                self.put_u7s([U7::MIN; 2]);
                self.put_u14_lsb_first(sequence.to_u14());
                self.put_u7s(*data);
                self.put_cue(cue);
            }
            Command::Complete { sequence, cue } => {
                self.put_all([0x23]);
                self.put_u7s([U7::MIN; 2]);
                self.put_u14_lsb_first(sequence.to_u14());
                self.put_optional_cue(cue.as_ref());
            }
            Command::Cancel { sequence, cue } => {
                self.put_all([0x24]);
                self.put_u7s([U7::MIN; 2]);
                self.put_u14_lsb_first(sequence.to_u14());
                self.put_cue(cue);
            }
            Command::Cancelled { status, sequence } => {
                self.put_all([0x25]);
                self.put_u7s([U7::MIN; 2]);
                self.put_u7s(status.to_bytes());
                self.put_u14_lsb_first(sequence.to_u14());
            }
            Command::Abort { status, sequence } => {
                self.put_all([0x26]);
                self.put_u7s([U7::MIN; 2]);
                self.put_u7s(status.to_bytes());
                self.put_u14_lsb_first(sequence.to_u14());
            }
        }
        if message.command.has_checksum() {
            self.put_two_phase_checksum(start + 1);
        }
    }

    /// Fills in the checksum of a two-phase commit message whose `<command_format>` is at
    /// `body`, over `<command_format> <command> <data>` and the device id of the header.
    fn put_two_phase_checksum(&mut self, body: usize) {
        let sent = self.as_slice();
        let checksum = Checksum::new(sent[1], sent[body..].iter().map(|byte| byte.get()));
        self.overwrite(body + Checksum::POSITION.start, &checksum.to_bytes());
    }

    fn put_command(&mut self, code: u8, cue: Option<&Cue>) {
        self.put_all([code]);
        self.put_optional_cue(cue);
    }

    fn put_list_command(&mut self, code: u8, field: Option<&CueField>) {
        self.put_all([code]);
        self.put_optional_field(field);
    }

    fn put_time(&mut self, bytes: [U7; 5]) {
        self.put_u7s(bytes);
    }

    fn put_optional_cue(&mut self, cue: Option<&Cue>) {
        if let Some(cue) = cue {
            self.put_cue(cue);
        }
    }

    /// `<Q_number> [00 <Q_list> [00 <Q_path>]]`.
    fn put_cue(&mut self, cue: &Cue) {
        self.put_ascii(cue.number());
        if let Some(list) = cue.list() {
            self.put_all([0x00]);
            self.put_ascii(list);
            if let Some(path) = cue.path() {
                self.put_all([0x00]);
                self.put_ascii(path);
            }
        }
    }

    fn put_optional_field(&mut self, field: Option<&CueField>) {
        if let Some(field) = field {
            self.put_ascii(field);
        }
    }

    fn put_ascii(&mut self, field: &CueField) {
        self.put_u7s(field.as_bytes().iter().copied().map(U7::masked));
    }
}
