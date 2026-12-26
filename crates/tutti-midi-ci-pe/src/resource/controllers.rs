//! The controller Resources: which knobs, sliders and wheels a device has, and what they do
//! (M2-117).
//!
//! A *controller* is a MIDI message that changes a sound while it plays, such as a Control Change
//! or Pitch Bend. `AllCtrlList` lists them for every Channel, `ChCtrlList` for one Channel.
//! `CtrlMapList` names the values of one controller.
//!
//! # Examples
//!
//! Reading the controllers of one Channel from JSON:
//!
//! ```
//! use tutti_midi_ci_pe::header::Json;
//! use tutti_midi_ci_pe::property::Data;
//! use tutti_midi_ci_pe::resource::Defined;
//!
//! let text = br#"[{"title":"Cutoff","ctrlType":"cc","ctrlIndex":[74]}]"#;
//! let json = Json::try_from(text.as_slice()).unwrap();
//! let Data::ChCtrlList(list) = Data::decode(Defined::ChCtrlList, &json).unwrap() else {
//!     unreachable!()
//! };
//! assert_eq!(list.as_slice()[0].ctrl().title.as_str(), "Cutoff");
//! ```

mod all_ctrl_list;
mod ch_ctrl_list;
mod control;
mod ctrl;
mod ctrl_map_list;
mod values;

pub use all_ctrl_list::*;
pub use ch_ctrl_list::*;
pub use control::{Control, ControlError, Range, Select, Stepped, Switch};
pub use ctrl::*;
pub use ctrl_map_list::*;
pub use values::*;

#[cfg(test)]
mod tests;
