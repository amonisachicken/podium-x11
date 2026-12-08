//! X11 session detection for podium-x11.
//!
//! podium-x11 is X11-only: the Wayland launcher is a separate application and
//! package. The only decision made here is whether the current session is X11.

pub mod session;

pub use session::{SessionError, SessionInfo, SessionKind};
