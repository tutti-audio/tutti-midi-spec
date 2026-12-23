//! RP-013's handling of command errors (pp.6 and 51 to 54): which commands of a message with
//! one in error are taken, and what a COMMAND ERROR says of the others.

use tutti_midi1::U7;
use tutti_ump::{Group, sysex7};
use tutti_universal_sysex::machine_control::{
    BytesError, Command, CommandError, ErrorCode, ErrorFlags, ErrorKind, ErrorReport, Event,
    EventDirection, EventFlags, Extension, InformationField, InformationFieldName, Procedure,
    Reassembler, Segment, SegmentBytes, SegmentCount, SegmentPlace, Sequence, Slot,
};
use tutti_universal_sysex::universal::{Read, Reader, RealTime, Received};
use tutti_universal_sysex::{DeviceId, Universal, read};

/// What a device gets for one command: the command, or the error code, the offset and bytes of
/// the command it names, and the PROCEDURE and EVENT flags.
type Got = Result<Command, (ErrorKind, Option<(u8, Vec<u8>)>, bool, bool)>;

fn got(result: Result<Command, CommandError>) -> Got {
    result.map_err(|e| {
        let named = e.command.map(|c| {
            let bytes = c.command.as_slice().iter().map(|b| b.get()).collect();
            (c.offset.get(), bytes)
        });
        (e.error, named, e.procedure_error, e.event_error)
    })
}

fn message(data: &[u8]) -> Vec<u8> {
    [&[0xF0, 0x7F, 0x7F, 0x06][..], data, &[0xF7]].concat()
}

fn parse(bytes: &[u8]) -> Read {
    read(sysex7::Message::try_from(bytes).expect("a framed message"))
}

/// What a device gets from a Command message of `data`.
fn commands_of(data: &[u8]) -> Vec<Got> {
    match parse(&message(data)) {
        Read::Universal(addressed) => match addressed.message {
            Universal::RealTime(RealTime::MachineControl(commands)) => {
                commands.iter().map(Ok).collect()
            }
            other => panic!("{other:?}"),
        },
        Read::MachineControlErrors { commands, .. } => commands.iter().map(got).collect(),
        other => panic!("{data:02X?}: {other:?}"),
    }
}

/// What a device gets from the COMMAND SEGMENTs of `parts`, once the last arrives.
fn reassembled(parts: &[&[u8]]) -> Vec<Got> {
    let mut reassembler = Reassembler::<Command>::new();
    let mut heard = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        let place = if index == 0 {
            SegmentPlace::First
        } else {
            SegmentPlace::Later
        };
        let left = u8::try_from(parts.len() - 1 - index).unwrap();
        let bytes: Vec<U7> = part.iter().map(|&b| U7::new(b).unwrap()).collect();
        let segment = Segment::new(
            place,
            SegmentCount::new(left).unwrap(),
            SegmentBytes::new(&bytes).unwrap(),
        );
        if let Ok(Some(commands)) = reassembler.push(segment) {
            heard = commands.map(got).collect();
        }
    }
    heard
}

/// What a device behind a [`Reader`] gets from each message of `messages`.
fn through_a_reader(messages: &[Vec<u8>]) -> Vec<Vec<Got>> {
    let mut reader = Reader::new(Group::MIN, DeviceId::DEFAULT);
    messages
        .iter()
        .map(|bytes| {
            let framed = sysex7::Message::try_from(&bytes[..]).unwrap();
            let mut heard = Vec::new();
            for packet in framed.packets(Group::MIN) {
                match reader.push(packet) {
                    Some(Received::Message(addressed)) => match addressed.message {
                        Universal::RealTime(RealTime::MachineControl(commands)) => {
                            heard = commands.iter().map(Ok).collect();
                        }
                        other => panic!("{other:?}"),
                    },
                    Some(Received::CommandErrors { commands, .. }) => {
                        heard = commands.iter().map(got).collect();
                    }
                    None => {}
                }
            }
            heard
        })
        .collect()
}

fn named(error: ErrorKind, offset: u8, command: &[u8]) -> Got {
    Err((error, Some((offset, command.to_vec())), false, false))
}

const PLAY: u8 = 0x02;
const STOP: u8 = 0x01;
/// LOCATE (target) at minute 60, which no time code has.
const BAD_LOCATE: [u8; 8] = [0x44, 0x06, 0x01, 0x00, 0x3C, 0x00, 0x00, 0x00];

/// RP-013 p.53: unrecognized command data (`42`) costs its own command only; the message goes
/// on at the next boundary. p.6: a device in its default state takes the error-free commands.
///
/// Spec: rp-013/p.6#3, rp-013/p.53#3, rp-013/p.53#5
#[test]
fn a_command_with_unrecognized_data_is_passed_over_and_the_next_is_taken() {
    let data = [&[PLAY][..], &BAD_LOCATE, &[STOP]].concat();
    assert_eq!(
        commands_of(&data),
        [
            Ok(Command::Play),
            named(ErrorKind::UnrecognizedCommandData, 4, &BAD_LOCATE),
            Ok(Command::Stop),
        ]
    );
}

/// RP-013 pp.28, 35, 38 and 39: a sub-command no table defines is `41`, named at its byte, and
/// the message goes on.
///
/// Spec: rp-013/p.53#4, rp-013/p.52#3
#[test]
fn an_unrecognized_sub_command_is_named_at_its_byte() {
    for command in [
        [0x43, 0x02, 0x02, 0x01],
        [0x44, 0x02, 0x02, 0x08],
        [0x50, 0x02, 0x04, 0x01],
        [0x51, 0x02, 0x04, 0x01],
        [0x52, 0x02, 0x02, 0x01],
    ] {
        let data = [&command[..], &[PLAY]].concat();
        assert_eq!(
            commands_of(&data),
            [
                named(ErrorKind::UnrecognizedSubCommand, 2, &command),
                Ok(Command::Play)
            ]
        );
    }
}

/// RP-013 p.52: a count that runs past the sysex is `03`, a major error: the commands before
/// it are taken and nothing after its start is read.
///
/// Spec: rp-013/p.52#7, rp-013/p.52#10, rp-013/p.52#4
#[test]
fn a_count_past_the_end_of_the_sysex_stops_the_message_at_that_command() {
    let data = [PLAY, STOP, 0x44, 0x09, 0x01, PLAY];
    assert_eq!(
        commands_of(&data),
        [
            Ok(Command::Play),
            Ok(Command::Stop),
            named(ErrorKind::CommandCount, 1, &[0x44, 0x09, 0x01, PLAY]),
        ]
    );
}

/// RP-013 p.52: a sysex that ends before a command's count or name is whole is `02`, major,
/// and its COMMAND ERROR names no command.
///
/// Spec: rp-013/p.52#2, rp-013/p.52#7, rp-013/p.52#10
#[test]
fn a_cut_message_delivers_what_came_before_the_cut() {
    for tail in [&[0x44][..], &[0x00], &[0x00, 0x00]] {
        let data = [&[PLAY, STOP][..], tail].concat();
        assert_eq!(
            commands_of(&data),
            [
                Ok(Command::Play),
                Ok(Command::Stop),
                Err((ErrorKind::CommandSysexLength, None, false, false)),
            ],
            "{data:02X?}"
        );
    }
}

/// RP-013 p.52: `00 00 00` where a name is due is `08`, major, whether it names a command or
/// stands in a command's data.
///
/// Spec: rp-013/p.52#13, rp-013/p.52#7
#[test]
fn a_third_extension_level_is_a_major_error() {
    assert_eq!(
        commands_of(&[PLAY, 0x00, 0x00, 0x00, STOP]),
        [
            Ok(Command::Play),
            named(ErrorKind::IllegalNameExtension, 2, &[0x00, 0x00, 0x00]),
        ]
    );
    let read = [0x42, 0x03, 0x00, 0x00, 0x00];
    assert_eq!(
        commands_of(&[&read[..], &[STOP]].concat()),
        [named(ErrorKind::IllegalNameExtension, 4, &read)]
    );
}

/// RP-013 p.52: `7F` as the name of a group assigned (`05`), a procedure assembled or
/// executed (`06`), or an event defined or tested (`07`) is a major error.
///
/// Spec: rp-013/p.52#12, rp-013/p.52#7
#[test]
fn a_reserved_name_is_a_major_error() {
    use ErrorKind::{IllegalEventName, IllegalGroupName, IllegalProcedureName};
    for (command, error) in [
        (&[0x52, 0x03, 0x00, 0x7F, 0x01][..], IllegalGroupName),
        (&[0x50, 0x03, 0x00, 0x7F, PLAY], IllegalProcedureName),
        (&[0x50, 0x02, 0x03, 0x7F], IllegalProcedureName),
        (
            &[0x51, 0x07, 0x00, 0x7F, 0x00, 0x01, 0x08, PLAY, PLAY],
            IllegalEventName,
        ),
        (&[0x51, 0x02, 0x03, 0x7F], IllegalEventName),
    ] {
        let data = [&[STOP][..], command, &[PLAY]].concat();
        assert_eq!(
            commands_of(&data),
            [Ok(Command::Stop), named(error, 3, command)],
            "{command:02X?}"
        );
    }
}

/// RP-013 pp.52 and 53: in a WRITE, a field count that runs past the data is `04`, major, and
/// field data that does not read is `62`, which the message goes on after.
///
/// Spec: rp-013/p.52#11, rp-013/p.53#6
#[test]
fn a_write_in_error_is_04_for_a_count_and_62_for_data() {
    let count = [0x40, 0x03, 0x4F, 0x05, 0x01];
    assert_eq!(
        commands_of(&[&[PLAY][..], &count, &[STOP]].concat()),
        [
            Ok(Command::Play),
            named(ErrorKind::FieldCountDuringWrite, 3, &count),
        ]
    );
    // SELECTED TIME CODE at minute 60.
    let value = [0x40, 0x06, 0x01, 0x00, 0x3C, 0x00, 0x00, 0x00];
    assert_eq!(
        commands_of(&[&value[..], &[STOP]].concat()),
        [
            named(ErrorKind::UnrecognizedFieldData, 4, &value),
            Ok(Command::Stop),
        ]
    );
}

/// RP-013 pp.34, 37 and 53: a definition holding what it may not is in error (`46` to `49`),
/// the whole definition is passed over, and the message goes on after it. The flags say which
/// pre-check found it.
///
/// Spec: rp-013/p.53#8, rp-013/p.53#9, rp-013/p.51#4
#[test]
fn a_definition_that_nests_is_passed_over_whole() {
    use ErrorKind::{
        NestedEventDefine, NestedProcedureAssemble, ProcedureAssembleInEventDefine,
        RecursiveProcedureExecute,
    };
    let assemble = [0x50, 0x02, 0x00, 0x02];
    let define = [0x51, 0x07, 0x00, 0x01, 0x00, 0x01, 0x08, PLAY, PLAY];
    let cases: [(Vec<u8>, ErrorKind, bool, bool); 4] = [
        (
            [&[0x50, 0x06, 0x00, 0x01][..], &assemble].concat(),
            NestedProcedureAssemble,
            true,
            false,
        ),
        (
            vec![0x50, 0x06, 0x00, 0x01, 0x50, 0x02, 0x03, 0x01],
            RecursiveProcedureExecute,
            true,
            false,
        ),
        (
            [&[0x51, 0x0E, 0x00, 0x02, 0x00, 0x01, 0x08][..], &define].concat(),
            NestedEventDefine,
            false,
            true,
        ),
        (
            [&[0x51, 0x09, 0x00, 0x02, 0x00, 0x01, 0x08][..], &assemble].concat(),
            ProcedureAssembleInEventDefine,
            false,
            true,
        ),
    ];
    for (command, error, procedure, event) in cases {
        let heard = commands_of(&[&command[..], &[STOP]].concat());
        let [
            Err((found, Some((_, bytes)), in_procedure, in_event)),
            Ok(Command::Stop),
        ] = &heard[..]
        else {
            panic!("{command:02X?}: {heard:?}");
        };
        assert_eq!(
            (*found, *in_procedure, *in_event),
            (error, procedure, event)
        );
        assert_eq!(bytes, &command);
    }
}

/// RP-013 p.53: an error in a command inside a PROCEDURE costs the whole PROCEDURE; p.54
/// note 2 (d): a major one, an event named `7F` inside it, ends the message.
///
/// Spec: rp-013/p.53#9, rp-013/p.54#1, rp-013/p.51#4
#[test]
fn an_error_in_an_embedded_command_is_the_definitions() {
    let soft = [&[0x50, 0x0A, 0x00, 0x01][..], &BAD_LOCATE].concat();
    assert_eq!(
        commands_of(&[&soft[..], &[STOP]].concat()),
        [
            Err((
                ErrorKind::UnrecognizedCommandData,
                Some((8, soft.clone())),
                true,
                false
            )),
            Ok(Command::Stop),
        ]
    );
    let major = [
        0x50, 0x0B, 0x00, 0x01, 0x51, 0x07, 0x00, 0x7F, 0x00, 0x01, 0x08, PLAY, PLAY,
    ];
    assert_eq!(
        commands_of(&[&major[..], &[STOP]].concat()),
        [Err((
            ErrorKind::IllegalEventName,
            Some((7, major.to_vec())),
            true,
            false
        ))]
    );
}

/// RP-013 p.53: the immediate operational errors of an embedded command come when it is executed,
/// not when it is defined: a PROCEDURE that executes a procedure no one defined reads.
///
/// Spec: rp-013/p.53#2
#[test]
fn an_embedded_command_raises_no_operational_error_when_it_is_defined() {
    let heard = commands_of(&[0x50, 0x06, 0x00, 0x01, 0x50, 0x02, 0x03, 0x05, STOP]);
    assert!(
        matches!(heard[..], [Ok(Command::Procedure(_)), Ok(Command::Stop)]),
        "{heard:?}"
    );
}

/// RP-013 pp.2 and 52: a message longer than a receiver takes is a receive buffer overflow
/// (`01`), which names no command, and no command of it is taken.
///
/// Spec: rp-013/p.52#2, rp-013/p.52#9
#[test]
fn a_message_past_48_bytes_is_a_receive_buffer_overflow() {
    assert_eq!(
        commands_of(&[STOP; 49]),
        [Err((ErrorKind::ReceiveBufferOverflow, None, false, false))]
    );
}

/// RP-013 p.52: the command goes into COMMAND ERROR in its entirety, cut where the response
/// could not hold it: the field written from any error fits one message.
///
/// Spec: rp-013/p.52#4
#[test]
fn a_long_command_in_error_is_cut_to_fit_the_command_error_field() {
    let mut data = vec![0x40, 0x2D, 0x01, 0x00, 0x3C, 0x00, 0x00, 0x00];
    data.extend([0x7C; 39]);
    let Read::MachineControlErrors { commands, .. } = parse(&message(&data)) else {
        panic!("in error");
    };
    let error = commands.iter().next().unwrap().unwrap_err();
    let command = error.command.unwrap();
    assert_eq!(command.command.as_slice().len(), 41);
    let mut response = Sequence::<InformationField>::new();
    response
        .push(&InformationField::CommandError(ErrorReport {
            flags: ErrorFlags {
                halted: true,
                procedure_error: error.procedure_error,
                event_error: error.event_error,
                unsolicited: true,
                sent_before: false,
            },
            level: U7::MAX,
            error: ErrorCode::Kind(error.error),
            command: Some(command),
        }))
        .unwrap();
    assert_eq!(response.as_slice().len(), 48);
}

/// RP-013 p.52: after a major error a device goes back to normal operation as soon as it
/// can: the next message is read as any other. A [`Reader`] hands over the message in error.
///
/// Spec: rp-013/p.52#8, rp-013/p.6#3
#[test]
fn a_reader_delivers_the_commands_of_a_message_in_error_and_reads_the_next() {
    let bad = message(&[PLAY, 0x44, 0x09]);
    assert_eq!(
        through_a_reader(&[bad, message(&[STOP])]),
        [
            vec![
                Ok(Command::Play),
                named(ErrorKind::CommandCount, 1, &[0x44, 0x09]),
            ],
            vec![Ok(Command::Stop)],
        ]
    );
}

/// RP-013 p.40: segmented commands are executed as if they had come in one sysex, so their
/// errors are handled the same way.
///
/// Spec: rp-013/p.40#2
#[test]
fn a_reassembled_string_handles_its_errors_as_one_message_does() {
    let data = [&[PLAY][..], &BAD_LOCATE, &[STOP]].concat();
    let heard = reassembled(&[&data[..4], &data[4..]]);
    assert_eq!(heard, commands_of(&data));
    assert_eq!(heard.len(), 3);
}

/// RP-013 p.6: a device that handles command errors has all three messages: COMMAND ERROR,
/// COMMAND ERROR LEVEL (p.54, written by the controller, read back by it) and COMMAND ERROR
/// RESET.
///
/// Spec: rp-013/p.6#4
#[test]
fn the_three_command_error_messages_read() {
    let level = InformationField::CommandErrorLevel(U7::new(0x3F).unwrap());
    let mut written = Sequence::<InformationField>::new();
    written.push(&level).unwrap();
    assert_eq!(
        commands_of(&[0x0C, 0x42, 0x02, 0x43, 0x44, 0x40, 0x03, 0x44, 0x01, 0x3F]),
        [
            Ok(Command::CommandErrorReset),
            Ok(Command::Read({
                let mut names = Sequence::new();
                for code in [0x43, 0x44] {
                    let extension = Extension::Base;
                    names
                        .push(
                            &InformationFieldName::new(extension, U7::new(code).unwrap()).unwrap(),
                        )
                        .unwrap();
                }
                names
            })),
            Ok(Command::Write(written)),
        ]
    );
}

/// Asserts that each command of `cases` alone reads as its error at its offset.
fn assert_offsets(cases: &[(&[u8], ErrorKind, u8)]) {
    for &(command, error, offset) in cases {
        let heard = commands_of(command);
        let [Err((found, Some((at, _)), _, _))] = &heard[..] else {
            panic!("{command:02X?}: {heard:?}");
        };
        assert_eq!((*found, *at), (error, offset), "{command:02X?}");
    }
}

/// RP-013 p.52: the offset is that of the byte which caused the error, from the first byte of
/// the command: a value out of its range or against the bytes before it.
///
/// Spec: rp-013/p.52#3
#[test]
fn the_offset_of_a_bad_value_is_its_byte() {
    use ErrorKind::{UnrecognizedCommandData as Data, UnrecognizedFieldData as Field};
    assert_offsets(&[
        // LOCATE (target): hour 24, subframes 100, a blank code with a frame, and status
        // where subframes are due.
        (&[0x44, 0x06, 0x01, 0x18, 0x00, 0x00, 0x00, 0x00], Data, 3),
        (&[0x44, 0x06, 0x01, 0x00, 0x00, 0x00, 0x00, 0x64], Data, 7),
        (&[0x44, 0x06, 0x01, 0x00, 0x00, 0x40, 0x01, 0x00], Data, 6),
        (&[0x44, 0x06, 0x01, 0x00, 0x00, 0x00, 0x20, 0x00], Data, 6),
        // GENERATOR COMMAND 03.
        (&[0x4A, 0x01, 0x03], Data, 2),
        // EVENT [DEFINE] with a reserved flag bit.
        (
            &[0x51, 0x07, 0x00, 0x01, 0x08, 0x01, 0x08, PLAY, PLAY],
            Data,
            4,
        ),
        // WRITE: the third group of the user bits, and a short time code's frame 30.
        (
            &[
                0x40, 0x0B, 0x47, 0x09, 0x01, 0x02, 0x10, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            ],
            Field,
            6,
        ),
        (&[0x40, 0x03, 0x21, 0x1E, 0x00], Field, 3),
    ]);
}

/// RP-013 p.52: data past its layout is in error at its first byte past it; data that ends
/// before its layout is complete at the count that ended it.
///
/// Spec: rp-013/p.52#3
#[test]
fn the_offset_of_a_wrong_length_is_the_byte_past_it_or_the_count() {
    use ErrorKind::{UnrecognizedCommandData as Data, UnrecognizedFieldData as Field};
    assert_offsets(&[
        (
            &[0x44, 0x07, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01],
            Data,
            8,
        ),
        (&[0x45, 0x04, 0x00, 0x00, 0x00, 0x00], Data, 5),
        (&[0x44, 0x02, 0x01, 0x61], Data, 1),
        (&[0x48, 0x00], Data, 1),
        // An EVENT of two commands, and of none.
        (
            &[0x51, 0x07, 0x00, 0x01, 0x00, 0x01, 0x08, PLAY, STOP],
            Data,
            8,
        ),
        (&[0x51, 0x05, 0x00, 0x01, 0x00, 0x01, 0x08], Data, 1),
        // WRITE ends inside a time code, and a MOTION CONTROL TALLY's own count is short.
        (&[0x40, 0x03, 0x01, 0x00, 0x00], Field, 1),
        (&[0x40, 0x03, 0x48, 0x01, 0x01], Field, 3),
    ]);
}

/// RP-013 p.52: the offset counts every byte of the command, the extension prefix of a name
/// (p.5) among them.
///
/// Spec: rp-013/p.52#3
#[test]
fn the_offset_counts_the_extension_prefix_of_a_name() {
    use ErrorKind::{UnrecognizedCommandData as Data, UnrecognizedFieldData as Field};
    assert_offsets(&[
        // LOCATE to the extended register `00 08`, and a byte after it.
        (&[0x44, 0x04, 0x00, 0x00, 0x08, 0x05], Data, 5),
        // MASKED WRITE of the extended field `00 4F`, and a byte after it.
        (&[0x41, 0x06, 0x00, 0x4F, 0x02, 0x7F, 0x01, 0x05], Data, 7),
        // WRITE of an extended field, then SELECTED TIME CODE at minute 60.
        (
            &[
                0x40, 0x0B, 0x00, 0x56, 0x02, 0x01, 0x02, 0x01, 0x00, 0x3C, 0x00, 0x00, 0x00,
            ],
            Field,
            9,
        ),
    ]);
}

/// RP-013 p.52: the offset of an error inside a definition counts from the first byte of the
/// definition, the command COMMAND ERROR names.
///
/// Spec: rp-013/p.52#3
#[test]
fn the_offset_inside_a_definition_counts_from_the_definition() {
    use ErrorKind::{
        NestedProcedureAssemble, UnrecognizedCommandData as Data, UnrecognizedSubCommand,
    };
    assert_offsets(&[
        // A PROCEDURE whose LOCATE has an extended name and a byte too many.
        (
            &[0x50, 0x08, 0x00, 0x01, 0x44, 0x04, 0x00, 0x00, 0x08, 0x05],
            Data,
            9,
        ),
        // An EVENT whose LOCATE is at minute 60.
        (
            &[
                0x51, 0x0D, 0x00, 0x01, 0x00, 0x01, 0x08, 0x44, 0x06, 0x01, 0x00, 0x3C, 0x00, 0x00,
                0x00,
            ],
            Data,
            11,
        ),
        // A PROCEDURE that ends inside its command: its own count.
        (&[0x50, 0x03, 0x00, 0x01, 0x44], Data, 1),
        (
            &[0x50, 0x06, 0x00, 0x01, 0x50, 0x02, 0x00, 0x02],
            NestedProcedureAssemble,
            4,
        ),
        (
            &[0x50, 0x06, 0x00, 0x01, 0x44, 0x02, 0x02, 0x08],
            UnrecognizedSubCommand,
            6,
        ),
    ]);
}

/// The list of `command`, checked.
fn listed(command: Command) -> Sequence<Command> {
    let mut list = Sequence::new();
    list.push(&command).unwrap();
    list
}

/// The code a push of `command` is refused with.
fn refusal(command: &Command) -> Option<ErrorKind> {
    let mut list = listed(Command::Play);
    let refused = list.push(command);
    assert_eq!(
        refused.is_err(),
        list == listed(Command::Play),
        "a refused push changes nothing"
    );
    match refused {
        Err(BytesError::CommandInError(error)) => Some(error),
        _ => None,
    }
}

/// RP-013 pp.34 and 37: a PROCEDURE holds no PROCEDURE [ASSEMBLE] and no EXECUTE of itself;
/// an EVENT holds one command, no EVENT [DEFINE] and no PROCEDURE [ASSEMBLE]. A sender
/// cannot write what they forbid.
///
/// Spec: rp-013/p.34#2, rp-013/p.36#1
#[test]
fn a_definition_holding_what_it_may_not_cannot_be_written() {
    let slot = |number| Slot::new(number).unwrap();
    let assemble = |number, commands| {
        Command::Procedure(Procedure::Assemble {
            procedure: slot(number),
            commands,
        })
    };
    let execute = |number| Command::Procedure(Procedure::Execute(slot(number)));
    let define = |command| {
        let extension = Extension::Base;
        let name = |code| InformationFieldName::new(extension, U7::new(code).unwrap()).unwrap();
        Command::Event(Event::Define {
            event: slot(1),
            flags: EventFlags {
                direction: EventDirection::Forward,
                all_speeds: false,
                keep: false,
            },
            trigger_source: name(0x01),
            time: name(0x08),
            command,
        })
    };
    let inner = assemble(2, listed(Command::Stop));
    let event = define(listed(Command::Play));
    let mut two = listed(Command::Play);
    two.push(&Command::Stop).unwrap();

    use ErrorKind::{
        NestedEventDefine, NestedProcedureAssemble, ProcedureAssembleInEventDefine,
        RecursiveProcedureExecute, UnrecognizedCommandData,
    };
    assert_eq!(
        refusal(&assemble(1, listed(inner))),
        Some(NestedProcedureAssemble)
    );
    assert_eq!(
        refusal(&assemble(1, listed(execute(1)))),
        Some(RecursiveProcedureExecute)
    );
    assert_eq!(refusal(&define(listed(event))), Some(NestedEventDefine));
    assert_eq!(
        refusal(&define(listed(inner))),
        Some(ProcedureAssembleInEventDefine)
    );
    assert_eq!(refusal(&define(two)), Some(UnrecognizedCommandData));
    assert_eq!(
        refusal(&define(Sequence::new())),
        Some(UnrecognizedCommandData)
    );
    // Another procedure may be executed, and an EVENT defined, inside a PROCEDURE.
    assert_eq!(refusal(&assemble(1, listed(execute(2)))), None);
    assert_eq!(refusal(&assemble(1, listed(event))), None);
}
