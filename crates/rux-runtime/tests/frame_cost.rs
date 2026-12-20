//! What one frame costs on a busy editor screen, phase by phase, measured
//! outside the window. Ignored by default; run it in release:
//!
//! `RUX_PROFILE=1 cargo test -p rux-runtime --release --test frame_cost -- --ignored --nocapture --test-threads 1`
//!
//! The screen (`tests/frame_cost/app.rux`) is shaped like an authoring tool:
//! a toolbar, an outline of rows that are components, a stage of positioned
//! elements that are components, an inspector, and a timeline dock with a
//! playhead. Each case changes one thing a frame, from a 16 ms timer, the way
//! a person or an animation would, and the frame is then laid out and drawn
//! into a Vello scene with the real text engine, as the shell does. The GPU's
//! part (Vello's render and present) is not in these figures.

use std::time::Instant;

const APP: &str = include_str!("frame_cost/app.rux");
const ROW: &str = include_str!("frame_cost/components/outline_row.rux");
const ITEM: &str = include_str!("frame_cost/components/stage_item.rux");

struct Size {
    nodes: usize,
    items: usize,
    tracks: usize,
}

const MAVA: Size = Size { nodes: 200, items: 60, tracks: 24 };

fn load(size: &Size, action: &str) -> rux_runtime::Document {
    let dir = std::env::temp_dir().join(format!("rux-frame-cost-{}-{}", std::process::id(), next()));
    write_app(&dir, size, action);
    rux_runtime::Document::load(dir.join("app.rux")).expect("load")
}

/// The editor screen with `action` on its 16 ms timer, written to `dir`.
fn write_app(dir: &std::path::Path, size: &Size, action: &str) {
    std::fs::create_dir_all(dir.join("components")).unwrap();
    let app = APP
        .replace("ACTION", action)
        .replace("NODES", &size.nodes.to_string())
        .replace("ITEMS", &size.items.to_string())
        .replace("TRACKS", &size.tracks.to_string());
    std::fs::write(dir.join("app.rux"), app).unwrap();
    std::fs::write(dir.join("components/outline_row.rux"), ROW).unwrap();
    std::fs::write(dir.join("components/stage_item.rux"), ITEM).unwrap();
}

/// Each case as an app of its own, to run in a window with `rux run` and
/// `RUX_PROFILE=1`, where the GPU's part is measured too. Written to
/// `RUX_CASES_DIR`, or `target/editor-cases`:
///
/// `cargo test -p rux-runtime --release --test frame_cost write_editor_cases -- --ignored`
#[test]
#[ignore]
fn write_editor_cases() {
    let root = std::env::var("RUX_CASES_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/editor-cases"));
    let cases = [
        ("type", "frame++; title = `Lesson ${frame}`;"),
        ("playhead", "time = (time + 3) % 600;"),
        ("select", "selected = (selected + 1) % ITEMS;"),
        ("tool", "frame++; if frame % 2 == 0 { tool = \"text\"; } else { tool = \"select\"; }"),
        ("drag", "frame++; let es = items; es[0] = { id: 0, label: `element 0`, x: frame % 800, y: 40 }; items = es;"),
        // Nothing on the timer: scroll the outline and move the pointer by hand.
        ("still", ""),
    ];
    for (name, action) in cases {
        write_app(&root.join(name), &MAVA, action);
    }
    eprintln!("wrote {} cases to {}", cases.len(), root.display());
}

fn next() -> u32 {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

fn count(n: &rux_layout::Node) -> usize {
    1 + n.children.iter().map(count).sum::<usize>()
}

/// Median and 90th percentile, in microseconds, of the frames after warm-up.
fn stats(v: &[f64]) -> (f64, f64) {
    let mut s: Vec<f64> = v[20..].to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    (s[s.len() / 2], s[s.len() * 9 / 10])
}

/// What a case does besides its script: nothing, scroll the outline, or move
/// the pointer down it.
#[derive(Clone, Copy, PartialEq)]
enum Also {
    Nothing,
    Scroll,
    Hover,
}

fn run(label: &str, size: &Size, action: &str, also: Also) {
    // `RUX_CASE` runs only the cases whose label holds it.
    if std::env::var("RUX_CASE").is_ok_and(|c| !label.contains(&c)) {
        return;
    }
    let mut doc = load(size, action);
    let mut text = rux_text::TextEngine::new();
    let mut images = rux_paint::ImageCache::new();
    let mut kept = rux_paint::SceneCache::new();
    let mut layout = rux_layout::LayoutState::new();
    let (w, h) = (1440.0, 900.0);
    // `RUX_FRAMES` for fewer, under a profiler; at least 30.
    let frames = std::env::var("RUX_FRAMES").ok().and_then(|f| f.parse().ok()).unwrap_or(120usize).max(30);
    let (mut script, mut lay, mut scene) = (Vec::new(), Vec::new(), Vec::new());
    let mut spent = [0u64; rux_script::profile::PHASES];
    let mut offsets: Vec<rux_layout::Offset> = Vec::new();
    let mut now = 0.0;
    let mut paints = 0;
    // The first frame, before any timer, as the window's first paint.
    let _ = layout.lay_out_revision(&doc.root, doc.root.revision(), w, h, &offsets, &mut rux_paint::EngineMeasure(&mut text));
    let _ = rux_script::profile::take();
    for f in 0..frames {
        now += 16.0;
        let t = Instant::now();
        if also == Also::Hover {
            // The pointer over the next outline row, a `:hover` in a component.
            let hovered = Some(vec![1, 0, f % 20]);
            doc.set_interaction(rux_runtime::InteractionState { hovered, ..Default::default() });
        }
        doc.fire_timers(now);
        script.push(t.elapsed().as_secs_f64() * 1e6);
        if also == Also::Scroll {
            // The outline scrolled a little each frame, nothing else moving.
            if offsets.is_empty() {
                offsets.push(rux_layout::Offset::default());
            }
            offsets[0].y = (f % 60) as f32 * 4.0;
        }
        let t = Instant::now();
        // What the document changed since the last layout, as the shell
        // hands it over: the boxes nothing touched are not built again.
        let touched = layout.laid_out_revision().and_then(|r| Some((r, doc.root.touched_since(r)?)));
        let out = layout.lay_out_touched(&doc.root, doc.root.revision(), touched, w, h, &offsets, &mut rux_paint::EngineMeasure(&mut text));
        lay.push(t.elapsed().as_secs_f64() * 1e6);
        if offsets.len() < out.scrolls.len() {
            offsets.resize(out.scrolls.len(), rux_layout::Offset::default());
        }
        paints = out.paints.len();
        let t = Instant::now();
        let s = rux_paint::build_scene_within_kept(&out.paints, &mut text, &mut images, false, (w, h), &mut kept);
        scene.push(t.elapsed().as_secs_f64() * 1e6);
        std::hint::black_box(s);
        let taken = rux_script::profile::take();
        if f >= 20 {
            for (i, n) in taken.spent.iter().enumerate() {
                spent[i] += n;
            }
        }
    }
    let (rows, comps) = (doc.row_reuse(), doc.component_reuse());
    let (sm, s9) = stats(&script);
    let (lm, l9) = stats(&lay);
    let (cm, c9) = stats(&scene);
    eprintln!(
        "{label:<34} nodes {:>5} paints {:>5} | script+tree {sm:>7.0} us (p90 {s9:>6.0}) | layout {lm:>6.0} (p90 {l9:>6.0}) | scene {cm:>6.0} (p90 {c9:>6.0}) | total {:>6.0} us",
        count(&doc.root),
        paints,
        sm + lm + cm,
    );
    if rux_script::profile::active() {
        let per = (frames - 20) as f64 * 1000.0;
        let line: Vec<String> = rux_script::profile::NAMES
            .iter()
            .zip(spent.iter())
            .filter(|(_, n)| **n > 0)
            .map(|(name, n)| format!("{name} {:.0}", *n as f64 / per))
            .collect();
        eprintln!("{:<34} per frame, us: {}", "", line.join(", "));
    }
    eprintln!(
        "{:<34} last build reused rows {}/{}, instances {}/{}; built alone: whole builds {}, styled {}, instances {}, hover {}; scene runs kept {}/{}",
        "", rows.0, rows.0 + rows.1, comps.0, comps.0 + comps.1,
        doc.splice_builds(), doc.styled_built_alone(), doc.components_built_alone(), doc.restyled_alone(),
        kept.last_frame().0, kept.last_frame().0 + kept.last_frame().1,
    );
}

/// Every case on the editor screen. The script's own timer does the work.
#[test]
#[ignore]
fn editor_frame_cost() {
    eprintln!();
    // A text the inspector and the toolbar both show, typed into: the cheap
    // road, a binding patched in place.
    run("type into the title", &MAVA, "frame++; title = `Lesson ${frame}`;", Also::Nothing);
    // An animation: the timeline's playhead, one `:style` moving.
    run("move the playhead", &MAVA, "time = (time + 3) % 600;", Also::Nothing);
    // A pick: every outline row and stage element reads `selected` as a prop.
    run("select the next element", &MAVA, "selected = (selected + 1) % ITEMS;", Also::Nothing);
    // The toolbar's tool, one `:class` in an eight-row list.
    run("switch the tool", &MAVA, "frame++; if frame % 2 == 0 { tool = \"text\"; } else { tool = \"select\"; }", Also::Nothing);
    // A stage element dragged: one row of a keyed list changes.
    run(
        "drag one element",
        &MAVA,
        "frame++; let es = items; es[0] = { id: 0, label: `element 0`, x: frame % 800, y: 40 }; items = es;",
        Also::Nothing,
    );
    // Nothing changes but where the outline is scrolled to.
    run("scroll the outline", &MAVA, "", Also::Scroll);
    // The pointer moving down the outline: a `:hover` rule on each row.
    run("hover the outline", &MAVA, "", Also::Hover);
}

/// The same moves on a screen twice and four times the size, to see how the
/// cost grows with what is on screen rather than with what changed.
#[test]
#[ignore]
fn editor_frame_cost_scaling() {
    eprintln!();
    for k in [1usize, 2, 4] {
        let size = Size { nodes: MAVA.nodes * k, items: MAVA.items * k, tracks: MAVA.tracks * k };
        run(&format!("x{k} move the playhead"), &size, "time = (time + 3) % 600;", Also::Nothing);
        run(&format!("x{k} type into the title"), &size, "frame++; title = `Lesson ${frame}`;", Also::Nothing);
    }
}
