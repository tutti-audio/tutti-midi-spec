//! Tests.

use crate::testing::*;
use crate::*;
use tutti_midi_ci::PeEncoding;
use tutti_midi_test_support::collected;

// M2-103 §6.1.6: the encodings a Resource supports are found with the ResourceList
// inquiry: the Initiator knows each entry's, and uses only those.
/// Spec: m2-103/6.1.6#3
#[test]
fn the_encodings_of_a_resource_are_those_the_resource_list_gave() {
    let mut link = Link::new(store(), 256);
    let list = link.init.resource_list().expect("the list was got").clone();
    let encodings = |name: &str| {
        list.entry(&custom_or_standard(name))
            .unwrap()
            .encodings()
            .to_vec()
    };
    assert_eq!(
        encodings("ChannelList"),
        [
            PeEncoding::Ascii,
            PeEncoding::Mcoded7,
            PeEncoding::ZlibMcoded7
        ]
    );
    assert_eq!(encodings("DeviceInfo"), [PeEncoding::Ascii]);
    assert_eq!(encodings("X-Blob"), [PeEncoding::Mcoded7]);
    // Each one the list gives is used; the ones it does not give are not.
    for (resource, encoding, listed) in [
        (
            PeResource::from(StandardResource::ChannelList),
            PeEncoding::ZlibMcoded7,
            true,
        ),
        (
            StandardResource::DeviceInfo.into(),
            PeEncoding::ZlibMcoded7,
            false,
        ),
        (custom("X-Blob"), PeEncoding::Ascii, false),
    ] {
        let made = collected(|out| {
            link.init
                .get(&get(resource).encoded(encoding), link.now, out)
        });
        assert_eq!(
            !matches!(
                made,
                Err(CallError::Refused(
                    RequestRefusedError::EncodingNotDeclared { .. }
                ))
            ),
            listed
        );
    }
}

// M2-103 §14.2: an encoding the entry does not list is refused before it is sent.
#[test]
fn an_unlisted_encoding_is_refused_by_the_initiator() {
    let mut link = Link::new(store(), 256);
    let sent = link.wire.len();
    let made = collected(|out| {
        link.init.get(
            &get(StandardResource::DeviceInfo).encoded(PeEncoding::Mcoded7),
            link.now,
            out,
        )
    });
    assert!(matches!(
        made,
        Err(CallError::Refused(
            RequestRefusedError::EncodingNotDeclared { .. }
        ))
    ));
    assert_eq!(link.wire.len(), sent);
}
