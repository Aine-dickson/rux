//! A list whose rows carry new long strings every frame (a chart's curves, a stream of pictures) must not grow the
//! process: what the rows held a frame ago is gone once the next frame is drawn. Found by streaming 100 curves of 200
//! points at 30 frames a second into a Rux app, which grew about 10 MB a second without end.
//!
//! The live heap is counted by a global allocator, so the test needs no window and no GPU.

use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicIsize, Ordering},
};

use rux_runtime::Document;

struct Counting;
static LIVE: AtomicIsize = AtomicIsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        LIVE.fetch_add(l.size() as isize, Ordering::Relaxed);
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size() as isize, Ordering::Relaxed);
        System.dealloc(p, l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        LIVE.fetch_add(new as isize - l.size() as isize, Ordering::Relaxed);
        System.realloc(p, l, new)
    }
}

#[global_allocator]
static A: Counting = Counting;

/// One frame, written by the document's own script: the handler's text never changes, so nothing here can be a cache of
/// handler source. Every `d` differs from the last frame's.
fn frame_script(curves: usize, points: usize) -> String {
    format!(
        "tick += 1; let out = []; let c = 0;          while c < {curves} {{ let d = \"M 0 0\"; let i = 0;            while i < {points} {{ d = d + \" L \" + (i * 3) + \" \" + (100 + Math.sin(i * 0.05 + tick * 0.07 + c * 0.3) * 60).toFixed(1); i += 1; }}            out.push(#{{ id: c, d: d }}); c += 1; }}          rows = out;"
    )
}

/// Live bytes added per frame between frame 100 and frame 300, for a document of this shape.
fn growth_per_frame(template: &str, curves: usize, points: usize) -> f64 {
    let source = format!(
        "<template><screen>{template}</screen></template>
<script>
let tick = signal(0); let rows = signal([#{{ id: 0, d: \"M 0 0 L 1 1\" }}]);
</script>"
    );
    let mut d = Document::from_source(&source).expect("loads");
    let script = frame_script(curves, points);
    let mut at_100 = 0;
    for frame in 0..300 {
        assert!(d.apply_handler(&script));
        if frame == 100 {
            at_100 = LIVE.load(Ordering::Relaxed);
        }
    }
    (LIVE.load(Ordering::Relaxed) - at_100) as f64 / 200.0
}

#[test]
fn rows_with_new_strings_every_frame_do_not_grow_the_process() {
    let shapes = [
        ("20 path rows", r#"<view><path r-for="c in rows" r-key="c.id" class="p" :d="c.d" /></view>"#, 20, 100),
        ("20 text rows", r#"<view><text r-for="c in rows" r-key="c.id">{{ c.d }}</text></view>"#, 20, 100),
        ("20 unkeyed text rows", r#"<view><text r-for="c in rows">{{ c.d }}</text></view>"#, 20, 100),
        ("20 keyed rows that read only the id", r#"<view><text r-for="c in rows" r-key="c.id">{{ c.id }}</text></view>"#, 20, 100),
        ("20 keyed rows that read the length", r#"<view><text r-for="c in rows" r-key="c.id">{{ c.d.length }}</text></view>"#, 20, 100),
        ("1 path", r#"<view><path class="p" :d="rows[0].d" /></view>"#, 1, 2000),
    ];
    let mut report = Vec::new();
    for (name, template, curves, points) in shapes {
        let per_frame = growth_per_frame(template, curves, points);
        report.push(format!("{name}: {per_frame:.0} bytes a frame"));
    }
    eprintln!("{}", report.join("\n"));
    // 20 curves of 100 points is about 27 KB of path data a frame; keeping any of it would show as tens of KB a frame.
    for line in &report {
        let bytes: f64 = line.rsplit(": ").next().unwrap().split(' ').next().unwrap().parse().unwrap();
        assert!(bytes < 2048.0, "{line}");
    }
}

