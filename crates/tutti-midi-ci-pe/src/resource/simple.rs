//! The Simple Property Resources (M2-103 §8.7): `CurrentMode`, `ChannelMode`,
//! `BasicChannelRx`, `BasicChannelTx`, `LocalOn` and `ExternalSync`. Their Property
//! Data is one scalar, which `data::Property` holds as its own type; each is a
//! `Resource` that reads and writes the JSON of its scalar.

use crate::header;
use tutti_midi1::MidiChannel;

use crate::ExpectedJson;
use crate::data;
use crate::fields::{self, ModeId, midi_mode, narrowed};
use crate::kind::StandardResource;
use crate::resource::spec::{Encode, Resource};

fn wrong(resource: StandardResource, expected: ExpectedJson) -> fields::DataError {
    fields::DataError::new(resource.as_str(), fields::ValueError::WrongType(expected))
}

fn not_valid(
    resource: StandardResource,
    error: impl Into<crate::InvalidValueError>,
) -> fields::DataError {
    fields::DataError::new(
        resource.as_str(),
        fields::ValueError::NotValid(error.into()),
    )
}

/// CurrentMode: the id of the Mode in use (M2-106 §3).
pub(crate) struct CurrentMode;

impl Resource for CurrentMode {
    const NAME: StandardResource = StandardResource::CurrentMode;
    type Value = ModeId;

    fn from_json(json: &header::Json) -> Result<ModeId, fields::DataError> {
        let text = json
            .as_str()
            .ok_or_else(|| wrong(Self::NAME, ExpectedJson::String))?;
        ModeId::try_from(text).map_err(|e| not_valid(Self::NAME, e))
    }

    fn wrap(mode: ModeId) -> data::Property {
        data::Property::CurrentMode(mode)
    }
}

impl Encode for ModeId {
    fn to_json(&self) -> header::Json {
        self.as_str().into()
    }
}

/// ChannelMode: the MIDI mode of a one-channel device (M2-108 §2.2).
pub(crate) struct ChannelMode;

impl Resource for ChannelMode {
    const NAME: StandardResource = StandardResource::ChannelMode;
    type Value = tutti_midi1::channel_mode::ChannelMode;

    fn from_json(
        json: &header::Json,
    ) -> Result<tutti_midi1::channel_mode::ChannelMode, fields::DataError> {
        let header::Json::Integer(n) = json else {
            return Err(wrong(Self::NAME, ExpectedJson::Integer));
        };
        midi_mode(*n).map_err(|e| not_valid(Self::NAME, e))
    }

    fn wrap(mode: tutti_midi1::channel_mode::ChannelMode) -> data::Property {
        data::Property::ChannelMode(mode)
    }
}

impl Encode for tutti_midi1::channel_mode::ChannelMode {
    fn to_json(&self) -> header::Json {
        i64::from(self.number()).into()
    }
}

/// The Channel of BasicChannelRx or BasicChannelTx, written 1 to 16
/// (M2-108 §3, §4).
fn channel_from(
    resource: StandardResource,
    json: &header::Json,
) -> Result<MidiChannel, fields::DataError> {
    let header::Json::Integer(n) = json else {
        return Err(wrong(resource, ExpectedJson::Integer));
    };
    narrowed::<u8, MidiChannel>(*n - 1).map_err(|e| not_valid(resource, e))
}

impl Encode for MidiChannel {
    fn to_json(&self) -> header::Json {
        i64::from(self.get() + 1).into()
    }
}

/// BasicChannelRx: the Channel received on (M2-108 §3).
pub(crate) struct BasicChannelRx;

impl Resource for BasicChannelRx {
    const NAME: StandardResource = StandardResource::BasicChannelRx;
    type Value = MidiChannel;

    fn from_json(json: &header::Json) -> Result<MidiChannel, fields::DataError> {
        channel_from(Self::NAME, json)
    }

    fn wrap(channel: MidiChannel) -> data::Property {
        data::Property::BasicChannelRx(channel)
    }
}

/// BasicChannelTx: the Channel sent on (M2-108 §4).
pub(crate) struct BasicChannelTx;

impl Resource for BasicChannelTx {
    const NAME: StandardResource = StandardResource::BasicChannelTx;
    type Value = MidiChannel;

    fn from_json(json: &header::Json) -> Result<MidiChannel, fields::DataError> {
        channel_from(Self::NAME, json)
    }

    fn wrap(channel: MidiChannel) -> data::Property {
        data::Property::BasicChannelTx(channel)
    }
}

/// The boolean of LocalOn (M2-109 §2.2) or ExternalSync (M2-112 §2).
fn bool_from(resource: StandardResource, json: &header::Json) -> Result<bool, fields::DataError> {
    match json {
        header::Json::Bool(b) => Ok(*b),
        _ => Err(wrong(resource, ExpectedJson::Boolean)),
    }
}

impl Encode for bool {
    fn to_json(&self) -> header::Json {
        header::Json::from(*self)
    }
}

/// LocalOn: whether the local input drives the tone generator (M2-109 §2).
pub(crate) struct LocalOn;

impl Resource for LocalOn {
    const NAME: StandardResource = StandardResource::LocalOn;
    type Value = bool;

    fn from_json(json: &header::Json) -> Result<bool, fields::DataError> {
        bool_from(Self::NAME, json)
    }

    fn wrap(on: bool) -> data::Property {
        data::Property::LocalOn(on)
    }
}

/// ExternalSync: whether the clock follows external MIDI sync (M2-112 §2).
pub(crate) struct ExternalSync;

impl Resource for ExternalSync {
    const NAME: StandardResource = StandardResource::ExternalSync;
    type Value = bool;

    fn from_json(json: &header::Json) -> Result<bool, fields::DataError> {
        bool_from(Self::NAME, json)
    }

    fn wrap(on: bool) -> data::Property {
        data::Property::ExternalSync(on)
    }
}

#[cfg(test)]
mod tests;
