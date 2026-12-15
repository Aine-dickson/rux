//! Native modules in the language: step 8.3 of `docs/archive/language-build-log.md`.
//!
//! A native module is linked the way a script module is (`use native::shop;`
//! makes `shop.cheapest(x)` the linked name `native/shop::cheapest`), with
//! its exports read from [`rux_native::registry`] rather than checked from a
//! script. A method of a native type (`p.discountedPrice(0.1)`) is found by
//! the receiver's type name, and called with the receiver first.
//!
//! What crosses is converted here, between the interpreter's [`V`] and
//! [`Any`]; an `int` stays an `int`, and a resource stays the resource.

use std::collections::BTreeMap;
use std::rc::Rc;

use rux_native::registry::{self, ItemKind};
use rux_native::{Any, Error};

use crate::interp::value::V;
use crate::link::{Export, ExportKind};
use crate::types::{parse_type, Type};

/// The module Rux's own native functions live in, the file dialogs among
/// them (Mava Studio's MS-005). A script calls them by bare name; see
/// [`builtin_aliases`].
pub const BUILTIN_MODULE: &str = "native/rux";

/// The functions [`BUILTIN_MODULE`] gives every script.
pub const BUILTIN_FNS: &[&str] = &["pickFile", "pickFiles", "pickSaveFile", "loadSound"];

/// The built-in module's interface: what `rux check` and every document are
/// checked against, whether or not a shell has installed the code. The shell
/// installs the same items with code behind them.
pub fn builtin_interface() -> rux_native::Interface {
    use rux_native::{FieldSig, Item, Sig};
    let field = |name: &str, ty: &str, optional: bool| FieldSig { name: name.into(), ty: ty.into(), optional };
    let dialog = |name: &str, result: &str| Item {
        name: name.into(),
        kind: ItemKind::Fn(Sig {
            params: vec![("options".into(), "FileDialog".into())],
            result: result.into(),
            is_async: true,
        }),
    };
    rux_native::Interface {
        path: "rux".into(),
        items: vec![
            Item {
                name: "FileFilter".into(),
                kind: ItemKind::Record(vec![field("name", "string", false), field("extensions", "string[]", false)]),
            },
            Item {
                name: "FileDialog".into(),
                kind: ItemKind::Record(vec![
                    field("title", "string", true),
                    field("filters", "FileFilter[]", true),
                    field("folder", "string", true),
                    field("name", "string", true),
                ]),
            },
            // A file the person chose (`docs/12-file-input-proposal.md`): what
            // `<input type="file">` binds. `path` is the desktop's alone; the
            // web and Android have no path to give.
            Item { name: "File".into(), kind: ItemKind::Record(file_fields()) },
            Item {
                name: "text".into(),
                kind: ItemKind::Method {
                    on: "File".into(),
                    sig: Sig { params: Vec::new(), result: "string".into(), is_async: true },
                },
            },
            // What was picked is a `File`, as an `<input type="file">` binds,
            // so one way to pick works everywhere (decision 3 of the file
            // input proposal). A save dialog names a file not there yet, so
            // it is still a path.
            dialog("pickFile", "File?"),
            dialog("pickFiles", "File[]"),
            dialog("pickSaveFile", "string?"),
        ]
        .into_iter()
        .chain(sound_items())
        .chain(video_items())
        .collect(),
    }
}

/// A sound (`docs/13-file-input-and-media-plan.md`, B.1): `loadSound(src)`
/// gives one, its methods play it, and its properties follow it as it plays.
fn sound_items() -> Vec<rux_native::Item> {
    use rux_native::{Item, Sig};
    let method = |name: &str, params: &[(&str, &str)]| Item {
        name: name.into(),
        kind: ItemKind::Method {
            on: "Sound".into(),
            sig: Sig {
                params: params.iter().map(|(n, t)| (n.to_string(), t.to_string())).collect(),
                result: "void".into(),
                is_async: false,
            },
        },
    };
    let property = |name: &str, ty: &str, writable: bool| Item {
        name: name.into(),
        kind: ItemKind::Property { on: "Sound".into(), ty: ty.into(), writable },
    };
    vec![
        Item { name: "Sound".into(), kind: ItemKind::Resource },
        Item {
            name: "loadSound".into(),
            kind: ItemKind::Fn(Sig { params: vec![("src".into(), "string".into())], result: "Sound".into(), is_async: true }),
        },
        method("play", &[]),
        method("pause", &[]),
        method("stop", &[]),
        method("seek", &[("seconds", "float")]),
        property("volume", "float", true),
        property("loop", "bool", true),
        // As HTML's: writing it seeks.
        property("currentTime", "float", true),
        // `none` while the file has not said.
        property("duration", "float?", false),
        property("playing", "bool", false),
    ]
}

/// A `<video>`'s player (C.2), shaped as a [`Sound`](sound_items) with the
/// picture's size besides. Only the element makes one, through a
/// `loadVideo` this does not declare, so no script can call it; declared
/// here so the element's controls can read it, and `__rux_media(key)` give
/// it to a script.
fn video_items() -> Vec<rux_native::Item> {
    use rux_native::{Item, Sig};
    let method = |name: &str, params: &[(&str, &str)]| Item {
        name: name.into(),
        kind: ItemKind::Method {
            on: "Video".into(),
            sig: Sig {
                params: params.iter().map(|(n, t)| (n.to_string(), t.to_string())).collect(),
                result: "void".into(),
                is_async: false,
            },
        },
    };
    let property = |name: &str, ty: &str, writable: bool| Item {
        name: name.into(),
        kind: ItemKind::Property { on: "Video".into(), ty: ty.into(), writable },
    };
    vec![
        Item { name: "Video".into(), kind: ItemKind::Resource },
        method("play", &[]),
        method("pause", &[]),
        method("stop", &[]),
        method("seek", &[("seconds", "float")]),
        property("volume", "float", true),
        property("loop", "bool", true),
        property("currentTime", "float", true),
        property("duration", "float?", false),
        property("playing", "bool", false),
        property("videoWidth", "int", false),
        property("videoHeight", "int", false),
        // Played or sought: the poster has given way to the picture.
        property("started", "bool", false),
        // Why it stopped part way, as `kind` and `message` with a tab between.
        property("error", "string?", false),
        // Its drawn controls are up: paused, or stirred in the last seconds.
        property("controlsShown", "bool", false),
        // It fills the screen.
        property("fullscreen", "bool", false),
    ]
}

fn file_fields() -> Vec<rux_native::FieldSig> {
    let field = |name: &str, ty: &str| rux_native::FieldSig { name: name.into(), ty: ty.into(), optional: false };
    vec![
        field("name", "string"),
        field("size", "int"),
        field("type", "string"),
        field("url", "string"),
        field("path", "string?"),
    ]
}

/// The types every script can name without a `use`, as name and text: `File`,
/// which an `<input type="file">` binds, so `let photo: File? = none` needs
/// no import, `Sound`, which `loadSound` gives, and `Surface`, which a native
/// export returns for a `<canvas>`. A file's own type of the
/// same name is its own.
pub fn prelude_types() -> Vec<(String, String)> {
    let mut types = vec![
        ("File".to_string(), rux_native::Interface::record_text(&file_fields())),
        ("Sound".to_string(), "#opaque Sound".to_string()),
        // What an app's native export draws on the GPU, shown by
        // `<canvas :surface>` (Mava's MS-035): `rux::gpu::Surface` in Rust.
        ("Surface".to_string(), "#opaque Surface".to_string()),
    ];
    types.extend(event_types().into_iter().map(|(n, t)| (n.to_string(), t)));
    types
}

/// Where a pointer is, as every gesture's `event` has it.
const POINTER_FIELDS: &str = "x: float, y: float, pageX: float, pageY: float, \
    width: float, height: float, button: int, buttons: int, ctrl: bool, shift: bool, alt: bool, meta: bool, primary: bool,     touches: { id: int, x: float, y: float }[]";
/// How far a drag or a swipe has gone, from where it landed and from the last move.
const TRAVEL_FIELDS: &str = "totalX: float, totalY: float, moveX: float, moveY: float";

/// What `event` is in the handlers that hand the same one everywhere, by the
/// name a parameter is annotated with: `fn onKey(e: KeyEvent)` (Tracer's
/// AW-007). `TapEvent` is `@tap`'s, `@press`'s, `@release`'s,
/// `@longpress`'s, `@contextmenu`'s and `@doubletap`'s.
pub fn event_types() -> Vec<(&'static str, String)> {
    vec![
        ("TapEvent", format!("{{ {POINTER_FIELDS} }}")),
        (
            "KeyEvent",
            "{ key: string, ctrl: bool, shift: bool, alt: bool, meta: bool, primary: bool, repeat: bool }".to_string(),
        ),
        // `@wheel`: how far it turned, in logical px, positive down and right
        // as a browser has them (Mava's MS-019).
        ("WheelEvent", format!("{{ {POINTER_FIELDS}, deltaX: float, deltaY: float }}")),
        ("DragEvent", format!("{{ {POINTER_FIELDS}, {TRAVEL_FIELDS}, phase: \"start\" | \"move\" | \"end\" }}")),
        // Every event of a drag that carries something: `@dragstart`,
        // `@dragmove`, `@dragenter`, `@dragover`, `@dragleave`, `@drop` and
        // `@dragend`. `data` is what the source's `drag-data` held.
        (
            "DropEvent",
            format!(
                "{{ {POINTER_FIELDS}, data: any, group: string?, index: int, before: any, dropped: bool,                  grabX: float, grabY: float }}"
            ),
        ),
        // Two fingers on a box: `@gesturestart`, `@gesturechange` and
        // `@gestureend`. `x` and `y` are the middle between the fingers.
        // `scale` is 1 at the start and `rotation` is degrees clockwise, both
        // since the fingers landed; the `delta` fields are since the last event.
        (
            "GestureEvent",
            format!(
                "{{ {POINTER_FIELDS}, scale: float, rotation: float, deltaScale: float, deltaRotation: float, \
                 deltaX: float, deltaY: float, phase: \"start\" | \"change\" | \"end\" }}"
            ),
        ),
        // A scroller's `@scroll` and `@scrollend`: where it is scrolled to and
        // how far it can go, in logical pixels (Urbandrop's UD-014).
        ("ScrollEvent", "{ scrollLeft: float, scrollTop: float, maxLeft: float, maxTop: float, clientWidth: float, clientHeight: float }".to_string()),
        (
            "SwipeEvent",
            format!("{{ {POINTER_FIELDS}, {TRAVEL_FIELDS}, direction: \"left\" | \"right\" | \"up\" | \"down\" }}"),
        ),
        // A field's `@select`: where the selection and the caret are, in
        // characters of the value (Tracer's AW-049).
        ("SelectEvent", "{ value: string, start: int, end: int, caret: int }".to_string()),
        // A text field's `@input`: its text, and what kind of edit it was
        // (Tracer's AW-050 and AW-051).
        (
            "InputEvent",
            r#"{ value: string, kind: "type" | "paste" | "cut" | "undo" | "redo" | "insert" | "drop" | "autofill", data: string }"#
                .to_string(),
        ),
        // One of `:marks`' ranges, which is not an event but is named with
        // them so a function building marks from `[]` can say what it holds.
        ("TextMark", "{ start: int, end: int, class: string }".to_string()),
    ]
}

/// The module behind `settings.get`, `settings.set` and `settings.remove`:
/// an app's own small store (Mava Studio's MS-007).
pub const SETTINGS_MODULE: &str = "native/rux/settings";

/// The name a script reaches [`SETTINGS_MODULE`] by without importing it.
pub const SETTINGS_NAME: &str = "settings";

/// The settings module's interface, as [`builtin_interface`] is the dialogs'.
pub fn settings_interface() -> rux_native::Interface {
    use rux_native::{Item, Sig};
    let f = |name: &str, params: &[(&str, &str)], result: &str| Item {
        name: name.into(),
        kind: ItemKind::Fn(Sig {
            params: params.iter().map(|(n, t)| (n.to_string(), t.to_string())).collect(),
            result: result.into(),
            is_async: false,
        }),
    };
    rux_native::Interface {
        path: "rux::settings".into(),
        items: vec![
            f("get", &[("key", "string")], "any?"),
            f("set", &[("key", "string"), ("value", "any")], "void"),
            f("remove", &[("key", "string")], "void"),
        ],
    }
}

/// The module behind `clipboard.writeText` and `clipboard.readText`: the
/// system clipboard, which text fields already copy to (Tracer's AW-025).
pub const CLIPBOARD_MODULE: &str = "native/rux/clipboard";

/// The name a script reaches [`CLIPBOARD_MODULE`] by without importing it.
pub const CLIPBOARD_NAME: &str = "clipboard";

/// The clipboard module's interface. `writeText` is a plain call, so a copy
/// button's `@tap` can make it; `readText` is awaited, since a browser asks
/// for the clipboard and answers later.
pub fn clipboard_interface() -> rux_native::Interface {
    use rux_native::{Item, Sig};
    let f = |name: &str, params: &[(&str, &str)], result: &str, is_async: bool| Item {
        name: name.into(),
        kind: ItemKind::Fn(Sig {
            params: params.iter().map(|(n, t)| (n.to_string(), t.to_string())).collect(),
            result: result.into(),
            is_async,
        }),
    };
    rux_native::Interface {
        path: "rux::clipboard".into(),
        items: vec![f("writeText", &[("text", "string")], "void", false), f("readText", &[], "string", true)],
    }
}

/// The module behind `permissions.status`, `permissions.request`,
/// `permissions.why` and `permissions.openSettings`: what the app declared in
/// `rux.toml`'s `[permissions]`, asked of the platform at run time.
pub const PERMISSIONS_MODULE: &str = "native/rux/permissions";

/// The name a script reaches [`PERMISSIONS_MODULE`] by without importing it.
pub const PERMISSIONS_NAME: &str = "permissions";

/// The module behind `app.state`: whether the app is on screen.
pub const APP_MODULE: &str = "native/rux/app";

/// The name a script reaches [`APP_MODULE`] by without importing it.
pub const APP_NAME: &str = "app";

/// The app module's interface: `state` is a signal, `"foreground"` while the
/// app is on screen and `"background"` while it is not (Android's `onStop`, a
/// hidden browser tab, every desktop window minimized).
pub fn app_interface() -> rux_native::Interface {
    use rux_native::Item;
    rux_native::Interface {
        path: "rux::app".into(),
        items: vec![Item { name: "state".into(), kind: ItemKind::Signal("string".into()) }],
    }
}

/// The module behind `background.start`, `background.stop` and
/// `background.active`: the service that keeps the app's Rust running while it
/// is not on screen.
pub const BACKGROUND_MODULE: &str = "native/rux/background";

/// The name a script reaches [`BACKGROUND_MODULE`] by without importing it.
pub const BACKGROUND_NAME: &str = "background";

/// The background module's interface. `start` takes `{ channel, title, text,
/// route }`, the permanent notification; `active` is a signal.
pub fn background_interface() -> rux_native::Interface {
    use rux_native::{Item, Sig};
    let f = |name: &str, params: &[(&str, &str)]| Item {
        name: name.into(),
        kind: ItemKind::Fn(Sig {
            params: params.iter().map(|(n, t)| (n.to_string(), t.to_string())).collect(),
            result: "void".into(),
            is_async: false,
        }),
    };
    rux_native::Interface {
        path: "rux::background".into(),
        items: vec![
            f("start", &[("options", "any")]),
            f("stop", &[]),
            Item { name: "active".into(), kind: ItemKind::Signal("bool".into()) },
        ],
    }
}

/// The module behind `location.current`, `location.watch`, `location.stop`,
/// `location.position` and `location.watching`: where the device is.
pub const LOCATION_MODULE: &str = "native/rux/location";

/// The name a script reaches [`LOCATION_MODULE`] by without importing it.
pub const LOCATION_NAME: &str = "location";

/// The location module's interface. `current` takes `{ accuracy, timeoutMs }`
/// and gives a fix, `{ lat, lng, accuracyM, at, isMock }`; `watch` takes
/// `{ accuracy, intervalMs, distanceM }`. `position` is the newest fix a
/// watch gave (`none` before one) and `watching` follows the watch.
pub fn location_interface() -> rux_native::Interface {
    use rux_native::{Item, Sig};
    let f = |name: &str, params: &[(&str, &str)], result: &str, is_async: bool| Item {
        name: name.into(),
        kind: ItemKind::Fn(Sig {
            params: params.iter().map(|(n, t)| (n.to_string(), t.to_string())).collect(),
            result: result.into(),
            is_async,
        }),
    };
    rux_native::Interface {
        path: "rux::location".into(),
        items: vec![
            f("current", &[("options", "any")], "any", true),
            f("watch", &[("options", "any")], "void", false),
            f("stop", &[], "void", false),
            f("enabled", &[], "bool", false),
            Item { name: "position".into(), kind: ItemKind::Signal("any".into()) },
            Item { name: "watching".into(), kind: ItemKind::Signal("bool".into()) },
        ],
    }
}

/// The module behind `links.open`, `links.dial`, `links.sms`,
/// `links.directions`, `links.share` and `links.canOpen`: handing over to
/// other apps.
pub const LINKS_MODULE: &str = "native/rux/links";

/// The name a script reaches [`LINKS_MODULE`] by without importing it.
pub const LINKS_NAME: &str = "links";

/// The links module's interface. `open` takes a URL (only `https`, `http`,
/// `tel`, `sms`, `mailto` and `geo` open); `dial` a number; `sms` a number and
/// the message text; `directions` `{ lat, lng, label }`; `share` `{ title, text }`;
/// `canOpen` a URL, and says whether something would handle it.
pub fn links_interface() -> rux_native::Interface {
    use rux_native::{Item, Sig};
    let f = |name: &str, params: &[(&str, &str)], result: &str| Item {
        name: name.into(),
        kind: ItemKind::Fn(Sig {
            params: params.iter().map(|(n, t)| (n.to_string(), t.to_string())).collect(),
            result: result.into(),
            is_async: false,
        }),
    };
    rux_native::Interface {
        path: "rux::links".into(),
        items: vec![
            f("open", &[("url", "string")], "void"),
            f("dial", &[("number", "string")], "void"),
            f("sms", &[("number", "string"), ("text", "string")], "void"),
            f("directions", &[("options", "any")], "void"),
            f("share", &[("options", "any")], "void"),
            f("canOpen", &[("url", "string")], "bool"),
        ],
    }
}

/// The module behind `network.online`: whether the device has a connection.
pub const NETWORK_MODULE: &str = "native/rux/network";

/// The name a script reaches [`NETWORK_MODULE`] by without importing it.
pub const NETWORK_NAME: &str = "network";

/// The network module's interface: one `bool` signal.
pub fn network_interface() -> rux_native::Interface {
    use rux_native::Item;
    rux_native::Interface {
        path: "rux::network".into(),
        items: vec![Item { name: "online".into(), kind: ItemKind::Signal("bool".into()) }],
    }
}

/// The module behind `secrets.get`, `secrets.set` and `secrets.remove`: a
/// string kept in what the platform protects (UD-007).
pub const SECRETS_MODULE: &str = "native/rux/secrets";

/// The name a script reaches [`SECRETS_MODULE`] by without importing it.
pub const SECRETS_NAME: &str = "secrets";

/// The secrets module's interface. Values are strings; `get` gives `none`
/// for a key nothing is kept under.
pub fn secrets_interface() -> rux_native::Interface {
    use rux_native::{Item, Sig};
    let f = |name: &str, params: &[(&str, &str)], result: &str| Item {
        name: name.into(),
        kind: ItemKind::Fn(Sig {
            params: params.iter().map(|(n, t)| (n.to_string(), t.to_string())).collect(),
            result: result.into(),
            is_async: false,
        }),
    };
    rux_native::Interface {
        path: "rux::secrets".into(),
        items: vec![
            f("get", &[("key", "string")], "string?"),
            f("set", &[("key", "string"), ("value", "string")], "void"),
            f("remove", &[("key", "string")], "void"),
        ],
    }
}

/// The module behind `notifications.post`, `notifications.cancel` and
/// `notifications.cancelAll`: local notifications on a channel `rux.toml`
/// declared.
pub const NOTIFICATIONS_MODULE: &str = "native/rux/notifications";

/// The name a script reaches [`NOTIFICATIONS_MODULE`] by without importing it.
pub const NOTIFICATIONS_NAME: &str = "notifications";

/// The notifications module's interface. `post` takes `{ id, channel, title,
/// text, route }`: the same `id` replaces the notification on screen, and a tap
/// opens the app on `route`.
pub fn notifications_interface() -> rux_native::Interface {
    use rux_native::{Item, Sig};
    let f = |name: &str, params: &[(&str, &str)]| Item {
        name: name.into(),
        kind: ItemKind::Fn(Sig {
            params: params.iter().map(|(n, t)| (n.to_string(), t.to_string())).collect(),
            result: "void".into(),
            is_async: false,
        }),
    };
    rux_native::Interface {
        path: "rux::notifications".into(),
        items: vec![f("post", &[("options", "any")]), f("cancel", &[("id", "string")]), f("cancelAll", &[])],
    }
}

/// The permissions module's interface. A name is `"location"`,
/// `"location-background"` (the separate step Android asks for after the first),
/// `"notifications"`, `"camera"` or `"microphone"`; the answer is `"granted"`,
/// `"limited"` (an approximate position only), `"denied"`, `"blocked"` (refused
/// for good, so only the settings page can change it) or `"unasked"`.
pub fn permissions_interface() -> rux_native::Interface {
    use rux_native::{Item, Sig};
    let f = |name: &str, params: &[(&str, &str)], result: &str, is_async: bool| Item {
        name: name.into(),
        kind: ItemKind::Fn(Sig {
            params: params.iter().map(|(n, t)| (n.to_string(), t.to_string())).collect(),
            result: result.into(),
            is_async,
        }),
    };
    rux_native::Interface {
        path: "rux::permissions".into(),
        items: vec![
            f("status", &[("name", "string")], "string", true),
            f("request", &[("name", "string")], "string", true),
            f("why", &[("name", "string")], "string", false),
            f("openSettings", &[], "void", false),
            f("openLocationSettings", &[], "void", false),
            f("openBatterySettings", &[], "void", false),
        ],
    }
}

/// The module behind `window.minimize()`, `window.maximize()`,
/// `window.restore()`, `window.toggleMaximize()` and `window.maximized`: the
/// desktop window an app with its own title bar draws the buttons of (Mava
/// Studio's MS-012).
pub const WINDOW_MODULE: &str = "native/rux/window";

/// The name a script reaches [`WINDOW_MODULE`] by without importing it.
pub const WINDOW_NAME: &str = "window";

/// The window module's interface. `maximized` is a signal: `none` until the
/// window exists, then a `bool` that follows the window.
pub fn window_interface() -> rux_native::Interface {
    use rux_native::{Item, Sig};
    let f = |name: &str| Item {
        name: name.into(),
        kind: ItemKind::Fn(Sig { params: Vec::new(), result: "void".into(), is_async: false }),
    };
    let method = |name: &str| Item {
        name: name.into(),
        kind: ItemKind::Method {
            on: "Window".into(),
            sig: Sig { params: Vec::new(), result: "void".into(), is_async: false },
        },
    };
    rux_native::Interface {
        path: "rux::window".into(),
        items: vec![
            f("minimize"),
            f("maximize"),
            f("restore"),
            f("toggleMaximize"),
            Item { name: "maximized".into(), kind: ItemKind::Signal("bool?".into()) },
            // The window's size and place, in logical pixels, following the
            // window as `maximized` does. `size` is the inside (what `[window]`
            // `width` and `height` set); `position` is the top left corner of
            // the window on the desktop. `none` until the window exists, and
            // `position` stays `none` where the system gives none (Wayland).
            // Typed `any`, as `location.position` is: a record here would make
            // every native struct of just `x` and `y` ambiguous to
            // `record_with`, and it would lose its declared field order.
            Item { name: "size".into(), kind: ItemKind::Signal("any?".into()) },
            Item { name: "position".into(), kind: ItemKind::Signal("any?".into()) },
            // The screens the system has: a list of `{ x, y, width, height,
            // scale, primary }` in logical px, `x` and `y` in the space
            // `position` is in; and `screen`, the one the window's middle is
            // on. The web and Android have one. `none` until the window
            // exists (Mava's MS-026).
            Item { name: "screens".into(), kind: ItemKind::Signal("any?".into()) },
            Item { name: "screen".into(), kind: ItemKind::Signal("any?".into()) },
            Item {
                name: "resizeTo".into(),
                kind: ItemKind::Fn(Sig {
                    params: vec![("width".into(), "number".into()), ("height".into(), "number".into())],
                    result: "void".into(),
                    is_async: false,
                }),
            },
            Item {
                name: "moveTo".into(),
                kind: ItemKind::Fn(Sig {
                    params: vec![("x".into(), "number".into()), ("y".into(), "number".into())],
                    result: "void".into(),
                    is_async: false,
                }),
            },
            // A window the app opened: `window.open(path, options)` gives one.
            Item { name: "Window".into(), kind: ItemKind::Resource },
            Item {
                name: "open".into(),
                kind: ItemKind::Fn(Sig {
                    params: vec![("path".into(), "string".into()), ("options".into(), "any".into())],
                    result: "Window".into(),
                    is_async: false,
                }),
            },
            // A document from an address, always sandboxed:
            // `window.openRemote(url, options)` gives a `Window` the same way.
            Item {
                name: "openRemote".into(),
                kind: ItemKind::Fn(Sig {
                    params: vec![("url".into(), "string".into()), ("options".into(), "any".into())],
                    result: "Window".into(),
                    is_async: false,
                }),
            },
            method("close"),
            method("focus"),
            // Why a window from `openRemote` did not open: text, `none`
            // while there is nothing wrong.
            Item {
                name: "error".into(),
                kind: ItemKind::Property { on: "Window".into(), ty: "string?".into(), writable: false },
            },
            // Whether it is still there. Follows the window as it closes.
            Item {
                name: "isOpen".into(),
                kind: ItemKind::Property { on: "Window".into(), ty: "bool".into(), writable: false },
            },
            // Whether this build can open windows at all: desktop yes,
            // Android and the web no.
            Item { name: "canOpen".into(), kind: ItemKind::Signal("bool".into()) },
        ],
    }
}

/// Declare the built-in modules if no shell has installed them, so a
/// document checked or run without one still knows the names.
pub fn ensure_builtins() {
    if registry::interface(BUILTIN_MODULE).is_none() {
        let _ = registry::declare(builtin_interface());
    }
    if registry::interface(SETTINGS_MODULE).is_none() {
        let _ = registry::declare(settings_interface());
    }
    if registry::interface(CLIPBOARD_MODULE).is_none() {
        let _ = registry::declare(clipboard_interface());
    }
    if registry::interface(WINDOW_MODULE).is_none() {
        let _ = registry::declare(window_interface());
    }
    if registry::interface(PERMISSIONS_MODULE).is_none() {
        let _ = registry::declare(permissions_interface());
    }
    if registry::interface(APP_MODULE).is_none() {
        let _ = registry::declare(app_interface());
    }
    if registry::interface(NOTIFICATIONS_MODULE).is_none() {
        let _ = registry::declare(notifications_interface());
    }
    if registry::interface(BACKGROUND_MODULE).is_none() {
        let _ = registry::declare(background_interface());
    }
    if registry::interface(LOCATION_MODULE).is_none() {
        let _ = registry::declare(location_interface());
    }
    if registry::interface(LINKS_MODULE).is_none() {
        let _ = registry::declare(links_interface());
    }
    if registry::interface(SECRETS_MODULE).is_none() {
        let _ = registry::declare(secrets_interface());
    }
    if registry::interface(NETWORK_MODULE).is_none() {
        let _ = registry::declare(network_interface());
    }
}

/// The built-in modules a scope reads by name without a `use`: the name, and
/// the module it links to.
pub const BUILTIN_MODULES: &[(&str, &str)] = &[
    (SETTINGS_NAME, SETTINGS_MODULE),
    (CLIPBOARD_NAME, CLIPBOARD_MODULE),
    (WINDOW_NAME, WINDOW_MODULE),
    (PERMISSIONS_NAME, PERMISSIONS_MODULE),
    (APP_NAME, APP_MODULE),
    (NOTIFICATIONS_NAME, NOTIFICATIONS_MODULE),
    (BACKGROUND_NAME, BACKGROUND_MODULE),
    (LOCATION_NAME, LOCATION_MODULE),
    (LINKS_NAME, LINKS_MODULE),
    (SECRETS_NAME, SECRETS_MODULE),
    (NETWORK_NAME, NETWORK_MODULE),
];

/// The imports a scope gets for free: each built-in function its code calls
/// and does not declare itself, linked to [`BUILTIN_MODULE`] as an explicit
/// `use native::rux::{pickFile};` would link it.
///
/// Under a sandbox only what it granted is given. A built-in the code uses and
/// was not granted is refused, with the offset of its first use; `window` and
/// `app`, which a trusted document always has for markup to read, are simply
/// left out.
pub fn builtin_aliases(
    code: &str,
    aliases: &[crate::link::Alias],
    sandbox: Option<&crate::Sandbox>,
) -> Result<Vec<crate::link::Alias>, (usize, String)> {
    let mut out = builtin_fn_aliases(code, aliases, sandbox)?;
    // `settings.get(…)`, `clipboard.writeText(…)`: each a whole module,
    // unless the file has one of that name of its own (a `use
    // native::settings;`, a `let settings`).
    for &(name, module) in BUILTIN_MODULES {
        let first_use = code.match_indices(&format!("{name}.")).map(|(at, _)| at).find(|&at| {
            !code[..at].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.')
        });
        let own = ["let ", "fn ", "const ", "prop "].iter().any(|d| code.contains(&format!("{d}{name}")))
            || code.contains(&format!("{name} ="))
            || aliases.iter().any(|a| a.local == name);
        // `window` and `app` are read in markup (`{{ window.maximized }}`,
        // `{{ app.state }}`), which this scan of the script cannot see, so
        // they are always there to be read.
        let always = name == WINDOW_NAME || name == APP_NAME;
        let granted = sandbox.is_none_or(|s| s.allows(module));
        if (first_use.is_some() || always) && !own {
            if !granted {
                match first_use {
                    Some(at) => return Err((at, crate::sandbox::not_granted(name))),
                    None => continue,
                }
            }
            out.push(crate::link::Alias {
                local: name.to_string(),
                target: crate::link::Target::Module(module.to_string()),
                line: 0,
            });
        }
    }
    Ok(out)
}

fn builtin_fn_aliases(
    code: &str,
    aliases: &[crate::link::Alias],
    sandbox: Option<&crate::Sandbox>,
) -> Result<Vec<crate::link::Alias>, (usize, String)> {
    let mut out = Vec::new();
    for name in BUILTIN_FNS {
        let first_call = code.match_indices(*name).map(|(at, _)| at).find(|&at| {
            let before = code[..at].chars().next_back();
            let after = code[at + name.len()..].trim_start().chars().next();
            !before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.') && after == Some('(')
        });
        let declared = code.contains(&format!("fn {name}"));
        let Some(at) = first_call else { continue };
        if declared || aliases.iter().any(|a| a.local == *name) {
            continue;
        }
        if sandbox.is_some_and(|s| !s.allows(BUILTIN_MODULE)) {
            return Err((at, crate::sandbox::not_granted("files")));
        }
        out.push(crate::link::Alias {
            local: name.to_string(),
            target: crate::link::Target::Member(BUILTIN_MODULE.to_string(), name.to_string()),
            line: 0,
        });
    }
    Ok(out)
}

/// Whether a linked module name is a native one: `native`, `native/shop`.
pub fn is_native(module: &str) -> bool {
    module == "native" || module.starts_with("native/")
}

/// A type's text as the registry holds it, read; what cannot be read is
/// `any`, which the source it came from was already checked against.
fn ty(text: &str) -> Type {
    parse_type(text).unwrap_or(Type::Any)
}

/// What native module `module` exports, as an importing file's checker
/// sees it: its functions and its types. `None` when there is no such
/// module in this process.
pub fn exports(module: &str) -> Option<Vec<Export>> {
    let i = registry::interface(module)?;
    Some(
        i.items
            .iter()
            .filter_map(|item| {
                let kind = match &item.kind {
                    ItemKind::Fn(s) => ExportKind::Fn {
                        params: s.params.iter().map(|(_, t)| ty(t)).collect(),
                        result: ty(&s.result),
                        is_async: s.is_async,
                        throws: rux_native::throws(module, &item.key()).and_then(|t| parse_type(&t).ok()),
                    },
                    ItemKind::Record(_) | ItemKind::Resource => ExportKind::Type,
                    // Read and followed like a script module's signal, and
                    // like one never written from outside its module.
                    ItemKind::Signal(t) => ExportKind::Signal(ty(t)),
                    ItemKind::Method { .. } | ItemKind::Property { .. } => return None,
                };
                Some(Export { name: item.name.clone(), kind })
            })
            .collect(),
    )
}

/// The types module `module` declares, as name, the text
/// [`crate::types::parse_decl`] reads, and the path an import would name:
/// what a file importing anything of it can resolve.
pub fn types(module: &str) -> Vec<(String, String, String)> {
    let Some(i) = registry::interface(module) else { return Vec::new() };
    let path = module.replace('/', "::");
    i.items
        .iter()
        .filter_map(|item| {
            let text = match &item.kind {
                ItemKind::Record(fields) => rux_native::Interface::record_text(fields),
                ItemKind::Resource => format!("#opaque {}", item.name),
                _ => return None,
            };
            Some((item.name.clone(), text, format!("{path}::{}", item.name)))
        })
        .collect()
}

/// A native type's text, for a file that imports it with `use type`.
pub fn type_text(item: &rux_native::Item) -> String {
    match &item.kind {
        ItemKind::Record(fields) => rux_native::Interface::record_text(fields),
        _ => format!("#opaque {}", item.name),
    }
}

/// A method of a native type.
#[derive(Clone, Debug)]
pub struct NativeMethod {
    /// Its linked name, `native/shop::Product.discountedPrice`.
    pub key: String,
    pub params: Vec<Type>,
    pub result: Type,
    pub is_async: bool,
}

/// The name of the native type a value of type `t` is, looking through
/// `T?`.
pub fn type_name(t: &Type) -> Option<&str> {
    match t {
        Type::Named(n) | Type::Opaque(n) => Some(n),
        Type::Union(m) => {
            let named: Vec<&str> = m.iter().filter(|x| **x != Type::Null).filter_map(type_name).collect();
            match named.as_slice() {
                [one] if m.len() == 2 => Some(one),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Method `name` of the native type called `on`, in whichever native module
/// declares it.
pub fn method(on: &str, name: &str) -> Option<NativeMethod> {
    for i in registry::all() {
        for item in &i.items {
            if let ItemKind::Method { on: t, sig } = &item.kind {
                if t == on && item.name == name {
                    return Some(NativeMethod {
                        key: format!("{}::{on}.{name}", i.rux_name()),
                        params: sig.params.iter().map(|(_, t)| ty(t)).collect(),
                        result: ty(&sig.result),
                        is_async: sig.is_async,
                    });
                }
            }
        }
    }
    None
}

/// The linked name of method `name` of the native type `v` is, found from
/// the value where its type was not known: a resource by its own type, a
/// record by being the one native record type with such a method whose
/// fields it has. `None` when that is not exactly one.
pub fn method_for_value(v: &V, name: &str) -> Option<String> {
    match v {
        V::Native(h) => method(h.type_name(), name).map(|m| m.key),
        V::Map(_) | V::Rec(_) => {
            let has = |name: &str| match v {
                V::Map(m) => m.contains_key(name),
                V::Rec(r) => r.has(name),
                _ => false,
            };
            let mut found = Vec::new();
            for i in registry::all() {
                let records: Vec<(&str, &Vec<rux_native::FieldSig>)> = i
                    .items
                    .iter()
                    .filter_map(|it| match &it.kind {
                        ItemKind::Record(f) => Some((it.name.as_str(), f)),
                        _ => None,
                    })
                    .collect();
                for item in &i.items {
                    let ItemKind::Method { on, .. } = &item.kind else { continue };
                    if item.name != name {
                        continue;
                    }
                    let fits = records
                        .iter()
                        .find(|(n, _)| n == on)
                        .is_some_and(|(_, fs)| fs.iter().all(|f| f.optional || has(&f.name)));
                    if fits {
                        found.push(format!("{}::{on}.{name}", i.rux_name()));
                    }
                }
            }
            match found.as_slice() {
                [one] => Some(one.clone()),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Whether any native type has a method called `name`.
pub fn has_method_named(name: &str) -> bool {
    registry::all().iter().any(|i| i.items.iter().any(|it| matches!(it.kind, ItemKind::Method { .. }) && it.name == name))
}

/// Whether native type `on` has any methods, for a message about one it
/// does not have.
/// A property of a native resource type, as the checker and lowering see it.
pub struct NativeProperty {
    /// Its getter's linked name, `native/rux::Sound.currentTime`.
    pub key: String,
    /// Its setter's, `native/rux::Sound.currentTime=`, when it is writable.
    pub setter: Option<String>,
    pub ty: Type,
}

/// Property `name` of the native type called `on`, in whichever native
/// module declares it.
pub fn property(on: &str, name: &str) -> Option<NativeProperty> {
    for i in registry::all() {
        for item in &i.items {
            if let ItemKind::Property { on: t, ty: text, .. } = &item.kind {
                if t == on && item.name == name {
                    let module = i.rux_name();
                    return Some(NativeProperty {
                        key: format!("{module}::{}", item.key()),
                        setter: item.setter_key().map(|k| format!("{module}::{k}")),
                        ty: ty(text),
                    });
                }
            }
        }
    }
    None
}

/// The name every read of a native property counts as, so whatever read one
/// is read again when Rust says something moved ([`rux_native::notify`]).
pub const PROPERTIES_READ: &str = "#native-properties";

/// Where [`crate::MEDIA_FN`] finds an `<audio>`'s sound: the shell's, which
/// loads and holds it. Unset, every element's sound is `none`.
static MEDIA: std::sync::OnceLock<fn(&str) -> Any> = std::sync::OnceLock::new();

/// Give [`crate::MEDIA_FN`] its lookup. Once per process; later calls are
/// the same code again and change nothing.
pub fn set_media(lookup: fn(&str) -> Any) {
    let _ = MEDIA.set(lookup);
}

/// The sound of the `<audio>` keyed `key`, as the interpreter holds values.
pub fn media(key: &str) -> V {
    MEDIA.get().map_or(V::None, |lookup| from_any(lookup(key)))
}

/// Whether linked name `key` is a native property's getter: `Type.name`
/// where `Type` has a property `name`. Asked once per key by the
/// interpreter, which caches its calls.
pub fn is_getter(key: &str) -> bool {
    let Some((_, member)) = crate::link::split(key) else { return false };
    let Some((on, name)) = member.split_once('.') else { return false };
    !name.ends_with('=') && property(on, name).is_some()
}

/// The names of the properties of native type `on`.
pub fn properties_of(on: &str) -> Vec<String> {
    let mut out = Vec::new();
    for i in registry::all() {
        for item in &i.items {
            if matches!(&item.kind, ItemKind::Property { on: t, .. } if t == on) {
                out.push(item.name.clone());
            }
        }
    }
    out
}

pub fn methods_of(on: &str) -> Vec<String> {
    let mut out = Vec::new();
    for i in registry::all() {
        for item in &i.items {
            if matches!(&item.kind, ItemKind::Method { on: t, .. } if t == on) {
                out.push(item.name.clone());
            }
        }
    }
    out
}

/// How to call the export with linked name `key`. An `Err` says why not.
pub fn call_of(key: &str) -> Result<rux_native::Call, String> {
    let (module, member) = crate::link::split(key).ok_or_else(|| format!("`{key}` is not a native name"))?;
    if let Some(c) = registry::call(module, member) {
        return Ok(c);
    }
    let shown = module.replace('/', "::");
    if registry::interface(module).is_some() {
        Err(format!(
            "{shown} is known from its Rust source but is not compiled into this program: \
             `rux run` builds the app's native/ crate in"
        ))
    } else {
        Err(format!("there is no native module {shown}"))
    }
}

/// What native signal `key` holds now, as the interpreter's own value; `none`
/// if it cannot be read.
/// Whether the native signal `key` is a channel: see [`rux_native::Channel`].
pub fn is_channel(key: &str) -> bool {
    call_of(key).is_ok_and(|c| rux_native::is_channel(&c))
}

pub fn read_signal(key: &str) -> V {
    let read = match call_of(key) {
        Ok(rux_native::Call::Sync(read)) => read(Vec::new()).ok(),
        _ => None,
    };
    read.map(from_any).unwrap_or(V::None)
}

/// A value on its way into Rust.
pub fn to_any(v: &V) -> Any {
    match v {
        V::None => Any::None,
        V::Bool(b) => Any::Bool(*b),
        V::Int(i) => Any::Int(*i),
        V::Float(f) => Any::Float(*f),
        V::Str(s) => Any::Str(s.to_string()),
        V::Array(items) => Any::Array(items.iter().map(to_any).collect()),
        V::Map(m) => Any::Map(m.iter().map(|(k, v)| (k.clone(), to_any(v))).collect()),
        V::Rec(r) => Any::Map(r.entries().map(|(k, v)| (k.to_string(), to_any(v))).collect()),
        V::Range(a, b) => Any::Array((*a..*b).map(Any::Int).collect()),
        V::Native(h) => Any::Resource(h.as_ref().clone()),
        // A closure runs only in the interpreter, so Rust is given a handle
        // to it and the closure stays where it can run: see [`Callback`].
        V::Fn(_) => park(v),
        // An element is the runtime's.
        V::Element(_) => Any::None,
    }
}

/// A script `fn` handed to a native call: an opaque resource Rust can keep and
/// give back with [`rux_runtime`-side] `Document::run_callback`. The closure
/// itself stays in the engine that made it (a closure's code is only
/// meaningful there), so a native call that stores the handle can neither call
/// it nor see into it.
///
/// Rust that is done with the handle just drops it: the closure is released
/// the next time its engine looks ([`Engine::claim_callbacks`]).
pub struct Callback {
    id: u64,
}

impl rux_native::Resource for Callback {
    const NAME: &'static str = "Callback";
}

impl Drop for Callback {
    fn drop(&mut self) {
        RELEASED.lock().unwrap_or_else(|e| e.into_inner()).push(self.id);
    }
}

/// The id of the closure a [`Callback`] handle stands for; `None` for any
/// other resource.
pub fn callback_id(handle: &rux_native::Handle) -> Option<u64> {
    handle.get::<Callback>().map(|c| c.id)
}

static NEXT_CALLBACK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Callbacks whose handle was dropped, until the engine that holds the
/// closure takes them. Shared by every engine, so each takes only its own.
static RELEASED: std::sync::Mutex<Vec<u64>> = std::sync::Mutex::new(Vec::new());

thread_local! {
    /// Closures given to a native call and not yet claimed by the engine
    /// that ran it. One engine runs at a time on the UI thread, and it
    /// claims them as it settles what the call did.
    static PARKED: std::cell::RefCell<Vec<(u64, V)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Keep closure `v` for its engine and hand Rust a [`Callback`] for it.
fn park(v: &V) -> Any {
    let id = NEXT_CALLBACK.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    PARKED.with(|p| p.borrow_mut().push((id, v.clone())));
    Any::Resource(rux_native::Handle::new(Callback { id }))
}

/// The closures parked since the last call.
pub(crate) fn take_parked() -> Vec<(u64, V)> {
    PARKED.with(|p| std::mem::take(&mut *p.borrow_mut()))
}

/// Remove from `held` every callback whose handle has been dropped, and from
/// the list, leaving the ones another engine holds for it.
pub(crate) fn release_dropped(held: &mut std::collections::HashMap<u64, V>) {
    let mut released = RELEASED.lock().unwrap_or_else(|e| e.into_inner());
    released.retain(|id| held.remove(id).is_none());
}

/// The shape of the one native record type a map from Rust with these keys
/// is (step 10.5.4), found once per set of keys while the modules stay as
/// they are: Rust hands a struct over keyed, without its fields' order.
fn record_shape(m: &BTreeMap<String, Any>) -> Option<Rc<crate::interp::value::Shape>> {
    thread_local! {
        static FOUND: std::cell::RefCell<(u64, std::collections::HashMap<Vec<String>, Option<Rc<crate::interp::value::Shape>>>)> =
            std::cell::RefCell::new((u64::MAX, std::collections::HashMap::new()));
    }
    let keys: Vec<String> = m.keys().cloned().collect();
    FOUND.with(|f| {
        let mut f = f.borrow_mut();
        let now = registry::generation();
        if f.0 != now {
            *f = (now, std::collections::HashMap::new());
        }
        if let Some(s) = f.1.get(&keys) {
            return s.clone();
        }
        let names: Vec<&str> = keys.iter().map(String::as_str).collect();
        let shape = registry::record_with(&names).map(|fields| {
            let fields: Vec<rux_ir::types::Field> = fields
                .iter()
                .map(|f| rux_ir::types::Field { name: f.name.clone(), optional: f.optional, ty: rux_ir::types::Type::Any })
                .collect();
            crate::interp::value::Shape::closed(&fields)
        });
        f.1.insert(keys, shape.clone());
        shape
    })
}

/// A value on its way back from Rust.
pub fn from_any(a: Any) -> V {
    match a {
        Any::None => V::None,
        Any::Bool(b) => V::Bool(b),
        Any::Int(i) => V::Int(i),
        Any::Float(f) => V::Float(f),
        Any::Str(s) => V::str(s),
        Any::Array(items) => V::array(items.into_iter().map(from_any).collect()),
        Any::Map(mut m) => match record_shape(&m) {
            // A Rust struct a module exports: a record in its declared order.
            Some(shape) => {
                let vals = shape.names().iter().map(|n| m.remove(&**n).map(from_any).unwrap_or(V::None)).collect();
                V::Rec(Rc::new(crate::interp::value::Record { shape, vals }))
            }
            None => V::Map(Rc::new(m.into_iter().map(|(k, v)| (k, from_any(v))).collect::<BTreeMap<_, _>>())),
        },
        Any::Resource(h) => V::Native(Rc::new(h)),
    }
}

/// A native error as the value `catch e` gives: `{ message, kind }`, then
/// the fields the app added, by name.
pub fn error_value(e: &Error) -> V {
    let (message, kind) = (V::str(e.message.as_str()), V::str(e.kind.as_str()));
    if e.fields.is_empty() {
        return crate::interp::error_record(message, kind);
    }
    use rux_ir::types::{Field, Type};
    let mut fields = vec![
        Field { name: "message".into(), optional: false, ty: Type::String },
        Field { name: "kind".into(), optional: false, ty: Type::String },
    ];
    let mut vals = vec![message, kind];
    for (name, value) in &e.fields {
        fields.push(Field { name: name.clone(), optional: false, ty: Type::Any });
        vals.push(from_any(value.clone()));
    }
    let shape = crate::interp::value::Shape::closed(&fields);
    V::Rec(Rc::new(crate::interp::value::Record { shape, vals: vals.into_boxed_slice() }))
}
