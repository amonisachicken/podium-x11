//! X11 session detection for podium-x11.
//!
//! podium-x11 is X11-only by design: the Wayland launcher is a separate
//! application and package (`podium`). Detection is env-var based on purpose;
//! probing the display happens in the UI layer once a `GdkDisplay` exists.
//! This module answers the cheap question that decides whether the launcher
//! may start at all.

use thiserror::Error;

/// Which display server the process is talking to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionKind {
    X11,
    Wayland,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionInfo {
    pub kind: SessionKind,
    /// `XDG_CURRENT_DESKTOP` split on `:`.
    pub desktops: Vec<String>,
}

impl SessionInfo {
    pub fn detect() -> Self {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    /// Build session info from an arbitrary variable lookup (testable).
    pub fn from_lookup(mut lookup: impl FnMut(&str) -> Option<String>) -> Self {
        let get = |key: &str, lookup: &mut dyn FnMut(&str) -> Option<String>| {
            lookup(key).filter(|value| !value.is_empty())
        };

        let wayland = get("WAYLAND_DISPLAY", &mut lookup).is_some();
        let session_type = get("XDG_SESSION_TYPE", &mut lookup);
        let display = get("DISPLAY", &mut lookup);

        let kind = match session_type.as_deref() {
            Some("x11") => SessionKind::X11,
            Some("wayland") => SessionKind::Wayland,
            _ if wayland => SessionKind::Wayland,
            _ if display.is_some() => SessionKind::X11,
            _ => SessionKind::Unknown,
        };

        let desktops: Vec<String> = get("XDG_CURRENT_DESKTOP", &mut lookup)
            .map(|value| {
                value
                    .split(':')
                    .map(str::trim)
                    .filter(|part| !part.is_empty())
                    .map(ToOwned::to_owned)
                    .collect()
            })
            .unwrap_or_default();

        Self { kind, desktops }
    }

    pub fn is_x11(&self) -> bool {
        self.kind == SessionKind::X11
    }

    /// Fail with a message that points Wayland users at the other application.
    pub fn require_x11(&self) -> Result<(), SessionError> {
        match self.kind {
            SessionKind::X11 => Ok(()),
            SessionKind::Wayland => Err(SessionError::Wayland),
            SessionKind::Unknown => Err(SessionError::Unknown),
        }
    }
}

#[derive(Debug, Error)]
pub enum SessionError {
    #[error(
        "podium-x11 requires an X11 session; this is a Wayland session (use the Wayland podium instead)"
    )]
    Wayland,
    #[error("could not detect an X11 session; is DISPLAY set?")]
    Unknown,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(vars: &[(&str, &str)]) -> SessionInfo {
        let owned: Vec<(String, String)> = vars
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect();
        SessionInfo::from_lookup(|key| {
            owned
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.clone())
        })
    }

    #[test]
    fn detects_x11_from_the_session_type() {
        let session = info(&[("DISPLAY", ":0"), ("XDG_SESSION_TYPE", "x11")]);
        assert_eq!(session.kind, SessionKind::X11);
        assert!(session.is_x11());
        assert!(session.require_x11().is_ok());
    }

    #[test]
    fn detects_x11_from_display_alone() {
        let session = info(&[("DISPLAY", ":0.0")]);
        assert_eq!(session.kind, SessionKind::X11);
    }

    #[test]
    fn x11_wins_over_a_stale_wayland_display() {
        // X11 sessions sometimes keep WAYLAND_DISPLAY exported; the session
        // type is the deciding hint.
        let session = info(&[
            ("XDG_SESSION_TYPE", "x11"),
            ("DISPLAY", ":0"),
            ("WAYLAND_DISPLAY", "wayland-0"),
        ]);
        assert_eq!(session.kind, SessionKind::X11);
    }

    #[test]
    fn wayland_is_rejected_with_a_pointer_to_podium() {
        let session = info(&[("WAYLAND_DISPLAY", "wayland-0")]);
        assert_eq!(session.kind, SessionKind::Wayland);
        assert!(matches!(
            session.require_x11(),
            Err(SessionError::Wayland)
        ));
        let message = SessionError::Wayland.to_string();
        assert!(message.contains("Wayland podium"), "{message}");
    }

    #[test]
    fn unknown_session_is_rejected() {
        let session = info(&[]);
        assert_eq!(session.kind, SessionKind::Unknown);
        assert!(session.require_x11().is_err());
    }

    #[test]
    fn desktops_are_split() {
        let session = info(&[("DISPLAY", ":0"), ("XDG_CURRENT_DESKTOP", "XFCE:KDE")]);
        assert_eq!(session.desktops, ["XFCE", "KDE"]);
    }
}
