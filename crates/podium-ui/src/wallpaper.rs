//! Wallpaper discovery, GPU blur and the backdrop widget behind the grid.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use gtk::gdk;
use gtk::gsk;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{glib, graphene};

/// Default opacity of the dark scrim over the wallpaper.
const DEFAULT_SCRIM_ALPHA: f32 = 0.55;

/// Find a wallpaper image for the current desktop.
///
/// X11 has no wallpaper standard: every tool keeps its own state, so the order
/// starts with the X11-native sources (`feh`, nitrogen, Xfce) and only then
/// falls back to the desktop environments. Every candidate is checked for
/// existence, because they all keep stale paths around.
pub fn detect() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("PODIUM_WALLPAPER")
        .map(PathBuf::from)
        .filter(|path| path.is_file())
    {
        return Some(path);
    }

    feh_background()
        .or_else(nitrogen_background)
        .or_else(xfce_background)
        .or_else(desktop_background)
        .or_else(kde_background)
        .or_else(i3_background)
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

/// Xfce keeps the live desktop wallpaper in the xfconf daemon. The XML file
/// under `~/.config/xfce4/xfconf/...` is only a cache that xfconfd may not
/// flush until it exits, so an untouched session can have empty
/// `last-image` properties in the file while there is a real wallpaper in
/// memory. Ask `xfconf-query` first and fall back to the XML file.
fn xfce_background() -> Option<PathBuf> {
    xfce_xfconf_background().or_else(xfce_xml_background)
}

fn xfce_xml_background() -> Option<PathBuf> {
    let text = std::fs::read_to_string(
        config_home()?.join("xfce4/xfconf/xfce-perchannel-xml/xfce4-desktop.xml"),
    )
    .ok()?;
    first_existing(xfce_candidates(&text))
}

fn xfce_xfconf_background() -> Option<PathBuf> {
    static CACHE: OnceLock<Mutex<XfceQueryCache>> = OnceLock::new();
    const TTL: Duration = Duration::from_secs(5);
    let cache = CACHE.get_or_init(|| Mutex::new(XfceQueryCache::default()));
    let now = Instant::now();
    if let Ok(entry) = cache.lock()
        && let Some(checked_at) = entry.checked_at
        && now.duration_since(checked_at) < TTL
    {
        return entry.path.clone();
    }
    let path = query_xfconf_wallpaper();
    if let Ok(mut entry) = cache.lock() {
        entry.checked_at = Some(now);
        entry.path = path.clone();
    }
    path
}

#[derive(Default)]
struct XfceQueryCache {
    checked_at: Option<Instant>,
    path: Option<PathBuf>,
}

/// Ask xfconf for the current `xfce4-desktop` wallpaper. `xfconf-query` is part
/// of Xfce, so it is present whenever xfconf is the wallpaper store; when it is
/// missing (or the daemon is not reachable) this returns `None` and the caller
/// falls back to parsing the XML file.
fn query_xfconf_wallpaper() -> Option<PathBuf> {
    let listing = std::process::Command::new("xfconf-query")
        .args(["-c", "xfce4-desktop", "-l"])
        .output()
        .ok()?;
    if !listing.status.success() {
        return None;
    }
    let listing = String::from_utf8_lossy(&listing.stdout);
    for property in xfce_property_order(&listing) {
        let Ok(output) = std::process::Command::new("xfconf-query")
            .args(["-c", "xfce4-desktop", "-p", &property])
            .output()
        else {
            continue;
        };
        if !output.status.success() {
            continue;
        }
        let value = String::from_utf8_lossy(&output.stdout);
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        let path = value_to_path(value);
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

/// Order the `xfce4-desktop` properties to try. Xfce 4.20 keeps the actual
/// per-workspace wallpaper in `monitor<name>/workspace<number>/last-image`
/// (`monitorLVDS-1/workspace0/last-image` on a MacBook), while the older
/// `monitor0/last-image` / `monitor1/last-image` entries can remain at the
/// distro default even after the user picks another wallpaper. Prefer
/// workspace-specific `last-image`, then `image-path`, then plain `last-image`.
fn xfce_property_order(listing: &str) -> Vec<String> {
    let mut properties: Vec<String> = listing
        .lines()
        .map(str::trim)
        .filter(|property| property.ends_with("/last-image") || property.ends_with("/image-path"))
        .map(str::to_owned)
        .collect();
    properties.sort_by_key(|property| xfce_sort_key(property));
    properties
}

fn xfce_sort_key(property: &str) -> (u8, u8, u32, String) {
    let workspace_last_image = property.contains("/workspace") && property.ends_with("/last-image");
    let rank = if workspace_last_image {
        0
    } else if property.ends_with("/image-path") {
        1
    } else {
        2
    };
    let (monitor_kind, monitor_number) = property
        .split('/')
        .find_map(|part| {
            let rest = part.strip_prefix("monitor")?;
            Some(match rest.parse::<u32>() {
                Ok(number) => (0u8, number),
                Err(_) => (1u8, 0),
            })
        })
        .unwrap_or((2u8, 0));
    (rank, monitor_kind, monitor_number, property.to_string())
}

fn xfce_candidates(text: &str) -> Vec<PathBuf> {
    let mut entries: Vec<(String, PathBuf)> = xfce_xml_property_values(text)
        .into_iter()
        .filter(|(property, _)| {
            property.ends_with("/last-image") || property.ends_with("/image-path")
        })
        .map(|(property, value)| (property, value_to_path(&value)))
        .collect();
    entries.sort_by_key(|(property, _)| xfce_sort_key(property));
    entries.into_iter().map(|(_, path)| path).collect()
}

/// Extract `(full_property_path, value)` pairs from an `xfce4-desktop.xml`
/// file. The fallback is only used when `xfconf-query` is unavailable, but it
/// should still prefer the workspace-specific current wallpaper over the
/// possibly stale `monitor0/last-image` entry in the XML.
fn xfce_xml_property_values(text: &str) -> Vec<(String, String)> {
    let mut stack: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with("</property>") {
            stack.pop();
            continue;
        }
        if !line.starts_with("<property ") {
            continue;
        }
        let Some(name) = xml_attr(line, "name") else {
            continue;
        };
        if let Some(value) = xml_attr(line, "value") {
            let mut path = String::from("/");
            if !stack.is_empty() {
                path.push_str(&stack.join("/"));
                path.push('/');
            }
            path.push_str(&name);
            out.push((path, value));
        }
        if !line.ends_with("/>") {
            stack.push(name);
        }
    }
    out
}

fn xml_attr(line: &str, attr: &str) -> Option<String> {
    let needle = format!("{attr}=\"");
    let start = line.find(&needle)? + needle.len();
    let rest = &line[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

/// Read the GSettings wallpaper for GNOME or MATE. Both schemas can be
/// installed at once, and the GNOME key often points at a distribution
/// fallback on a MATE session, so prefer the schema owned by the running
/// desktop.
fn desktop_background() -> Option<PathBuf> {
    let session = podium_platform::SessionInfo::detect();
    desktop_background_for(&session.desktops, mate_background(), gnome_background())
}

fn desktop_background_for(
    desktops: &[String],
    mate: Option<PathBuf>,
    gnome: Option<PathBuf>,
) -> Option<PathBuf> {
    if desktops
        .iter()
        .any(|desktop| desktop.eq_ignore_ascii_case("MATE"))
    {
        mate.or(gnome)
    } else {
        gnome.or(mate)
    }
}

/// MATE stores its current desktop wallpaper in
/// `org.mate.background picture-filename`.
fn mate_background() -> Option<PathBuf> {
    let schema = gtk::gio::SettingsSchemaSource::default()?.lookup("org.mate.background", true)?;
    if !schema.has_key("picture-filename") {
        return None;
    }
    let settings = gtk::gio::Settings::new("org.mate.background");
    let raw = settings.string("picture-filename");
    let path = value_to_path(&raw);
    path.is_file().then_some(path)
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

fn i3_background() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    for name in [".config/i3/config"] {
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
    fn xfce_xml_prefers_workspace_last_image_over_monitor0_last_image() {
        let text = r#"
<channel name="xfce4-desktop" version="1.0">
  <property name="backdrop" type="empty">
    <property name="screen0" type="empty">
      <property name="monitor0" type="empty">
        <property name="image-path" type="string" value="/home/me/current.png"/>
        <property name="last-image" type="string" value="/home/me/stale.png"/>
      </property>
      <property name="monitorLVDS-1" type="empty">
        <property name="workspace0" type="empty">
          <property name="last-image" type="string" value="/home/me/current-ws.png"/>
        </property>
      </property>
    </property>
  </property>
</channel>
"#;
        assert_eq!(
            xfce_candidates(text),
            [
                PathBuf::from("/home/me/current-ws.png"),
                PathBuf::from("/home/me/current.png"),
                PathBuf::from("/home/me/stale.png"),
            ]
        );
        // Unrelated properties are ignored.
        assert!(
            xfce_candidates(r##"<property name="color1" type="string" value="#000"/>"##).is_empty()
        );
    }

    #[test]
    fn xfce_properties_prefer_workspace_then_image_path_then_last_image() {
        let listing = concat!(
            "/backdrop/screen0/monitor0/image-path\n",
            "/backdrop/screen0/monitor0/last-image\n",
            "/backdrop/screen0/monitor1/image-path\n",
            "/backdrop/screen0/monitor1/last-image\n",
            "/backdrop/screen0/monitorLVDS-1/workspace0/last-image\n",
            "/desktop-icons/confirm-sorting\n",
        );
        assert_eq!(
            xfce_property_order(listing),
            [
                "/backdrop/screen0/monitorLVDS-1/workspace0/last-image",
                "/backdrop/screen0/monitor0/image-path",
                "/backdrop/screen0/monitor1/image-path",
                "/backdrop/screen0/monitor0/last-image",
                "/backdrop/screen0/monitor1/last-image",
            ]
        );
    }

    #[test]
    fn values_may_be_file_uris() {
        assert_eq!(
            value_to_path("file:///home/me/c%20d.png"),
            PathBuf::from("/home/me/c d.png")
        );
    }

    #[test]
    fn mate_session_prefers_the_mate_wallpaper() {
        let desktops = vec!["MATE".to_owned()];
        assert_eq!(
            desktop_background_for(
                &desktops,
                Some(PathBuf::from("/home/me/mate.png")),
                Some(PathBuf::from("/home/me/gnome.png")),
            ),
            Some(PathBuf::from("/home/me/mate.png"))
        );
    }

    #[test]
    fn other_sessions_prefer_the_gnome_wallpaper() {
        let desktops = vec!["GNOME".to_owned()];
        assert_eq!(
            desktop_background_for(
                &desktops,
                Some(PathBuf::from("/home/me/mate.png")),
                Some(PathBuf::from("/home/me/gnome.png")),
            ),
            Some(PathBuf::from("/home/me/gnome.png"))
        );
    }

    #[test]
    fn a_session_falls_back_when_its_preferred_wallpaper_is_unavailable() {
        let desktops = vec!["MATE".to_owned()];
        assert_eq!(
            desktop_background_for(&desktops, None, Some(PathBuf::from("/home/me/gnome.png")),),
            Some(PathBuf::from("/home/me/gnome.png"))
        );
    }
}
