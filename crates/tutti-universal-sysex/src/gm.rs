//! General MIDI on and off: messages that put a synthesizer into a standard set of sounds.
//!
//! General MIDI (GM) fixes which program number is which instrument, so a song file sounds alike
//! on different devices. A player sends one of these before the song. They are MIDI System
//! Exclusive (SysEx, MIDI's container for longer data), Universal Non-Real Time with sub-ID#1
//! `09` (M1 p.52 for Level 1, GM2 section 4.9 for Level 2).

/// General MIDI System On or Off.
///
/// Specification: M1 p.52 and Table VIIa (T-8), sub-ID#1 `09`; GM2 section 4.9.
///
/// # Examples
///
/// Reading "GM System On":
///
/// ```
/// use tutti_universal_sysex::gm::Mode;
/// use tutti_universal_sysex::universal::NonRealTime;
/// use tutti_universal_sysex::{Read, Universal, read};
///
/// let bytes = [0xF0, 0x7E, 0x7F, 0x09, 0x01, 0xF7];
/// let message = tutti_ump::sysex7::Message::try_from(&bytes[..]).unwrap();
/// let Read::Universal(addressed) = read(message) else { panic!() };
/// assert_eq!(
///     addressed.message,
///     Universal::NonRealTime(NonRealTime::GeneralMidi(Mode::SystemOn))
/// );
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    /// `09 01`, GM1 System On (M1 p.52; GM2 section 4.9.2): the device takes General MIDI
    /// Level 1's starting settings.
    SystemOn,
    /// `09 02`, GM System Off (M1 p.52; GM2 section 4.9.3): a device that has another mode
    /// returns to it; a device that only does GM ignores this.
    SystemOff,
    /// `09 03`, GM2 System On (GM2 section 4.9.1): the device takes General MIDI Level 2's
    /// starting settings.
    Level2SystemOn,
}
