# Changelog

## Unreleased

- BasicChannelRx and BasicChannelTx refuse the least 64-bit integer as they refuse any other number that is no Channel; it overflowed.
- Breaking: the `IdentityReply` inside a saved state (`resource::state::SavedState`, `DeviceInfo`) takes `tutti-midi1`'s new shape with the `serde` feature: `family_code` and `family_member_code` are each one number, where they were an array of two 7-bit values (`"family_code":[1,0]` is now `"family_code":1`). Saved state written before this change does not read back; rewrite the two fields as the number `lsb + 128 * msb`.
