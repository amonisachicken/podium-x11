//! A global hotkey for X11, implemented with a passive `XGrabKey` grab.
//!
//! Wayland uses the compositor's own key binding (the launcher cannot grab
//! keys there), so this module is only used on X11. The grab lives on its own
//! X connection in a thread; the GTK main loop polls [`Hotkey::pressed`]. A
//! 10 ms poll keeps the extra latency below one frame and costs one cheap
//! socket read per tick.
//!
//! Keys are grabbed with the `Lock` and `Mod2` variants of the modifier mask,
//! so Caps Lock and Num Lock do not stop the shortcut from working.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{GrabMode, ModMask};

/// Presses closer together than this (in X server milliseconds) are
/// auto-repeat, not distinct presses. Servers repeat at roughly 30 ms; a human
/// double press is slower.
const AUTO_REPEAT_WINDOW_MS: u32 = 150;

/// Debounce two toggles, so a duplicate event cannot flip the overlay twice.
const DEBOUNCE_MS: u32 = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedKey {
    pub modifiers: ModMask,
    pub keysym: u32,
}

/// A running grab. Dropping it ungrabs the key and stops the thread.
pub struct Hotkey {
    state: Arc<State>,
    thread: Option<JoinHandle<()>>,
}

struct State {
    pressed: AtomicBool,
    stop: AtomicBool,
    error: Mutex<Option<String>>,
}

impl Hotkey {
    /// Grab `spec` (for example `"Super+Space"`). Parsing and grabbing happen
    /// on the worker thread; failures surface through [`Hotkey::take_error`].
    pub fn grab(spec: &str) -> Self {
        let state = Arc::new(State {
            pressed: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            error: Mutex::new(None),
        });
        let thread = {
            let state = Arc::clone(&state);
            let spec = spec.to_owned();
            thread::Builder::new()
                .name("podium-hotkey".to_owned())
                .spawn(move || {
                    if let Err(error) = grab_and_listen(&spec, &state)
                        && let Ok(mut slot) = state.error.lock()
                    {
                        *slot = Some(error);
                    }
                })
                .ok()
        };
        Self { state, thread }
    }

    /// Take a pending press, if any.
    pub fn pressed(&self) -> bool {
        self.state.pressed.swap(false, Ordering::SeqCst)
    }

    /// Take a pending error message, if any.
    pub fn take_error(&self) -> Option<String> {
        self.state.error.lock().ok()?.take()
    }
}

impl Drop for Hotkey {
    fn drop(&mut self) {
        self.state.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn grab_and_listen(spec: &str, state: &State) -> Result<(), String> {
    let parsed = parse_key(spec)?;
    let (connection, screen) = x11rb::connect(None)
        .map_err(|error| format!("cannot open the X display for the hotkey: {error}"))?;
    let root = connection.setup().roots[screen].root;
    let keycode = keycode_for_keysym(&connection, parsed.keysym).ok_or_else(|| {
        format!(
            "the X keymap has no keycode for keysym 0x{:x} ({spec})",
            parsed.keysym
        )
    })?;

    let masks = modifier_variants(parsed.modifiers);
    for (index, mask) in masks.iter().enumerate() {
        let grabbed = x11rb::protocol::xproto::grab_key(
            &connection,
            true,
            root,
            *mask,
            keycode,
            GrabMode::ASYNC,
            GrabMode::ASYNC,
        )
        .map_err(|error| format!("cannot grab {spec}: {error}"))?
        .check();
        if let Err(error) = grabbed {
            for mask in masks.iter().take(index) {
                let _ = x11rb::protocol::xproto::ungrab_key(&connection, keycode, root, *mask);
            }
            return Err(format!(
                "cannot grab {spec}: {error} (another program already uses it)"
            ));
        }
    }

    let debug = std::env::var_os("PODIUM_DEBUG").is_some();
    // Server timestamps, not wall clock: if the thread is descheduled, queued
    // presses are processed back-to-back with the same `Instant::now()` and
    // would wrongly look like auto-repeat.
    let mut last_fire: Option<u32> = None;
    let mut last_press: Option<u32> = None;
    while !state.stop.load(Ordering::SeqCst) {
        match connection.poll_for_event() {
            Ok(Some(event)) => {
                if debug {
                    let detail = match &event {
                        Event::KeyPress(press) => {
                            format!("press {} at {}", press.detail, press.time)
                        }
                        Event::KeyRelease(release) => {
                            format!("release {} at {}", release.detail, release.time)
                        }
                        other => format!("{other:?}"),
                    };
                    eprintln!("podium-x11: hotkey event {detail}");
                }
                if let Event::KeyPress(press) = &event
                    && press.detail == keycode
                {
                    let now = press.time;
                    let fire = press_should_fire(now, last_press, last_fire);
                    if fire {
                        state.pressed.store(true, Ordering::SeqCst);
                        last_fire = Some(now);
                    }
                    last_press = Some(now);
                }
            }
            Ok(None) => thread::sleep(Duration::from_millis(10)),
            Err(error) => {
                eprintln!("podium-x11: hotkey poll failed: {error}");
                break;
            }
        }
    }

    for mask in masks {
        let _ = x11rb::protocol::xproto::ungrab_key(&connection, keycode, root, mask);
    }
    let _ = connection.flush();
    Ok(())
}

/// Whether a press (with an X server timestamp in milliseconds) should toggle
/// the launcher.
///
/// X11 auto-repeat is a stream of `KeyPress` events with no release in
/// between, so a press that follows the previous one too closely is a repeat.
/// Only tracking presses (not releases) also means a lost `KeyRelease` -- for
/// example while the window is being unmapped -- cannot wedge the hotkey.
fn press_should_fire(now: u32, last_press: Option<u32>, last_fire: Option<u32>) -> bool {
    let is_repeat = last_press.is_some_and(|at| now.wrapping_sub(at) < AUTO_REPEAT_WINDOW_MS);
    let debounced = last_fire.is_some_and(|at| now.wrapping_sub(at) < DEBOUNCE_MS);
    !is_repeat && !debounced
}

/// Grab the mask with every lock combination, so Caps Lock / Num Lock do not
/// break the binding.
fn modifier_variants(mask: ModMask) -> [ModMask; 4] {
    const LOCK: ModMask = ModMask::LOCK;
    const NUM: ModMask = ModMask::M2;
    [mask, mask | LOCK, mask | NUM, mask | LOCK | NUM]
}

/// Find the keycode that produces `keysym` in the first two columns of the
/// keyboard mapping (unshifted/shifted).
fn keycode_for_keysym(connection: &impl Connection, keysym: u32) -> Option<u8> {
    let setup = connection.setup();
    let min = setup.min_keycode;
    let count = setup.max_keycode.checked_sub(min)?.checked_add(1)?;
    let reply = x11rb::protocol::xproto::get_keyboard_mapping(connection, min, count)
        .ok()?
        .reply()
        .ok()?;
    let per = usize::from(reply.keysyms_per_keycode);
    if per == 0 {
        return None;
    }
    reply
        .keysyms
        .chunks(per)
        .position(|row| row.iter().take(2).any(|&candidate| candidate == keysym))
        .and_then(|index| u8::try_from(index).ok())
        .map(|index| min + index)
}

pub fn parse_key(spec: &str) -> Result<ParsedKey, String> {
    let mut modifiers = ModMask::default();
    let mut tokens: Vec<&str> = spec
        .split('+')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    let key = tokens
        .pop()
        .ok_or_else(|| format!("empty hotkey: {spec:?}"))?;
    for token in tokens {
        let mask = match token.to_ascii_lowercase().as_str() {
            "super" | "win" | "meta" | "mod4" => ModMask::M4,
            "alt" | "mod1" => ModMask::M1,
            "ctrl" | "control" => ModMask::CONTROL,
            "shift" => ModMask::SHIFT,
            "mod2" => ModMask::M2,
            "mod3" => ModMask::M3,
            "mod5" => ModMask::M5,
            other => return Err(format!("unknown modifier {other:?} in {spec:?}")),
        };
        modifiers |= mask;
    }
    let keysym = keysym_for(key).ok_or_else(|| format!("unknown key {key:?} in {spec:?}"))?;
    Ok(ParsedKey { modifiers, keysym })
}

/// A small, predictable name → keysym table. Printable ASCII keysyms equal
/// their character code, which covers every letter/digit/punctuation key.
fn keysym_for(name: &str) -> Option<u32> {
    let lower = name.to_ascii_lowercase();
    let named = match lower.as_str() {
        "space" => 0x0020,
        "return" | "enter" => 0xff0d,
        "escape" | "esc" => 0xff1b,
        "tab" => 0xff09,
        "backspace" => 0xff08,
        "delete" => 0xffff,
        "insert" => 0xff63,
        "home" => 0xff50,
        "end" => 0xff57,
        "page_up" | "pageup" => 0xff55,
        "page_down" | "pagedown" => 0xff56,
        "left" => 0xff51,
        "up" => 0xff52,
        "right" => 0xff53,
        "down" => 0xff54,
        "grave" => 0x0060,
        "minus" => 0x002d,
        "equal" => 0x003d,
        "comma" => 0x002c,
        "period" => 0x002e,
        "slash" => 0x002f,
        "semicolon" => 0x003b,
        "apostrophe" => 0x0027,
        "backslash" => 0x005c,
        "bracketleft" => 0x005b,
        "bracketright" => 0x005d,
        _ => {
            let mut chars = name.chars();
            let only = chars.next()?;
            if chars.next().is_some() {
                return None;
            }
            u32::from(only)
        }
    };
    Some(named)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_default_binding() {
        let parsed = parse_key("Super+Space").expect("default parses");
        assert_eq!(parsed.modifiers, ModMask::M4);
        assert_eq!(parsed.keysym, 0x20);
    }

    #[test]
    fn parses_common_modifiers_and_keys() {
        assert_eq!(parse_key("ctrl+alt+t").unwrap().keysym, 0x74);
        assert_eq!(
            parse_key("Ctrl+Alt+T").unwrap().modifiers,
            ModMask::CONTROL | ModMask::M1
        );
        assert_eq!(parse_key("Super+Return").unwrap().keysym, 0xff0d);
    }

    #[test]
    fn rejects_unknown_tokens() {
        assert!(parse_key("Hyper+Space").is_err());
        assert!(parse_key("Super+NoSuchKey").is_err());
        assert!(parse_key("").is_err());
    }

    #[test]
    fn lock_variants_cover_caps_and_num_lock() {
        let variants = modifier_variants(ModMask::M4);
        assert_eq!(variants[0], ModMask::M4);
        assert!(variants[1].contains(ModMask::LOCK));
        assert!(variants[2].contains(ModMask::M2));
        assert!(variants[3].contains(ModMask::LOCK | ModMask::M2));
    }

    #[test]
    fn auto_repeat_does_not_retoggle() {
        let mut last_press = None;
        let mut last_fire = None;
        // First press fires.
        assert!(press_should_fire(1_000, last_press, last_fire));
        last_press = Some(1_000);
        last_fire = Some(1_000);
        // Server auto-repeat: presses every 30 ms for as long as it is held.
        for step in 1..40u32 {
            let now = 1_000 + step * 30;
            assert!(
                !press_should_fire(now, last_press, last_fire),
                "repeat at {step} fired"
            );
            last_press = Some(now);
        }
        // A genuine second press after release fires again.
        assert!(press_should_fire(3_000, last_press, last_fire));
    }

    #[test]
    fn double_events_are_debounced() {
        // Two events 50 ms apart, as distinct presses: the second is dropped.
        assert!(press_should_fire(1_000, None, None));
        assert!(!press_should_fire(1_050, None, Some(1_000)));
    }

    #[test]
    fn timestamps_may_wrap() {
        // X11 timestamps wrap every ~49 days; wrapping_sub keeps them sane.
        assert!(press_should_fire(
            5,
            Some(u32::MAX - 1_000),
            Some(u32::MAX - 1_000)
        ));
    }
}
