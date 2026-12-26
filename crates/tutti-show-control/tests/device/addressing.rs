//! Which messages are for a device, and what it drops of those it takes.

use tutti_show_control::GroupId;
use tutti_universal_sysex::show_control::{CommandFormat, CueField};

use crate::rig::*;

/// Spec: rp-002/2.2#2
#[test]
fn a_device_answers_to_its_id_and_to_the_all_call() {
    for (to, starts_the_cue) in [(ID, true), (ALL_CALL, true), (0x02, false), (0x70, false)] {
        let mut device = device(&[&["1"]]);
        let asked = send(&mut device, &message_from(to, LIGHTING, GO, &[]));
        assert_eq!(!asked.is_empty(), starts_the_cue, "{to:02X}");
    }
}

#[test]
fn a_device_answers_to_the_groups_it_is_in() {
    let group = GroupId::new(0x72).unwrap();
    for (to, starts_the_cue) in [(0x72, true), (0x70, false), (0x73, false), (ID, true)] {
        let mut device = device_with(config().with_group(group), &[&["1"]]);
        let asked = send(&mut device, &message_from(to, LIGHTING, GO, &[]));
        assert_eq!(!asked.is_empty(), starts_the_cue, "{to:02X}");
    }
}

/// Spec: rp-002/2.2#4
#[test]
fn both_the_device_id_and_the_format_must_match() {
    for (to, format) in [(ID, SOUND), (0x02, LIGHTING), (0x02, SOUND)] {
        let mut device = device(&[&["1"]]);
        let asked = send(&mut device, &message_from(to, format, GO, &[]));
        assert_eq!(asked, [], "{to:02X} {format:02X}");
        // Another device's message is nothing this one ignored.
        assert_eq!(device.ignored_commands(), 0);
    }
    let both = config().with_format(CommandFormat::Sound);
    let mut device = device_with(both, &[&["1"], &["2"]]);
    let asked = send(&mut device, &message_from(ID, SOUND, GO, &[]));
    assert_eq!(asked, starts(&[&["1"]]));
}

/// Spec: rp-002/4.1#2
#[test]
fn a_device_accepts_the_all_types_format() {
    let mut device = device(&[&["1"]]);
    let asked = send(&mut device, &message_from(ID, ALL_TYPES, GO, &[]));
    assert_eq!(asked, starts(&[&["1"]]));
}

/// A device without cue lists discards everything from the list's delimiter, and one without cue
/// paths everything from the path's.
///
/// Spec: rp-002/3.1#4
#[test]
fn a_list_or_path_the_device_does_not_support_is_discarded() {
    let named = message(GO, &names(&["2", "8", "9"]));
    let mut plain = device_with(config().without_cue_lists(), &[&["1"], &["2"]]);
    assert_eq!(send(&mut plain, &named), starts(&[&["2"]]));
    let mut pathless = device_with(config().without_cue_paths(), &[&["2", "8"], &["2", "7"]]);
    assert_eq!(send(&mut pathless, &named), starts(&[&["2", "8"]]));
}

/// Spec: rp-002/3.1#5
#[test]
fn subsections_past_those_supported_are_cut_off_and_counted() {
    let one = config().with_max_subsections(1);
    let mut device = device_with(one, &[&["235.3", "36.6"]]);
    let named = message(GO, &names(&["235.3.7.8", "36.6.1"]));
    assert_eq!(send(&mut device, &named), starts(&[&["235.3", "36.6"]]));
    assert_eq!(device.cut_fields(), 2);
    // Two points are one, before the cut and after.
    let named = message(GO, &names(&["235..3..7", "36.6"]));
    assert_eq!(send(&mut device, &named), starts(&[&["235.3", "36.6"]]));
    assert_eq!(device.cut_fields(), 3);
}

/// A command that names no path means the base path, and one that names no list every list.
///
/// Spec: rp-002/3.1#6
#[test]
fn a_command_without_a_list_or_path_uses_the_current_ones() {
    let cues: &[&[&str]] = &[&["5", "1"], &["5", "2"], &["5", "1", "4"]];
    let mut pathless = device(cues);
    let asked = send(&mut pathless, &message(GO, &names(&["5"])));
    assert_eq!(asked, starts(&[&["5", "1"], &["5", "2"]]));

    let based = config().with_base_path(CueField::new("4").unwrap());
    let mut device = device_with(based, cues);
    let asked = send(&mut device, &message(GO, &names(&["5"])));
    assert_eq!(asked, starts(&[&["5", "1", "4"]]));
}
