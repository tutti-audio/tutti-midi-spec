# Changelog

## Unreleased

- Breaking: `IdentityReply::family_code` and `family_member_code` are `U14`, as the MIDI 1.0 Detailed Specification defines them (14 bits, LSB first), where they were `[U7; 2]`. The wire bytes are unchanged. With the `serde` feature each is one number, where it was an array of two: `"family_code":[1,0]` is now `"family_code":1`. Saved state written before this change does not read back; rewrite the two fields as the number `lsb + 128 * msb`.
