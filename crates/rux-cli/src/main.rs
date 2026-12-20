//! `rux`: the Rux command-line entry point.
//!
//! ```text
//! rux                      print the usage
//! rux new my-app           create a project
//! rux run                  run the workspace's app.rux or index.rux
//! rux run app.rux          run a named file
//! rux app.rux              the same, said shorter
//! rux app.rux --route /x   open it on a route, the way a deep link arrives
//! rux check [path...]      report what is wrong with a file or a tree
//! rux fmt [path...]        re-indent, and format the CSS inside
//! rux vocab                print the runtime's vocabulary as JSON, for editors
//! rux lsp                  run the language server over stdio
//! rux doctor               check this machine for the Android toolchain
//! ```
//!
//! `rux app.rux` keeps working because it is what every doc, blog post and
//! README written so far tells people to type. A bare first argument that is not
//! a known subcommand is a path, which is unambiguous while no subcommand ends
//! in `.rux`.
//!
//! **`rux run` is the way to run a workspace, and bare `rux` prints the usage.**
//! A tool that launches a GUI when invoked with no arguments is a surprise; one
//! that explains itself is what `cargo`, `git` and `npm` all do. The old bare
//! form defaulted to `examples/battery.rux`, a path that exists only in a
//! checkout of this repo, so it panicked for everyone else.

mod android;
mod aot;
mod apk;
mod build;
mod check;
mod commands;
mod device;
mod files;
mod fmt;
mod icon;
mod iconset;
mod lsp;
mod manifest;
mod native;
mod new;
mod permission_check;
mod vocab;
mod web;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "\
rux: the Rux runtime and tools

Usage:
  rux new [name]             Create a project: app.rux, pages/, stores/,
                             components/, native/ (the app's Rust), assets/.
                             Asks for the name at a terminal when none is given
      --template <name>      minimal (default) or tasks, a larger example
      --router, --no-router  With or without a router (minimal only; asked
                             at a terminal, on where nobody can answer)
      --no-native            Leave out the native/ Rust crate
  rux run                    Run the workspace: its app.rux or index.rux,
                             looked for here and in every parent directory
  rux run <app.rux>          Run a named document
      --sandbox[=a,b]       Open it as a document that is not the app's own:
                             limits on what it may spend, and no native
                             module unless named (clipboard, files, images,
                             native::shop, ...), one function (links.open)
                             or one host (links.open@example.com).
                             Not for an app with native/
  rux run <https://...>      Fetch one document and open it, always
                             sandboxed with no grants unless --sandbox=a,b
                             names some. One file, no hot reload; plain
                             http only for localhost
  rux <app.rux>              The same, for a file you can name
  rux check [path...]        Check documents and report problems: every .rux
                             file in the project by default, each in its own
                             context
      --sandbox[=a,b]       Check as a document opened with those grants,
                             so a module it was not granted is reported
  rux fmt [path...]          Re-indent files in place, and format their CSS
                             (defaults to the current directory)
  rux build                  Build the project into something you can hand
                             to someone: one executable, in dist/
  rux native [dir]           Print what Rux sees of the app's Rust in native/,
                             as Rux declarations
  rux vocab                  Print what the runtime understands (elements,
                             directives, honored CSS) as JSON, for an editor
  rux lsp                    Run the language server over stdio, for an
                             editor: what rux check reports, as you type,
                             with completion, hover, outline, go to
                             definition and formatting
  rux doctor                 Check this machine for the Android toolchain:
                             what is here, where it is, and the one command
                             that installs whatever is not

Run options:
  --route <path>             Open on this route instead of `/`, the way a
                             deep link arrives. With --device it is sent
                             as a real link, so rux.toml needs a `scheme`
  --preview <device>         Size the window to a device and answer as one:
                             density and safe-area insets, which a desktop
                             window has no honest values for. Naming a
                             device that does not exist lists the ones that
                             do (phone, phone-small, phone-android, tablet)
  --device                   Build an APK, install it and start it on the
                             attached device or running emulator. Needs a
                             `rux.toml`; `rux doctor` says what it needs.
                             Then stays, and hot reloads on every save
  --no-watch                 With --device: install, start and exit
  --serial <serial>          With --device: which device, when several are
                             attached (or set ANDROID_SERIAL). Without
                             either, rux asks

Check options:
  --format json              Emit diagnostics as JSON, for an editor
  --types                    With --format json: also the types the checker
                             worked out, for hover and completion
  --deny-warnings            Exit non-zero on warnings as well as errors
  --native                   Also run `cargo check` on the app's native/ crate,
                             to check the Rust bodies. Can take several minutes,
                             so it is off unless asked for

Build options:
  --release                  Embed the documents, so the artifact carries
                             its own contents. Without it the build reads
                             the project from disk and hot reload works
  --locked                   Build with exactly the versions in
                             locks/<target>.lock, and fail if they would
                             change. For CI; commit locks/ to the repository
  --target <name>            What to build for (default: desktop)
  --rux-source <dir>         Build against a Rux checkout instead of the
                             published crates, for tracking the tip (a
                             -dev rux uses the checkout it was built from)

Format options:
  --indent <n|tab>           One indent level: spaces, or a tab (default 2)
  --check                    Change nothing; exit non-zero if a file would
  --stdout                   Write the result out instead of back to the file
  -                          Read the document from stdin, write it to stdout

Other:
  -h, --help                 Show this
  -V, --version              Show the version

Exit codes: 0 clean, 1 problems found, 2 the request itself was wrong.
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    // Before anything reads a document. `rux-style` ships the hook and no data,
    // so without this every `<icon>` draws as an empty box of the right size:
    // a silent failure that looks like a styling problem. Installed once here
    // rather than per command, because forgetting it in one of them is exactly
    // how that bug would arrive.
    iconset::install();

    match args.first().map(String::as_str) {
        Some("-h" | "--help" | "help") => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        Some("-V" | "--version" | "version") => {
            println!("rux {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        // On a thread with room to spare: the style builders recurse once per
        // level of a page, and a debug build gives every match arm its own
        // locals, so the main thread's stack was one frame from the end on
        // the larger scaffolds (watchlist #41).
        Some("check") => {
            let rest = args[1..].to_vec();
            let code = std::thread::Builder::new()
                .stack_size(256 * 1024 * 1024)
                .spawn(move || {
                    // The icon hook is per thread.
                    iconset::install();
                    check(&rest)
                })
                .ok()
                .and_then(|t| t.join().ok());
            ExitCode::from(code.unwrap_or(1) as u8)
        }
        Some("fmt") => ExitCode::from(format(&args[1..]) as u8),
        Some("new") => ExitCode::from(new::create(&args[1..]) as u8),
        Some("vocab") if args.get(1).is_some_and(|a| a == "--css-reference") => {
            ExitCode::from(vocab::css_reference() as u8)
        }
        Some("vocab") => ExitCode::from(vocab::emit() as u8),
        Some("lsp") => ExitCode::from(lsp::run(&args[1..]) as u8),
        Some("native") => ExitCode::from(native::print(&args[1..]) as u8),
        Some("doctor") => ExitCode::from(android::doctor() as u8),
        Some("build") => build_command(&args[1..]),
        // Checked before a path is resolved, because running on a device is not
        // "run this file elsewhere": it builds a whole project from its
        // `rux.toml`, exactly as `rux build` does, and there is no file to name.
        Some("run") if args.iter().any(|a| a == "--device") => {
            ExitCode::from(device::run(&args[1..]) as u8)
        }
        Some("run") => match args.get(1).filter(|a| !a.starts_with('-')) {
            Some(path) => run(PathBuf::from(path), &args[2..]),
            // `run` with no file means the same as bare `rux`: the workspace's
            // own entry point. It used to be a usage error, which was correct
            // when there was no such thing as a workspace.
            None => match entry(&std::env::current_dir().unwrap_or_default()) {
                Some(path) => run(path, &args[1..]),
                None => {
                    eprintln!("{}", no_entry_message());
                    ExitCode::from(2)
                }
            },
        },
        // A bare path, the form everything written so far tells people to use.
        Some(path) if !path.starts_with('-') => run(PathBuf::from(path), &args[1..]),
        Some(flag) => {
            eprintln!("rux: unknown option `{flag}`\n\n{USAGE}");
            ExitCode::from(2)
        }
        // Bare `rux` says what `rux` is. Running a workspace is `rux run`,
        // which is worth typing: it is the command that appears in every
        // README and every terminal recording, and a bare tool name that
        // launches a GUI is a surprise, while a bare tool name that explains
        // itself is what `cargo`, `git` and `npm` all do.
        //
        // This used to default to `examples/battery.rux`, which exists only in
        // a checkout of this repo, so the first thing a new user typed after
        // `cargo install ruxlang` was a panic out of the file watcher.
        None => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
    }
}

/// The entry files a workspace can have, in the order they are looked for.
///
/// `app.rux` is what `rux new` writes and what every doc calls the file you
/// run. `index.rux` is accepted because the web habit is strong and someone
/// will reach for it; it is not *generated*, because offering two names for one
/// thing is how a convention stops being one.
const ENTRIES: &[&str] = &["app.rux", "index.rux"];

/// Find the workspace entry point, starting at `from` and walking up.
///
/// Walking up is the point: `rux` should work from `components/` the way `git`
/// works from a subdirectory, because being told to `cd` back to the root is a
/// papercut in a tool people run dozens of times an hour.
///
/// A directory holding both names is not an error. `app.rux` wins, silently,
/// because the alternative is refusing to start over a question the author does
/// not care about at the moment they asked to run something.
/// `rux build [--release] [--target <name>] [--rux-source <dir>]`.
fn build_command(args: &[String]) -> ExitCode {
    // `abis: None` lets the build choose: one for a dev build, every one for a
    // release. `rux run --device` is the only caller that names them, because
    // it is the only one that knows what is plugged in.
    let mut options = build::Options {
        release: false,
        target: build::Target::Desktop,
        // As `rux run` does, so the two agree on where Rux comes from.
        rux_source: crate::native::default_rux_source(),
        abis: None,
        before: true,
        locked: false,
    };
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--release" => options.release = true,
            "--locked" => options.locked = true,
            "--target" => {
                let Some(name) = args.get(i + 1) else {
                    eprintln!("rux: --target needs a name, like `--target desktop`");
                    return ExitCode::from(2);
                };
                match build::Target::parse(name) {
                    Ok(target) => options.target = target,
                    Err(e) => {
                        eprintln!("rux: {e}");
                        return ExitCode::from(2);
                    }
                }
                i += 1;
            }
            "--rux-source" => {
                let Some(dir) = args.get(i + 1) else {
                    eprintln!("rux: --rux-source needs a directory");
                    return ExitCode::from(2);
                };
                options.rux_source = Some(PathBuf::from(dir));
                i += 1;
            }
            other => {
                eprintln!("rux: unknown build option `{other}`\n\n{USAGE}");
                return ExitCode::from(2);
            }
        }
        i += 1;
    }

    let target = options.target;
    match build::run(options) {
        Ok(_) => {
            // Only when the build was asked for on its own. Saying it at the end
            // of `rux run --device`, which has just done exactly that, reads as
            // though something did not happen.
            if target == build::Target::Android {
                println!("rux: `rux run --device` installs and starts it");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("rux: {e}");
            ExitCode::from(1)
        }
    }
}

fn entry(from: &Path) -> Option<PathBuf> {
    let mut dir = Some(from);
    while let Some(current) = dir {
        for name in ENTRIES {
            let candidate = current.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        dir = current.parent();
    }
    None
}

/// Said when there is nothing to run.
///
/// The whole usage follows, because bare `rux` is what someone types the first
/// minute after `cargo install ruxlang`, and until this existed what they got
/// was a panic out of the file watcher: the default path pointed at
/// `examples/battery.rux`, which exists only in a checkout of this repo. A
/// stack trace is not an answer to "what does this program do", and that is the
/// question actually being asked. So: what went wrong, what to do about it,
/// then the commands.
fn no_entry_message() -> String {
    format!(
        "rux: no {} found here or in any parent directory\n\n\
         Start a project:          rux new my-app\n\
         Or run a file directly:   rux path/to/app.rux\n\n\
         {USAGE}",
        ENTRIES.join(" or ")
    )
}

/// `rux run https://example.com/app.rux`: fetch one document and open it as one
/// that is not the app's own. Always sandboxed, with no grants unless
/// `--sandbox=a,b` names some; one file, https (plain http only for this
/// machine's own), no hot reload.
fn run_url(url: &str, args: &[String]) -> ExitCode {
    let mut sandbox = rux_runtime::Sandbox::new();
    let mut preview = None;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            flag if flag == "--sandbox" || flag.starts_with("--sandbox=") => match sandbox_from_flag(flag) {
                Ok(s) => sandbox = s,
                Err(why) => {
                    eprintln!("rux: {why}");
                    return ExitCode::from(2);
                }
            },
            "--preview" => match rest.next().and_then(|v| rux_shell::DeviceProfile::by_name(v)) {
                Some(profile) => preview = Some(profile),
                None => {
                    eprintln!(
                        "rux: `--preview` needs a device\n\nTry one of:\n{}",
                        rux_shell::DeviceProfile::names_with_descriptions()
                    );
                    return ExitCode::from(2);
                }
            },
            flag => {
                eprintln!(
                    "rux: `{flag}` does not go with an address: a fetched document takes `--sandbox=...` and `--preview`"
                );
                return ExitCode::from(2);
            }
        }
    }
    if let Err(why) = rux_runtime::fetch::check_url(url) {
        eprintln!("rux: {why}");
        return ExitCode::from(2);
    }
    // Its windows, and anything else it opens, are under the same terms.
    rux_runtime::set_default_sandbox(Some(sandbox.clone()));
    match rux_shell::run_fetched(url, sandbox, preview) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("rux: {why}");
            ExitCode::from(1)
        }
    }
}

fn run(path: PathBuf, args: &[String]) -> ExitCode {
    if let Some(url) = path.to_str().filter(|s| s.starts_with("http://") || s.starts_with("https://")) {
        return run_url(url, args);
    }
    // Checked here rather than left to the runtime, which starts a file watcher
    // on the path and panics when there is nothing to watch. A missing file is
    // an ordinary mistake, not a bug in Rux, and it should not read like one.
    if !path.exists() {
        eprintln!("rux: `{}` does not exist", path.display());
        if path.extension().is_none() {
            eprintln!("\nDid you mean a subcommand? `rux --help` lists them.");
        }
        return ExitCode::from(2);
    }
    if path.is_dir() {
        eprintln!(
            "rux: `{}` is a directory\n\nRun a file, or `cd` into a project and run `rux`.",
            path.display()
        );
        return ExitCode::from(2);
    }
    // A module has no `<template>` and nothing to show, so running it would
    // open an empty window and say nothing.
    let module = std::fs::read_to_string(&path)
        .ok()
        .and_then(|src| rux_parser::parse_sfc(&src).ok())
        .is_some_and(|sfc| sfc.module);
    if module {
        eprintln!(
            "rux: `{}` is a module, with no <template>, so there is nothing to show\n\nRun a \
             file that imports it. `rux check` checks this one.",
            path.display()
        );
        return ExitCode::from(2);
    }

    let mut route = None;
    let mut preview = None;
    let mut sandboxed = false;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            flag if flag == "--sandbox" || flag.starts_with("--sandbox=") => match sandbox_from_flag(flag) {
                Ok(sandbox) => {
                    rux_runtime::set_default_sandbox(Some(sandbox));
                    sandboxed = true;
                }
                Err(why) => {
                    eprintln!("rux: {why}");
                    return ExitCode::from(2);
                }
            },
            "--route" => match rest.next() {
                Some(value) => route = Some(value.clone()),
                None => {
                    eprintln!("rux: `--route` needs a path, like `--route /settings`");
                    return ExitCode::from(2);
                }
            },
            "--preview" => match rest.next() {
                Some(value) => match rux_shell::DeviceProfile::by_name(value) {
                    Some(profile) => preview = Some(profile),
                    None => {
                        eprintln!(
                            "rux: there is no device profile called `{value}`\n\nTry one of:\n{}",
                            rux_shell::DeviceProfile::names_with_descriptions()
                        );
                        return ExitCode::from(2);
                    }
                },
                None => {
                    eprintln!(
                        "rux: `--preview` needs a device\n\nTry one of:\n{}",
                        rux_shell::DeviceProfile::names_with_descriptions()
                    );
                    return ExitCode::from(2);
                }
            },
            flag => {
                eprintln!("rux: unknown option `{flag}`\n\n{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    if let Some(profile) = preview {
        // Said out loud, because the window is about to open at a size nobody
        // asked for and `env(safe-area-inset-*)` is about to answer something
        // no desktop ever does. Both read as the app misbehaving if the reason
        // is not on the screen the command was typed into.
        eprintln!(
            "rux: previewing as `{}`, {} by {} at {}x, safe area {}/{}/{}/{}",
            profile.name,
            profile.width as i32,
            profile.height as i32,
            profile.density,
            profile.safe_area.top,
            profile.safe_area.right,
            profile.safe_area.bottom,
            profile.safe_area.left,
        );
    }
    // The window a build of this project opens, so `rux run` and `rux build`
    // agree on it. A bare file with no rux.toml above it keeps today's window.
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let manifest = match manifest::Manifest::find(dir) {
        Ok(m) => Some(m),
        Err(e) if dir.ancestors().any(|d| d.join(manifest::MANIFEST).is_file()) => {
            eprintln!("rux: {e}");
            return ExitCode::from(2);
        }
        Err(_) => None,
    };
    // Before the window, because a `<style src>` naming a file that `before`
    // writes is a load failure until it has run once. Before the watchers too,
    // so the two are not writing the same file at once.
    if let Some(m) = &manifest {
        if let Err(e) = commands::run_before(&m.build_before, &m.root) {
            eprintln!("rux: {e}");
            return ExitCode::from(1);
        }
    }
    // Held until the window closes; dropping it stops the commands.
    let _watching = match &manifest {
        Some(m) => match commands::start_watch(&m.dev_watch, &m.root) {
            Ok(watching) => Some(watching),
            Err(e) => {
                eprintln!("rux: {e}");
                return ExitCode::from(2);
            }
        },
        None => None,
    };
    // An app with Rust of its own runs as a build of itself, since the Rust
    // has to be compiled in; its documents still hot reload from disk.
    if let Some(native) = native::find_above(&path) {
        if sandboxed {
            eprintln!(
                "rux: `--sandbox` cannot run an app with Rust of its own: that code is compiled in and \
                 has full trust, so there is nothing to sandbox"
            );
            return ExitCode::from(2);
        }
        return native::run(&path, &native, route.as_deref(), preview.map(|p| p.name));
    }
    let window = match &manifest {
        Some(m) => {
            // Where `settings.set` keeps this app's values.
            rux_shell::set_app_id(&m.id);
            rux_shell::set_app_name(&m.name);
            let entries: Vec<_> = m
                .permissions
                .entries
                .iter()
                .map(|e| (e.name.as_str(), e.why.as_str(), e.background, e.approximate))
                .collect();
            let android: Vec<&str> = m.permissions.android.iter().map(String::as_str).collect();
            rux_shell::set_permissions(&entries, &android);
            let channels: Vec<_> =
                m.channels.iter().map(|c| (c.id.as_str(), c.name.as_str(), c.importance.word())).collect();
            rux_shell::set_channels(&channels);
            let (types, keep_awake) = match &m.background {
                Some(b) => (b.types.iter().map(String::as_str).collect::<Vec<_>>(), b.keep_awake),
                None => (Vec::new(), false),
            };
            rux_shell::set_background(&types, keep_awake);
            m.window_settings()
        }
        None => rux_shell::WindowSettings::default(),
    };
    rux_shell::run_windowed(path, route, preview, window);
    ExitCode::SUCCESS
}

/// `--sandbox`, or `--sandbox=clipboard,files`: the terms a document is opened on
/// when it is not the app's own, with the grants it names.
fn sandbox_from_flag(flag: &str) -> Result<rux_runtime::Sandbox, String> {
    let mut sandbox = rux_runtime::Sandbox::new();
    let Some(list) = flag.strip_prefix("--sandbox=") else { return Ok(sandbox) };
    if list.is_empty() {
        return Err("`--sandbox=` needs the names to grant after the `=`, like `--sandbox=clipboard,files`; \
                    leave the `=` off to grant nothing".to_string());
    }
    for name in list.split(',') {
        if let Err(why) = rux_runtime::Sandbox::check(name) {
            return Err(format!("`--sandbox` cannot grant `{name}`: {why}"));
        }
        sandbox = sandbox.grant(name);
    }
    Ok(sandbox)
}

fn check(args: &[String]) -> i32 {
    let mut options = check::Options { paths: Vec::new(), json: false, types: false, deny_warnings: false, native: false };
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--deny-warnings" => options.deny_warnings = true,
            "--types" => options.types = true,
            "--native" => options.native = true,
            flag if flag == "--sandbox" || flag.starts_with("--sandbox=") => match sandbox_from_flag(flag) {
                Ok(sandbox) => rux_runtime::set_default_sandbox(Some(sandbox)),
                Err(why) => {
                    eprintln!("rux: {why}");
                    return 2;
                }
            },
            "--format" => match rest.next().map(String::as_str) {
                Some("json") => options.json = true,
                Some("text") => options.json = false,
                Some(other) => {
                    eprintln!("rux: unknown format `{other}` (expected `text` or `json`)");
                    return 2;
                }
                None => {
                    eprintln!("rux: `--format` needs a value (`text` or `json`)");
                    return 2;
                }
            },
            "-h" | "--help" => {
                print!("{USAGE}");
                return 0;
            }
            flag if flag.starts_with('-') => {
                eprintln!("rux: unknown option `{flag}`\n\n{USAGE}");
                return 2;
            }
            path => options.paths.push(PathBuf::from(path)),
        }
    }
    if options.types && !options.json {
        eprintln!("rux: `--types` is for an editor, so it needs `--format json`");
        return 2;
    }
    check::run(options)
}

fn format(args: &[String]) -> i32 {
    let mut options = fmt::Options {
        paths: Vec::new(),
        indent: fmt::Indent::default(),
        check: false,
        to_stdout: false,
        stdin: false,
    };
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--check" => options.check = true,
            "--stdout" => options.to_stdout = true,
            // The conventional spelling for "the document is on stdin".
            "-" => options.stdin = true,
            "--indent" => match rest.next() {
                Some(spec) => match fmt::Indent::parse(spec) {
                    Ok(indent) => options.indent = indent,
                    Err(e) => {
                        eprintln!("rux: {e}");
                        return 2;
                    }
                },
                None => {
                    eprintln!("rux: `--indent` needs a value (1 to 16, or `tab`)");
                    return 2;
                }
            },
            "-h" | "--help" => {
                print!("{USAGE}");
                return 0;
            }
            flag if flag.starts_with('-') => {
                eprintln!("rux: unknown option `{flag}`\n\n{USAGE}");
                return 2;
            }
            path => options.paths.push(PathBuf::from(path)),
        }
    }
    if options.stdin && !options.paths.is_empty() {
        eprintln!("rux: `-` reads one document from stdin, so it takes no paths");
        return 2;
    }
    fmt::run(options)
}
