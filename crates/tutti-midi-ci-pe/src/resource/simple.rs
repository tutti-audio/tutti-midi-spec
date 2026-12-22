//! The Simple Property Resources (M2-103 §8.7): `CurrentMode`, `ChannelMode`,
//! `BasicChannelRx`, `BasicChannelTx`, `LocalOn` and `ExternalSync`. Their Property
//! Data is one scalar, which `property::Data` holds as its own type; each is a
//! `Resource` that reads and writes the JSON of its scalar.

use crate::header;
use tutti_midi1::MidiChannel;

use crate::property;
use crate::property::ExpectedJson;
use crate::property::narrowed;
use crate::resource::Defined;
use crate::resource::channels::midi_mode;
use crate::resource::mode_list::ModeId;
use crate::resource::spec::{Encode, Resource};

fn wrong(resource: Defined, expected: ExpectedJson) -> property::Error {
    property::Error::new(resource.as_str(), property::ValueError::WrongType(expected))
}

fn not_valid(resource: Defined, error: impl Into<property::InvalidValueError>) -> property::Error {
    property::Error::new(
        resource.as_str(),
        property::ValueError::NotValid(error.into()),
    )
}

/// CurrentMode: the id of the Mode in use (M2-106 §3).
pub(crate) struct CurrentMode;

impl Resource for CurrentMode {
    const NAME: Defined = Defined::CurrentMode;
    type Value = ModeId;

    fn from_json(json: &header::Json) -> Result<ModeId, property::Error> {
        let text = json
            .as_str()
            .ok_or_else(|| wrong(Self::NAME, ExpectedJson::String))?;
        ModeId::try_from(text).map_err(|e| not_valid(Self::NAME, e))
    }

    fn wrap(mode: ModeId) -> property::Data {
        property::Data::CurrentMode(mode)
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
    const NAME: Defined = Defined::ChannelMode;
    type Value = tutti_midi1::channel_mode::Mode;

    fn from_json(json: &header::Json) -> Result<tutti_midi1::channel_mode::Mode, property::Error> {
        let header::Json::Integer(n) = json else {
            return Err(wrong(Self::NAME, ExpectedJson::Integer));
        };
        midi_mode(*n).map_err(|e| not_valid(Self::NAME, e))
    }

    fn wrap(mode: tutti_midi1::channel_mode::Mode) -> property::Data {
        property::Data::ChannelMode(mode)
    }
}

impl Encode for tutti_midi1::channel_mode::Mode {
    fn to_json(&self) -> header::Json {
        i64::from(self.number()).into()
    }
}

/// The Channel of BasicChannelRx or BasicChannelTx, written 1 to 16
/// (M2-108 §3, §4).
fn channel_from(resource: Defined, json: &header::Json) -> Result<MidiChannel, property::Error> {
    let header::Json::Integer(n) = json else {
        return Err(wrong(resource, ExpectedJson::Integer));
    };
    narrowed::<u8, MidiChannel>(n.saturating_sub(1)).map_err(|e| not_valid(resource, e))
}

impl Encode for MidiChannel {
    fn to_json(&self) -> header::Json {
        i64::from(self.one_based()).into()
    }
}

/// BasicChannelRx: the Channel received on (M2-108 §3).
pub(crate) struct BasicChannelRx;

impl Resource for BasicChannelRx {
    const NAME: Defined = Defined::BasicChannelRx;
    type Value = MidiChannel;

    fn from_json(json: &header::Json) -> Result<MidiChannel, property::Error> {
        channel_from(Self::NAME, json)
    }

    fn wrap(channel: MidiChannel) -> property::Data {
        property::Data::BasicChannelRx(channel)
    }
}

/// BasicChannelTx: the Channel sent on (M2-108 §4).
pub(crate) struct BasicChannelTx;

impl Resource for BasicChannelTx {
    const NAME: Defined = Defined::BasicChannelTx;
    type Value = MidiChannel;

    fn from_json(json: &header::Json) -> Result<MidiChannel, property::Error> {
        channel_from(Self::NAME, json)
    }

    fn wrap(channel: MidiChannel) -> property::Data {
        property::Data::BasicChannelTx(channel)
    }
}

/// The boolean of LocalOn (M2-109 §2.2) or ExternalSync (M2-112 §2).
fn bool_from(resource: Defined, json: &header::Json) -> Result<bool, property::Error> {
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
    const NAME: Defined = Defined::LocalOn;
    type Value = bool;

    fn from_json(json: &header::Json) -> Result<bool, property::Error> {
        bool_from(Self::NAME, json)
    }

    fn wrap(on: bool) -> property::Data {
        property::Data::LocalOn(on)
    }
}

/// ExternalSync: whether the clock follows external MIDI sync (M2-112 §2).
pub(crate) struct ExternalSync;

impl Resource for ExternalSync {
    const NAME: Defined = Defined::ExternalSync;
    type Value = bool;

    fn from_json(json: &header::Json) -> Result<bool, property::Error> {
        bool_from(Self::NAME, json)
    }

    fn wrap(on: bool) -> property::Data {
        property::Data::ExternalSync(on)
    }
}

#[cfg(test)]
mod tests;
