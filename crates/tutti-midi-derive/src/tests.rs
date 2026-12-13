use quote::quote;

use crate::{checked_text, valued_enum};

fn wire_out(input: proc_macro2::TokenStream) -> String {
    valued_enum::expand_wire(input)
        .expect("expands")
        .to_string()
}

fn wire_refusal(input: proc_macro2::TokenStream) -> String {
    valued_enum::expand_wire(input)
        .expect_err("the input is refused")
        .to_string()
}

fn text_out(input: proc_macro2::TokenStream) -> String {
    valued_enum::expand_text(input)
        .expect("expands")
        .to_string()
}

fn text_refusal(input: proc_macro2::TokenStream) -> String {
    valued_enum::expand_text(input)
        .expect_err("the input is refused")
        .to_string()
}

/// A wire enum writes `ALL`, every variant in declaration order (not in byte order).
#[test]
fn a_wire_enum_lists_every_variant_in_declaration_order() {
    let out = wire_out(quote! {
        enum Sign { #[wire(0x7F)] Negative, #[wire(0)] Positive, #[wire(5)] Other }
    });
    assert!(
        out.contains("pub const ALL : [Self ; 3usize] = [Self :: Negative , Self :: Positive , Self :: Other]"),
        "{out}"
    );
}

/// A wire enum writes `new`, `get`, `From` and `TryFrom` over each variant's byte, as written,
/// and the `RangeChecked` text of the refusal lists the defined bytes in order.
#[test]
fn a_wire_enum_writes_the_range_checked_shape_over_each_byte() {
    let out = wire_out(quote! {
        enum Sign { #[wire(0x7F)] Negative, #[wire(0)] Positive }
    });
    assert!(out.contains("const fn new (raw : u8)"), "{out}");
    assert!(out.contains("const fn get (self) -> u8"), "{out}");
    assert!(
        out.contains("0 => :: core :: option :: Option :: Some (Self :: Positive)")
            && out.contains("0x7F => :: core :: option :: Option :: Some (Self :: Negative)"),
        "{out}"
    );
    assert!(
        out.contains("TryFrom < u8 > for Sign")
            && out.contains("type Error = :: tutti_units :: OutOfRange < Self >")
            && out.contains("From < Sign > for u8"),
        "{out}"
    );
    assert!(out.contains("\"one of 0x00, 0x7f\""), "{out}");
    assert!(!out.contains(":: std"), "{out}");
}

/// `#[wire_enum(repr = u16)]` widens the raw to `u16`: the values may pass a byte and the range
/// text lists four hex digits.
#[test]
fn a_wire_enum_with_a_u16_repr_writes_a_u16_raw() {
    let out = wire_out(quote! {
        #[wire_enum(repr = u16)]
        enum Code { #[wire(1)] A, #[wire(0x0101)] B }
    });
    assert!(out.contains("const fn new (raw : u16)"), "{out}");
    assert!(out.contains("From < Code > for u16"), "{out}");
    assert!(out.contains("0x0101 =>"), "{out}");
    assert!(out.contains("\"one of 0x0001, 0x0101\""), "{out}");
}

/// The repr is `u8` or `u16`, and a value must fit it.
#[test]
fn a_wire_enum_refuses_a_repr_it_does_not_have_and_a_value_past_it() {
    let msg = wire_refusal(quote! {
        #[wire_enum(repr = u32)]
        enum E { #[wire(1)] A }
    });
    assert!(
        msg.contains("`E`") && msg.contains("`u8` or `u16`"),
        "{msg}"
    );
    let msg = wire_refusal(quote! {
        #[wire_enum(repr = u16)]
        enum E { #[wire(65536)] A }
    });
    assert!(
        msg.contains("variant `A` has a value that is no 16-bit value"),
        "{msg}"
    );
}

/// Two variants with one byte could not both be read back.
#[test]
fn a_wire_enum_refuses_a_byte_two_variants_share() {
    let msg = wire_refusal(quote! {
        enum Sign { #[wire(1)] A, #[wire(0x01)] B }
    });
    assert!(
        msg.contains("`Sign`") && msg.contains("`A` and `B`") && msg.contains("value 1"),
        "{msg}"
    );
}

/// The byte is an integer literal that fits a `u8`, on every variant, once.
#[test]
fn a_wire_enum_refuses_a_variant_without_a_byte() {
    for (input, reason) in [
        (
            quote! { enum E { A } },
            "variant `A` needs exactly one `#[wire(..)]`",
        ),
        (
            quote! { enum E { #[wire(1)] #[wire(2)] A } },
            "variant `A` needs exactly one `#[wire(..)]`",
        ),
        (
            quote! { enum E { #[wire(256)] A } },
            "variant `A` has a value that is no byte",
        ),
        (
            quote! { enum E { #[wire("a")] A } },
            "variant `A` has a value that is no byte",
        ),
        (
            quote! { enum E { #[wire(-1)] A } },
            "variant `A` has a value that is no byte",
        ),
        (
            quote! { enum E { #[wire] A } },
            "variant `A` needs a literal in `#[wire(..)]`",
        ),
        (
            quote! { enum E { #[wire(foo)] A } },
            "variant `A` needs a literal in `#[wire(..)]`",
        ),
    ] {
        let msg = wire_refusal(input);
        assert!(msg.contains("`E`") && msg.contains(reason), "{msg}");
    }
}

/// What is no fieldless enum has no variants to number.
#[test]
fn a_wire_or_text_enum_refuses_what_is_not_a_fieldless_enum() {
    for refuse in [wire_refusal as fn(_) -> String, text_refusal] {
        for (input, reason) in [
            (quote! { struct E { a: u8 } }, "only a fieldless enum"),
            (quote! { union E { a: u8, b: i8 } }, "only a fieldless enum"),
            (quote! { enum E<T> { A } }, "a generic enum"),
            (quote! { enum E {} }, "an enum with no variant"),
            (quote! { enum E { A(u8) } }, "variant `A` has fields"),
        ] {
            let msg = refuse(input);
            assert!(msg.contains("`E`") && msg.contains(reason), "{msg}");
        }
    }
}

/// A text enum writes `as_str`, `new` and `TryFrom<&str>` whose error lists every text.
#[test]
fn a_text_enum_writes_its_methods_and_lists_the_texts_in_declaration_order() {
    let out = text_out(quote! {
        #[text_enum(error = UnlistedText)]
        enum Kind { #[text("cc")] ControlChange, #[text("chPress")] ChannelPressure }
    });
    assert!(
        out.contains("const fn as_str (self) -> & 'static str"),
        "{out}"
    );
    assert!(out.contains("fn new (text : & str)"), "{out}");
    assert!(out.contains("type Error = UnlistedText"), "{out}");
    assert!(
        out.contains("UnlistedText { allowed : & [\"cc\" , \"chPress\"] }"),
        "{out}"
    );
    assert!(!out.contains(":: std"), "{out}");
}

/// Two variants with one text could not both be read back.
#[test]
fn a_text_enum_refuses_a_text_two_variants_share() {
    let msg = text_refusal(quote! {
        #[text_enum(error = UnlistedText)]
        enum Kind { #[text("cc")] A, #[text("cc")] B }
    });
    assert!(
        msg.contains("`Kind`") && msg.contains("`A` and `B`") && msg.contains("\"cc\""),
        "{msg}"
    );
}

/// The text is a string literal on every variant, once, and the error struct is named.
#[test]
fn a_text_enum_refuses_a_missing_or_wrong_value_or_error() {
    for (input, reason) in [
        (
            quote! { #[text_enum(error = E)] enum Kind { A } },
            "variant `A` needs exactly one `#[text(..)]`",
        ),
        (
            quote! { #[text_enum(error = E)] enum Kind { #[text(1)] A } },
            "variant `A` has a value that is no string",
        ),
        (
            quote! { enum Kind { #[text("a")] A } },
            "it needs exactly one `#[text_enum(error = Name)]`",
        ),
        (
            quote! { #[text_enum] enum Kind { #[text("a")] A } },
            "expected attribute arguments",
        ),
        (
            quote! { #[text_enum(error = E)] enum Kind { #[text] A } },
            "variant `A` needs a literal in `#[text(..)]`",
        ),
    ] {
        let msg = text_refusal(input);
        assert!(msg.contains("`Kind`") && msg.contains(reason), "{msg}");
    }
}

fn checked_out(input: proc_macro2::TokenStream) -> String {
    checked_text::expand(input).expect("expands").to_string()
}

fn checked_refusal(input: proc_macro2::TokenStream) -> String {
    checked_text::expand(input)
        .expect_err("the input is refused")
        .to_string()
}

/// The check is called before the store holds the text, so a character is named before a length.
#[test]
fn a_checked_text_runs_its_check_before_the_store_holds_the_text() {
    let out = checked_out(quote! {
        #[checked_text(error = PeTextError, check = |t| alphabet(t, |b| b.is_ascii(), "ASCII"))]
        struct Name(Text<1, 8>);
    });
    let check = out.find("CHECK (text) ?").expect("calls the check");
    let hold = out
        .find("FromStr > :: from_str (text)")
        .expect("holds the text");
    assert!(check < hold, "{out}");
    assert!(
        out.contains("| t | alphabet (t , | b | b . is_ascii () , \"ASCII\")"),
        "{out}"
    );
    for written in [
        "pub fn new (text : & str)",
        "pub fn as_str (& self)",
        "TryFrom < & str > for Name",
        "TryFrom < :: std :: string :: String > for Name",
        "From < Name > for :: std :: string :: String",
        "Display for Name",
    ] {
        assert!(out.contains(written), "{written}: {out}");
    }
}

/// A fn path is a check as a closure is.
#[test]
fn a_checked_text_check_may_be_a_fn_path() {
    let out = checked_out(quote! {
        #[checked_text(error = E, check = checks::name)]
        struct Name(String);
    });
    assert!(
        out.contains(
            "CHECK : fn (& str) -> :: core :: result :: Result < () , E > = checks :: name ;"
        ),
        "{out}"
    );
}

/// Without a tuple struct of one field and the whole attribute there is no text to check.
#[test]
fn a_checked_text_refuses_what_it_cannot_write_naming_the_type() {
    let attr = quote! { #[checked_text(error = E, check = f)] };
    for (input, reason) in [
        (
            quote! { #attr enum Name { A } },
            "only a struct holds checked text",
        ),
        (
            quote! { #attr struct Name { text: String } },
            "a tuple struct with one field",
        ),
        (
            quote! { #attr struct Name(String, u8); },
            "a tuple struct with one field",
        ),
        (
            quote! { #attr struct Name; },
            "a tuple struct with one field",
        ),
        (quote! { #attr struct Name<T>(T); }, "a generic type"),
        (
            quote! { #attr struct Name(pub String); },
            "its field is private",
        ),
        (
            quote! { struct Name(String); },
            "it needs exactly one `#[checked_text(",
        ),
        (
            quote! { #[checked_text(error = E, )] struct Name(String); },
            "it needs exactly one `#[checked_text(",
        ),
        (
            quote! { #[checked_text(check = f)] struct Name(String); },
            "it needs exactly one `#[checked_text(",
        ),
        (
            quote! { #[checked_text(error = E, error = F, check = f)] struct Name(String); },
            "each `checked_text` key is given once",
        ),
        (
            quote! { #[checked_text(error = E, check = )] struct Name(String); },
            "expected a closure or a fn path",
        ),
    ] {
        let msg = checked_refusal(input);
        assert!(
            msg.contains("Name") && msg.contains(reason),
            "{reason}: {msg}"
        );
    }
}

/// A suffix that is not the repr would put a mismatched literal into the expansion.
#[test]
fn a_wire_enum_refuses_a_suffix_that_is_not_its_repr() {
    let msg = wire_refusal(quote! {
        enum E { #[wire(1u16)] A }
    });
    assert!(
        msg.contains("`E`") && msg.contains("suffixed `u16`") && msg.contains("repr is `u8`"),
        "{msg}"
    );
    let ok = wire_out(quote! {
        enum E { #[wire(1u8)] A }
    });
    assert!(ok.contains("1u8 =>"), "{ok}");
}

/// A discriminant beside the attribute would read as the wire value and be ignored.
#[test]
fn an_enum_refuses_an_explicit_discriminant() {
    let msg = wire_refusal(quote! {
        enum E { #[wire(1)] A = 7 }
    });
    assert!(msg.contains("`E`") && msg.contains("discriminant"), "{msg}");
}
