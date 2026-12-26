//! Discovery: the TXT keys and the service instance name.

use crate::discovery;
use crate::discovery::{
    SERVICE_TYPE, ServiceInstanceName, TTL, TXT_KEY_PRODUCT_INSTANCE_ID, TXT_KEY_UMP_ENDPOINT_NAME,
    identity_from_txt, local_hostname, read_txt, service_instance_name, txt_properties,
};

use std::time::Duration;
use tutti_ump::unicode::BoundedTextError;

use crate::tests::sim::identity;

#[test]
fn the_service_type_and_txt_keys_are_the_registered_ones() {
    assert_eq!(SERVICE_TYPE, "_midi2._udp.local.");
    assert_eq!(TXT_KEY_UMP_ENDPOINT_NAME, "UMPEndpointName");
    assert_eq!(TXT_KEY_PRODUCT_INSTANCE_ID, "ProductInstanceId");
}

/// Spec: m2-124/4.4#1
#[test]
fn the_txt_record_holds_the_name_and_the_instance_id_of_the_invitation_replies() {
    // M2-124 section 4.4's example record.
    let props = txt_properties(&identity("MIDI Workbench", "173ACEHDI3nVAUiFH"));
    assert_eq!(
        props,
        [
            ("UMPEndpointName", "MIDI Workbench".to_owned()),
            ("ProductInstanceId", "173ACEHDI3nVAUiFH".to_owned())
        ]
    );
}

/// The name is a function of the identity alone, so it is the same after a power cycle. The
/// expected one is M2-124 section 4.2's example.
/// Spec: m2-124/4.2#3
#[test]
fn the_instance_name_is_the_id_a_dash_and_the_name() {
    assert_eq!(
        service_instance_name(&identity("MIDIWorkbench", "173ACE"))
            .unwrap()
            .as_str(),
        "173ACE-MIDIWorkbench"
    );
}

/// Two Hosts of one device share a Product Instance Id and differ in Endpoint Name.
/// Spec: m2-124/4.2#2
#[test]
fn hosts_with_one_product_instance_id_and_different_names_have_different_instance_names() {
    let name = |endpoint| service_instance_name(&identity(endpoint, "173ACE")).unwrap();
    assert_ne!(name("Workbench A"), name("Workbench B"));
}

/// Spec: m2-124/4.6#1
#[test]
fn the_record_lifetime_is_one_minute_at_most() {
    assert!(TTL <= Duration::from_secs(60), "{TTL:?}");
}

/// RFC 6763 section 4.1.1: an instance name is a DNS label of at most 63
/// octets; a longer one is refused, never cut.
/// Spec: rfc6763/4.1.1
#[test]
fn an_instance_name_holds_63_octets_not_64() {
    assert!(ServiceInstanceName::new(&"i".repeat(63)).is_ok());
    assert_eq!(
        "i".repeat(64).parse::<ServiceInstanceName>(),
        Err(BoundedTextError::TooLong { max: 63 })
    );
    // RFC 1035 section 2.3.4: a label is not empty.
    assert_eq!(
        "".parse::<ServiceInstanceName>(),
        Err(BoundedTextError::TooShort { min: 1 })
    );
    // Octets, not characters: 31 two-octet characters and a one-octet one
    // are 63; one more two-octet character is 65.
    let at_edge = format!("{}x", "é".repeat(31));
    assert_eq!(at_edge.len(), 63);
    assert!(ServiceInstanceName::new(&at_edge).is_ok());
    let past = format!("{}x", "é".repeat(32));
    assert_eq!(past.len(), 65);
    assert_eq!(
        past.parse::<ServiceInstanceName>(),
        Err(BoundedTextError::TooLong { max: 63 })
    );
}

#[test]
fn an_identity_whose_instance_name_passes_63_octets_has_none() {
    // The id (42 octets at most), a dash and the name: 42 + 1 + 21 = 64
    // octets is one past the label, and 20 name octets make 63.
    let id = "i".repeat(42);
    assert_eq!(
        service_instance_name(&identity(&"n".repeat(21), &id)),
        Err(BoundedTextError::TooLong { max: 63 })
    );
    assert_eq!(
        service_instance_name(&identity(&"n".repeat(20), &id))
            .unwrap()
            .as_str()
            .len(),
        63
    );
}

/// Spec: m2-124/4.4#5, m2-124/4.4#10
#[test]
fn a_txt_record_with_an_empty_name_or_instance_id_is_not_a_host() {
    assert_eq!(
        identity_from_txt("MIDI Workbench", "173ACE").unwrap(),
        identity("MIDI Workbench", "173ACE")
    );
    assert!(matches!(
        identity_from_txt("", "173ACE"),
        Err(discovery::Error::Empty(TXT_KEY_UMP_ENDPOINT_NAME))
    ));
    assert!(matches!(
        identity_from_txt(&"n".repeat(99), "173ACE"),
        Err(discovery::Error::EndpointName(_))
    ));
    assert!(matches!(
        identity_from_txt("MIDI Workbench", "\u{7}"),
        Err(discovery::Error::ProductInstanceId(_))
    ));
    assert!(matches!(
        identity_from_txt("MIDI Workbench", ""),
        Err(discovery::Error::Empty(TXT_KEY_PRODUCT_INSTANCE_ID))
    ));
}

/// M2-124 section 4.3: the hostname is ASCII and includes the `.local.` domain, whichever way
/// the caller spells it.
/// Spec: m2-124/4.3#1
#[test]
fn a_hostname_is_ascii_and_ends_in_the_local_domain() {
    for spelled in ["desktop", "desktop.", "desktop.local", "desktop.local."] {
        assert_eq!(
            local_hostname(spelled).unwrap(),
            "desktop.local.",
            "{spelled}"
        );
    }
    assert!(local_hostname("d\u{e9}sktop").is_err());
}

/// M2-124 section 4.6: a Host sets its service TTL to one minute or less.
#[test]
fn the_service_ttl_is_at_most_one_minute() {
    assert_eq!(TTL, Duration::from_secs(60));
}

/// M2-124 section 4.4: both keys are required, and a value is UTF-8.
#[test]
fn a_txt_record_must_hold_both_keys_as_utf8() {
    let record = |name: &'static [u8], id: &'static [u8]| {
        move |key: &str| match key {
            TXT_KEY_UMP_ENDPOINT_NAME => Some(name),
            TXT_KEY_PRODUCT_INSTANCE_ID => Some(id),
            _ => None,
        }
    };
    assert_eq!(
        read_txt(record(b"MIDI Workbench", b"173ACE")).unwrap(),
        identity("MIDI Workbench", "173ACE")
    );
    assert!(matches!(
        read_txt(|key| (key == TXT_KEY_UMP_ENDPOINT_NAME).then_some(&b"x"[..])),
        Err(discovery::Error::MissingKey(TXT_KEY_PRODUCT_INSTANCE_ID))
    ));
    assert!(matches!(
        read_txt(|_| None),
        Err(discovery::Error::MissingKey(TXT_KEY_UMP_ENDPOINT_NAME))
    ));
    assert!(matches!(
        read_txt(record(b"\xff", b"173ACE")),
        Err(discovery::Error::NotUtf8 {
            key: TXT_KEY_UMP_ENDPOINT_NAME,
            ..
        })
    ));
}
