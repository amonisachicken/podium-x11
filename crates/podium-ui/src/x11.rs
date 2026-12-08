//! X11 window hints and host queries.
//!
//! The launcher is a *managed* fullscreen window on X11: there is no layer
//! shell, and override-redirect windows are hard to focus reliably (and would
//! need an unmap/set/remap hack), so the window manager keeps managing it.
//! `skip-taskbar`/`skip-pager` keep it out of panels and pagers, and
//! fullscreen puts it above normal windows, including a plank dock.

use gdk4_x11::X11Surface;
use gtk::prelude::*;

/// The X11 surface of a realized window, or `None` while it is unrealized.
pub fn surface(window: &gtk::ApplicationWindow) -> Option<X11Surface> {
    window.surface()?.downcast::<X11Surface>().ok()
}

/// Keep the launcher out of taskbars and pagers.
///
/// Called at realize time, before the window is mapped, so a taskbar entry
/// never flashes. Returns whether the surface was an X11 one.
pub fn install_window_hints(window: &gtk::ApplicationWindow) -> bool {
    let Some(surface) = surface(window) else {
        return false;
    };
    surface.set_skip_taskbar_hint(true);
    surface.set_skip_pager_hint(true);
    true
}

/// Whether an X11 compositing manager owns `_NET_WM_CM_S<screen>`.
///
/// Without one the launcher's RGBA window is composited by nobody and shows up
/// black, so `podium doctor` warns about it. `None` means the X display could
/// not be queried (no `DISPLAY`, no authority, ...).
pub fn compositing_manager_running() -> Option<bool> {
    let (connection, screen) = x11rb::connect(None).ok()?;
    let name = format!("_NET_WM_CM_S{screen}");
    let atom = x11rb::protocol::xproto::intern_atom(&connection, true, name.as_bytes())
        .ok()?
        .reply()
        .ok()?;
    let owner = x11rb::protocol::xproto::get_selection_owner(&connection, atom.atom)
        .ok()?
        .reply()
        .ok()?;
    Some(owner.owner != x11rb::NONE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compositing_probe_never_panics() {
        // Runs in Xvfb-less CI too: without a display the probe returns None.
        let _ = compositing_manager_running();
    }
}
