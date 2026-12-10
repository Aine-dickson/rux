//! `rux.toml`: what a project is called and what it builds into.
//!
//! The manifest deliberately says as little as possible. Whatever it says in
//! v0.8 is a surface that cannot be taken back, and a field the runtime cannot
//! honor is a promise broken on arrival, so a key earns its place by being
//! needed by something that already works.
//!
//! Four keys do:
//!
//! - `name`, what the built thing is called to a person.
//! - `id`, reverse-DNS. Android requires one and refuses to install without it,
//!   and inventing it at packaging time would mean it changed whenever the
//!   packaging did, which for Android is the difference between an update and a
//!   different app.
//! - `version`, the app's own, which is not Rux's.
//! - `entry`, the document to open. It defaults to the same `app.rux` /
//!   `index.rux` that `rux run` already looks for, so a project that wants the
//!   convention writes nothing.
//!
//! Two more do as of the icon, and they arrive as a pair:
//!
//! - `icon`, the foreground art.
//! - `icon-background`, the plate behind it.
//!
//! **Two keys rather than one, because Android's icon is two layers.** Every
//! device Rux supports masks an icon to whatever shape the launcher likes, so
//! art handed over as a single square is either letterboxed into the middle of
//! it or cropped by it. Naming the background separately is what lets the
//! foreground bleed to the edges of a circle without the corners of a square
//! showing. See `icon.rs`.
//!
//! Two more do as of deep links, and each is opt-in:
//!
//! - `scheme`, a custom URL scheme: `myapp://settings` opens the app on
//!   `/settings`.
//! - `link-hosts`, the https domains whose links the app claims:
//!   `https://example.com/settings` opens it on `/settings`. Android only hands
//!   these to the app once the domain has vouched for it, which is what the
//!   `assetlinks.json` a build writes beside the APK is for.
//!
//! **Neither has a default.** An app with no key has no link filter at all,
//! because a scheme invented from the id is one nobody would think to type and
//! a claim on a domain nobody named is not a claim.
//!
//! A `[window]` table does as of the first desktop app built on Rux (Mava
//! Studio 2, MS-002 in `docs/field-reports/`): `width`, `height`,
//! `min-width`, `min-height` and `maximized`, every one optional. The title
//! needs no key, it is `name`. Android and the web ignore the table.
//!
//! `[dev] watch` and `[build] before` do as of Tailwind, which asked to run
//! beside `rux run` instead of in a second terminal: commands Rux starts and
//! stops, knowing nothing about what they do. See `commands.rs`.
//!
//! A `[permissions]` table does as of the platform services (UD-002 location,
//! UD-003 notifications, `docs/field-reports/urbandrop.md`): one sub-table per
//! permission, each with the reason for asking, and nothing inferred. See
//! [`Permissions`].
//!
//! **Deliberately absent.** `splash` names an asset nothing yet draws. It is
//! scheduled, and lands in the commit that makes it do something rather than
//! ahead of it.
//!
//! The manifest is also what makes a project root explicit. `workspace_root`
//! infers one today by finding `app.rux` while walking up, which is a guess
//! that happens to be right; `rux.toml` is the file that says so.

use std::path::{Path, PathBuf};

/// The file that marks a project root.
pub const MANIFEST: &str = "rux.toml";

/// The entry documents looked for when the manifest names none, in the order
/// `rux run` already prefers them.
const DEFAULT_ENTRIES: [&str; 2] = ["app.rux", "index.rux"];

#[derive(Debug, Clone)]
pub struct Manifest {
    /// The directory the manifest was found in. Every path in the manifest is
    /// relative to this, never to the working directory, so `rux build` from a
    /// subdirectory builds the same thing as from the root.
    pub root: PathBuf,
    pub name: String,
    pub id: String,
    pub version: String,
    /// Relative to `root`.
    pub entry: PathBuf,
    /// The key a release is signed with, when the author has one.
    ///
    /// `None` means a release is signed with the shared debug key, which is
    /// enough to install and not enough to publish.
    pub signing: Option<Signing>,
    /// The launcher icon, when the author has drawn one.
    ///
    /// `None` means the platform's own default, which on Android is the robot.
    /// An app with no icon still builds, installs and runs: this is the one
    /// piece of polish that must not be a wall in front of a first build.
    pub icon: Option<Icon>,
    /// The custom URL scheme that opens the app, lowercase and without `://`.
    pub scheme: Option<String>,
    /// The https domains whose links open the app, lowercase. Empty means none.
    pub link_hosts: Vec<String>,
    /// The desktop window, from `[window]`. Default when there is none.
    pub window: Window,
    /// `[permissions]`: what the app asks the platform for, with the reason.
    pub permissions: Permissions,
    /// `[channels.<id>]`: the notification channels, in the order written.
    pub channels: Vec<Channel>,
    /// `[background]`: the service that keeps the app's Rust running while it
    /// is not on screen. `None` when the app has no such thing.
    pub background: Option<Background>,
    /// `[dev] watch`: commands kept running beside `rux run`.
    pub dev_watch: Vec<String>,
    /// `[build] before`: commands run to completion before a build, and before
    /// `rux run` opens the window.
    pub build_before: Vec<String>,
}

/// The permissions Rux has a portable name for. Each earns its place by
/// having a mapping on Android and a request behind it; a name is added in the
/// commit that makes it do something.
pub const PORTABLE_PERMISSIONS: [&str; 4] = ["location", "notifications", "camera", "microphone"];

/// `[permissions]`: the one place an app says what it asks the platform for.
///
/// **Declared, never inferred.** A permission the build adds on its own is one
/// the author did not decide and may not know they ship, and the Rust in an
/// app's `native/` crate cannot be read for what it will ask. So nothing is
/// requested that is not written here, and `rux check` and the runtime say
/// what to add when script asks for one that is not.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Permissions {
    /// `network = true`: ask for the network whatever the scan finds. For an
    /// app whose connections are made by code the scan cannot read.
    pub network: bool,
    /// The portable permissions, in the order written.
    pub entries: Vec<Permission>,
    /// Platform names Rux has no portable name for, copied as written. Android
    /// only; the runtime refuses to ask for one on another target.
    pub android: Vec<String>,
}

/// One `[permissions.<name>]` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Permission {
    /// One of [`PORTABLE_PERMISSIONS`].
    pub name: String,
    /// Why the app asks, in the author's words. Required: it is shown back to
    /// the person when they have refused, and some platforms print it in the
    /// system dialog.
    pub why: String,
    /// `location` only: also while the app is not on screen.
    pub background: bool,
    /// `location` only: a rough position is enough.
    pub approximate: bool,
}

impl Permissions {
    /// The declared permission called `name`, if any.
    pub fn get(&self, name: &str) -> Option<&Permission> {
        self.entries.iter().find(|p| p.name == name)
    }

    /// Why a call asking for `name` would throw `undeclared`, or `None` when
    /// the manifest allows it. The same rule the runtime holds a script to
    /// (`permissions.rs` in `rux-shell`), said before the app is run.
    pub fn undeclared(&self, name: &str) -> Option<String> {
        match name {
            "location-background" => match self.get("location") {
                Some(p) if p.background => None,
                Some(_) => Some(
                    "`location-background` needs `background = true` under [permissions.location] in rux.toml"
                        .to_string(),
                ),
                None => Some(format!("`{name}` is not declared: add [permissions.location] with `background = true` and a `why` to rux.toml")),
            },
            n if PORTABLE_PERMISSIONS.contains(&n) => self
                .get(n)
                .is_none()
                .then(|| format!("`{n}` is not declared: add [permissions.{n}] with a `why` to rux.toml")),
            n if self.android.iter().any(|a| a == n) => None,
            n => Some(format!(
                "`{n}` is not a permission this app declared. The names are {}, or a platform name listed under `android = [...]` in [permissions] of rux.toml",
                PORTABLE_PERMISSIONS.join(", ")
            )),
        }
    }
}

/// How loud a notification channel is. Android's four useful levels; the
/// desktop and the web map them onto what they have (silent or not).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Importance {
    /// Sound, and pops up on screen.
    High,
    /// Sound.
    Default,
    /// No sound.
    Low,
    /// No sound, and collapsed in the shade.
    Min,
}

impl Importance {
    /// The word written in `rux.toml`, and handed to the shell.
    pub fn word(self) -> &'static str {
        match self {
            Importance::High => "high",
            Importance::Default => "default",
            Importance::Low => "low",
            Importance::Min => "min",
        }
    }
}

/// One `[channels.<id>]` table: a kind of notification the person can tune
/// (or switch off) on its own in the system settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Channel {
    /// The key: what `notifications.post({ channel: "jobs" })` names.
    pub id: String,
    /// What the person reads in the system settings, so say what it is.
    pub name: String,
    pub importance: Importance,
}

/// The foreground service types Rux knows, as Android names them, and the
/// `FOREGROUND_SERVICE_*` permission each needs. Since Android 14 a service
/// declares what it is for, and the platform refuses one that does not.
pub const SERVICE_TYPES: [(&str, &str); 8] = [
    ("location", "FOREGROUND_SERVICE_LOCATION"),
    ("dataSync", "FOREGROUND_SERVICE_DATA_SYNC"),
    ("mediaPlayback", "FOREGROUND_SERVICE_MEDIA_PLAYBACK"),
    ("connectedDevice", "FOREGROUND_SERVICE_CONNECTED_DEVICE"),
    ("remoteMessaging", "FOREGROUND_SERVICE_REMOTE_MESSAGING"),
    ("camera", "FOREGROUND_SERVICE_CAMERA"),
    ("microphone", "FOREGROUND_SERVICE_MICROPHONE"),
    ("health", "FOREGROUND_SERVICE_HEALTH"),
];

/// `[background]`: what a running service is for, and whether it holds the
/// processor awake.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Background {
    /// Android foreground service types, from [`SERVICE_TYPES`]. At least one.
    pub types: Vec<String>,
    /// `keep-awake = true`: hold a partial wake lock while the service runs, so
    /// the processor keeps working with the screen off.
    pub keep_awake: bool,
}

/// `[window]`: the desktop window's opening size, its smallest, and whether
/// it opens maximized. Logical pixels. `None` is the shell's own default.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Window {
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub min_width: Option<f64>,
    pub min_height: Option<f64>,
    pub maximized: bool,
    /// `decorations = false`: no title bar and no border, the app draws its own.
    pub frameless: bool,
    /// `title-bar = "overlay"`: the system's frame and buttons stay and the
    /// app's content extends into the title row beside them.
    pub title_overlay: bool,
    /// `remember = true`: the shell keeps the window's size, place and
    /// maximized state when it closes and puts the window back as it was at
    /// the next start, kept on a screen that is still there.
    pub remember: bool,
}

/// The launcher icon, as two layers.
///
/// **Not one square image, and the reason is that Android will not show one.**
/// Since API 26, which is also Rux's floor, a launcher masks every icon into a
/// shape it chooses: a circle, a squircle, a rounded square, whatever the
/// device's skin prefers. An icon supplied as a single opaque square is shrunk
/// onto a white plate so that none of it is lost, which is why an app that
/// ships one looks smaller and paler than every app beside it.
///
/// So the author supplies the foreground and says what colour sits behind it,
/// and the mask falls on the plate instead of on the art.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Icon {
    /// The foreground art, relative to the project root unless it is absolute.
    ///
    /// The whole image is the 108dp canvas, of which **only the middle 72dp is
    /// guaranteed to be visible**; the rest is under the mask and may be
    /// animated by the launcher. Art that runs to the edges of the file will
    /// have its edges eaten, and that is the platform's rule rather than ours.
    pub foreground: PathBuf,
    /// The plate behind it, normalized to `#rrggbb`.
    pub background: String,
    /// The colour behind the splash screen, normalized to `#rrggbb`.
    ///
    /// **Defaults to [`Icon::background`]**, because on Android a splash screen
    /// is the launcher icon on a plate and the obvious plate is the one the
    /// icon already has. It is separate only so that an app whose first screen
    /// is a different colour can stop the splash flashing against it.
    pub splash: String,
}

/// Where a release build's signing key lives.
///
/// **No passwords, and that is the whole design.** `rux.toml` is a file people
/// commit, and a keystore password committed beside the keystore it opens is
/// the same as no password at all. The passwords come from the environment, so
/// the manifest can say which key to use without saying how to open it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signing {
    /// The keystore, relative to the project root unless it is absolute.
    pub keystore: PathBuf,
    /// Which key inside it.
    pub alias: String,
}

/// The environment variable holding the keystore's password.
pub const KEYSTORE_PASSWORD: &str = "RUX_KEYSTORE_PASSWORD";

/// The environment variable holding the key's own password.
///
/// Falls back to [`KEYSTORE_PASSWORD`], because the two are the same in most
/// keystores and making someone set an identical value twice is a way to be
/// asked why.
pub const KEY_PASSWORD: &str = "RUX_KEY_PASSWORD";

impl Manifest {
    /// Find the manifest by walking up from `from`, the way `rux run` finds an
    /// entry point, so the command works from anywhere inside the project.
    pub fn find(from: &Path) -> Result<Self, String> {
        let mut dir = Some(from);
        while let Some(current) = dir {
            let candidate = current.join(MANIFEST);
            if candidate.is_file() {
                return Self::read(&candidate);
            }
            dir = current.parent();
        }
        Err(format!(
            "no {MANIFEST} here or in any parent directory.\n\
             A build needs one: it is what says what the app is called and what its id is.\n\
             Create it beside your entry document:\n\
             \n\
             [app]\n\
             name = \"My App\"\n\
             id = \"dev.example.myapp\"\n\
             version = \"0.1.0\""
        ))
    }

    pub fn read(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("reading {}: {e}", path.display()))?;
        let root = path.parent().unwrap_or_else(|| Path::new(".")).to_path_buf();
        Self::parse(&text, root).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Parsed out of a `toml::Value` by hand rather than derived.
    ///
    /// Deriving would pull `serde_derive` and a proc-macro build into a crate
    /// that reads one four-key table, and the compile-time cost of the toolchain
    /// is something this milestone is explicitly judged on. Reading the keys
    /// also lets each one fail in its own words.
    pub fn parse(text: &str, root: PathBuf) -> Result<Self, String> {
        let value: toml::Table = text.parse().map_err(|e| format!("{e}"))?;
        let app = value
            .get("app")
            .ok_or("no [app] table. Every manifest needs one; it is where name, id and version live")?
            .as_table()
            .ok_or("[app] must be a table")?;

        let string = |key: &str| -> Result<String, String> {
            match app.get(key) {
                None => Err(format!("[app] has no `{key}`")),
                Some(toml::Value::String(s)) if !s.trim().is_empty() => Ok(s.clone()),
                Some(toml::Value::String(_)) => Err(format!("[app] `{key}` is empty")),
                Some(_) => Err(format!("[app] `{key}` must be a string")),
            }
        };

        let name = string("name")?;
        let id = string("id")?;
        let version = string("version")?;

        // Reverse-DNS, checked here rather than at packaging time so the message
        // arrives while the author is looking at the manifest. Android rejects
        // an id with no dot in it, and it is the one field that cannot be
        // corrected later without the store treating it as a different app.
        if !id.contains('.') || id.starts_with('.') || id.ends_with('.') {
            return Err(format!(
                "[app] `id` should be reverse-DNS, like `dev.example.myapp`, and `{id}` is not.\n\
                 It is what an operating system files the app under, and changing it later makes \
                 it a different app rather than an update."
            ));
        }

        let entry = match app.get("entry") {
            Some(toml::Value::String(s)) => PathBuf::from(s),
            Some(_) => return Err("[app] `entry` must be a string".into()),
            None => DEFAULT_ENTRIES
                .iter()
                .map(PathBuf::from)
                .find(|candidate| root.join(candidate).is_file())
                .ok_or_else(|| {
                    format!(
                        "[app] names no `entry` and neither {} nor {} is here, \
                         so there is nothing to build",
                        DEFAULT_ENTRIES[0], DEFAULT_ENTRIES[1]
                    )
                })?,
        };

        if !root.join(&entry).is_file() {
            return Err(format!("[app] `entry` names {}, which is not here", entry.display()));
        }

        // Named in the one spelling, because a key that is silently ignored is
        // worse than one that is refused: the author sees a robot on the
        // launcher and has nothing to read that explains it.
        for (wrong, right) in
            [("icon_background", "icon-background"), ("splash_background", "splash-background")]
        {
            if app.contains_key(wrong) {
                return Err(format!("[app] `{wrong}` is spelled `{right}`, with a dash"));
            }
        }

        // A splash screen is the launcher icon on a plate, so there is nothing
        // to colour the plate of without one. Refused rather than ignored, for
        // the same reason the misspellings above are.
        if app.contains_key("splash-background") && !app.contains_key("icon") {
            return Err(
                "[app] names a `splash-background` and no `icon`. A splash screen is the app's \
                 icon on a coloured plate, so there is nothing to show without one"
                    .to_string(),
            );
        }

        let icon = match (app.get("icon"), app.get("icon-background")) {
            (None, None) => None,
            (Some(_), None) => {
                return Err(format!(
                    "[app] names an `icon` and no `icon-background`. An Android launcher masks \
                     every icon to its own shape, so it needs to know what colour is behind the \
                     art when the mask is wider than it.\n\nAdd `icon-background = \"#rrggbb\"`."
                ))
            }
            (None, Some(_)) => {
                return Err("[app] names an `icon-background` and no `icon`".to_string())
            }
            (Some(toml::Value::String(path)), Some(background)) if !path.trim().is_empty() => {
                let toml::Value::String(background) = background else {
                    return Err("[app] `icon-background` must be a string".into());
                };
                let background = normalize_color(background)?;
                let splash = match app.get("splash-background") {
                    // The icon's own plate, which is what a splash screen is
                    // drawn on when nobody says otherwise.
                    None => background.clone(),
                    Some(toml::Value::String(s)) => normalize_color(s)?,
                    Some(_) => return Err("[app] `splash-background` must be a string".into()),
                };
                Some(Icon { foreground: PathBuf::from(path), background, splash })
            }
            (Some(toml::Value::String(_)), Some(_)) => {
                return Err("[app] `icon` is empty".to_string())
            }
            (Some(_), Some(_)) => return Err("[app] `icon` must be a string".to_string()),
        };

        let signing = match value.get("signing") {
            None => None,
            Some(toml::Value::Table(table)) => {
                let field = |key: &str| -> Result<String, String> {
                    match table.get(key) {
                        Some(toml::Value::String(s)) if !s.trim().is_empty() => Ok(s.clone()),
                        Some(toml::Value::String(_)) => {
                            Err(format!("[signing] `{key}` is empty"))
                        }
                        Some(_) => Err(format!("[signing] `{key}` must be a string")),
                        None => Err(format!(
                            "[signing] has no `{key}`. A signing block needs both `keystore` \
                             and `alias`, or neither"
                        )),
                    }
                };
                // Refused by name, because someone will try it: a password here
                // is a password in version control, beside the keystore it
                // opens. Saying where it goes instead is the whole point of
                // noticing.
                for secret in ["password", "keystore_password", "key_password", "storepass"] {
                    if table.contains_key(secret) {
                        return Err(format!(
                            "[signing] `{secret}` does not belong in {MANIFEST}, which is a file \
                             you commit.\n\nSet {KEYSTORE_PASSWORD} in the environment instead, \
                             and {KEY_PASSWORD} if the key's own password differs."
                        ));
                    }
                }
                Some(Signing { keystore: PathBuf::from(field("keystore")?), alias: field("alias")? })
            }
            Some(_) => return Err("[signing] must be a table".into()),
        };

        if app.contains_key("link_hosts") {
            return Err("[app] `link_hosts` is spelled `link-hosts`, with a dash".to_string());
        }
        let scheme = match app.get("scheme") {
            None => None,
            Some(toml::Value::String(s)) => Some(check_scheme(s)?),
            Some(_) => return Err("[app] `scheme` must be a string".into()),
        };
        let link_hosts = match app.get("link-hosts") {
            None => Vec::new(),
            Some(toml::Value::Array(hosts)) => {
                let mut out = Vec::with_capacity(hosts.len());
                for host in hosts {
                    let toml::Value::String(host) = host else {
                        return Err("[app] `link-hosts` must be a list of strings".into());
                    };
                    out.push(check_host(host)?);
                }
                out
            }
            // One host written bare is the likeliest slip, and a list of one
            // is what was meant.
            Some(toml::Value::String(host)) => {
                return Err(format!(
                    "[app] `link-hosts` is a list, even of one: `link-hosts = [\"{host}\"]`"
                ))
            }
            Some(_) => return Err("[app] `link-hosts` must be a list of strings".into()),
        };

        let window = match value.get("window") {
            None => Window::default(),
            Some(toml::Value::Table(table)) => read_window(table)?,
            Some(_) => return Err("[window] must be a table".into()),
        };

        let permissions = match value.get("permissions") {
            None => Permissions::default(),
            Some(toml::Value::Table(table)) => read_permissions(table)?,
            Some(_) => return Err("[permissions] must be a table".into()),
        };

        let channels = match value.get("channels") {
            None => Vec::new(),
            Some(toml::Value::Table(table)) => read_channels(table)?,
            Some(_) => return Err("[channels] must be a table".into()),
        };
        let background = match value.get("background") {
            None => None,
            Some(toml::Value::Table(table)) => Some(read_background(table)?),
            Some(_) => return Err("[background] must be a table".into()),
        };
        check_notification_tables(&permissions, &channels, background.as_ref())?;

        let dev_watch = read_commands(&value, "dev", "watch")?;
        let build_before = read_commands(&value, "build", "before")?;

        Ok(Manifest {
            root,
            name,
            id,
            version,
            entry,
            signing,
            icon,
            scheme,
            link_hosts,
            window,
            permissions,
            channels,
            background,
            dev_watch,
            build_before,
        })
    }

    /// What the shell is handed to open the window: the app's name as its
    /// title, and `[window]`.
    pub fn window_settings(&self) -> rux_shell::WindowSettings {
        rux_shell::WindowSettings {
            title: Some(self.name.clone()),
            width: self.window.width,
            height: self.window.height,
            min_width: self.window.min_width,
            min_height: self.window.min_height,
            maximized: self.window.maximized,
            frameless: self.window.frameless,
            title_overlay: self.window.title_overlay,
            remember: self.window.remember,
        }
    }

    /// The icon's foreground file, checked to be there.
    ///
    /// Resolved here rather than when the resources are packed, for the reason
    /// [`Manifest::signing_key`] gives: a release build spends sixteen minutes
    /// on four ABIs before it packages anything, and a typo in a path should
    /// not cost that.
    pub fn icon_source(&self) -> Result<Option<(PathBuf, &str, &str)>, String> {
        let Some(icon) = &self.icon else { return Ok(None) };
        let foreground = if icon.foreground.is_absolute() {
            icon.foreground.clone()
        } else {
            self.root.join(&icon.foreground)
        };
        if !foreground.is_file() {
            return Err(format!(
                "[app] names the icon {}, which is not there.\n\nThe path is relative to \
                 {MANIFEST} unless it is absolute.",
                foreground.display()
            ));
        }
        Ok(Some((foreground, icon.background.as_str(), icon.splash.as_str())))
    }

    /// The keystore to sign with, and the two passwords, or why not.
    ///
    /// Resolved here rather than at the moment of signing, so a release build
    /// that cannot be signed says so before it spends sixteen minutes
    /// compiling four ABIs.
    pub fn signing_key(&self) -> Result<Option<(PathBuf, String, String, String)>, String> {
        let Some(signing) = &self.signing else { return Ok(None) };
        let keystore = if signing.keystore.is_absolute() {
            signing.keystore.clone()
        } else {
            self.root.join(&signing.keystore)
        };
        if !keystore.is_file() {
            return Err(format!(
                "[signing] names the keystore {}, which is not there.\n\nThe path is relative to \
                 {MANIFEST} unless it is absolute.",
                keystore.display()
            ));
        }
        let store_password = std::env::var(KEYSTORE_PASSWORD).map_err(|_| {
            format!(
                "[signing] names a keystore, and {KEYSTORE_PASSWORD} is not set.\n\nPasswords are \
                 read from the environment rather than {MANIFEST}, because a manifest is a file \
                 you commit."
            )
        })?;
        // The same password unless told otherwise, which is how most keystores
        // are made.
        let key_password = std::env::var(KEY_PASSWORD).unwrap_or_else(|_| store_password.clone());
        Ok(Some((keystore, signing.alias.clone(), store_password, key_password)))
    }

    /// A file-system-safe stem for the artifact, derived from `name`.
    ///
    /// The name is for a person and may hold spaces and capitals; an executable
    /// should not have to.
    pub fn artifact_stem(&self) -> String {
        let stem: String = self
            .name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
            .collect();
        // Runs of `-` collapse, and the ends are trimmed, so "My App!" is
        // `my-app` and not `my-app-`.
        let mut out = String::with_capacity(stem.len());
        for part in stem.split('-').filter(|p| !p.is_empty()) {
            if !out.is_empty() {
                out.push('-');
            }
            out.push_str(part);
        }
        if out.is_empty() {
            "app".into()
        } else {
            out
        }
    }
}

/// Schemes that already belong to something, which an app claiming them would
/// put itself in the chooser for every phone number or email address on the
/// device. Refused rather than warned about, since the author meant a scheme of
/// their own and picked one that was taken.
const TAKEN_SCHEMES: [&str; 10] =
    ["http", "https", "file", "content", "intent", "mailto", "tel", "sms", "geo", "javascript"];

fn read_permissions(table: &toml::Table) -> Result<Permissions, String> {
    let mut out = Permissions::default();
    for (key, value) in table {
        match key.as_str() {
            "network" => match value {
                toml::Value::Boolean(b) => out.network = *b,
                _ => return Err("[permissions] `network` must be true or false".into()),
            },
            "android" => {
                let toml::Value::Array(names) = value else {
                    return Err("[permissions] `android` must be a list of strings".into());
                };
                for name in names {
                    let toml::Value::String(name) = name else {
                        return Err("[permissions] `android` must be a list of strings".into());
                    };
                    out.android.push(check_android_permission(name)?);
                }
            }
            name if PORTABLE_PERMISSIONS.contains(&name) => {
                let toml::Value::Table(t) = value else {
                    return Err(format!(
                        "[permissions] `{name}` is a table with the reason for asking:\n\n\
                         [permissions.{name}]\nwhy = \"What the person gets from allowing it\""
                    ));
                };
                out.entries.push(read_permission(name, t)?);
            }
            other => {
                return Err(format!(
                    "[permissions] has no permission called `{other}`. The portable ones are {}.\n\n\
                     For one Rux has no name for, list the platform's own in \
                     `android = [\"android.permission.NAME\"]`.",
                    PORTABLE_PERMISSIONS.join(", ")
                ))
            }
        }
    }
    Ok(out)
}

fn read_permission(name: &str, table: &toml::Table) -> Result<Permission, String> {
    let location = name == "location";
    for key in table.keys() {
        let known = key == "why" || (location && (key == "background" || key == "approximate"));
        if !known {
            return Err(if key == "background" || key == "approximate" {
                format!("[permissions.{name}] `{key}` only means something for `location`")
            } else {
                format!("[permissions.{name}] has no `{key}`. Its keys are `why`{}", if location {
                    ", `background` and `approximate`"
                } else {
                    ""
                })
            });
        }
    }
    let why = match table.get("why") {
        Some(toml::Value::String(s)) if !s.trim().is_empty() => s.trim().to_string(),
        Some(toml::Value::String(_)) => return Err(format!("[permissions.{name}] `why` is empty")),
        Some(_) => return Err(format!("[permissions.{name}] `why` must be a string")),
        None => {
            return Err(format!(
                "[permissions.{name}] has no `why`. Say what the person gets from allowing it; \
                 the app can show that sentence if they refuse, and the system may print it"
            ))
        }
    };
    let flag = |key: &str| match table.get(key) {
        None => Ok(false),
        Some(toml::Value::Boolean(b)) => Ok(*b),
        Some(_) => Err(format!("[permissions.{name}] `{key}` must be true or false")),
    };
    let (background, approximate) = (flag("background")?, flag("approximate")?);
    if background && approximate {
        return Err(format!(
            "[permissions.{name}] asks for `background` and `approximate` together. A position \
             followed while the app is away is a precise one; choose one"
        ));
    }
    Ok(Permission { name: name.to_string(), why, background, approximate })
}

/// A platform permission name, checked to be one that can be written into a
/// manifest. Only the shape is checked: Rux does not carry the list of what
/// Android defines, and a name it does not know fails at install, not here.
fn check_android_permission(name: &str) -> Result<String, String> {
    let ok = name.contains('.')
        && !name.starts_with('.')
        && !name.ends_with('.')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_');
    if ok {
        Ok(name.to_string())
    } else {
        Err(format!(
            "[permissions] `android` has `{name}`, which is not a permission name. Write it in \
             full, like `android.permission.READ_CONTACTS`"
        ))
    }
}

fn read_channels(table: &toml::Table) -> Result<Vec<Channel>, String> {
    let mut out = Vec::new();
    for (id, value) in table {
        let valid = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !valid {
            return Err(format!(
                "[channels.{id}]: a channel's id is letters, digits, `-` and `_`, since script writes it in a call"
            ));
        }
        let toml::Value::Table(t) = value else {
            return Err(format!(
                "[channels] `{id}` is a table:\n\n[channels.{id}]\nname = \"What the person sees in settings\"\nimportance = \"default\""
            ));
        };
        for key in t.keys() {
            if key != "name" && key != "importance" {
                return Err(format!("[channels.{id}] has no `{key}`. Its keys are `name` and `importance`"));
            }
        }
        let name = match t.get("name") {
            Some(toml::Value::String(s)) if !s.trim().is_empty() => s.trim().to_string(),
            Some(toml::Value::String(_)) => return Err(format!("[channels.{id}] `name` is empty")),
            Some(_) => return Err(format!("[channels.{id}] `name` must be a string")),
            None => {
                return Err(format!(
                    "[channels.{id}] has no `name`. It is what the person reads in the system's notification settings"
                ))
            }
        };
        let importance = match t.get("importance") {
            None => Importance::Default,
            Some(toml::Value::String(s)) => match s.as_str() {
                "high" => Importance::High,
                "default" => Importance::Default,
                "low" => Importance::Low,
                "min" => Importance::Min,
                other => {
                    return Err(format!(
                        "[channels.{id}] `importance` is `{other}`; it is one of \"high\" (sound, pops up), \"default\" (sound), \"low\" (silent) or \"min\" (silent, collapsed)"
                    ))
                }
            },
            Some(_) => return Err(format!("[channels.{id}] `importance` must be a string")),
        };
        out.push(Channel { id: id.clone(), name, importance });
    }
    Ok(out)
}

fn read_background(table: &toml::Table) -> Result<Background, String> {
    for key in table.keys() {
        if key != "types" && key != "keep-awake" {
            return Err(format!("[background] has no `{key}`. Its keys are `types` and `keep-awake`"));
        }
    }
    let names = SERVICE_TYPES.map(|(n, _)| n).join(", ");
    let types = match table.get("types") {
        Some(toml::Value::Array(list)) if !list.is_empty() => {
            let mut types = Vec::new();
            for item in list {
                let toml::Value::String(name) = item else {
                    return Err("[background] `types` must be a list of strings".into());
                };
                if !SERVICE_TYPES.iter().any(|(n, _)| n == name) {
                    return Err(format!("[background] `types` has `{name}`. The types are {names}"));
                }
                if !types.contains(name) {
                    types.push(name.clone());
                }
            }
            types
        }
        Some(toml::Value::Array(_)) | None => {
            return Err(format!(
                "[background] needs `types`, what the service is for: `types = [\"location\"]`. Android refuses a service that does not say. The types are {names}"
            ))
        }
        Some(_) => return Err("[background] `types` must be a list of strings".into()),
    };
    let keep_awake = match table.get("keep-awake") {
        None => false,
        Some(toml::Value::Boolean(b)) => *b,
        Some(_) => return Err("[background] `keep-awake` must be true or false".into()),
    };
    Ok(Background { types, keep_awake })
}

/// What the notification tables need from `[permissions]`, said at the
/// manifest rather than when the first post fails: a channel nothing may post
/// to, and a service whose type the platform will refuse without a permission.
fn check_notification_tables(
    permissions: &Permissions,
    channels: &[Channel],
    background: Option<&Background>,
) -> Result<(), String> {
    let needs_notifications = |what: String| {
        format!(
            "{what} needs the notification permission declared:\n\n[permissions.notifications]\nwhy = \"What the person gets from the notifications\""
        )
    };
    if let Some(c) = channels.first() {
        if permissions.get("notifications").is_none() {
            return Err(needs_notifications(format!("[channels.{}]", c.id)));
        }
    }
    if let Some(b) = background {
        if permissions.get("notifications").is_none() {
            return Err(needs_notifications("[background]".into()));
        }
        // A service of this type is refused without the matching runtime
        // permission, with a security error the person cannot see the cause of.
        for ty in ["location", "camera", "microphone"] {
            if b.types.iter().any(|t| t == ty) && permissions.get(ty).is_none() {
                return Err(format!(
                    "[background] `types` has `{ty}`, which needs [permissions.{ty}] declared: Android refuses to start the service otherwise"
                ));
            }
        }
    }
    Ok(())
}

fn read_window(table: &toml::Table) -> Result<Window, String> {
    const KEYS: [&str; 8] =
        ["width", "height", "min-width", "min-height", "maximized", "decorations", "title-bar", "remember"];
    for key in table.keys() {
        if KEYS.contains(&key.as_str()) {
            continue;
        }
        // Refused by name, like `icon_background`: a key silently ignored is
        // a window that opens wrong with nothing to read about why.
        let dashed = key.replace('_', "-");
        if KEYS.contains(&dashed.as_str()) {
            return Err(format!("[window] `{key}` is spelled `{dashed}`, with a dash"));
        }
        if key == "title" {
            return Err("[window] has no `title`: the window is titled with [app] `name`".into());
        }
        return Err(format!(
            "[window] has no `{key}`. It takes {}",
            KEYS.iter().map(|k| format!("`{k}`")).collect::<Vec<_>>().join(", ")
        ));
    }
    let size = |key: &str| -> Result<Option<f64>, String> {
        let n = match table.get(key) {
            None => return Ok(None),
            Some(toml::Value::Integer(n)) => *n as f64,
            Some(toml::Value::Float(n)) => *n,
            Some(_) => return Err(format!("[window] `{key}` must be a number of logical pixels")),
        };
        if !(n.is_finite() && n > 0.0) {
            return Err(format!("[window] `{key}` must be more than 0"));
        }
        Ok(Some(n))
    };
    let window = Window {
        width: size("width")?,
        height: size("height")?,
        min_width: size("min-width")?,
        min_height: size("min-height")?,
        maximized: match table.get("maximized") {
            None => false,
            Some(toml::Value::Boolean(b)) => *b,
            Some(_) => return Err("[window] `maximized` must be true or false".into()),
        },
        frameless: match table.get("decorations") {
            None => false,
            Some(toml::Value::Boolean(b)) => !*b,
            Some(_) => return Err("[window] `decorations` must be true or false".into()),
        },
        title_overlay: match table.get("title-bar") {
            None => false,
            Some(toml::Value::String(s)) if s == "system" => false,
            Some(toml::Value::String(s)) if s == "overlay" => true,
            Some(_) => return Err("[window] `title-bar` must be \"system\" or \"overlay\"".into()),
        },
        remember: match table.get("remember") {
            None => false,
            Some(toml::Value::Boolean(b)) => *b,
            Some(_) => return Err("[window] `remember` must be true or false".into()),
        },
    };
    if window.title_overlay && window.frameless {
        return Err("[window] `title-bar = \"overlay\"` keeps the system's frame and buttons, and \
                    `decorations = false` removes them: use one or the other"
            .into());
    }
    // A window asked to open smaller than it may ever be is two numbers that
    // disagree, and the platform would quietly pick one.
    for (open, min, axis) in [
        (window.width, window.min_width, "width"),
        (window.height, window.min_height, "height"),
    ] {
        if let (Some(open), Some(min)) = (open, min) {
            if open < min {
                return Err(format!(
                    "[window] `{axis}` is {open} and `min-{axis}` is {min}: it would open \
                     smaller than it is allowed to be"
                ));
            }
        }
    }
    Ok(window)
}

/// `[table] key = ["command", ...]`, the one key each of `[dev]` and `[build]`
/// takes. Any other key is refused by name, as `[window]`'s are.
fn read_commands(value: &toml::Table, table: &str, key: &str) -> Result<Vec<String>, String> {
    let entries = match value.get(table) {
        None => return Ok(Vec::new()),
        Some(toml::Value::Table(entries)) => entries,
        Some(_) => return Err(format!("[{table}] must be a table")),
    };
    if let Some(other) = entries.keys().find(|k| k.as_str() != key) {
        return Err(format!("[{table}] has no `{other}`. It takes `{key}`, a list of commands"));
    }
    match entries.get(key) {
        None => Ok(Vec::new()),
        Some(toml::Value::Array(items)) => items
            .iter()
            .map(|item| match item {
                toml::Value::String(s) if !s.trim().is_empty() => Ok(s.clone()),
                toml::Value::String(_) => Err(format!("[{table}] `{key}` has an empty command")),
                _ => Err(format!("[{table}] `{key}` must be a list of strings")),
            })
            .collect(),
        // One command written bare is the likeliest slip, as with `link-hosts`.
        Some(toml::Value::String(s)) => {
            Err(format!("[{table}] `{key}` is a list, even of one: `{key} = [\"{s}\"]`"))
        }
        Some(_) => Err(format!("[{table}] `{key}` must be a list of strings")),
    }
}

/// A custom scheme, checked and lowercased.
///
/// **Lowercased, not refused.** RFC 3986 says a scheme is case-insensitive and
/// browsers lowercase one on the way through, while Android matches an
/// intent-filter's scheme case-sensitively. An app declaring `MyApp` would
/// match nothing a browser sent it, so the one spelling that works is the only
/// one written into the filter.
fn check_scheme(text: &str) -> Result<String, String> {
    let bare = text.trim_end_matches("://").trim_end_matches(':');
    if bare != text {
        return Err(format!("[app] `scheme` is the name alone, without `:` or `://`: `{bare}`"));
    }
    let scheme = text.to_ascii_lowercase();
    let mut chars = scheme.chars();
    let valid = chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "+-.".contains(c));
    if !valid {
        return Err(format!(
            "[app] `scheme` should be letters, digits, `+`, `-` or `.`, starting with a letter, \
             like `myapp`, and `{text}` is not"
        ));
    }
    if scheme == "http" || scheme == "https" {
        return Err(format!(
            "[app] `scheme = \"{scheme}\"` would claim every web link on the device.\n\n\
             To open links to your own site, name the site instead: \
             `link-hosts = [\"example.com\"]`."
        ));
    }
    if TAKEN_SCHEMES.contains(&scheme.as_str()) {
        return Err(format!(
            "[app] `scheme = \"{scheme}\"` belongs to the system already, and claiming it would \
             offer this app for every `{scheme}:` link on the device. Pick a name of your own, \
             like the app's."
        ));
    }
    Ok(scheme)
}

/// One entry of `link-hosts`, checked and lowercased.
///
/// A bare domain, optionally with a leading `*.` for its subdomains, which is
/// the form Android's intent filter takes. A URL is the likely mistake, and
/// the message says what to cut off it.
fn check_host(text: &str) -> Result<String, String> {
    if let Some((_, rest)) = text.split_once("://") {
        let host = rest.split('/').next().unwrap_or(rest);
        return Err(format!(
            "[app] `link-hosts` holds domains, not URLs: `\"{host}\"` rather than `\"{text}\"`.\n\n\
             Every path on a listed domain opens the app, and the path is the route."
        ));
    }
    if text.contains('/') {
        return Err(format!(
            "[app] `link-hosts` entry `{text}` has a path in it. List the domain alone; every path \
             on it opens the app, and the path is the route"
        ));
    }
    if text.contains(':') {
        return Err(format!(
            "[app] `link-hosts` entry `{text}` has a port in it. App links are https on port 443, \
             so the domain alone is what Android verifies"
        ));
    }
    let host = text.to_ascii_lowercase();
    let name = host.strip_prefix("*.").unwrap_or(&host);
    let labels_ok = name.split('.').all(|label| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    });
    if !name.contains('.') || !labels_ok {
        return Err(format!(
            "[app] `link-hosts` entry `{text}` is not a domain like `example.com` or \
             `*.example.com`"
        ));
    }
    Ok(host)
}

/// `#rgb` or `#rrggbb` to the `#rrggbb` an Android colour resource wants.
///
/// **Hex only, and no CSS colour names.** A stylesheet's `background` is CSS
/// and follows CSS; this is a manifest key naming a value that is written
/// verbatim into a platform resource file, and accepting `rebeccapurple` here
/// would mean carrying a colour table into the packager to translate it.
///
/// Alpha is refused rather than passed through. Android would take `#aarrggbb`,
/// but a launcher composites the plate against its own background, so a
/// translucent one is a bug that only shows on some devices.
fn normalize_color(text: &str) -> Result<String, String> {
    let bad = || {
        format!(
            "[app] `icon-background` should be a hex colour like `#7c3aed`, and `{text}` is not"
        )
    };
    let digits = text.strip_prefix('#').ok_or_else(bad)?;
    if !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(bad());
    }
    match digits.len() {
        3 => {
            // `#abc` is `#aabbcc`, the same doubling CSS does.
            let mut out = String::with_capacity(7);
            out.push('#');
            for c in digits.chars() {
                out.push(c.to_ascii_lowercase());
                out.push(c.to_ascii_lowercase());
            }
            Ok(out)
        }
        6 => Ok(format!("#{}", digits.to_ascii_lowercase())),
        4 | 8 => Err(format!(
            "[app] `icon-background` is `{text}`, which carries transparency.\n\nThe plate behind \
             an icon is composited against whatever the launcher puts behind it, so it has to be \
             opaque. Use `#rrggbb`."
        )),
        _ => Err(bad()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Manifest, String> {
        Manifest::parse(text, PathBuf::from("."))
    }

    const MINIMAL: &str = r#"
[app]
name = "Task List"
id = "dev.example.tasks"
version = "0.1.0"
entry = "Cargo.toml"
"#;

    #[test]
    fn permissions_are_optional_and_read_with_their_reasons() {
        assert_eq!(parse(MINIMAL).unwrap().permissions, Permissions::default());
        let text = format!(
            "{MINIMAL}\n[permissions]\nnetwork = true\nandroid = [\"android.permission.READ_CONTACTS\"]\n\
             [permissions.location]\nwhy = \"Shows the rider\"\nbackground = true\n\
             [permissions.notifications]\nwhy = \"New jobs\"\n"
        );
        let p = parse(&text).unwrap().permissions;
        assert!(p.network);
        assert_eq!(p.android, ["android.permission.READ_CONTACTS"]);
        let location = p.get("location").unwrap();
        assert_eq!(location.why, "Shows the rider");
        assert!(location.background && !location.approximate);
        assert!(p.get("notifications").is_some());
        assert!(p.get("camera").is_none());
    }

    #[test]
    fn a_permission_is_refused_in_its_own_words() {
        let bad = |body: &str| parse(&format!("{MINIMAL}\n[permissions]\n{body}")).unwrap_err();
        assert!(bad("telepathy = {why = \"x\"}").contains("no permission called `telepathy`"));
        assert!(bad("location = true").contains("[permissions.location]"));
        assert!(bad("[permissions.location]\nbackground = true").contains("no `why`"));
        assert!(bad("[permissions.camera]\nwhy = \"  \"").contains("`why` is empty"));
        assert!(bad("[permissions.camera]\nwhy = \"x\"\nbackground = true").contains("only means something for `location`"));
        assert!(bad("[permissions.location]\nwhy = \"x\"\nbackground = true\napproximate = true")
            .contains("together"));
        assert!(bad("[permissions.camera]\nwhy = \"x\"\nflash = 1").contains("no `flash`"));
        assert!(bad("android = [\"READ_CONTACTS\"]").contains("not a permission name"));
        assert!(bad("android = [\"a.b\\\" />\"]").contains("not a permission name"));
        assert!(bad("network = \"yes\"").contains("true or false"));
        // Before `[app]`, or it would be a key of that table.
        assert!(parse(&format!("permissions = 3\n{MINIMAL}")).unwrap_err().contains("must be a table"));
    }

    const NOTIFYING: &str = "[permissions.notifications]\nwhy = \"New jobs\"\n";

    #[test]
    fn channels_and_background_are_optional_and_read() {
        let none = parse(MINIMAL).unwrap();
        assert!(none.channels.is_empty() && none.background.is_none());
        let text = format!(
            "{MINIMAL}\n{NOTIFYING}[permissions.location]\nwhy = \"Shows the rider\"\n\
             [channels.jobs]\nname = \"New jobs\"\nimportance = \"high\"\n\
             [channels.shift]\nname = \"On shift\"\n\
             [background]\ntypes = [\"location\", \"dataSync\", \"location\"]\nkeep-awake = true\n"
        );
        let m = parse(&text).unwrap();
        assert_eq!(m.channels.len(), 2);
        let jobs = m.channels.iter().find(|c| c.id == "jobs").unwrap();
        assert_eq!((jobs.name.as_str(), jobs.importance), ("New jobs", Importance::High));
        let shift = m.channels.iter().find(|c| c.id == "shift").unwrap();
        assert_eq!(shift.importance, Importance::Default, "importance is optional");
        let b = m.background.unwrap();
        assert_eq!(b.types, ["location", "dataSync"], "a type written twice is one");
        assert!(b.keep_awake);
    }

    #[test]
    fn channels_and_background_are_refused_in_their_own_words() {
        let with = |body: &str| parse(&format!("{MINIMAL}\n{body}")).unwrap_err();
        let notifying = |body: &str| parse(&format!("{MINIMAL}\n{NOTIFYING}{body}")).unwrap_err();
        // The permission they need.
        assert!(with("[channels.jobs]\nname = \"x\"").contains("[permissions.notifications]"));
        assert!(with("[background]\ntypes = [\"dataSync\"]").contains("[permissions.notifications]"));
        // Channels.
        assert!(notifying("[channels.jobs]").contains("no `name`"));
        assert!(notifying("[channels.jobs]\nname = \" \"").contains("`name` is empty"));
        assert!(notifying("[channels.jobs]\nname = \"x\"\nimportance = \"loud\"").contains("one of"));
        assert!(notifying("[channels.jobs]\nname = \"x\"\nsound = true").contains("no `sound`"));
        assert!(notifying("[channels.\"new jobs\"]\nname = \"x\"").contains("letters, digits"));
        assert!(notifying("[channels]\njobs = 3").contains("is a table"));
        // Background.
        assert!(notifying("[background]").contains("needs `types`"));
        assert!(notifying("[background]\ntypes = []").contains("needs `types`"));
        assert!(notifying("[background]\ntypes = [\"flying\"]").contains("The types are"));
        assert!(notifying("[background]\ntypes = [\"dataSync\"]\nforever = true").contains("no `forever`"));
        assert!(notifying("[background]\ntypes = [\"dataSync\"]\nkeep-awake = 1").contains("true or false"));
        // A service type that needs a permission of its own.
        assert!(notifying("[background]\ntypes = [\"location\"]").contains("[permissions.location]"));
        assert!(notifying("[background]\ntypes = [\"camera\"]").contains("[permissions.camera]"));
        assert!(parse(&format!("channels = 3
{MINIMAL}")).unwrap_err().contains("[channels] must be a table"));
    }

    #[test]
    fn a_window_table_reads_and_is_optional() {
        assert_eq!(parse(MINIMAL).unwrap().window, Window::default());
        let text = format!(
            "{MINIMAL}\n[window]\nwidth = 1280\nheight = 800.5\nmin-width = 960\nmaximized = true\n"
        );
        let window = parse(&text).unwrap().window;
        assert_eq!(window.width, Some(1280.0));
        assert_eq!(window.height, Some(800.5));
        assert_eq!(window.min_width, Some(960.0));
        assert_eq!(window.min_height, None);
        assert!(window.maximized);
        assert!(!window.frameless, "a window has its frame unless told otherwise");
        let settings = parse(&text).unwrap().window_settings();
        assert_eq!(settings.title.as_deref(), Some("Task List"));
        assert!(!settings.frameless);
    }

    /// `remember = true` asks the shell to keep the window across runs (Mava's MS-026).
    #[test]
    fn remember_is_a_flag_the_shell_gets() {
        let on = format!("{MINIMAL}\n[window]\nremember = true\n");
        let manifest = parse(&on).unwrap();
        assert!(manifest.window.remember && manifest.window_settings().remember);
        assert!(!parse(MINIMAL).unwrap().window.remember);
        let bad = format!("{MINIMAL}\n[window]\nremember = \"yes\"\n");
        assert!(parse(&bad).unwrap_err().contains("remember"));
    }

    /// `decorations = false` is a window with no frame (Mava Studio's MS-012).
    #[test]
    fn decorations_false_is_a_frameless_window() {
        let text = format!("{MINIMAL}\n[window]\ndecorations = false\n");
        let manifest = parse(&text).unwrap();
        assert!(manifest.window.frameless);
        assert!(manifest.window_settings().frameless);
        let text = format!("{MINIMAL}\n[window]\ndecorations = true\n");
        assert!(!parse(&text).unwrap().window.frameless);
    }

    /// `title-bar = "overlay"` keeps the frame and lets the app into the title row.
    #[test]
    fn title_bar_overlay_is_read_and_cannot_join_decorations_false() {
        let overlay = |body: &str| parse(&format!("{MINIMAL}\n[window]\n{body}\n"));
        let manifest = overlay("title-bar = \"overlay\"").unwrap();
        assert!(manifest.window.title_overlay && !manifest.window.frameless);
        assert!(manifest.window_settings().title_overlay);
        assert!(!overlay("title-bar = \"system\"").unwrap().window.title_overlay);
        assert!(!parse(MINIMAL).unwrap().window.title_overlay);
        let both = overlay("title-bar = \"overlay\"\ndecorations = false").unwrap_err();
        assert!(both.contains("title-bar") && both.contains("decorations"), "{both}");
        assert!(overlay("title-bar = \"custom\"").unwrap_err().contains("\"overlay\""));
        assert!(overlay("title-bar = true").unwrap_err().contains("\"system\""));
    }

    #[test]
    fn a_window_key_that_is_not_one_is_refused_by_name() {
        for (key, says) in [
            ("min_width = 10", "min-width"),
            ("title = \"x\"", "[app] `name`"),
            ("resizable = true", "`resizable`"),
            ("width = 0", "more than 0"),
            ("width = \"wide\"", "number"),
            ("maximized = 1", "true or false"),
            ("decorations = \"no\"", "true or false"),
            ("width = 800\nmin-width = 900", "smaller than"),
        ] {
            let text = format!("{MINIMAL}\n[window]\n{key}\n");
            let error = parse(&text).expect_err(key);
            assert!(error.contains(says), "{key}: {error}");
        }
    }

    #[test]
    fn dev_and_build_commands_read_and_are_optional() {
        let m = parse(MINIMAL).unwrap();
        assert!(m.dev_watch.is_empty() && m.build_before.is_empty());
        let text = format!(
            "{MINIMAL}\n[dev]\nwatch = [\"tw -i a.css -o b.css --watch\"]\n\
             [build]\nbefore = [\"tw -i a.css -o b.css\", \"other\"]\n"
        );
        let m = parse(&text).unwrap();
        assert_eq!(m.dev_watch, ["tw -i a.css -o b.css --watch"]);
        assert_eq!(m.build_before, ["tw -i a.css -o b.css", "other"]);
    }

    #[test]
    fn a_command_key_that_is_not_one_is_refused_by_name() {
        for (text, says) in [
            ("[dev]\nwatch = \"tw\"\n", "[\"tw\"]"),
            ("[dev]\nbefore = [\"tw\"]\n", "`before`"),
            ("[build]\nwatch = [\"tw\"]\n", "`watch`"),
            ("[build]\nbefore = [1]\n", "list of strings"),
            ("[build]\nbefore = [\" \"]\n", "empty"),
        ] {
            let error = parse(&format!("{MINIMAL}\n{text}")).expect_err(text);
            assert!(error.contains(says), "{text}: {error}");
        }
    }

    #[test]
    fn a_signing_block_reads_and_is_optional() {
        assert_eq!(parse(MINIMAL).unwrap().signing, None);
        let text = format!("{MINIMAL}\n[signing]\nkeystore = \"release.jks\"\nalias = \"upload\"\n");
        let signing = parse(&text).unwrap().signing.expect("a signing block");
        assert_eq!(signing.keystore, PathBuf::from("release.jks"));
        assert_eq!(signing.alias, "upload");
    }

    #[test]
    fn an_icon_reads_as_two_layers_and_is_optional() {
        assert_eq!(parse(MINIMAL).unwrap().icon, None);
        let text = format!("{MINIMAL}icon = \"assets/icon.png\"\nicon-background = \"#7C3AED\"\n");
        let icon = parse(&text).unwrap().icon.expect("an icon");
        assert_eq!(icon.foreground, PathBuf::from("assets/icon.png"));
        // Normalized on the way in, so everything downstream writes one spelling
        // into the resource file rather than whatever the author typed.
        assert_eq!(icon.background, "#7c3aed");
    }

    #[test]
    fn an_icon_without_a_background_says_what_to_add() {
        let text = format!("{MINIMAL}icon = \"assets/icon.png\"\n");
        let error = parse(&text).expect_err("half an icon");
        assert!(error.contains("icon-background"), "{error}");
    }

    #[test]
    fn the_underscore_spelling_is_refused_by_name() {
        // Silently ignored, this is an author staring at a robot on their
        // launcher with nothing to read that explains it.
        let text =
            format!("{MINIMAL}icon = \"assets/icon.png\"\nicon_background = \"#7c3aed\"\n");
        let error = parse(&text).expect_err("the wrong spelling");
        assert!(error.contains("icon-background"), "{error}");
    }

    #[test]
    fn a_three_digit_colour_doubles_the_way_css_does() {
        let text = format!("{MINIMAL}icon = \"i.png\"\nicon-background = \"#ABC\"\n");
        assert_eq!(parse(&text).unwrap().icon.expect("an icon").background, "#aabbcc");
    }

    #[test]
    fn a_translucent_plate_is_refused_with_the_reason() {
        let text = format!("{MINIMAL}icon = \"i.png\"\nicon-background = \"#7c3aed80\"\n");
        let error = parse(&text).expect_err("alpha in a plate");
        assert!(error.contains("opaque"), "{error}");
    }

    #[test]
    fn a_colour_that_is_not_one_names_what_was_written() {
        let text = format!("{MINIMAL}icon = \"i.png\"\nicon-background = \"violet\"\n");
        let error = parse(&text).expect_err("a colour name");
        assert!(error.contains("violet"), "{error}");
    }

    #[test]
    fn the_splash_defaults_to_the_icons_own_plate() {
        let text = format!("{MINIMAL}icon = \"i.png\"\nicon-background = \"#7c3aed\"\n");
        let icon = parse(&text).unwrap().icon.expect("an icon");
        assert_eq!(icon.splash, icon.background);
    }

    #[test]
    fn a_splash_colour_overrides_the_plate_without_changing_it() {
        let text = format!(
            "{MINIMAL}icon = \"i.png\"\nicon-background = \"#7c3aed\"\n\
             splash-background = \"#101018\"\n"
        );
        let icon = parse(&text).unwrap().icon.expect("an icon");
        assert_eq!(icon.background, "#7c3aed");
        assert_eq!(icon.splash, "#101018");
    }

    #[test]
    fn a_splash_colour_with_no_icon_is_refused() {
        // Silently ignored, this is an author wondering why the colour they set
        // never appears. There is no splash without an icon to put on it.
        let text = format!("{MINIMAL}splash-background = \"#101018\"\n");
        let error = parse(&text).expect_err("a splash with nothing on it");
        assert!(error.contains("icon"), "{error}");
    }

    #[test]
    fn the_splash_underscore_spelling_is_refused_by_name() {
        let text = format!(
            "{MINIMAL}icon = \"i.png\"\nicon-background = \"#7c3aed\"\n\
             splash_background = \"#101018\"\n"
        );
        let error = parse(&text).expect_err("the wrong spelling");
        assert!(error.contains("splash-background"), "{error}");
    }

    #[test]
    fn a_missing_icon_file_is_reported_before_anything_is_built() {
        let text = format!("{MINIMAL}icon = \"nope.png\"\nicon-background = \"#7c3aed\"\n");
        // Parsing accepts it; the check belongs where the build can run it
        // early, for the reason `signing_key` is resolved early.
        let manifest = parse(&text).expect("a manifest that parses");
        let error = manifest.icon_source().expect_err("a path that is not there");
        assert!(error.contains("nope.png"), "{error}");
    }

    #[test]
    fn a_password_in_the_manifest_is_refused_by_name() {
        // The point of the whole design. `rux.toml` is committed, and a
        // keystore password committed beside the keystore it opens is the same
        // as no password. Every spelling someone might reach for is caught, and
        // the message says where it goes instead.
        for key in ["password", "keystore_password", "key_password", "storepass"] {
            let text = format!(
                "{MINIMAL}\n[signing]\nkeystore = \"r.jks\"\nalias = \"a\"\n{key} = \"hunter2\"\n"
            );
            let error = parse(&text).expect_err("a password should be refused");
            assert!(error.contains(key), "{error}");
            assert!(error.contains(KEYSTORE_PASSWORD), "should say where it goes: {error}");
        }
    }

    #[test]
    fn half_a_signing_block_is_an_error_naming_the_missing_half() {
        let text = format!("{MINIMAL}\n[signing]\nkeystore = \"release.jks\"\n");
        let error = parse(&text).expect_err("alias is required");
        assert!(error.contains("alias"), "{error}");
    }

    #[test]
    fn a_missing_keystore_is_reported_before_anything_is_built() {
        let text = format!("{MINIMAL}\n[signing]\nkeystore = \"nope.jks\"\nalias = \"a\"\n");
        let error = parse(&text).unwrap().signing_key().expect_err("no such keystore");
        assert!(error.contains("nope.jks"), "{error}");
    }

    #[test]
    fn deep_links_are_opt_in() {
        let m = parse(MINIMAL).unwrap();
        assert_eq!(m.scheme, None);
        assert!(m.link_hosts.is_empty());
    }

    #[test]
    fn a_scheme_and_hosts_read_lowercased() {
        let text = format!(
            "{MINIMAL}scheme = \"Tasks\"\nlink-hosts = [\"Example.com\", \"*.example.org\"]\n"
        );
        let m = parse(&text).unwrap();
        // Android matches a filter's scheme case-sensitively and a browser
        // lowercases what it sends, so `Tasks` would match nothing.
        assert_eq!(m.scheme.as_deref(), Some("tasks"));
        assert_eq!(m.link_hosts, ["example.com", "*.example.org"]);
    }

    #[test]
    fn a_scheme_written_as_a_url_prefix_says_what_to_write() {
        let error = parse(&format!("{MINIMAL}scheme = \"tasks://\"\n")).unwrap_err();
        assert!(error.contains("`tasks`"), "{error}");
    }

    #[test]
    fn claiming_the_web_or_a_system_scheme_is_refused() {
        let error = parse(&format!("{MINIMAL}scheme = \"https\"\n")).unwrap_err();
        assert!(error.contains("link-hosts"), "should point at the real way: {error}");
        let error = parse(&format!("{MINIMAL}scheme = \"tel\"\n")).unwrap_err();
        assert!(error.contains("every `tel:` link"), "{error}");
    }

    #[test]
    fn a_scheme_that_is_not_one_is_refused() {
        for bad in ["1app", "my app", "my_app", ""] {
            let error = parse(&format!("{MINIMAL}scheme = \"{bad}\"\n")).unwrap_err();
            assert!(error.contains("scheme"), "{bad}: {error}");
        }
    }

    #[test]
    fn a_host_written_as_a_url_says_what_to_cut() {
        let text = format!("{MINIMAL}link-hosts = [\"https://example.com/app\"]\n");
        let error = parse(&text).unwrap_err();
        assert!(error.contains("`\"example.com\"`"), "{error}");
    }

    #[test]
    fn a_host_with_a_path_or_port_or_no_dot_is_refused() {
        for bad in ["example.com/app", "example.com:8443", "localhost", "-x.com", "a..com"] {
            let text = format!("{MINIMAL}link-hosts = [\"{bad}\"]\n");
            assert!(parse(&text).is_err(), "{bad} should be refused");
        }
    }

    #[test]
    fn one_host_written_bare_is_told_it_is_a_list() {
        let error = parse(&format!("{MINIMAL}link-hosts = \"example.com\"\n")).unwrap_err();
        assert!(error.contains("[\"example.com\"]"), "{error}");
        let error = parse(&format!("{MINIMAL}link_hosts = [\"example.com\"]\n")).unwrap_err();
        assert!(error.contains("link-hosts"), "{error}");
    }

    #[test]
    fn a_minimal_manifest_reads() {
        let m = parse(MINIMAL).expect("should parse");
        assert_eq!(m.name, "Task List");
        assert_eq!(m.id, "dev.example.tasks");
        assert_eq!(m.version, "0.1.0");
    }

    #[test]
    fn an_id_without_a_dot_is_refused_with_the_reason() {
        let err = parse(&MINIMAL.replace("dev.example.tasks", "tasks")).unwrap_err();
        assert!(err.contains("reverse-DNS"), "{err}");
        assert!(err.contains("different app"), "the why should be in the message: {err}");
    }

    #[test]
    fn a_missing_key_names_the_key() {
        let text = MINIMAL.replace("id = \"dev.example.tasks\"\n", "");
        let err = parse(&text).unwrap_err();
        assert!(err.contains("`id`"), "{err}");
    }

    #[test]
    fn a_missing_app_table_says_so() {
        let err = parse("[other]\nx = 1\n").unwrap_err();
        assert!(err.contains("[app]"), "{err}");
    }

    #[test]
    fn the_artifact_stem_is_safe_and_readable() {
        let m = parse(MINIMAL).unwrap();
        assert_eq!(m.artifact_stem(), "task-list");
        let loud = parse(&MINIMAL.replace("Task List", "My App!!")).unwrap();
        assert_eq!(loud.artifact_stem(), "my-app");
    }
}
