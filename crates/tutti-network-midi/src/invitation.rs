//! Asking a Host for a connection, called an *Invitation* (M2-124 section 6.4).
//!
//! An invitation says in its [`Capabilities`] which passwords the Client can send if the Host asks
//! (sections 6.7 to 6.10).

use bitflags::bitflags;

bitflags! {
    /// Which kinds of password a Client can send (M2-124 section 6.4, Table 11).
    ///
    /// The reserved bits are zero when written and dropped when read.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_network_midi::invitation::Capabilities;
    ///
    /// assert!(Capabilities::all().contains(Capabilities::AUTHENTICATION));
    /// ```
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct Capabilities: u8 {
        /// The Client can send a shared secret (section 6.9).
        const AUTHENTICATION = 0b01;
        /// The Client can send a username and password (section 6.10).
        const USER_AUTHENTICATION = 0b10;
    }
}
