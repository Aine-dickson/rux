//! `[window] remember = true`: the main window's size, place and maximized
//! state, kept when the app closes and put back at the next start (Mava's
//! MS-026).
//!
//! The file is `window.json`, beside the app's `settings.json`, and Rux's own:
//! the app's `settings` store never sees it. The place is kept in **physical**
//! pixels, the way the desktop numbers it, so putting it back needs no guess
//! at which scale the window was on; the size is the inside of the window in
//! logical pixels, the way `window.size` and `[window] width` say it.
//!
//! A saved place is used only while the window would still show at least
//! [`MIN_SHOWN`] pixels both ways on some screen. Otherwise the size is kept
//! and the system (or the shell's own centring) places the window, which is
//! what happens after a monitor is unplugged or a resolution drops.

use crate::window_module::{reachable, Screen};

/// How much of a window must be on a screen for its place to be kept, in
/// physical pixels each way: enough to find it and drag it.
pub(crate) const MIN_SHOWN: i32 = 100;

/// A window as it was left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Saved {
    /// The outer top left corner, physical px.
    pub x: i32,
    pub y: i32,
    /// The inside, logical px.
    pub width: f64,
    pub height: f64,
    pub maximized: bool,
}

/// What to open the window with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Restore {
    pub width: f64,
    pub height: f64,
    /// `None`: leave the place to the system.
    pub position: Option<(i32, i32)>,
    pub maximized: bool,
}

/// Decide what a saved window becomes on the screens there are now.
pub(crate) fn plan(saved: &Saved, screens: &[Screen]) -> Restore {
    // The scale of the screen the corner is on, to know how many physical
    // pixels the window takes; the first screen's when it is on none.
    let scale = screens
        .iter()
        .find(|s| {
            saved.x >= s.x && saved.y >= s.y && saved.x < s.x + s.width as i32 && saved.y < s.y + s.height as i32
        })
        .or_else(|| screens.first())
        .map_or(1.0, |s| s.scale);
    let (pw, ph) = ((saved.width * scale).round() as u32, (saved.height * scale).round() as u32);
    let keep = reachable(screens, saved.x, saved.y, pw, ph, MIN_SHOWN);
    Restore {
        width: saved.width,
        height: saved.height,
        position: keep.then_some((saved.x, saved.y)),
        maximized: saved.maximized,
    }
}

fn file() -> Option<std::path::PathBuf> {
    crate::settings::data_dir().map(|d| d.join("window.json"))
}

/// What the last run left, if it left one this version can read.
pub(crate) fn load() -> Option<Saved> {
    let text = std::fs::read_to_string(file()?).ok()?;
    parse(&text)
}

fn parse(text: &str) -> Option<Saved> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let n = |k: &str| v.get(k).and_then(serde_json::Value::as_f64).filter(|n| n.is_finite());
    let (width, height) = (n("width")?, n("height")?);
    if width < 1.0 || height < 1.0 {
        return None;
    }
    Some(Saved {
        x: n("x")? as i32,
        y: n("y")? as i32,
        width,
        height,
        maximized: v.get("maximized").and_then(serde_json::Value::as_bool).unwrap_or(false),
    })
}

fn render(saved: &Saved) -> String {
    serde_json::json!({
        "x": saved.x, "y": saved.y, "width": saved.width, "height": saved.height, "maximized": saved.maximized,
    })
    .to_string()
}

/// Keep the window as it is. A failure is not worth stopping a close for.
pub(crate) fn save(saved: &Saved) {
    let Some(path) = file() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // Written beside and renamed over, so a close that is cut short never
    // leaves half a file.
    let part = path.with_extension("json.part");
    if std::fs::write(&part, render(saved)).is_ok() {
        let _ = std::fs::rename(&part, &path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(x: i32, y: i32, w: u32, h: u32, scale: f64) -> Screen {
        Screen { x, y, width: w, height: h, scale, primary: x == 0 }
    }

    fn saved(x: i32, y: i32) -> Saved {
        Saved { x, y, width: 800.0, height: 600.0, maximized: false }
    }

    #[test]
    fn a_place_on_a_screen_that_is_there_is_kept() {
        let two = [screen(0, 0, 1920, 1080, 1.0), screen(-1280, 0, 1280, 1024, 1.0)];
        assert_eq!(plan(&saved(-1200, 100), &two).position, Some((-1200, 100)), "a monitor left of the main one");
        assert_eq!(plan(&saved(300, 200), &two).position, Some((300, 200)));
    }

    #[test]
    fn a_place_on_a_screen_that_is_gone_is_left_to_the_system_and_the_size_stays() {
        let one = [screen(0, 0, 1920, 1080, 1.0)];
        let r = plan(&saved(-1200, 100), &one);
        assert_eq!(r.position, None);
        assert_eq!((r.width, r.height), (800.0, 600.0));
        assert_eq!(plan(&saved(2500, 100), &one).position, None, "off to the right");
        assert_eq!(plan(&saved(100, 2000), &one).position, None, "below");
    }

    #[test]
    fn the_scale_is_the_screens_the_corner_is_on() {
        // 800 logical at scale 2 is 1600 physical: on a 1920 screen at x = 1850
        // only 70 px show, which is not enough, where at scale 1 it would be too.
        let one = [screen(0, 0, 1920, 1080, 2.0)];
        assert_eq!(plan(&saved(1850, 100), &one).position, None);
        assert_eq!(plan(&saved(1000, 100), &one).position, Some((1000, 100)));
    }

    #[test]
    fn no_screens_known_keeps_nothing_it_cannot_check() {
        assert_eq!(plan(&saved(10, 10), &[]).position, None);
    }

    #[test]
    fn a_saved_window_round_trips_and_a_broken_file_is_ignored() {
        let s = Saved { x: -5, y: 40, width: 1085.5, height: 659.0, maximized: true };
        assert_eq!(parse(&render(&s)), Some(s));
        assert_eq!(parse("not json"), None);
        assert_eq!(parse(r#"{"x":1,"y":2,"width":0,"height":5}"#), None, "a size of nothing");
        assert_eq!(parse(r#"{"x":1,"y":2,"width":5}"#), None, "a missing field");
    }
}
