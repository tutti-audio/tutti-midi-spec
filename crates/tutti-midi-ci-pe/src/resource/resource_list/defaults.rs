use tutti_midi_derive::TextEnum;

/// What a ResourceList entry declares for a Resource when it names nothing
/// (M2-103 §14.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Defaults {
    /// Whether the Resource can be read with Get.
    pub can_get: bool,
    /// What Set does with the Resource.
    pub can_set: CanSet,
    /// Whether the Resource can be subscribed to.
    pub can_subscribe: bool,
    /// Whether the Resource, a List Resource, answers `offset` and `limit`.
    pub can_paginate: bool,
    /// Whether every inquiry names an entry of the Resource with `resId`.
    pub require_res_id: bool,
}

/// What Set Property Data may do to a Resource (M2-103 §14.2, Table 79).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
pub enum CanSet {
    /// `none`: the Resource is read only. The name is the value M2-103 section 14.2 (Table 79)
    /// gives the `canSet` property.
    #[text("none")]
    None,
    /// `full`: the whole Property Data can be set.
    #[text("full")]
    Full,
    /// `partial`: the whole Property Data or a part of it can be set.
    #[text("partial")]
    Partial,
}

/// How an inquiry for a Resource names an entry of it (M2-103 §8.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ResIdUse {
    /// Every inquiry carries a `resId`.
    Required,
    /// No inquiry carries a `resId`.
    Unused,
    /// The ResourceList entry says (`requireResId`).
    Declared,
}
