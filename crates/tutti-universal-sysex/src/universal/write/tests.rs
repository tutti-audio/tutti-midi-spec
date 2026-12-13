use super::*;
use crate::MtcLabels;
use crate::UniversalRead;
use crate::file_dump::{FileDump, FileName, FileRequest, FileType};
use crate::machine_control::{MmcCommand, MmcSequence, MmcSubframes};
use crate::mtc::cueing::{MtcCueTime, MtcCueing, MtcSetUp, MtcSetUpAction};
use crate::mtc::user_bits::MtcUserBits;
use crate::notation::{BarNumber, Notation};
use crate::sample_dump::SampleDump;
use crate::show_control::{ShowCommand, ShowCommandFormat, ShowControl, ShowCue};
use crate::{MtcRate, MtcTimeCode, Recipient, SysexDeviceId, read};
use tutti_midi1::identity::SoftwareRevision;
use tutti_midi1::sysex::ManufacturerId;
use tutti_ump::sysex7;

/// A distinct index for each variant: the match is exhaustive here, so a
/// variant added to `Universal` fails to compile until it has a sample.
const fn index(message: &Universal) -> usize {
    match message {
        Universal::IdentityRequest => 0,
        Universal::IdentityReply(_) => 1,
        Universal::GeneralMidi(_) => 2,
        Universal::MasterVolume(_) => 3,
        Universal::MasterBalance(_) => 4,
        Universal::MasterFineTuning(_) => 5,
        Universal::MasterCoarseTuning(_) => 6,
        Universal::Tuning(_) => 7,
        Universal::MtcFullMessage(_) => 8,
        Universal::MachineControl(_) => 9,
        Universal::ShowControl(_) => 10,
        Universal::SampleDump(_) => 11,
        Universal::Notation(_) => 12,
        Universal::MtcSetUp(_) => 13,
        Universal::MtcCueing(_) => 14,
        Universal::FileDump(_) => 15,
        Universal::MtcUserBits(_) => 16,
        Universal::Dls(_) => 17,
        Universal::FileReference(_) => 18,
        Universal::VisualControl(_) => 19,
        Universal::GlobalParameter(_) => 20,
        Universal::ControllerDestination(_) => 21,
        Universal::KeyBasedControl(_) => 22,
        Universal::ScalablePolyphony(_) => 23,
        Universal::MobilePhone(_) => 24,
    }
}

/// Every variant of `Universal` has a payload, and `read` gives back the
/// message it was written from, to each kind of recipient. The forms of
/// `TuningMessage` are read back one by one in the `write` module of
/// `tests/wire/universal.rs`; one sample of each nested kind is enough here.
///
/// Spec: m1/p.34#1
#[test]
fn every_universal_message_is_written_and_read_back() {
    let samples = [
        Universal::IdentityRequest,
        Universal::IdentityReply(DeviceIdentity {
            manufacturer: ManufacturerId::of([0x41, 0, 0]),
            family: [U7::new(1).unwrap(), U7::new(2).unwrap()],
            model: [U7::new(3).unwrap(), U7::new(4).unwrap()],
            revision: SoftwareRevision::from([
                U7::new(5).unwrap(),
                U7::new(6).unwrap(),
                U7::new(7).unwrap(),
                U7::new(8).unwrap(),
            ]),
        }),
        Universal::GeneralMidi(GeneralMidiMode::On),
        Universal::GeneralMidi(GeneralMidiMode::Level2On),
        Universal::MasterVolume(U14::new(0x1234).unwrap()),
        Universal::MasterBalance(U14::new(0x0102).unwrap()),
        Universal::MasterFineTuning(U14::new(0x2000).unwrap()),
        Universal::MasterCoarseTuning(U7::new(0x40).unwrap()),
        Universal::Tuning(TuningMessage::DumpRequest {
            bank: None,
            program: U7::new(3).unwrap(),
        }),
        Universal::MtcFullMessage(
            MtcTimeCode::new(
                MtcRate::Fps30,
                MtcLabels {
                    hours: 1,
                    minutes: 2,
                    seconds: 3,
                    frames: 4,
                },
            )
            .unwrap(),
        ),
        Universal::MachineControl(MmcSequence::<MmcCommand>::stop()),
        Universal::ShowControl(
            ShowControl::new(
                ShowCommandFormat::Lighting,
                ShowCommand::Go(Some(ShowCue::new("5").unwrap())),
            )
            .unwrap(),
        ),
        Universal::SampleDump(SampleDump::Request(U14::new(300).unwrap())),
        Universal::Notation(Notation::BarNumber(BarNumber::Unknown)),
        Universal::MtcSetUp(MtcSetUp {
            time: MtcCueTime {
                time_code: MtcTimeCode::new(
                    MtcRate::Fps25,
                    MtcLabels {
                        hours: 1,
                        minutes: 2,
                        seconds: 3,
                        frames: 4,
                    },
                )
                .unwrap(),
                subframes: MmcSubframes::new(50).unwrap(),
            },
            action: MtcSetUpAction::DeleteCuePoint(U14::new(9).unwrap()),
        }),
        Universal::MtcCueing(MtcCueing::SystemStop),
        Universal::FileDump(FileDump::Request(FileRequest {
            source: SysexDeviceId::new(2).unwrap(),
            file_type: FileType::MIDI,
            name: FileName::new("a.mid").unwrap(),
        })),
        Universal::MtcUserBits(MtcUserBits::from_characters(*b"TAKE")),
        Universal::Dls(crate::dls::DlsControl::On),
        Universal::FileReference(crate::file_reference::FileReference::Close {
            context: U14::new(5).unwrap(),
        }),
        Universal::VisualControl(crate::visual_control::VisualControl::on()),
        Universal::GlobalParameter(crate::global_parameter::GlobalParameterControl::new(
            crate::global_parameter::SlotPath::gm2_reverb(),
            crate::global_parameter::ParameterWidth::new(1).unwrap(),
            crate::global_parameter::ValueWidth::new(1).unwrap(),
        )),
        Universal::ControllerDestination(
            crate::controller_destination::ControllerDestination::new(
                crate::controller_destination::ControlSource::ChannelPressure,
                tutti_midi1::MidiChannel::new(0).unwrap(),
            ),
        ),
        Universal::KeyBasedControl(crate::key_based::KeyBasedControl::new(
            tutti_midi1::MidiChannel::new(9).unwrap(),
            tutti_midi1::channel_voice::NoteNumber::new(36).unwrap(),
        )),
        Universal::ScalablePolyphony(crate::scalable_polyphony::MipTable::new()),
        Universal::MobilePhone(crate::mobile_phone::MobilePhoneControl {
            class: crate::mobile_phone::PhoneClass::Standard(tutti_ump::reserved::Field::Value(
                crate::mobile_phone::DeviceClass::Vibrator,
            )),
            index: crate::mobile_phone::ALL_INSTANCES,
            command: crate::mobile_phone::PhoneCommand::On,
        }),
    ];
    let mut seen = [false; 25];
    for message in samples {
        seen[index(&message)] = true;
        for destination in [
            Recipient::AllCall,
            Recipient::Device(SysexDeviceId::new(5).unwrap()),
        ] {
            let payload = Addressed {
                destination,
                message,
            }
            .payload();
            let mut framed = alloc::vec![0xF0];
            framed.extend(payload.as_slice().iter().map(|b| b.get()));
            framed.push(0xF7);
            let read = read(sysex7::Message::try_from(&framed[..]).unwrap());
            assert_eq!(
                read,
                UniversalRead::Universal(Addressed {
                    destination,
                    message
                })
            );
        }
    }
    assert!(seen.iter().all(|&s| s), "a variant has no sample");
}
