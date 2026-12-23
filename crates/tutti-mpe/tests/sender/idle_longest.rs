//! [`IdleLongest`] in the sender.

use tutti_mpe::sender::IdleLongest;

use super::*;

/// A sender that picks by [`IdleLongest`], with one zone: the Manager Ch1 and `members`
/// Members from Ch2, its first note played and ended, so the range is sent.
fn started(members: u8) -> Sender<Zones, IdleLongest> {
    let mut sender = Sender::with_choice(IdleLongest);
    configure(&mut sender, Group::MIN, one_zone(lower(members, 48)));
    feed(&mut sender, 0, note_on(0));
    feed(&mut sender, 0, note_off(0));
    sender
}

/// **Each note has its own Member until none is unoccupied** (M1-100 section 2.2.4.1, page
/// 13; M2-120 section 3.6.1), and a freed Member is taken again after the one idle longest.
///
/// Spec: m1-100/tx/own-channel
#[test]
fn each_note_takes_the_member_idle_longest() {
    let mut s = Sender::with_choice(IdleLongest);
    configure(&mut s, Group::MIN, one_zone(lower(3, 48)));
    for (key, member) in [(60, 1), (64, 2)] {
        let sent = feed(&mut s, 0, note_on(key));
        assert_eq!(notes(&sent), [(member, note_on(key))]);
    }
    assert_eq!(feed(&mut s, 0, note_off(60)), [(1, note_off(60))]);
    for (key, member) in [(67, 3), (71, 1)] {
        let sent = feed(&mut s, 0, note_on(key));
        assert_eq!(notes(&sent), [(member, note_on(key))]);
    }
}

/// **With no unoccupied Member a new note shares one with an existing note** and ends none:
/// the one with the fewest notes, then the one given a note longest ago.
///
/// Spec: m1-100/tx/own-channel
#[test]
fn a_note_shares_the_least_loaded_member_when_none_is_unoccupied() {
    let mut s = started(2);
    let mut play = |key| notes(&feed(&mut s, 0, note_on(key)));
    assert_eq!(play(60), [(2, note_on(60))]);
    assert_eq!(play(64), [(1, note_on(64))]);
    // One each: the one given a note longest ago is Ch3.
    assert_eq!(play(67), [(2, note_on(67))]);
    assert_eq!(play(70), [(1, note_on(70))]);
    // Releasing one of Ch3's two leaves it the least loaded.
    assert_eq!(feed(&mut s, 0, note_off(60)), [(2, note_off(60))]);
    assert_eq!(notes(&feed(&mut s, 0, note_on(72))), [(2, note_on(72))]);
}

/// **A note shares no Member that plays its key while another does not**, since a receiver
/// would end both at one Note Off: Ch3 plays one note, key 60, and Ch2 two, so 60 from
/// another source joins Ch2.
#[test]
fn a_note_does_not_share_a_member_that_plays_its_key() {
    let mut s = started(2);
    for key in [64, 60, 67] {
        feed(&mut s, 0, note_on(key));
    }
    assert_eq!(notes(&feed(&mut s, 1, note_on(60))), [(2, note_on(60))]);
    assert_eq!(feed(&mut s, 1, note_off(60)), [(2, note_off(60))]);
    assert_eq!(feed(&mut s, 0, note_off(60)), [(1, note_off(60))]);
}
