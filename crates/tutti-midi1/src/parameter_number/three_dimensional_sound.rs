//! The Three Dimensional Sound Controllers, the Registered Parameters with bank 3DH (RP-049).
//!
//! They place a channel's sound around the listener: a direction, a distance, a gain and the
//! sector that Pan moves in. Each is set with a 14-bit Data Entry value. This module gives each
//! value its unit, writes the messages that send one, and has the two calculations RP-049 defines
//! for turning values into a direction and a distance gain.
//!
//! What a receiver keeps and resets is not here.
//!
//! # Examples
//!
//! Placing a channel's sound to the right of the listener:
//!
//! ```
//! use tutti_midi1::parameter_number::three_dimensional_sound::Value;
//! use tutti_midi1::MidiChannel;
//! use tutti_units::Azimuth;
//!
//! // `Azimuth` counts to the left, so the right is negative.
//! let messages = Value::Azimuth(Azimuth::new(-90.0)).messages();
//! let channel = MidiChannel::new(0).unwrap();
//! let numbers = messages.map(|message| message.to_bytes(channel).as_slice()[1]);
//! let values = messages.map(|message| message.to_bytes(channel).as_slice()[2]);
//! assert_eq!((numbers, values), ([101, 100, 6, 38], [0x3D, 0, 0x60, 0]));
//! ```

use tutti_units::{ArcDegrees, Azimuth, Db, Direction, Elevation, Metres, Normalized};

use super::{DataEntry, Rpn};
use crate::channel_voice::Message;
use crate::control_change::ControllerNumber;
use crate::{U7, U14};

/// The bank (RPN high byte) of every Three Dimensional Sound Controller.
pub const BANK: U7 = U7::new(0x3D).unwrap();

/// How many steps the 14-bit data divides a turn, a ratio or the maximum distance into.
const STEPS: f64 = 16_384.0;
/// The highest data value, `7F/7F`.
const MAX_DATA: u16 = 0x3FFF;
/// The farthest maximum distance, in distance units.
const MAX_DISTANCE: f64 = 1_000.0;

/// One of the Three Dimensional Sound Controllers.
///
/// The other indexes of bank 3DH are reserved.
///
/// # Examples
///
/// ```
/// use tutti_midi1::parameter_number::three_dimensional_sound::{Parameter, Value};
///
/// let rpn = Parameter::RollAngle.rpn();
/// assert_eq!((rpn.bank().get(), rpn.index().get()), (0x3D, 8));
/// assert_eq!(Parameter::from_rpn(rpn), Some(Parameter::RollAngle));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Parameter {
    /// The direction in the horizontal plane, index 0.
    Azimuth,
    /// The height in the vertical plane through the source, index 1.
    Elevation,
    /// A gain, added to the channel's others, index 2.
    Gain,
    /// The distance as a share of the maximum distance, index 3.
    DistanceRatio,
    /// The distance past which the sound gets no quieter, index 4.
    MaximumDistance,
    /// The gain at the maximum distance, index 5.
    GainAtMaximumDistance,
    /// The share of the maximum distance within which distance does not attenuate, index 6.
    ReferenceDistanceRatio,
    /// Half the angle of the stereo field that Pan moves in, index 7.
    PanSpreadAngle,
    /// The turn of the stereo field about its middle, index 8.
    RollAngle,
}

impl Parameter {
    /// Every parameter, in the order of their indexes.
    pub const ALL: [Self; 9] = [
        Self::Azimuth,
        Self::Elevation,
        Self::Gain,
        Self::DistanceRatio,
        Self::MaximumDistance,
        Self::GainAtMaximumDistance,
        Self::ReferenceDistanceRatio,
        Self::PanSpreadAngle,
        Self::RollAngle,
    ];

    /// Returns the parameter's Registered Parameter Number.
    ///
    /// See [`Parameter`] for an example.
    #[must_use]
    pub const fn rpn(self) -> Rpn {
        Rpn::new(BANK, U7::masked(self as u8))
    }

    /// Returns the parameter `rpn` addresses, or `None` for another bank or a reserved index.
    ///
    /// See [`Parameter`] for an example.
    #[must_use]
    pub fn from_rpn(rpn: Rpn) -> Option<Self> {
        if rpn.bank() != BANK {
            return None;
        }
        Self::ALL.get(usize::from(rpn.index().get())).copied()
    }

    /// Returns the value the parameter has at power-up and after Reset All Controllers.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::parameter_number::three_dimensional_sound::{Parameter, Value};
    /// use tutti_units::Db;
    ///
    /// let value = Parameter::GainAtMaximumDistance.default_value();
    /// assert_eq!(value, Value::GainAtMaximumDistance(Db::new(-60.0)));
    /// ```
    #[must_use]
    pub fn default_value(self) -> Value {
        Value::from_data_entry(self, self.default_data_entry())
    }

    fn default_data_entry(self) -> DataEntry {
        let data = match self {
            Self::Azimuth | Self::Elevation | Self::RollAngle => 0x2000,
            Self::Gain | Self::MaximumDistance => MAX_DATA,
            Self::DistanceRatio | Self::ReferenceDistanceRatio => 0x0010,
            Self::GainAtMaximumDistance => 0x288F,
            Self::PanSpreadAngle => 0x2555,
        };
        DataEntry::from_u14(U14::masked(data))
    }
}

/// The value of one Three Dimensional Sound Controller, in its unit.
///
/// The elevation, pan spread and roll angles each run from -180 up to 180 degrees, so they are
/// [`ArcDegrees`] with RP-049's signs rather than a [`tutti_units::Elevation`].
///
/// # Examples
///
/// ```
/// use tutti_midi1::parameter_number::three_dimensional_sound::{Parameter, Value};
/// use tutti_units::Db;
///
/// let quieter = Value::Gain(Db::new(-6.0));
/// assert_eq!(quieter.parameter(), Parameter::Gain);
/// assert_eq!(Value::from_data_entry(Parameter::Gain, quieter.to_data_entry()), quieter);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Value {
    /// The direction of the sound, or of the middle of its stereo field.
    ///
    /// [`Azimuth`] counts to the left; the wire counts to the right.
    Azimuth(Azimuth),
    /// The angle above the horizontal plane. Past 90 degrees either way it comes down on the far
    /// side of the listener.
    Elevation(ArcDegrees),
    /// A gain, at most 0 dB. Negative infinity is silence.
    Gain(Db),
    /// The distance as a share of the maximum distance.
    DistanceRatio(Normalized),
    /// The maximum distance, up to 1000 distance units, which may be read as metres.
    MaximumDistance(Metres),
    /// The gain at the maximum distance, at most 0 dB.
    GainAtMaximumDistance(Db),
    /// The reference distance as a share of the maximum distance, at least 1/16384.
    ReferenceDistanceRatio(Normalized),
    /// Half the width of the stereo field. A negative one swaps its edges.
    PanSpreadAngle(ArcDegrees),
    /// The turn of the stereo field about its middle: positive lowers its right edge.
    RollAngle(ArcDegrees),
}

impl Value {
    /// Returns which parameter this is a value of.
    ///
    /// See [`Value`] for an example.
    #[must_use]
    pub const fn parameter(self) -> Parameter {
        match self {
            Self::Azimuth(_) => Parameter::Azimuth,
            Self::Elevation(_) => Parameter::Elevation,
            Self::Gain(_) => Parameter::Gain,
            Self::DistanceRatio(_) => Parameter::DistanceRatio,
            Self::MaximumDistance(_) => Parameter::MaximumDistance,
            Self::GainAtMaximumDistance(_) => Parameter::GainAtMaximumDistance,
            Self::ReferenceDistanceRatio(_) => Parameter::ReferenceDistanceRatio,
            Self::PanSpreadAngle(_) => Parameter::PanSpreadAngle,
            Self::RollAngle(_) => Parameter::RollAngle,
        }
    }

    /// Returns the value `data` gives `parameter`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::{U14, parameter_number::DataEntry};
    /// use tutti_midi1::parameter_number::three_dimensional_sound::{Parameter, Value};
    /// use tutti_units::ArcDegrees;
    ///
    /// let data = DataEntry::from_u14(U14::new(0x3000).unwrap());
    /// let value = Value::from_data_entry(Parameter::Elevation, data);
    /// assert_eq!(value, Value::Elevation(ArcDegrees::new(90.0)));
    /// ```
    #[must_use]
    pub fn from_data_entry(parameter: Parameter, data: DataEntry) -> Self {
        let data = data.to_u14().get();
        let number = f64::from(data);
        let degrees = -180.0 + number * 360.0 / STEPS;
        let decibels = (number - f64::from(MAX_DATA)) / 100.0;
        let share = if data == MAX_DATA {
            1.0
        } else {
            number / STEPS
        };
        match parameter {
            Parameter::Azimuth => Self::Azimuth(Azimuth::new(-degrees).wrap()),
            Parameter::Elevation => Self::Elevation(ArcDegrees::new(degrees)),
            Parameter::Gain if data == 0 => Self::Gain(Db::new(f64::NEG_INFINITY)),
            Parameter::Gain => Self::Gain(Db::new(decibels)),
            Parameter::DistanceRatio => Self::DistanceRatio(Normalized::clamped(share)),
            Parameter::MaximumDistance => {
                Self::MaximumDistance(Metres::clamped(share * MAX_DISTANCE))
            }
            Parameter::GainAtMaximumDistance => Self::GainAtMaximumDistance(Db::new(decibels)),
            Parameter::ReferenceDistanceRatio => {
                Self::ReferenceDistanceRatio(Normalized::clamped((number + 1.0) / STEPS))
            }
            Parameter::PanSpreadAngle => Self::PanSpreadAngle(ArcDegrees::new(degrees)),
            Parameter::RollAngle => Self::RollAngle(ArcDegrees::new(degrees)),
        }
    }

    /// Returns the data nearest the value.
    ///
    /// An angle wraps into -180 up to 180 degrees and any other value is clamped to what the data
    /// can carry; a gain below the quietest step is silence where the parameter has it. A NaN
    /// gives the parameter's default.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::parameter_number::three_dimensional_sound::Value;
    /// use tutti_units::Db;
    ///
    /// assert_eq!(Value::Gain(Db::new(12.0)).to_data_entry().to_u14().get(), 0x3FFF);
    /// ```
    #[must_use]
    pub fn to_data_entry(self) -> DataEntry {
        let top = f64::from(MAX_DATA);
        let data = match self {
            Self::Azimuth(azimuth) => angle_to_data(-azimuth.get()),
            Self::Elevation(angle) | Self::PanSpreadAngle(angle) | Self::RollAngle(angle) => {
                angle_to_data(angle.get())
            }
            Self::Gain(gain) if gain.get() < (0.5 - top) / 100.0 => 0.0,
            Self::Gain(gain) => (libm::round(gain.get() * 100.0) + top).clamp(1.0, top),
            Self::GainAtMaximumDistance(gain) => {
                (libm::round(gain.get() * 100.0) + top).clamp(0.0, top)
            }
            Self::DistanceRatio(ratio) => share_to_data(ratio.get()),
            Self::MaximumDistance(distance) => share_to_data(distance.get() / MAX_DISTANCE),
            Self::ReferenceDistanceRatio(ratio) => {
                (libm::round(ratio.get() * STEPS) - 1.0).clamp(0.0, top)
            }
        };
        if data.is_nan() {
            return self.parameter().default_data_entry();
        }
        DataEntry::from_u14(U14::masked(data as u16))
    }

    /// Returns the messages that set this value on a channel.
    ///
    /// They select the parameter with controllers 101 and 100, then send both Data Entry bytes,
    /// controllers 6 and 38. The parameter stays selected.
    ///
    /// See the [module's example](self#examples).
    #[must_use]
    pub fn messages(self) -> [Message; 4] {
        let rpn = self.parameter().rpn();
        let data = self.to_data_entry();
        [
            Message::control_change(ControllerNumber::RPN_MSB, rpn.bank()),
            Message::control_change(ControllerNumber::RPN_LSB, rpn.index()),
            Message::control_change(ControllerNumber::DATA_ENTRY_MSB, data.msb()),
            Message::control_change(ControllerNumber::DATA_ENTRY_LSB, data.lsb()),
        ]
    }
}

/// The data of an angle in degrees, or NaN.
fn angle_to_data(degrees: f64) -> f64 {
    let wrapped = Azimuth::new(degrees).wrap().get();
    let data = libm::round((wrapped + 180.0) * STEPS / 360.0);
    // Just below 180 degrees rounds to a whole turn, which is -180.
    if data >= STEPS { 0.0 } else { data }
}

/// The data of a share of the whole, whose top value means exactly 1.
fn share_to_data(share: f64) -> f64 {
    let top = f64::from(MAX_DATA);
    // The values next to the top are two steps apart.
    if share >= 1.0 - 1.0 / STEPS {
        top
    } else {
        libm::round(share * STEPS).clamp(0.0, top - 1.0)
    }
}

/// The sector of directions that Pan moves a channel's sound across (RP-049 Technical Note 1).
///
/// The default has its edges 30 degrees either side of straight ahead.
///
/// # Examples
///
/// ```
/// use tutti_midi1::U7;
/// use tutti_midi1::parameter_number::three_dimensional_sound::StereoField;
///
/// let field = StereoField::default();
/// let right = field.direction(U7::MAX);
/// assert!((right.azimuth.get() + 30.0).abs() < 0.02);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct StereoField {
    /// The direction of the middle, as [`Value::Azimuth`].
    pub azimuth: Azimuth,
    /// The height of the middle, as [`Value::Elevation`].
    pub elevation: ArcDegrees,
    /// Half the width, as [`Value::PanSpreadAngle`].
    pub spread: ArcDegrees,
    /// The turn about the middle, as [`Value::RollAngle`].
    pub roll: ArcDegrees,
}

impl Default for StereoField {
    /// The four parameters' default values.
    fn default() -> Self {
        let value = |parameter: Parameter| parameter.default_data_entry();
        let degrees = |parameter| {
            ArcDegrees::new(-180.0 + f64::from(value(parameter).to_u14().get()) * 360.0 / STEPS)
        };
        Self {
            azimuth: Azimuth::FRONT,
            elevation: degrees(Parameter::Elevation),
            spread: degrees(Parameter::PanSpreadAngle),
            roll: degrees(Parameter::RollAngle),
        }
    }
}

impl StereoField {
    /// Returns the direction Pan value `pan` puts the sound in: 0 is the left edge, 64 the middle
    /// and 127 the right edge, in equal steps of angle on each side.
    ///
    /// See [`StereoField`] for an example.
    #[must_use]
    pub fn direction(&self, pan: U7) -> Direction {
        let steps = f64::from(pan.get()) - 64.0;
        let side = if steps < 0.0 { 64.0 } else { 63.0 };
        let within = libm::sin((self.spread.get() * steps / side).to_radians());
        let along = libm::cos((self.spread.get() * steps / side).to_radians());

        // The listener's axes are (right, front, up).
        let azimuth = -self.azimuth.get().to_radians();
        let elevation = self.elevation.get().to_radians();
        let roll = self.roll.get().to_radians();
        let (sin_azimuth, cos_azimuth) = (libm::sin(azimuth), libm::cos(azimuth));
        let (sin_elevation, cos_elevation) = (libm::sin(elevation), libm::cos(elevation));
        let middle = [
            cos_elevation * sin_azimuth,
            cos_elevation * cos_azimuth,
            sin_elevation,
        ];
        let right = [cos_azimuth, -sin_azimuth, 0.0];
        let above = [
            -sin_elevation * sin_azimuth,
            -sin_elevation * cos_azimuth,
            cos_elevation,
        ];
        let [x, y, z]: [f64; 3] = core::array::from_fn(|axis| {
            let rolled = right[axis] * libm::cos(roll) - above[axis] * libm::sin(roll);
            middle[axis] * along + rolled * within
        });

        Direction::new(
            Azimuth::new(-libm::atan2(x, y).to_degrees()).wrap(),
            Elevation::clamped(libm::asin(z.clamp(-1.0, 1.0)).to_degrees()),
        )
    }
}

/// How distance quietens a channel (RP-049 Technical Note 2).
///
/// Distances are shares of the maximum distance, which the law does not otherwise depend on.
///
/// # Examples
///
/// ```
/// use tutti_midi1::parameter_number::three_dimensional_sound::DistanceModel;
/// use tutti_units::{Db, Normalized};
///
/// let model = DistanceModel::default();
/// assert_eq!(model.gain(Normalized::clamped(1.0)), Db::new(-60.0));
/// assert_eq!(model.gain(model.reference_ratio), Db::UNITY);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DistanceModel {
    /// The gain at the maximum distance, as [`Value::GainAtMaximumDistance`].
    pub gain_at_maximum: Db,
    /// The reference distance, as [`Value::ReferenceDistanceRatio`].
    pub reference_ratio: Normalized,
}

impl Default for DistanceModel {
    /// The two parameters' default values: -60 dB and 17/16384.
    fn default() -> Self {
        let reference = Parameter::ReferenceDistanceRatio.default_data_entry();
        Self {
            gain_at_maximum: Db::new(-60.0),
            reference_ratio: Normalized::clamped(
                (f64::from(reference.to_u14().get()) + 1.0) / STEPS,
            ),
        }
    }
}

impl DistanceModel {
    /// Returns the gain distance gives a sound at `distance_ratio` of the maximum distance.
    ///
    /// It is 0 dB up to the reference distance and [`gain_at_maximum`](Self::gain_at_maximum) at
    /// the maximum; between them it is `20 log10(ref / (ref + rolloff (distance - ref)))`. With a
    /// reference ratio of 1, only the maximum itself is quieter.
    ///
    /// See [`DistanceModel`] for an example.
    #[must_use]
    pub fn gain(&self, distance_ratio: Normalized) -> Db {
        let (distance, reference) = (distance_ratio.get(), self.reference_ratio.get());
        if distance >= 1.0 {
            return self.gain_at_maximum;
        }
        if distance <= reference {
            return Db::UNITY;
        }
        // The rolloff factor put into the law, where the reference distance cancels out.
        let at_maximum = libm::pow(10.0, -self.gain_at_maximum.get() / 20.0);
        let share = (distance - reference) / (1.0 - reference);
        Db::new(-20.0 * libm::log10(1.0 + (at_maximum - 1.0) * share))
    }
}

/// Returns the distance that `ratio` of the `maximum` distance is: the sound's from a
/// [`Value::DistanceRatio`], the reference distance from a [`Value::ReferenceDistanceRatio`].
///
/// # Examples
///
/// ```
/// use tutti_midi1::parameter_number::three_dimensional_sound::distance;
/// use tutti_units::{Metres, Normalized};
///
/// let maximum = Metres::new(10.0).unwrap();
/// assert_eq!(Some(distance(Normalized::clamped(0.25), maximum)), Metres::new(2.5));
/// ```
#[must_use]
pub fn distance(ratio: Normalized, maximum: Metres) -> Metres {
    Metres::clamped(ratio.get() * maximum.get())
}

#[cfg(test)]
mod tests;
