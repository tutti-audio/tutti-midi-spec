//! Tests of the client subscription.

use crate::testing::*;
use crate::*;
use tutti_midi_ci::CiMessage;
use tutti_midi_ci::PeCiMessage;
use tutti_midi_ci::PeHeader;
use tutti_midi_ci::PeJson;
use tutti_midi_ci::PeMessageKind;
use tutti_midi_ci::PeStatus;
use tutti_midi_ci::PeUpdateCommand;

// M2-103 §11.1: a `full` update of a Simple Property Resource is the value, which is
// the whole Property Data (§11.1.1).
/// Spec: m2-103/11.1.1#3
#[test]
fn a_full_update_of_a_simple_resource_is_its_value() {
    let (mut script, id) = subscribed_script();
    script.events.clear();
    script.subscription(5, update(PeUpdateCommand::Full, &id), b"true");
    assert!(matches!(
        script.events.as_slice(),
        [ResourceEvent::Updated {
            data: PeData::LocalOn(true),
            how: UpdateKind::Full,
            ..
        }]
    ));
}

// M2-103 §11.2: an Initiator that receives a `partial` or a `full` it cannot handle
// replies with success and Gets the Resource to stay in step.
/// Spec: m2-103/11.2#3
#[test]
fn an_update_that_cannot_be_applied_is_answered_and_the_resource_got_again() {
    let (mut script, id) = subscribed_script();
    script.events.clear();
    let gets = sent_gets(&script);
    let replied_with = |script: &Script| {
        script.sent.iter().rev().find_map(|m| match m {
            CiMessage::PropertyExchange {
                message: PeCiMessage::Chunk { kind, chunk },
                ..
            } if *kind == PeMessageKind::SUBSCRIPTION_REPLY => {
                match PeHeader::try_from(chunk.header()) {
                    Ok(PeHeader::Reply(r)) => Some(r.status),
                    _ => None,
                }
            }
            _ => None,
        })
    };
    // The pointer names no place in a boolean.
    script.subscription(
        6,
        update(PeUpdateCommand::Partial, &id),
        br#"{"/nowhere":1}"#,
    );
    assert_eq!(replied_with(&script), Some(PeStatus::Ok));
    assert_eq!(sent_gets(&script), gets + 1);
    let get_id = script.last_get_id();
    script.reply(get_id, PeStatus::Ok, None, &PeJson::Bool(true));
    assert!(matches!(
        script.events.as_slice(),
        [ResourceEvent::Updated {
            data: PeData::LocalOn(true),
            how: UpdateKind::Refreshed,
            ..
        }]
    ));
    // The same for a `full` whose data is not the Resource's, and for `notify`.
    script.events.clear();
    script.sent.clear();
    script.subscription(7, update(PeUpdateCommand::Full, &id), b"\"yes\"");
    assert_eq!(replied_with(&script), Some(PeStatus::Ok));
    assert_eq!(sent_gets(&script), 1);
    script.subscription(8, update(PeUpdateCommand::Notify, &id), b"");
    assert_eq!(sent_gets(&script), 2);
}
