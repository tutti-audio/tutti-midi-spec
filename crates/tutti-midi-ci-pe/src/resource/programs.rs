//! The Property Data of the ProgramList Resource, which lists a device's programs (M2-107
//! section 2), and of the ModeList Resource, which lists its modes (M2-106 section 2).

mod category;
mod mode_list;
mod program_list;

pub use category::*;
pub use mode_list::*;
pub use program_list::*;

#[cfg(test)]
mod tests;
