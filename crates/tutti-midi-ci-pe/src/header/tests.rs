//! Property Exchange Header Data (M2-103 §6.1, §7, §8.4 to §8.6, §11) and Mcoded7
//! (§6.1.7). Each test names the property of the spec it holds.

use std::num::NonZeroU32;

use super::*;
use crate::encoding::mcoded7::{self, Error as Mcoded7Error};
use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;

fn parse(text: &str) -> Result<Data, Error> {
    Data::try_from(text.as_bytes())
}

fn request(text: &str) -> Request {
    match parse(text) {
        Ok(Data::Request(request)) => request,
        other => panic!("not a request: {other:?}"),
    }
}

fn reply(text: &str) -> Reply {
    match parse(text) {
        Ok(Data::Reply(reply)) => reply,
        other => panic!("not a reply: {other:?}"),
    }
}

fn largest_sysex_size() -> ReceivableMaximumSysExMessageSize {
    ReceivableMaximumSysExMessageSize::new(ReceivableMaximumSysExMessageSize::MAX).unwrap()
}

fn name(text: &str) -> PropertyName {
    PropertyName::new(text).unwrap()
}

// §8.6.2 Table 21: a List Resource inquiry carries offset and limit together.
/// Spec: m2-103/8.6.2#2
#[test]
fn a_pagination_request_reads_offset_and_limit() {
    let got = request(r#"{"resource":"SongList","offset":20,"limit":3}"#);
    assert_eq!(got.resource.as_str(), "SongList");
    assert_eq!(
        got.page,
        Some(Page {
            offset: 20,
            limit: NonZeroU32::new(3).unwrap()
        })
    );
}

// §8.6.2 Table 19: offset is an integer of at least 0, limit an integer of at
// least 1, and both are present if either is.
/// Spec: m2-103/8.6.2#3
#[test]
fn pagination_limits_are_those_of_table_19() {
    assert!(
        request(r#"{"resource":"A","offset":0,"limit":1}"#)
            .page
            .is_some()
    );
    for bad in [
        r#"{"resource":"A","offset":-1,"limit":1}"#,
        r#"{"resource":"A","offset":0,"limit":0}"#,
        r#"{"resource":"A","offset":0.5,"limit":1}"#,
        r#"{"resource":"A","offset":"0","limit":1}"#,
        r#"{"resource":"A","offset":0}"#,
        r#"{"resource":"A","limit":1}"#,
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
}

// §7.3 Table 14, §7.4: a reply has status first; an error reply says why.
#[test]
fn reply_examples_read() {
    assert_eq!(reply(r#"{"status":200}"#), Reply::new(status::Code::Ok));
    let got = reply(r#"{"status":404,"message":"No such resource here."}"#);
    assert_eq!(got.status, status::Code::ResourceNotFound);
    assert_eq!(got.message.unwrap().as_str(), "No such resource here.");
}

// §8.6.2 Table 20: totalCount is an integer of at least 0.
#[test]
fn total_count_is_an_unsigned_integer() {
    assert_eq!(
        reply(r#"{"status":200,"totalCount":128}"#).total_count,
        Some(128)
    );
    assert!(parse(r#"{"status":200,"totalCount":-1}"#).is_err());
    assert!(parse(r#"{"status":200,"totalCount":1.5}"#).is_err());
}

// §7.3 Table 14, §7.4.3: cacheTime is an integer of at least 0, in seconds.
#[test]
fn cache_time_is_a_non_negative_integer() {
    assert_eq!(
        reply(r#"{"status":200,"cacheTime":30}"#).cache_time,
        Some(CacheTime::from_secs(30))
    );
    assert_eq!(
        reply(r#"{"status":200,"cacheTime":0}"#).cache_time,
        Some(CacheTime::from_secs(0))
    );
    assert!(parse(r#"{"status":200,"cacheTime":-5}"#).is_err());
    assert!(parse(r#"{"status":200,"cacheTime":"30"}"#).is_err());
}

// §7.4.1 Table 15 and §12: the codes a header may carry, and no others.
/// Spec: m2-103/7.4.1#1, m2-103/7.3#1
#[test]
fn status_is_a_code_of_the_table() {
    let listed = [
        200, 201, 341, 342, 343, 400, 403, 404, 405, 406, 407, 413, 415, 445, 500, 100, 144, 408,
    ];
    for code in listed {
        let status = status::Code::new(code).unwrap();
        assert_eq!(status.get(), code);
        assert_eq!(reply(&format!(r#"{{"status":{code}}}"#)).status, status);
    }
    for code in [0, 199, 202, 300, 344, 401, 499, 501, 999] {
        assert_eq!(status::Code::new(code), None, "{code}");
        assert!(parse(&format!(r#"{{"status":{code}}}"#)).is_err());
    }
}

// §6.1.6 Table 12: the three standard encodings, spelled as the table does.
#[test]
fn mutual_encoding_is_one_of_the_three_standard_values() {
    for (text, want) in [
        ("ASCII", Mutual::Ascii),
        ("Mcoded7", Mutual::Mcoded7),
        ("zlib+Mcoded7", Mutual::ZlibMcoded7),
    ] {
        assert_eq!(want.as_str(), text);
        assert_eq!(Mutual::new(text), Some(want));
        let got = request(&format!(r#"{{"resource":"A","mutualEncoding":"{text}"}}"#));
        assert_eq!(got.mutual_encoding, Some(want));
    }
    for bad in ["ascii", "zlib", "Mcoded", "mcoded7", ""] {
        assert_eq!(Mutual::new(bad), None, "{bad}");
    }
    assert!(parse(r#"{"resource":"A","mutualEncoding":"gzip"}"#).is_err());
}

// §7.2 Table 13: resource is 1 to 36 ASCII alphanumerics; §8.4: or the X- prefix
// of a custom Resource.
/// Spec: m2-103/8.4#3
#[test]
fn a_resource_name_is_1_to_36_characters() {
    assert!(parse(&format!(r#"{{"resource":"{}"}}"#, "a".repeat(37))).is_err());
    assert!(parse(r#"{"resource":""}"#).is_err());
}

// §7.2 Table 13, §8.5: resId is 1 to 36 ASCII alphanumerics or underscores.
#[test]
fn a_res_id_is_1_to_36_alphanumerics_or_underscores() {
    let got = request(r#"{"resource":"ProgramEdit","resId":"abc_9"}"#);
    assert_eq!(got.res_id.unwrap().as_str(), "abc_9");
}

// §6.1, §7.1.1, §6.1.4: a property name is camelCase ASCII of at most 20
// characters, not only digits; a manufacturer's starts x-.
/// Spec: m2-103/6.1#2, m2-103/6.1.4#2
#[test]
fn a_property_name_is_camel_case_of_at_most_20_characters() {
    assert!(matches!(
        parse(r#"{"resource":"A","1":true}"#),
        Err(Error::InvalidName(_))
    ));
}

// §6.1: Property Names are case sensitive, so `Resource` is no `resource`, and
// the two can stand side by side in one header.
#[test]
fn property_names_are_case_sensitive() {
    assert!(matches!(
        parse(r#"{"Resource":"A"}"#),
        Err(Error::FirstProperty)
    ));
    let got = request(r#"{"resource":"A","Resource":"B"}"#);
    assert_eq!(got.resource.as_str(), "A");
    assert_ne!(name("Resource"), name("resource"));
    let upper = request(r#"{"resource":"A","Offset":5,"Limit":2}"#);
    assert_eq!(upper.page, None);
}

// §7.5 Table 16: mediaType is a string of at most 75 characters.
#[test]
fn a_media_type_is_a_type_and_a_subtype() {
    let got = request(r#"{"resource":"A","mediaType":"audio/midi"}"#);
    assert_eq!(got.media_type.unwrap().as_str(), "audio/midi");
}

// §7.3 Table 14: message is at most 512 bytes after escaping.
#[test]
fn message_is_at_most_512_bytes_escaped() {
    let long = format!(r#"{{"status":400,"message":"{}"}}"#, "a".repeat(513));
    assert!(parse(&long).is_err());
}

// §7.1.1: requests start with resource, replies with status and subscription
// messages with command.
/// Spec: m2-103/7.1.1#4, m2-103/7.1.1#5, m2-103/7.1.1#6
#[test]
fn the_first_property_gives_the_shape() {
    assert!(matches!(parse(r#"{"resource":"A"}"#), Ok(Data::Request(_))));
    assert!(matches!(parse(r#"{"status":200}"#), Ok(Data::Reply(_))));
    assert!(matches!(
        parse(r#"{"command":"end","subscribeId":"s1"}"#),
        Ok(Data::Subscription(_))
    ));
    for bad in [r#"{}"#, r#"{"resId":"a","resource":"A"}"#, r#"{"x-a":1}"#] {
        assert_eq!(parse(bad), Err(Error::FirstProperty), "{bad}");
    }
}

// §7.1.1: a header has no whitespace outside a string and is all on one line.
/// Spec: m2-103/7.1.1#7, m2-103/7.1.1#8
#[test]
fn whitespace_outside_a_string_is_refused() {
    for bad in [
        "{\"resource\": \"A\"}",
        "{ \"resource\":\"A\"}",
        "{\"resource\":\"A\"}\n",
        "{\"resource\":\"A\",\n\"resId\":\"b\"}",
        "{\"resource\":\"A\"} ",
        "{\"resource\":\"A\"\t}",
    ] {
        assert!(
            matches!(Data::try_from(bad.as_bytes()), Err(Error::Malformed { .. })),
            "{bad:?}"
        );
    }
    // A space inside a string is text.
    assert!(parse(r#"{"status":400,"message":"two words"}"#).is_ok());
}

// §7.1.1: a property is a number, a boolean or a string.
/// Spec: m2-103/7.1.1#1, m2-103/7.2#1
#[test]
fn a_property_value_is_a_number_boolean_or_string() {
    for bad in [
        r#"{"resource":"A","x-a":null}"#,
        r#"{"resource":"A","x-a":{"b":1}}"#,
        r#"{"resource":"A","x-a":[1]}"#,
        r#"{"resource":"A","x-a":'b'}"#,
        r#"{"resource":"A","x-a":01}"#,
        r#"{"resource":"A","x-a":+1}"#,
        r#"{"resource":"A","x-a":1.}"#,
        r#"{"resource":"A","x-a":.5}"#,
        r#"{"resource":"A","x-a":1e}"#,
        r#"{"resource":"A","x-a":0x7F}"#,
        r#"{"resource":"A","x-a":TRUE}"#,
        r#"{"resource":"A","x-a":NaN}"#,
        r#"{"resource":"A","x-a":1e999}"#,
    ] {
        assert!(matches!(parse(bad), Err(Error::Malformed { .. })), "{bad}");
    }
    let got = request(r#"{"resource":"A","x-i":-12,"x-d":2.5,"x-e":1e3,"x-b":false,"x-s":"t"}"#);
    assert_eq!(got.extra.get("x-i"), Some(&Json::Integer(-12)));
    assert_eq!(
        got.extra.get("x-d"),
        Some(&Json::Decimal(Decimal::new(2.5).unwrap()))
    );
    assert_eq!(
        got.extra.get("x-e"),
        Some(&Json::Decimal(Decimal::new(1000.0).unwrap()))
    );
    assert_eq!(got.extra.get("x-b"), Some(&Json::Bool(false)));
    assert_eq!(got.extra.get("x-s"), Some(&Json::String("t".into())));
}

#[test]
fn truncated_and_garbled_headers_are_malformed() {
    for bad in [
        r#"{"resource":"A""#,
        r#"{"resource":"A","#,
        r#"{"resource":"A",}"#,
        r#"{"resource":"A"}}"#,
        r#"{"resource":"A"}x"#,
        r#"{resource:"A"}"#,
        r#"["resource"]"#,
        r#""resource""#,
        r#"{"resource""#,
        r#"{"resource":}"#,
        r#"{"resource":"A\x"}"#,
        r#"{"resource":"A\u12"}"#,
        r#"{"resource":"A\uzzzz"}"#,
        "{\"resource\":\"A\u{1}\"}",
        "",
    ] {
        assert!(
            matches!(parse(bad), Err(Error::Malformed { .. })),
            "{bad:?}"
        );
    }
}

// §6.1.1: Header Data is 7-bit ASCII; anything else is a JSON \u escape.
/// Spec: m2-103/6.1.1#2
#[test]
fn a_non_ascii_byte_is_refused() {
    let mut bytes = br#"{"status":400,"message":"caf"#.to_vec();
    bytes.extend_from_slice("\u{e9}".as_bytes());
    bytes.extend_from_slice(br#""}"#);
    assert_eq!(
        Data::try_from(bytes.as_slice()),
        Err(Error::NotAscii { offset: 28 })
    );
    assert!(matches!(
        Data::try_from(b"{\"resource\":\"A\x80\"}".as_slice()),
        Err(Error::NotAscii { .. })
    ));
}

// §6.1.1: characters outside 7-bit ASCII are UTF-16 units escaped with \u; a
// character past the BMP is a surrogate pair; a slash may be written either way.
/// Spec: m2-103/6.1.1#1, m2-103/6.1.1#2
#[test]
fn escapes_read_as_json_reads_them() {
    let got = reply(r#"{"status":400,"message":"Beats\u266a \ud83c\udfb9 a\/b \"q\" \\ \n"}"#);
    assert_eq!(
        got.message.unwrap().as_str(),
        "Beats\u{266a} \u{1f3b9} a/b \"q\" \\ \n"
    );
    assert_eq!(
        reply(r#"{"status":400,"message":"a/b"}"#).message,
        Message::new("a/b")
    );
    for lone in [r#"\ud83c"#, r#"\udfb9"#, r#"\ud83c\u0041"#] {
        assert!(
            parse(&format!(r#"{{"status":400,"message":"{lone}"}}"#)).is_err(),
            "{lone}"
        );
    }
}

/// Spec: m2-103/6.1.1#2
#[test]
fn the_writer_escapes_everything_outside_printable_ascii() {
    let mut reply = Reply::new(status::Code::BadRequest);
    reply.message = Message::new("Beats\u{266a} \u{1f3b9} \"q\" \\ \n\t a/b");
    let bytes = Data::Reply(reply).encode(largest_sysex_size()).unwrap();
    assert_eq!(
        bytes,
        br#"{"status":400,"message":"Beats\u266a \ud83c\udfb9 \"q\" \\ \n\t a/b"}"#
    );
    assert!(bytes.is_ascii());
}

// §6.1.4: an x- property and a property the spec does not name are kept.
#[test]
fn unknown_properties_are_kept_in_order() {
    let got = request(r#"{"resource":"DeviceInfo","x-uniqueKey":"v","future":7}"#);
    let names: Vec<_> = got.extra.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["x-uniqueKey", "future"]);
    let bytes = Data::Request(got).encode(largest_sysex_size()).unwrap();
    assert_eq!(
        bytes,
        br#"{"resource":"DeviceInfo","x-uniqueKey":"v","future":7}"#
    );
}

#[test]
fn a_property_of_another_shape_is_not_an_extra() {
    assert_eq!(
        parse(r#"{"resource":"A","status":200}"#),
        Err(Error::Misplaced("status".into()))
    );
    assert!(matches!(
        parse(r#"{"status":200,"offset":1,"limit":1}"#),
        Err(Error::Misplaced(_))
    ));
    assert!(matches!(
        parse(r#"{"command":"end","subscribeId":"a","resource":"A"}"#),
        Err(Error::Misplaced(_))
    ));
    let mut extra = Extra::default();
    assert!(extra.insert(name("status"), Json::Bool(true)).is_err());
    assert!(extra.insert(name("x-a"), Json::Bool(true)).is_ok());
    assert!(extra.insert(name("x-a"), Json::Integer(1)).is_ok());
    assert_eq!(extra.iter().count(), 1);
    assert_eq!(extra.get("x-a"), Some(&Json::Integer(1)));
}

#[test]
fn a_property_twice_is_refused() {
    assert_eq!(
        parse(r#"{"resource":"A","resId":"a","resId":"b"}"#),
        Err(Error::Duplicate("resId".into()))
    );
}

// §11.1 Table 39: command is start, partial, full, notify or end; subscribeId
// is required in all but start, which the Responder answers with one.
#[test]
fn subscription_messages_read() {
    let Data::Subscription(Subscription::Start(start)) =
        parse(r#"{"command":"start","resource":"Mode","resId":"m1"}"#).unwrap()
    else {
        panic!("not a start")
    };
    assert_eq!(start.resource.as_str(), "Mode");
    assert_eq!(start.res_id.unwrap().as_str(), "m1");
    assert_eq!(
        reply(r#"{"status":200,"subscribeId":"sub12"}"#)
            .subscribe_id
            .unwrap()
            .as_str(),
        "sub12"
    );
    for text in ["partial", "full"] {
        let got = parse(&format!(
            r#"{{"command":"{text}","subscribeId":"sub12","mutualEncoding":"Mcoded7"}}"#
        ));
        let (Ok(Data::Subscription(Subscription::Partial(update)))
        | Ok(Data::Subscription(Subscription::Full(update)))) = &got
        else {
            panic!("not an update: {got:?}")
        };
        // Table 39: "partial" and "full" are two commands.
        assert_eq!(
            matches!(got, Ok(Data::Subscription(Subscription::Full(_)))),
            text == "full"
        );
        assert_eq!(update.subscribe_id.as_str(), "sub12");
        assert_eq!(update.mutual_encoding, Some(Mutual::Mcoded7));
    }
    let got = parse(r#"{"command":"notify","subscribeId":"sub12"}"#);
    let Ok(Data::Subscription(Subscription::Notify { subscribe_id, .. })) = got else {
        panic!("not a notify: {got:?}")
    };
    assert_eq!(subscribe_id.as_str(), "sub12");
    for (text, want) in [
        ("initiator", Some(Role::Initiator)),
        ("responder", Some(Role::Responder)),
    ] {
        let got = parse(&format!(
            r#"{{"command":"end","subscribeId":"s1","endedBy":"{text}"}}"#
        ));
        let Ok(Data::Subscription(Subscription::End { ended_by, .. })) = got else {
            panic!("not an end: {got:?}")
        };
        assert_eq!(ended_by, want);
    }
    for bad in [
        r#"{"command":"full"}"#,
        r#"{"command":"end"}"#,
        r#"{"command":"start"}"#,
        r#"{"command":"pause","subscribeId":"s1"}"#,
        r#"{"command":"end","subscribeId":"s1","endedBy":"both"}"#,
        r#"{"command":"end","subscribeId":"TooLongId9"}"#,
        r#"{"command":1}"#,
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
}

/// Spec: m2-103/7.1.1#4, m2-103/7.1.1#5, m2-103/7.1.1#6, m2-103/7.4#1
#[test]
fn the_writer_puts_the_required_property_first() {
    let mut start = Request::new(ResourceName::new("Mode").unwrap());
    start.res_id = ResourceId::new("m1");
    assert_eq!(
        Data::Subscription(Subscription::Start(start))
            .encode(largest_sysex_size())
            .unwrap(),
        br#"{"command":"start","resource":"Mode","resId":"m1"}"#
    );
    let mut reply = Reply::new(status::Code::Ok);
    reply.total_count = Some(128);
    assert_eq!(
        Data::Reply(reply).encode(largest_sysex_size()).unwrap(),
        br#"{"status":200,"totalCount":128}"#
    );
}

fn everything() -> Vec<Data> {
    let mut full = Request::new(ResourceName::new("X-Custom").unwrap());
    full.res_id = ResourceId::new("a_1");
    full.mutual_encoding = Some(Mutual::ZlibMcoded7);
    full.flow_control = FlowControl::On;
    full.page = Some(Page {
        offset: 4_000_000_000,
        limit: NonZeroU32::new(u32::MAX).unwrap(),
    });
    full.set_scope = Change::Partial(());
    full.media_type = MediaType::new("application/x-thing; v=1");
    full.extra
        .insert(
            name("x-text"),
            Json::String("q\"\\/\u{e9}\u{1f3b9}\u{1}".into()),
        )
        .unwrap();
    full.extra
        .insert(name("x-int"), Json::Integer(i64::MIN))
        .unwrap();
    full.extra
        .insert(name("x-dec"), Json::Decimal(Decimal::new(1.0).unwrap()))
        .unwrap();
    full.extra
        .insert(name("x-big"), Json::Decimal(Decimal::new(1.5e300).unwrap()))
        .unwrap();
    full.extra.insert(name("x-bool"), Json::Bool(true)).unwrap();

    let mut answer = Reply::new(status::Code::TerminateInquiry);
    answer.message = Message::new("hint: \u{266a}");
    answer.mutual_encoding = Some(Mutual::Mcoded7);
    answer.cache_time = Some(CacheTime::from_secs(u32::MAX));
    answer.total_count = Some(0);
    answer.subscribe_id = SubscribeId::new("s_1");
    answer.media_type = MediaType::new("audio/midi");
    answer
        .extra
        .insert(name("future"), Json::Bool(false))
        .unwrap();

    vec![
        Data::Request(Request::new(ResourceName::new("ResourceList").unwrap())),
        Data::Request(full.clone()),
        Data::Reply(Reply::new(status::Code::Ok)),
        Data::Reply(answer),
        Data::Subscription(Subscription::Start(full)),
        Data::Subscription(Subscription::Full(Update {
            subscribe_id: SubscribeId::new("sub1").unwrap(),
            mutual_encoding: Some(Mutual::Ascii),
            media_type: MediaType::new("x/y"),
            extra: Extra::default(),
        })),
        Data::Subscription(Subscription::Partial(Update {
            subscribe_id: SubscribeId::new("sub1").unwrap(),
            mutual_encoding: None,
            media_type: None,
            extra: Extra::default(),
        })),
        Data::Subscription(Subscription::End {
            subscribe_id: SubscribeId::new("sub1").unwrap(),
            ended_by: Some(Role::Responder),
            extra: Extra::default(),
        }),
    ]
}

/// Spec: m2-103/7.1#1
#[test]
fn what_the_writer_writes_the_reader_reads() {
    for header in everything() {
        let bytes = header.encode(largest_sysex_size()).unwrap();
        assert!(bytes.is_ascii());
        assert_eq!(Data::try_from(bytes.as_slice()), Ok(header));
    }
}

// M2-101 §8.3.2: a header has no Property Data to chunk, so the message holds it
// whole: 24 bytes of message around the header, and at most 16383 of it.
/// Spec: m2-101/8.3.2#1
#[test]
fn a_header_is_limited_to_the_receivable_sysex_size() {
    let with = |len: usize| {
        let mut request = Request::new(ResourceName::new("A").unwrap());
        request
            .extra
            .insert(name("x-a"), Json::String("a".repeat(len)))
            .unwrap();
        Data::Request(request)
    };
    let base = with(0).encode(largest_sysex_size()).unwrap().len();
    let small = ReceivableMaximumSysExMessageSize::new(128).unwrap();
    let fits = with(128 - 24 - base).encode(small).unwrap();
    assert_eq!(fits.len(), 104);
    assert_eq!(
        with(128 - 24 - base + 1).encode(small),
        Err(SizeError {
            len: 105,
            limit: 104
        })
    );
    // The 14-bit length is the other bound.
    let top = with(MAX_HEADER_DATA_LEN - base)
        .encode(largest_sysex_size())
        .unwrap();
    assert_eq!(top.len(), MAX_HEADER_DATA_LEN);
    assert_eq!(
        with(MAX_HEADER_DATA_LEN - base + 1).encode(largest_sysex_size()),
        Err(SizeError {
            len: MAX_HEADER_DATA_LEN + 1,
            limit: MAX_HEADER_DATA_LEN
        })
    );
    assert!(Data::try_from(top.as_slice()).is_ok());
    let mut over = top;
    over.push(b' ');
    assert_eq!(
        Data::try_from(over.as_slice()),
        Err(Error::TooLong {
            len: MAX_HEADER_DATA_LEN + 1
        })
    );
}

// Mcoded7 (§6.1.7). The group layout, from the description there: seven data
// bytes become a sign byte then their low seven bits; the sign byte holds the
// data bytes' top bits, the first at bit 6 down to the seventh at bit 0.

/// Spec: m2-103/6.1.7#1
#[test]
fn mcoded7_encodes_known_bytes() {
    // Three bytes, a short group: tops 1,0,1 sit at bits 6,5,4, so the sign byte
    // is 0b0101_0000; the lows are 0x00, 0x01, 0x7F.
    assert_eq!(
        mcoded7::encode_vec(&[0x80, 0x01, 0xFF]),
        [0x50, 0x00, 0x01, 0x7F]
    );
    // Seven bytes with tops 0,1,0,1,0,1,0: sign 0b0010_1010; every low is 0.
    assert_eq!(
        mcoded7::encode_vec(&[0x00, 0x80, 0x00, 0x80, 0x00, 0x80, 0x00]),
        [0x2A, 0, 0, 0, 0, 0, 0, 0]
    );
    // Seven bytes all 0xFF: sign 0x7F, lows 0x7F.
    assert_eq!(mcoded7::encode_vec(&[0xFF; 7]), [0x7F; 8]);
    // Eight bytes: a full group, then a group of one: sign bit 6 only.
    assert_eq!(
        mcoded7::encode_vec(&[0x7F, 0, 0, 0, 0, 0, 0, 0x81]),
        [0, 0x7F, 0, 0, 0, 0, 0, 0, 0x40, 0x01]
    );
    // One byte: the sign byte, then the low bits.
    assert_eq!(mcoded7::encode_vec(&[0x92]), [0x40, 0x12]);
    assert_eq!(mcoded7::encode_vec(&[]), Vec::<u8>::new());
}

fn pattern(len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| (i as u8).wrapping_mul(37) | 0x80 & (i as u8 * 11))
        .collect()
}

/// Spec: m2-103/6.1.7#1
#[test]
fn mcoded7_round_trips_at_the_group_edges() {
    for len in [0, 1, 2, 6, 7, 8, 13, 14, 15, 21] {
        let data = pattern(len);
        let wire = mcoded7::encode_vec(&data);
        assert_eq!(wire.len(), mcoded7::encoded_len(len), "{len}");
        assert!(wire.iter().all(|b| b & 0x80 == 0), "{len}");
        assert_eq!(mcoded7::decoded_len(wire.len()), Some(len), "{len}");
        assert_eq!(
            mcoded7::decode_vec(&wire).as_deref(),
            Ok(&data[..]),
            "{len}"
        );
    }
    // Every byte value, at each place of a group.
    let all: Vec<u8> = (0..=255).collect();
    assert_eq!(
        mcoded7::decode_vec(&mcoded7::encode_vec(&all)).as_deref(),
        Ok(&all[..])
    );
}

#[test]
fn mcoded7_lengths_follow_the_group_layout() {
    for (data, wire) in [(0, 0), (1, 2), (6, 7), (7, 8), (8, 10), (14, 16), (15, 18)] {
        assert_eq!(mcoded7::encoded_len(data), wire);
        assert_eq!(mcoded7::decoded_len(wire), Some(data));
    }
    // A group has a sign byte and then data, so no data encodes to 1 mod 8 bytes.
    for wire in [1, 9, 17] {
        assert_eq!(mcoded7::decoded_len(wire), None);
    }
}

#[test]
fn mcoded7_writes_into_the_callers_buffer() {
    let mut out = [0xEE; 8];
    assert_eq!(mcoded7::encode(&[0x80, 0x01, 0xFF], &mut out), Ok(4));
    assert_eq!(out, [0x50, 0x00, 0x01, 0x7F, 0xEE, 0xEE, 0xEE, 0xEE]);
    let mut data = [0xEE; 5];
    assert_eq!(mcoded7::decode(&out[..4], &mut data), Ok(3));
    assert_eq!(data, [0x80, 0x01, 0xFF, 0xEE, 0xEE]);
    assert_eq!(
        mcoded7::encode(&[1, 2, 3], &mut out[..3]),
        Err(Mcoded7Error::OutputTooShort { need: 4, have: 3 })
    );
    assert_eq!(
        mcoded7::decode(&out[..4], &mut data[..2]),
        Err(Mcoded7Error::OutputTooShort { need: 3, have: 2 })
    );
}

/// Spec: m2-103/6.1.7#1
#[test]
fn mcoded7_refuses_a_byte_with_the_top_bit_set_and_a_cut_group() {
    assert_eq!(
        mcoded7::decode_vec(&[0x00, 0x80]),
        Err(Mcoded7Error::NotSevenBit { offset: 1 })
    );
    assert_eq!(mcoded7::decode_vec(&[0x00]), Err(Mcoded7Error::Truncated));
    assert_eq!(
        mcoded7::decode_vec(&[0x7F; 9]),
        Err(Mcoded7Error::Truncated)
    );
}

// The unused sign bits of a short group are not data: the decoder leaves them.
#[test]
fn mcoded7_ignores_the_unused_sign_bits_of_a_short_group() {
    assert_eq!(
        mcoded7::decode_vec(&[0x50 | 0x0F, 0x00, 0x01, 0x7F]),
        Ok(vec![0x80, 0x01, 0xFF])
    );
}

proptest::proptest! {
    #[test]
    fn mcoded7_round_trips_any_bytes(data in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..200)) {
        let wire = mcoded7::encode_vec(&data);
        proptest::prop_assert!(wire.iter().all(|b| b & 0x80 == 0));
        proptest::prop_assert_eq!(mcoded7::decode_vec(&wire), Ok(data));
    }
}

// M2-103 §6.1, §7.1.1: a header string with a described length has that maximum, and
// one byte more is refused.
/// Spec: m2-103/7.1.1#2
#[test]
fn a_header_string_has_the_maximum_length_its_table_gives() {
    let ok = |text: String| assert!(parse(&text).is_ok(), "{text}");
    let bad = |text: String| assert!(parse(&text).is_err(), "{text}");
    let letters = |len: usize| "a".repeat(len);
    for (max, header) in [
        (36, r#"{"resource":"A"}"#.replace('A', "$")),
        (36, r#"{"resource":"A","resId":"$"}"#.to_owned()),
        (75, r#"{"resource":"A","mediaType":"$"}"#.to_owned()),
        (512, r#"{"status":400,"message":"$"}"#.to_owned()),
        (8, r#"{"command":"end","subscribeId":"$"}"#.to_owned()),
    ] {
        ok(header.replace('$', &letters(max)));
        bad(header.replace('$', &letters(max + 1)));
    }
}

// M2-103 §7.3 Table 14: a Reply's properties have the types the table gives, and a
// value of another type is refused.
/// Spec: m2-103/7.3#2
#[test]
fn a_reply_property_has_the_type_of_its_table() {
    let got = reply(
        r#"{"status":200,"message":"m","cacheTime":30,"totalCount":5,"mutualEncoding":"Mcoded7","mediaType":"a/b","subscribeId":"s1"}"#,
    );
    assert_eq!(got.status, status::Code::Ok);
    assert_eq!(got.message.as_ref().map(Message::as_str), Some("m"));
    assert_eq!(got.cache_time, Some(CacheTime::from_secs(30)));
    assert_eq!(got.total_count, Some(5));
    assert_eq!(got.mutual_encoding, Some(Mutual::Mcoded7));
    for (key, wrong) in [
        ("status", r#""200""#),
        ("status", "200.5"),
        ("message", "5"),
        ("cacheTime", "true"),
        ("totalCount", r#""5""#),
        ("totalCount", "-1"),
        ("mutualEncoding", "7"),
        ("mediaType", "7"),
        ("subscribeId", "7"),
    ] {
        let text = if key == "status" {
            format!(r#"{{"status":{wrong}}}"#)
        } else {
            format!(r#"{{"status":200,"{key}":{wrong}}}"#)
        };
        assert!(parse(&text).is_err(), "{text}");
    }
}

// M2-103 §6.1: a number in Header Data is decimal: the writer writes integers and
// decimals as decimal digits, and a hexadecimal literal is not JSON.
/// Spec: m2-103/6.1#4
#[test]
fn a_header_number_is_written_and_read_in_decimal() {
    let mut request = Request::new(ResourceName::new("A").unwrap());
    request
        .extra
        .insert(name("x-a"), Json::Integer(0x7D))
        .unwrap();
    request
        .extra
        .insert(name("x-b"), Json::Integer(-0x10))
        .unwrap();
    request.page = Some(Page {
        offset: 0xFF,
        limit: NonZeroU32::new(0x10).unwrap(),
    });
    let bytes = Data::Request(request).encode(largest_sysex_size()).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    assert!(text.contains(r#""x-a":125"#), "{text}");
    assert!(text.contains(r#""x-b":-16"#), "{text}");
    assert!(text.contains(r#""offset":255,"limit":16"#), "{text}");
    assert!(!text.contains("0x") && !text.contains("0X"), "{text}");
    for hex in ["0x7D", "0X7d", "-0x10", "7Dh", "$7D"] {
        let hexed = format!(r#"{{"resource":"A","x-a":{hex}}}"#);
        assert!(
            matches!(parse(&hexed), Err(Error::Malformed { .. })),
            "{hexed}"
        );
    }
}

// M2-103 §7.1: Header Data is Property Data (JSON, 7-bit ASCII, escapes) under the
// extra rules of a header: one line without whitespace outside a string, a required
// property first. A header the writer writes keeps both.
/// Spec: m2-103/7.1#2
#[test]
fn header_data_is_property_data_under_the_extra_header_rules() {
    // What Property Data allows and a header allows too.
    assert!(parse(r#"{"resource":"A","x-s":"Beats\u266a \"q\" \\ \/"}"#).is_ok());
    // Not JSON: not an object, a bare key, a trailing comma.
    for bad in [
        r#"["resource","A"]"#,
        r#"{resource:"A"}"#,
        r#"{"resource":"A",}"#,
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
    // Property Data rules a header keeps: 7-bit ASCII only.
    assert!(matches!(
        Data::try_from("{\"resource\":\"A\",\"x-s\":\"\u{e9}\"}".as_bytes()),
        Err(Error::NotAscii { .. })
    ));
    // The extra rules: no whitespace outside a string (Property Data has it), and the
    // required property first.
    assert!(Json::try_from(br#"{"resource": "A"}"#.as_slice()).is_ok());
    assert!(parse(r#"{"resource": "A"}"#).is_err());
    assert_eq!(
        parse(r#"{"x-s":"1","resource":"A"}"#),
        Err(Error::FirstProperty)
    );
    // Everything the writer writes meets both.
    for header in everything() {
        let bytes = header.encode(largest_sysex_size()).unwrap();
        assert!(bytes.is_ascii() && !bytes.contains(&b'\n'));
        assert!(Json::try_from(bytes.as_slice()).is_ok());
        assert!(Data::try_from(bytes.as_slice()).is_ok());
    }
}

// M2-103 Table 39 `command`: five values, "start", "partial", "full", "notify", "end"; a Subscription
// header writes the command its variant names.
#[test]
fn a_subscription_header_writes_one_of_the_five_commands_of_table_39() {
    let subscribe_id = || SubscribeId::new("sub1").unwrap();
    let update = || Update {
        subscribe_id: subscribe_id(),
        mutual_encoding: None,
        media_type: None,
        extra: Extra::default(),
    };
    let max = ReceivableMaximumSysExMessageSize::new(512).unwrap();
    let command = |subscription: Subscription| {
        let bytes = Data::Subscription(subscription).encode(max).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        text.split("\"command\":\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
            .to_owned()
    };
    let start = Request::new(ResourceName::new("ChannelList").unwrap());
    assert_eq!(command(Subscription::Start(start)), "start");
    assert_eq!(command(Subscription::Partial(update())), "partial");
    assert_eq!(command(Subscription::Full(update())), "full");
    assert_eq!(
        command(Subscription::Notify {
            subscribe_id: subscribe_id(),
            extra: Extra::default()
        }),
        "notify"
    );
    assert_eq!(
        command(Subscription::End {
            subscribe_id: subscribe_id(),
            ended_by: None,
            extra: Extra::default()
        }),
        "end"
    );
}

// §7.1.1: a property is a scalar, so a header stops being one at the `{` of a nested object.
#[test]
fn a_header_error_is_at_the_byte_where_the_grammar_stops() {
    assert_eq!(
        parse(r#"{"resource":{}}"#).map(|_| ()),
        Err(Error::Malformed { offset: 12 })
    );
}
