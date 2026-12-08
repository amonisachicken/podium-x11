//! Wallpaper discovery, GPU blur and the backdrop widget behind the grid.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;

use gtk::gdk;
use gtk::gsk;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{glib, graphene};

/// Default opacity of the dark scrim over the wallpaper.
const DEFAULT_SCRIM_ALPHA: f32 = 0.55;

/// Find a wallpaper image for the current desktop.
///
/// X11 has no wallpaper standard: the common tools each keep their own state,
/// so the X11 order starts with `feh` (the setup this port targets), then
/// nitrogen, then Xfce. The test order for every source is "the last file that
/// still exists", because they all keep stale paths around.
pub fn detect(is_x11: bool) -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("PODIUM_WALLPAPER")
        .map(PathBuf::from)
        .filter(|path| path.is_file())
    {
        return Some(path);
    }

    if is_x11 {
        let x11 = feh_background()
            .or_else(nitrogen_background)
            .or_else(xfce_background);
        if x11.is_some() {
            return x11;
        }
    }

    gnome_background()
        .or_else(kde_background)
        .or_else(sway_background)
}

fn config_home() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
}

fn first_existing(paths: Vec<PathBuf>) -> Option<PathBuf> {
    paths.into_iter().find(|path| path.is_file())
}

fn last_existing(paths: Vec<PathBuf>) -> Option<PathBuf> {
    paths.into_iter().rev().find(|path| path.is_file())
}

fn value_to_path(value: &str) -> PathBuf {
    uri_to_path(value).unwrap_or_else(|| expand_home(value))
}

/// `feh` rewrites `~/.fehbg` on every run; it is a shell script with the last
/// `feh --bg-* <path>` invocation.
fn feh_background() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    let text = std::fs::read_to_string(home.join(".fehbg")).ok()?;
    last_existing(feh_candidates(&text))
}

fn feh_candidates(text: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        for raw in line.split_whitespace() {
            let token = raw.trim_matches(|character| character == '\'' || character == '"');
            // Skip flags (`--no-fehbg`, `--bg-scale`) and non-path words.
            if token.is_empty() || token.starts_with('-') || !token.contains('/') {
                continue;
            }
            out.push(expand_home(token));
        }
    }
    out
}

/// nitrogen keeps the last set wallpaper per screen in `bg-saved.cfg`.
fn nitrogen_background() -> Option<PathBuf> {
    let text = std::fs::read_to_string(config_home()?.join("nitrogen/bg-saved.cfg")).ok()?;
    first_existing(nitrogen_candidates(&text))
}

fn nitrogen_candidates(text: &str) -> Vec<PathBuf> {
    text.lines()
        .filter_map(|line| {
            let (key, value) = line.trim().split_once('=')?;
            if key.trim() != "file" {
                return None;
            }
            let value = value.trim().trim_matches('"');
            (!value.is_empty()).then(|| value_to_path(value))
        })
        .collect()
}

/// Xfce stores the desktop wallpaper in `xfce4-desktop.xml`
/// (`property name="last-image"`).
fn xfce_background() -> Option<PathBuf> {
    let text = std::fs::read_to_string(
        config_home()?.join("xfce4/xfconf/xfce-perchannel-xml/xfce4-desktop.xml"),
    )
    .ok()?;
    first_existing(xfce_candidates(&text))
}

fn xfce_candidates(text: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for line in text.lines() {
        if !line.contains("last-image") {
            continue;
        }
        let Some(start) = line.find("value=\"") else {
            continue;
        };
        let rest = &line[start + "value=\"".len()..];
        let Some(end) = rest.find('"') else {
            continue;
        };
        let value = &rest[..end];
        if !value.is_empty() {
            out.push(value_to_path(value));
        }
    }
    out
}

fn gnome_background() -> Option<PathBuf> {
    let schema =
        gtk::gio::SettingsSchemaSource::default()?.lookup("org.gnome.desktop.background", true)?;
    let settings = gtk::gio::Settings::new("org.gnome.desktop.background");
    for key in ["picture-uri-dark", "picture-uri"] {
        if !schema.has_key(key) {
            continue;
        }
        if let Some(path) = uri_to_path(&settings.string(key))
            && path.is_file()
        {
            return Some(path);
        }
    }
    None
}

fn kde_background() -> Option<PathBuf> {
    let config = std::env::var_os("HOME")
        .map(|home| PathBuf::from(home).join(".config/plasma-org.kde.plasma.desktop-appletsrc"))?;
    let text = std::fs::read_to_string(config).ok()?;
    for line in text.lines() {
        let line = line.trim();
        if let Some(value) = line.strip_prefix("Image=")
            && let Some(path) = uri_to_path(value)
            && path.is_file()
        {
            return Some(path);
        }
    }
    None
}

fn sway_background() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    for name in [".config/sway/config", ".config/i3/config"] {
        let Ok(text) = std::fs::read_to_string(home.join(name)) else {
            continue;
        };
        for line in text.lines() {
            let line = line.trim();
            if !line.starts_with("output") || !line.contains(" bg ") {
                continue;
            }
            let mut tokens = line.split_whitespace();
            while let Some(token) = tokens.next() {
                if token == "bg" {
                    if let Some(raw) = tokens.next() {
                        let raw = raw.trim_matches('"');
                        let path = expand_home(raw);
                        if path.is_file() {
                            return Some(path);
                        }
                    }
                    break;
                }
            }
        }
    }
    None
}

fn expand_home(raw: &str) -> PathBuf {
    if let Some(rest) = raw.strip_prefix("~/")
        && let Some(home) = std::env::var_os("HOME")
    {
        return PathBuf::from(home).join(rest);
    }
    PathBuf::from(raw)
}

fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let uri = uri.trim();
    let raw = uri.strip_prefix("file://")?;
    Some(PathBuf::from(percent_decode(raw)))
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let (Some(high), Some(low)) = (hex(bytes[index + 1]), hex(bytes[index + 2]))
        {
            out.push(high * 16 + low);
            index += 3;
            continue;
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Blur and cover-crop the wallpaper into a texture for the current window
/// size. `push_blur` becomes a GskBlurNode, which the GL and Vulkan renderers
/// implement on the GPU.
pub fn blurred_texture(
    renderer: &gsk::Renderer,
    texture: &gdk::Texture,
    width: f64,
    height: f64,
    radius: f64,
) -> Option<gdk::Texture> {
    let texture_width = f64::from(texture.width());
    let texture_height = f64::from(texture.height());
    if texture_width <= 0.0 || texture_height <= 0.0 || width <= 1.0 || height <= 1.0 {
        return None;
    }

    // Blurring samples transparent pixels outside the image, which leaves a
    // soft transparent ring at the texture borders. Draw an overscanned image
    // and render only the central viewport, so the visible edges are sampled
    // from inside the blurred wallpaper instead of from its border.
    let pad = (radius * 1.5).ceil().max(8.0);
    let out_width = width + pad * 2.0;
    let out_height = height + pad * 2.0;
    let scale = (out_width / texture_width).max(out_height / texture_height);
    let offset_x = (out_width - texture_width * scale) / 2.0 - pad;
    let offset_y = (out_height - texture_height * scale) / 2.0 - pad;

    let snapshot = gtk::Snapshot::new();
    snapshot.push_blur(radius);
    snapshot.save();
    snapshot.translate(&graphene::Point::new(offset_x as f32, offset_y as f32));
    snapshot.scale(scale as f32, scale as f32);
    snapshot.append_texture(
        texture,
        &graphene::Rect::new(0.0, 0.0, texture_width as f32, texture_height as f32),
    );
    snapshot.restore();
    snapshot.pop();

    let node = snapshot.to_node()?;
    let viewport = graphene::Rect::new(0.0, 0.0, width as f32, height as f32);
    Some(renderer.render_texture(&node, Some(&viewport)))
}

// ---------------------------------------------------------------------------
// Backdrop widget
// ---------------------------------------------------------------------------

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Backdrop {
        pub(super) texture: RefCell<Option<gdk::Texture>>,
        pub(super) scrim_alpha: Cell<f32>,
    }

    impl std::fmt::Debug for Backdrop {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.debug_struct("Backdrop").finish_non_exhaustive()
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Backdrop {
        const NAME: &'static str = "PodiumBackdrop";
        type Type = super::Backdrop;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Backdrop {}

    impl WidgetImpl for Backdrop {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            self.obj().draw(snapshot);
        }
    }
}

glib::wrapper! {
    pub struct Backdrop(ObjectSubclass<imp::Backdrop>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for Backdrop {
    fn default() -> Self {
        Self::new()
    }
}

impl Backdrop {
    pub fn new() -> Self {
        let backdrop: Self = glib::Object::new();
        backdrop.imp().scrim_alpha.set(DEFAULT_SCRIM_ALPHA);
        backdrop
    }

    pub fn set_scrim(&self, alpha: f64) {
        let alpha = alpha.clamp(0.0, 1.0) as f32;
        if (self.imp().scrim_alpha.get() - alpha).abs() > f32::EPSILON {
            self.imp().scrim_alpha.set(alpha);
            self.queue_draw();
        }
    }

    pub fn set_texture(&self, texture: Option<gdk::Texture>) {
        self.imp().texture.replace(texture);
        self.queue_draw();
    }

    fn draw(&self, snapshot: &gtk::Snapshot) {
        let width = f64::from(self.width());
        let height = f64::from(self.height());
        if width <= 1.0 || height <= 1.0 {
            return;
        }
        let bounds = graphene::Rect::new(0.0, 0.0, width as f32, height as f32);

        if let Some(texture) = self.imp().texture.borrow().as_ref() {
            let tw = f64::from(texture.width());
            let th = f64::from(texture.height());
            if tw > 0.0 && th > 0.0 {
                let scale = (width / tw).max(height / th);
                let dx = (width - tw * scale) / 2.0;
                let dy = (height - th * scale) / 2.0;
                snapshot.save();
                snapshot.translate(&graphene::Point::new(dx as f32, dy as f32));
                snapshot.scale(scale as f32, scale as f32);
                snapshot.append_texture(
                    texture,
                    &graphene::Rect::new(0.0, 0.0, tw as f32, th as f32),
                );
                snapshot.restore();
            }
        } else {
            snapshot.append_color(&gdk::RGBA::new(0.08, 0.08, 0.10, 1.0), &bounds);
        }

        snapshot.append_color(
            &gdk::RGBA::new(0.05, 0.05, 0.07, self.imp().scrim_alpha.get()),
            &bounds,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fehbg_takes_the_last_wallpaper() {
        let text = "#!/bin/sh\nfeh --no-fehbg --bg-scale '/old.png'\nfeh --no-fehbg --bg-fill \"/home/me/new.png\"\n";
        let paths = feh_candidates(text);
        assert_eq!(paths.len(), 2);
        assert_eq!(paths[1], PathBuf::from("/home/me/new.png"));
    }

    #[test]
    fn fehbg_expands_home_and_ignores_flags() {
        let paths = feh_candidates("feh --no-fehbg --bg-scale '~/Pictures/w.png'\n");
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        assert_eq!(paths, [home.join("Pictures/w.png")]);
    }

    #[test]
    fn nitrogen_reads_file_keys_only() {
        let text = "[xin_-1]\nfile=/home/me/a.png\nbgcolor=#000000\nmode=5\n";
        assert_eq!(nitrogen_candidates(text), [PathBuf::from("/home/me/a.png")]);
    }

    #[test]
    fn xfce_reads_last_image_values() {
        let text = r#"<property name="last-image" type="string" value="/home/me/b.png"/>"#;
        assert_eq!(xfce_candidates(text), [PathBuf::from("/home/me/b.png")]);
        // Unrelated properties are ignored.
        assert!(
            xfce_candidates(r##"<property name="color1" type="string" value="#000"/>"##).is_empty()
        );
    }

    #[test]
    fn values_may_be_file_uris() {
        assert_eq!(
            value_to_path("file:///home/me/c%20d.png"),
            PathBuf::from("/home/me/c d.png")
        );
    }
}
