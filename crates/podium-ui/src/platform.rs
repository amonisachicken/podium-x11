//! Compile-time platform glue.
//!
//! The real X11 code lives in [`crate::x11`] and [`crate::hotkey`] (Linux only).
//! This facade keeps the rest of the UI free of `cfg` noise and keeps the crate
//! building on other operating systems, where the features simply report as
//! unavailable.

#[cfg(target_os = "linux")]
mod imp {
    pub use crate::hotkey::Hotkey;
    pub use crate::x11::{compositing_manager_running, install_window_hints};
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use gtk::prelude::*;

    /// Placeholder on non-Linux builds: no grab, never pressed.
    pub struct Hotkey;

    impl Hotkey {
        pub fn grab(_spec: &str) -> Self {
            Self
        }

        pub fn pressed(&self) -> bool {
            false
        }

        pub fn take_error(&self) -> Option<String> {
            None
        }
    }

    pub fn install_window_hints(_window: &gtk::ApplicationWindow) -> bool {
        false
    }

    pub fn compositing_manager_running() -> Option<bool> {
        Some(true)
    }
}

pub use imp::{Hotkey, compositing_manager_running, install_window_hints};
