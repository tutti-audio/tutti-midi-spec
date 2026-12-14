//! The Property Exchange message kinds (M2-101 §8, Appendix E). Each test names the
//! property of the spec it holds.

use super::*;

// M2-101 §8: the sub-ID#2 of each chunked message, and the inquiry an ACK names.
#[test]
fn the_kinds_are_the_sub_ids_of_section_8() {
    for (sub, kind, transaction, reply) in [
        (0x34, MessageKind::GET_INQUIRY, Transaction::Get, false),
        (0x35, MessageKind::GET_REPLY, Transaction::Get, true),
        (0x36, MessageKind::SET_INQUIRY, Transaction::Set, false),
        (0x37, MessageKind::SET_REPLY, Transaction::Set, true),
        (
            0x38,
            MessageKind::SUBSCRIPTION_INQUIRY,
            Transaction::Subscription,
            false,
        ),
        (
            0x39,
            MessageKind::SUBSCRIPTION_REPLY,
            Transaction::Subscription,
            true,
        ),
    ] {
        let sub = U7::new(sub).unwrap();
        assert_eq!(MessageKind::from_sub_id2(sub), Some(kind));
        assert_eq!(kind.sub_id2(), sub);
        assert_eq!(kind.transaction, transaction);
        assert_eq!(kind.reply, reply);
    }
    assert_eq!(MessageKind::from_sub_id2(U7::new(0x3F).unwrap()), None);
    assert_eq!(MessageKind::from_sub_id2(U7::new(0x30).unwrap()), None);
}
