//! Inviting a Host to open a Session (M2-124 section 6.4, "Invitation").
//!
//! An Invitation says in its [`Capabilities`] which authenticated Invitations the Client can
//! send, if the Host asks for authentication (sections 6.7 to 6.10).

use bitflags::bitflags;

bitflags! {
    /// The Capabilities of an Invitation (M2-124 section 6.4, Table 11, "Capabilities for
    /// Invitation"): which authenticated Invitations a Client can send. The reserved bits are
    /// zero when written and dropped when read.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
    pub struct Capabilities: u8 {
        /// The Client supports sending an Invitation with Authentication (section 6.9): a shared
        /// secret.
        const AUTHENTICATION = 0b01;
        /// The Client supports sending an Invitation with User Authentication (section 6.10): a
        /// username and password.
        const USER_AUTHENTICATION = 0b10;
    }
}
