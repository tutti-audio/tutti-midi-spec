//! The Property Exchange message kinds (M2-101 §8, Appendix E). Each test names the
//! property of the spec it holds.

use super::*;

// M2-101 §8: the sub-ID#2 of each chunked message, and the inquiry an ACK names.
#[test]
fn the_kinds_are_the_sub_ids_of_section_8() {
    for (sub, kind, transaction, reply) in [
        (0x34, PeMessageKind::GET_INQUIRY, PeTransaction::Get, false),
        (0x35, PeMessageKind::GET_REPLY, PeTransaction::Get, true),
        (0x36, PeMessageKind::SET_INQUIRY, PeTransaction::Set, false),
        (0x37, PeMessageKind::SET_REPLY, PeTransaction::Set, true),
        (
            0x38,
            PeMessageKind::SUBSCRIPTION_INQUIRY,
            PeTransaction::Subscription,
            false,
        ),
        (
            0x39,
            PeMessageKind::SUBSCRIPTION_REPLY,
            PeTransaction::Subscription,
            true,
        ),
    ] {
        let sub = U7::new(sub).unwrap();
        assert_eq!(PeMessageKind::from_sub_id2(sub), Some(kind));
        assert_eq!(kind.sub_id2(), sub);
        assert_eq!(kind.transaction, transaction);
        assert_eq!(kind.reply, reply);
    }
    assert_eq!(PeMessageKind::from_sub_id2(U7::new(0x3F).unwrap()), None);
    assert_eq!(PeMessageKind::from_sub_id2(U7::new(0x30).unwrap()), None);
}
