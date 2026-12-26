use tutti_midi_derive::TextEnum;

/// What a Resource allows when its ResourceList entry says nothing (M2-103 §14.3).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::resource::Defined;
///
/// let defaults = Defined::ProgramList.defaults();
/// assert!(defaults.can_paginate && defaults.require_res_id);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Defaults {
    /// Whether it can be read with Get.
    pub can_get: bool,
    /// What Set may do to it.
    pub can_set: CanSet,
    /// Whether it can be subscribed to.
    pub can_subscribe: bool,
    /// Whether a list takes `offset` and `limit`, to be read in pages.
    pub can_paginate: bool,
    /// Whether every request names an entry with `resId`.
    pub require_res_id: bool,
}

/// What Set may do to a Resource (M2-103 §14.2, Table 79).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::resource::resource_list::CanSet;
///
/// assert_eq!(CanSet::new("partial"), Some(CanSet::Partial));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
pub enum CanSet {
    /// `none`: read only, as M2-103 Table 79 spells it.
    #[text("none")]
    None,
    /// `full`: the whole data can be replaced.
    #[text("full")]
    Full,
    /// `partial`: the whole data or a part of it can be changed.
    #[text("partial")]
    Partial,
}

/// Whether a request for a Resource names one of its entries (M2-103 §8.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ResIdUse {
    /// Every request carries a `resId`.
    Required,
    /// No request carries a `resId`.
    Unused,
    /// The Resource's ResourceList entry says (`requireResId`).
    Declared,
}
