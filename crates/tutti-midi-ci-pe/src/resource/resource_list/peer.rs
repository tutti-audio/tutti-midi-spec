use super::*;
use crate::encoding::MutualError;
use crate::resource;
use alloc::borrow::ToOwned;

impl Entry {
    /// Checks an entry a peer sent. A standard Resource keeps its defaults of
    /// `canGet`, `canSet`, `requireResId` and `canPaginate` (M2-103 §14.3), and
    /// the schema rules bind the sender, so any schema is taken. A refusal names
    /// the property it is of.
    pub(super) fn received(&self) -> Result<(), (EntryError, &'static str)> {
        if let resource::Resource::Defined(standard) = &self.resource {
            let d = standard.defaults();
            let overrides = [
                ("canGet", self.can_get != d.can_get),
                ("canSet", self.can_set != d.can_set),
                ("requireResId", self.require_res_id != d.require_res_id),
                ("canPaginate", self.can_paginate != d.can_paginate),
            ];
            if let Some((property, _)) = overrides.into_iter().find(|(_, differs)| *differs) {
                let error = EntryError::NotOverridable {
                    resource: self.resource.as_str().to_owned(),
                    property,
                };
                return Err((error, property));
            }
        }
        self.checked()
    }

    /// What an author of an entry owes its schema (M2-103 §14.3, §14.4): a
    /// manufacturer-specific Resource gives one with at least a `title` and a
    /// `type`. A received entry takes whatever schema its peer sent.
    pub(super) fn schema_authored(&self) -> Result<(), EntryError> {
        let Some(schema) = &self.schema else {
            return Ok(());
        };
        let member = |name| schema.as_object().and_then(|o| o.get(name));
        let titled = member("title").and_then(header::Json::as_str).is_some();
        // A Resource whose media types leave out JSON is not JSON (§14.6): its schema
        // has a title and no type, and `type` as an empty array counts as none.
        let json = self
            .media_types
            .as_ref()
            .is_none_or(|types| types.iter().any(MediaType::is_json));
        let name = || self.resource.as_str().to_owned();
        let typed = member("type");
        if !titled {
            return Err(EntryError::SchemaIncomplete(name()));
        }
        if json {
            let typed = typed.is_some_and(|t| t.as_str().is_some() || t.as_array().is_some());
            return if typed {
                Ok(())
            } else {
                Err(EntryError::SchemaIncomplete(name()))
            };
        }
        match typed {
            None => Ok(()),
            Some(t) if t.as_array().is_some_and(<[header::Json]>::is_empty) => Ok(()),
            Some(_) => Err(EntryError::SchemaTypedNonJson(name())),
        }
    }

    /// Checks the properties against each other; a refusal names the property
    /// it is of.
    pub(super) fn checked(&self) -> Result<(), (EntryError, &'static str)> {
        let name = || self.resource.as_str().to_owned();
        if (self.can_paginate || !self.columns.is_empty()) && !self.resource.is_list() {
            let field = if self.can_paginate {
                "canPaginate"
            } else {
                "columns"
            };
            return Err((EntryError::NotAList(name()), field));
        }
        if self.fc_on_get && !self.can_get {
            return Err((EntryError::FlowControlWithoutTransaction(name()), "fcOnGet"));
        }
        if self.fc_on_set && self.can_set == CanSet::None {
            return Err((EntryError::FlowControlWithoutTransaction(name()), "fcOnSet"));
        }
        if let Some(encodings) = &self.encodings {
            if encodings.is_empty() {
                return Err((EntryError::Empty("encodings"), "encodings"));
            }
            if let Some(twice) = encodings
                .iter()
                .enumerate()
                .find(|(at, e)| encodings[..*at].contains(e))
            {
                let twice = twice.1.as_str().to_owned();
                return Err((EntryError::Duplicate(twice), "encodings"));
            }
        }
        if let Some(media_types) = &self.media_types {
            if media_types.is_empty() {
                return Err((EntryError::Empty("media types"), "mediaTypes"));
            }
            if let Some(twice) = media_types
                .iter()
                .enumerate()
                .find(|(at, m)| media_types[..*at].contains(m))
            {
                let twice = twice.1.as_str().to_owned();
                return Err((EntryError::Duplicate(twice), "mediaTypes"));
            }
        }
        Ok(())
    }
}

/// The encoding a ResourceList names. The spec spells Mcoded7 with a capital C
/// once (M2-103 Table 82), so the names are read without regard to case.
pub(super) fn encoding_of(text: &str) -> Result<Mutual, MutualError> {
    let unlisted = match Mutual::try_from(text) {
        Ok(encoding) => return Ok(encoding),
        Err(unlisted) => unlisted,
    };
    [Mutual::Ascii, Mutual::Mcoded7, Mutual::ZlibMcoded7]
        .into_iter()
        .find(|e| e.as_str().eq_ignore_ascii_case(text))
        .ok_or(unlisted)
}
