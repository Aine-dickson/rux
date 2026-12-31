//! The `File` value: a file the person chose, as `<input type="file">` binds
//! it and a script reads it (`docs/12-file-input-proposal.md`).
//!
//! A `File` is a record of the built-in module, `name`, `size`, `type`, `url`
//! and `path`, so it crosses signals and props as any record does, and its
//! one method, `text()`, is found by the checker through its type. What it
//! reads is named by the record itself: `path` on the desktop.

use rux_runtime::native::{Any, Call, Error};

/// The calls behind `File`'s methods, keyed as the module's calls are.
pub(crate) fn calls() -> Vec<(String, Call)> {
    vec![("File.text".to_string(), Call::future(|args: Vec<Any>| text(args.into_iter().next().unwrap_or_default())))]
}

/// `await file.text()`: the whole file, as UTF-8, with what is not UTF-8
/// replaced, as a browser's `File.text()` does. An async native runs on a
/// thread of its own, so the read here does not stall a frame.
#[cfg(not(target_arch = "wasm32"))]
async fn text(file: Any) -> Result<Any, Error> {
    let bytes = read(&file)?;
    Ok(Any::Str(String::from_utf8_lossy(&bytes).into_owned()))
}

/// The same in a browser, which reads a file only by a promise: started
/// here, on the page's one thread, and answered through a [`Slot`], since
/// a native call's future must be `Send` and a promise is not.
#[cfg(target_arch = "wasm32")]
fn text(file: Any) -> Slot {
    let slot = Slot::default();
    let Some(dom) = url_of(&file).and_then(|u| WEB_FILES.with(|m| m.borrow().get(&u).cloned())) else {
        slot.set(Err(Error::new("type", "this `File` was not picked in this page")));
        return slot;
    };
    let answer = slot.clone();
    wasm_bindgen_futures::spawn_local(async move {
        let read = wasm_bindgen_futures::JsFuture::from(dom.text()).await;
        answer.set(match read.ok().and_then(|t| t.as_string()) {
            Some(t) => Ok(Any::Str(t)),
            None => Err(Error::new("io", format!("cannot read {}", dom.name()))),
        });
    });
    slot
}

#[cfg(target_arch = "wasm32")]
fn url_of(file: &Any) -> Option<String> {
    match file {
        Any::Map(m) => match m.get("url") {
            Some(Any::Str(u)) => Some(u.clone()),
            _ => None,
        },
        _ => None,
    }
}

/// An answer that arrives from elsewhere: a one-shot channel, as a future.
#[cfg(any(target_arch = "wasm32", target_os = "android"))]
pub(crate) struct Slot<T = Any>(std::sync::Arc<std::sync::Mutex<(Option<Result<T, Error>>, Option<std::task::Waker>)>>);

#[cfg(any(target_arch = "wasm32", target_os = "android"))]
impl<T> Clone for Slot<T> {
    fn clone(&self) -> Self {
        Slot(self.0.clone())
    }
}

#[cfg(any(target_arch = "wasm32", target_os = "android"))]
impl<T> Default for Slot<T> {
    fn default() -> Self {
        Slot(Default::default())
    }
}

#[cfg(any(target_arch = "wasm32", target_os = "android"))]
impl<T> Slot<T> {
    /// A slot already answered with this error.
    pub(crate) fn failed(error: Error) -> Self {
        let slot = Slot::default();
        slot.set(Err(error));
        slot
    }

    pub(crate) fn set(&self, answer: Result<T, Error>) {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        s.0 = Some(answer);
        if let Some(w) = s.1.take() {
            w.wake();
        }
    }
}

#[cfg(any(target_arch = "wasm32", target_os = "android"))]
impl<T> std::future::Future for Slot<T> {
    type Output = Result<T, Error>;
    fn poll(self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<Self::Output> {
        let mut s = self.0.lock().unwrap_or_else(|e| e.into_inner());
        match s.0.take() {
            Some(answer) => std::task::Poll::Ready(answer),
            None => {
                s.1 = Some(cx.waker().clone());
                std::task::Poll::Pending
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
thread_local! {
    /// The browser's own file behind each picked file's `blob:` URL, which
    /// `text()` reads. Kept for the page's life, as the URL is: a `File`
    /// value can be copied anywhere, so nothing says when the last one goes.
    static WEB_FILES: std::cell::RefCell<std::collections::HashMap<String, web_sys::File>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

/// The `File` for a file the browser's picker gave: its `url` an object URL,
/// and no `path`, which a browser never tells a page. An image's bytes are
/// read now, so the painter, which reads at once, can draw its `url`.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn from_web_file(file: web_sys::File) -> Option<Any> {
    let url = web_sys::Url::create_object_url_with_blob(&file).ok()?;
    if file.type_().starts_with("image/") {
        if let Ok(buffer) = wasm_bindgen_futures::JsFuture::from(file.array_buffer()).await {
            rux_runtime::remember_url_bytes(&url, js_sys::Uint8Array::new(&buffer).to_vec());
        }
    }
    let mut m = std::collections::BTreeMap::new();
    m.insert("name".to_string(), Any::Str(file.name()));
    m.insert("size".to_string(), Any::Int(file.size() as i64));
    m.insert("type".to_string(), Any::Str(file.type_()));
    m.insert("url".to_string(), Any::Str(url.clone()));
    m.insert("path".to_string(), Any::None);
    WEB_FILES.with(|f| f.borrow_mut().insert(url, file));
    Some(Any::Map(m))
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
fn read(file: &Any) -> Result<Vec<u8>, Error> {
    let Any::Map(m) = file else { return Err(Error::new("type", "`text` is a method of a `File`")) };
    let Some(Any::Str(path)) = m.get("path") else {
        return Err(Error::new("type", "this `File` has no `path` to read"));
    };
    std::fs::read(path).map_err(|e| Error::new("io", format!("cannot read {path}: {e}")))
}

/// On Android a picked file is a `content://` URI, which only the
/// platform's `ContentResolver` opens; the activity reads it for us, on
/// this thread.
#[cfg(target_os = "android")]
fn read(file: &Any) -> Result<Vec<u8>, Error> {
    let Any::Map(m) = file else { return Err(Error::new("type", "`text` is a method of a `File`")) };
    let Some(Any::Str(url)) = m.get("url") else {
        return Err(Error::new("type", "this `File` has no `url` to read"));
    };
    crate::android_read_uri(url).ok_or_else(|| Error::new("io", format!("cannot read {url}")))
}

/// Install how the app's own Rust reads a `File` (`rux::File::bytes`).
pub(crate) fn install_reader() {
    rux_runtime::native::files::set_reader(read_bytes);
}

type Bytes = std::pin::Pin<Box<dyn std::future::Future<Output = Result<Vec<u8>, Error>> + Send + 'static>>;

/// The desktop reads the path the picker gave. An async native runs on a
/// thread of its own, so the read does not stall a frame.
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
fn read_bytes(file: rux_runtime::native::files::File) -> Bytes {
    Box::pin(async move {
        let Some(path) = file.path else {
            return Err(Error::new("io", format!("`{}` has no path to read on this platform", file.name)));
        };
        std::fs::read(&path).map_err(|e| Error::new("io", format!("cannot read {path}: {e}")))
    })
}

/// On Android a picked file is a `content://` URI that only the activity's
/// `ContentResolver` opens; the call attaches whichever thread runs it.
#[cfg(target_os = "android")]
fn read_bytes(file: rux_runtime::native::files::File) -> Bytes {
    Box::pin(async move {
        crate::android_read_uri(&file.url).ok_or_else(|| Error::new("io", format!("cannot read {}", file.url)))
    })
}

/// A browser reads a file only by a promise, started on the page's thread and
/// answered through a [`Slot`], since a native future must be `Send`.
#[cfg(target_arch = "wasm32")]
fn read_bytes(file: rux_runtime::native::files::File) -> Bytes {
    let slot: Slot<Vec<u8>> = Slot::default();
    let Some(dom) = WEB_FILES.with(|m| m.borrow().get(&file.url).cloned()) else {
        slot.set(Err(Error::new("type", "this `File` was not picked in this page")));
        return Box::pin(slot);
    };
    let answer = slot.clone();
    wasm_bindgen_futures::spawn_local(async move {
        let read = wasm_bindgen_futures::JsFuture::from(dom.array_buffer()).await;
        answer.set(match read {
            Ok(buffer) => Ok(js_sys::Uint8Array::new(&buffer).to_vec()),
            Err(_) => Err(Error::new("io", format!("cannot read {}", dom.name()))),
        });
    });
    Box::pin(slot)
}

/// The `File`s a picker's answer describes: one line per file, its URI,
/// size, media type and name, tab-separated, as `RuxActivity` writes them.
#[cfg(target_os = "android")]
pub(crate) fn from_android(lines: &str) -> Vec<Any> {
    lines
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(4, '\t');
            let (url, size, kind, name) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
            let mut m = std::collections::BTreeMap::new();
            m.insert("name".to_string(), Any::Str(name.to_string()));
            m.insert("size".to_string(), Any::Int(size.parse::<i64>().unwrap_or(0).max(0)));
            m.insert("type".to_string(), Any::Str(kind.to_string()));
            m.insert("url".to_string(), Any::Str(url.to_string()));
            m.insert("path".to_string(), Any::None);
            Some(Any::Map(m))
        })
        .collect()
}

/// Read each picked image now and hold its bytes for its URL, as the web
/// does, so the painter, which reads at once, can draw `file.url`.
#[cfg(target_os = "android")]
pub(crate) fn remember_images(files: &[Any]) {
    for file in files {
        let Any::Map(m) = file else { continue };
        let (Some(Any::Str(url)), Some(Any::Str(kind))) = (m.get("url"), m.get("type")) else { continue };
        if kind.starts_with("image/") {
            if let Some(bytes) = crate::android_read_uri(url) {
                rux_runtime::remember_url_bytes(url, bytes);
            }
        }
    }
}

/// What Android's picker is asked for: `accept` as media types,
/// comma-separated, an extension through the table. Empty for any file, and
/// also when one of them is an extension the table does not know, since
/// leaving it out would hide the very files asked for.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn accept_mime_types(accept: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for part in accept.split(',').map(|p| p.trim().to_lowercase()).filter(|p| !p.is_empty()) {
        let kind = match part.strip_prefix('.') {
            Some(ext) => match media_type(ext) {
                Some(t) => t.to_string(),
                None => return String::new(),
            },
            None => part,
        };
        if !out.contains(&kind) {
            out.push(kind);
        }
    }
    out.join(",")
}

/// A script's `pickFile` or `pickFiles` waiting on the picker a file input
/// also opens, and whether it asked for several. Its answer comes back as an
/// input's does, and is taken here first. See [`answer_script_pick`].
#[cfg(any(target_arch = "wasm32", target_os = "android"))]
static SCRIPT_PICK: std::sync::Mutex<Option<(Slot, bool)>> = std::sync::Mutex::new(None);

/// Wait for the picker's next answer, for a script. An error while another
/// script's pick is waiting: there is one picker.
#[cfg(any(target_arch = "wasm32", target_os = "android"))]
pub(crate) fn script_pick(multiple: bool) -> Result<Slot, Error> {
    let mut waiting = SCRIPT_PICK.lock().unwrap_or_else(|e| e.into_inner());
    if waiting.is_some() {
        return Err(Error::new("busy", "a picker is already open"));
    }
    let slot = Slot::default();
    *waiting = Some((slot.clone(), multiple));
    Ok(slot)
}

/// Whether a script is waiting on the picker, which a file input then
/// leaves alone.
#[cfg(any(target_arch = "wasm32", target_os = "android"))]
pub(crate) fn script_picking() -> bool {
    SCRIPT_PICK.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

/// Give a picker's answer to the script waiting on it: `pickFile` a `File`
/// or `none`, `pickFiles` a list, empty when cancelled. The files back when
/// no script is waiting, for the file input that is.
#[cfg(any(target_arch = "wasm32", target_os = "android"))]
pub(crate) fn answer_script_pick(files: Option<Vec<Any>>) -> Option<Option<Vec<Any>>> {
    let Some((slot, multiple)) = SCRIPT_PICK.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return Some(files);
    };
    let files = files.unwrap_or_default();
    slot.set(Ok(if multiple { Any::Array(files) } else { files.into_iter().next().unwrap_or(Any::None) }));
    None
}

/// The file input whose picker is open: where its answer goes, and what
/// runs then. Held rather than looked up when the answer comes, because the
/// tree may have been rebuilt in between.
pub(crate) struct PendingFile {
    pub model: String,
    pub row: Option<String>,
    pub instance: Option<String>,
    pub on_change: Option<rux_layout::Handler>,
    pub on_cancel: Option<rux_layout::Handler>,
    pub multiple: bool,
}

impl PendingFile {
    /// The input a laid-out region is, as its picker's answer will need it.
    pub fn of(region: rux_layout::FileRegion) -> Self {
        let file = region.field.file.as_deref();
        PendingFile {
            on_cancel: file.and_then(|f| f.on_cancel.clone()),
            multiple: file.is_some_and(|f| f.multiple),
            on_change: region.field.on_change,
            model: region.model,
            row: region.row,
            instance: region.instance,
        }
    }
}

/// Open the platform's picker for a file input, on a thread of its own so
/// the window keeps painting, and send what was chosen back to the loop.
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
pub(crate) fn open_picker(proxy: winit::event_loop::EventLoopProxy<crate::RuxEvent>, accept: &str, multiple: bool) {
    let extensions = accept_extensions(accept);
    let label = accept_label(accept);
    let spawned = std::thread::Builder::new().name("rux-file-picker".into()).spawn(move || {
        let mut d = rfd::AsyncFileDialog::new();
        // The accepted files first, so the dialog opens on them, then every
        // file: `accept` is a hint, and a browser's dialog offers both.
        if !extensions.is_empty() {
            d = d.add_filter(&label, &extensions).add_filter("All files", &["*"]);
        }
        let files = |hs: Vec<rfd::FileHandle>| hs.iter().filter_map(|h| from_path(h.path())).collect::<Vec<_>>();
        let picked = pollster::block_on(async {
            if multiple {
                d.pick_files().await.map(files)
            } else {
                d.pick_file().await.map(|h| files(vec![h]))
            }
        });
        let _ = proxy.send_event(crate::RuxEvent::PickedFiles { files: picked });
    });
    if let Err(e) = spawned {
        eprintln!("rux: could not open the file picker: {e}");
    }
}

/// A `File` (or anything else from native code) as a signal holds it.
pub(crate) fn to_value(a: Any) -> rux_reactive::Value {
    use rux_reactive::Value;
    match a {
        Any::None | Any::Resource(_) => Value::Null,
        Any::Bool(b) => Value::Bool(b),
        Any::Int(i) => Value::Number(i as f64),
        Any::Float(f) => Value::Number(f),
        Any::Str(s) => Value::Text(s),
        Any::Array(xs) => Value::List(xs.into_iter().map(to_value).collect()),
        Any::Map(m) => Value::map(m.into_iter().map(|(k, v)| (k, to_value(v))).collect()),
    }
}

/// The `File` for the file at `path`, or `None` when it cannot be looked at
/// (gone between the dialog closing and now).
#[cfg_attr(any(target_arch = "wasm32", target_os = "android"), allow(dead_code))]
pub(crate) fn from_path(path: &std::path::Path) -> Option<Any> {
    let size = std::fs::metadata(path).ok()?.len();
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut m = std::collections::BTreeMap::new();
    m.insert("name".to_string(), Any::Str(name));
    m.insert("size".to_string(), Any::Int(size as i64));
    m.insert("type".to_string(), Any::Str(media_type(&ext).unwrap_or("").to_string()));
    // Numbered, so the painter, which keeps an image by its `src`, decodes
    // a file picked again afresh: it may have changed in between.
    static PICKS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let pick = PICKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    m.insert("url".to_string(), Any::Str(format!("{}#{pick}", file_url(path))));
    m.insert("path".to_string(), Any::Str(path.to_string_lossy().into_owned()));
    Some(Any::Map(m))
}

/// `file:///C:/a%20b.png` for `C:\a b.png`: a URL, with the separators
/// forward and what a URL cannot hold escaped.
fn file_url(path: &std::path::Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let mut out = String::from(if text.starts_with('/') { "file://" } else { "file:///" });
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b':' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The media type of a file by its extension, lowercase and without the
/// dot: what `File.type` says, and, read backwards, which extensions an
/// `accept` of `image/*` or `application/pdf` offers on a desktop picker.
/// The common ones only; anything else is `""`, as a browser says too.
const MEDIA_TYPES: &[(&str, &str)] = &[
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("avif", "image/avif"),
    ("bmp", "image/bmp"),
    ("svg", "image/svg+xml"),
    ("ico", "image/x-icon"),
    ("heic", "image/heic"),
    ("mp4", "video/mp4"),
    ("m4v", "video/mp4"),
    ("mov", "video/quicktime"),
    ("webm", "video/webm"),
    ("mkv", "video/x-matroska"),
    ("avi", "video/x-msvideo"),
    ("mp3", "audio/mpeg"),
    ("m4a", "audio/mp4"),
    ("aac", "audio/aac"),
    ("wav", "audio/wav"),
    ("ogg", "audio/ogg"),
    ("oga", "audio/ogg"),
    ("opus", "audio/opus"),
    ("flac", "audio/flac"),
    ("txt", "text/plain"),
    ("csv", "text/csv"),
    ("md", "text/markdown"),
    ("html", "text/html"),
    ("css", "text/css"),
    ("js", "text/javascript"),
    ("json", "application/json"),
    ("xml", "application/xml"),
    ("pdf", "application/pdf"),
    ("zip", "application/zip"),
    ("doc", "application/msword"),
    ("docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
    ("xls", "application/vnd.ms-excel"),
    ("xlsx", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
    ("ppt", "application/vnd.ms-powerpoint"),
    ("pptx", "application/vnd.openxmlformats-officedocument.presentationml.presentation"),
];

fn media_type(ext: &str) -> Option<&'static str> {
    MEDIA_TYPES.iter().find(|(e, _)| *e == ext).map(|(_, t)| *t)
}

/// The extensions an `accept` list offers, for a picker that filters by
/// extension: `.png` as written, `application/pdf` by the table,
/// `image/*` as every image in it. Empty when nothing in it is known, which
/// a caller reads as "no filter" rather than "nothing may be picked".
#[cfg_attr(any(target_arch = "wasm32", target_os = "android"), allow(dead_code))]
pub(crate) fn accept_extensions(accept: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |e: &str| {
        if !out.iter().any(|o| o == e) {
            out.push(e.to_string());
        }
    };
    for part in accept.split(',').map(|p| p.trim().to_lowercase()).filter(|p| !p.is_empty()) {
        if let Some(ext) = part.strip_prefix('.') {
            add(ext);
        } else if let Some(family) = part.strip_suffix("/*") {
            MEDIA_TYPES.iter().filter(|(_, t)| t.split('/').next() == Some(family)).for_each(|(e, _)| add(e));
        } else {
            MEDIA_TYPES.iter().filter(|(_, t)| *t == part).for_each(|(e, _)| add(e));
        }
    }
    out
}

/// What a picker calls an `accept` filter: "Images" for `image/*`, the
/// families and extensions joined for a mix, as a browser names its own.
#[cfg_attr(any(target_arch = "wasm32", target_os = "android"), allow(dead_code))]
fn accept_label(accept: &str) -> String {
    let parts: Vec<String> = accept
        .split(',')
        .map(|p| p.trim().to_lowercase())
        .filter(|p| !p.is_empty())
        .map(|p| match p.as_str() {
            "image/*" => "Images".to_string(),
            "video/*" => "Videos".to_string(),
            "audio/*" => "Audio".to_string(),
            "text/*" => "Text files".to_string(),
            _ => p,
        })
        .collect();
    parts.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accept_reads_extensions_types_and_families() {
        assert_eq!(accept_extensions(".PNG, application/pdf, image/png"), ["png", "pdf"]);
        let images = accept_extensions("image/*");
        assert!(images.iter().any(|e| e == "jpeg") && images.iter().all(|e| media_type(e).unwrap().starts_with("image/")));
        assert!(accept_extensions("x-unknown/thing").is_empty());
        assert_eq!(accept_mime_types("image/*, .PDF, image/*"), "image/*,application/pdf");
        assert_eq!(accept_mime_types(".png, .weird"), "", "an unknown extension asks for any file");
        assert_eq!(accept_mime_types(""), "");
        assert_eq!(accept_label("image/*"), "Images");
        assert_eq!(accept_label("image/*, .pdf"), "Images, .pdf");
    }

    #[test]
    fn a_path_becomes_a_file_url() {
        assert_eq!(file_url(std::path::Path::new(r"C:\a b\ü.png")), "file:///C:/a%20b/%C3%BC.png");
        assert_eq!(file_url(std::path::Path::new("/home/x.png")), "file:///home/x.png");
    }

    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    #[test]
    fn the_apps_rust_reads_a_picked_file_by_its_path() {
        use rux_runtime::native::files::File;
        use rux_runtime::native::FromRux;
        install_reader();
        let dir = std::env::temp_dir().join(format!("rux-file-bytes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("id.bin");
        std::fs::write(&path, [0u8, 255, 7]).unwrap();
        let file = File::from_rux(from_path(&path).unwrap()).unwrap();
        assert_eq!(rux_runtime::native::block_on(file.bytes()).unwrap(), vec![0, 255, 7]);
        // A file that is gone is an `io` error, not a panic.
        std::fs::remove_file(&path).unwrap();
        assert_eq!(rux_runtime::native::block_on(file.bytes()).unwrap_err().kind, "io");
        // A file with no path (a browser's or a phone's) cannot be read on the desktop.
        let mut no_path = file.clone();
        no_path.path = None;
        assert_eq!(rux_runtime::native::block_on(no_path.bytes()).unwrap_err().kind, "io");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    #[test]
    fn a_file_is_described_and_read() {
        let dir = std::env::temp_dir().join(format!("rux-file-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("note.TXT");
        std::fs::write(&path, b"caf\xc3\xa9 \xff").unwrap();
        let file = from_path(&path).unwrap();
        let Any::Map(m) = &file else { panic!("a record") };
        assert_eq!(m["name"], Any::Str("note.TXT".into()));
        assert_eq!(m["size"], Any::Int(7));
        assert_eq!(m["type"], Any::Str("text/plain".into()));
        assert!(matches!(&m["url"], Any::Str(u) if u.starts_with("file:///") && u.contains("/note.TXT#")));
        let read = rux_runtime::native::block_on(text(file)).unwrap();
        assert_eq!(read, Any::Str("café \u{fffd}".into()));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
