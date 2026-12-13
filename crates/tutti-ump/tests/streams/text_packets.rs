//! `text_packets`, the cut of a text into Complete, Start, Continue and End packets.

use tutti_ump::stream::text_packets;
use tutti_ump::sysex7::Form;

/// M2-104 7.1.4: a name of up to W bytes is one Complete packet; a longer
/// one is Start, Continues, End with the last padded with zeros.
/// Spec: m2-104/7.1.4#3, m2-104/7.1.4#4, m2-104/7.1.4#5
#[test]
fn a_text_is_one_complete_packet_or_start_continues_end() {
    let forms = |text: &[u8]| {
        text_packets::<4>(text)
            .map(|(form, _)| form)
            .collect::<Vec<_>>()
    };
    assert_eq!(forms(b"abcd"), [Form::Complete]);
    assert_eq!(forms(b"abcde"), [Form::Start, Form::End]);
    assert_eq!(
        forms(b"abcdefghi"),
        [Form::Start, Form::Continue, Form::End]
    );
    assert_eq!(forms(b""), [Form::Complete]);
    assert_eq!(text_packets::<4>(b"abcdefghi").len(), 3);
}
