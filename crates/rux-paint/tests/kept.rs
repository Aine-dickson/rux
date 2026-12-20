//! A scene kept from the frame before: what the next frame takes from it and
//! what it draws again.

use rux_layout::*;
use rux_paint::{build_scene_within, build_scene_within_kept, ImageCache, SceneCache};
use rux_text::TextEngine;

fn rect(i: usize, r: f32) -> Paint {
    Paint::Rect(PaintRect {
        x: (i % 20) as f32 * 12.0,
        y: (i / 20) as f32 * 12.0,
        width: 10.0,
        height: 10.0,
        background: Some(Background::Color(Rgba::new(r, 0.0, 0.0, 1.0))),
        radius: [0.0; 4],
        radius_y: None,
        border: Sides::default(),
        border_color: None,
    })
}

fn screen() -> Vec<Paint> {
    (0..100).map(|i| rect(i, 0.5)).collect()
}

const VIEW: (f32, f32) = (400.0, 300.0);

/// The same paints twice: the second frame draws nothing again, and its
/// scene is the first one's.
#[test]
fn the_same_paints_take_every_run() {
    let (mut text, mut images, mut kept) = (TextEngine::new(), ImageCache::new(), SceneCache::new());
    let items = screen();
    let first = build_scene_within_kept(&items, &mut text, &mut images, false, VIEW, &mut kept);
    assert_eq!(kept.last_frame(), (0, 7), "100 paints are seven runs, all drawn the first time");
    let second = build_scene_within_kept(&items, &mut text, &mut images, false, VIEW, &mut kept);
    if !cfg!(debug_assertions) {
        assert_eq!(kept.last_frame(), (7, 0));
    } else {
        // A debug build draws a kept run as well, to compare the two.
        assert_eq!(kept.last_frame().0, 7);
    }
    assert_eq!(first.encoding().draw_tags.len(), second.encoding().draw_tags.len());
    assert_eq!(first.encoding().path_data, second.encoding().path_data);
}

/// One paint changed: its run is drawn again, and the scene draws the new
/// colour, as one drawn from nothing does.
#[test]
fn a_changed_paint_draws_only_its_run_again() {
    let (mut text, mut images, mut kept) = (TextEngine::new(), ImageCache::new(), SceneCache::new());
    let mut items = screen();
    build_scene_within_kept(&items, &mut text, &mut images, false, VIEW, &mut kept);
    items[40] = rect(40, 0.9);
    let scene = build_scene_within_kept(&items, &mut text, &mut images, false, VIEW, &mut kept);
    let drawn = kept.last_frame().1;
    if !cfg!(debug_assertions) {
        assert_eq!(kept.last_frame(), (6, 1));
    } else {
        assert_eq!(drawn, 1);
    }
    let fresh = build_scene_within(&items, &mut text, &mut images, false, VIEW);
    assert_eq!(scene.encoding().draw_data, fresh.encoding().draw_data, "the same colours in the same order");
}

/// A run with an image in it reads the image cache, so it is always drawn.
#[test]
fn a_run_with_an_image_is_always_drawn() {
    let (mut text, mut images, mut kept) = (TextEngine::new(), ImageCache::new(), SceneCache::new());
    let mut items = screen();
    items[3] = Paint::Image(PaintImage {
        x: 0.0,
        y: 0.0,
        width: 10.0,
        height: 10.0,
        content: ImageContent::new("missing.png".into()),
    });
    build_scene_within_kept(&items, &mut text, &mut images, false, VIEW, &mut kept);
    build_scene_within_kept(&items, &mut text, &mut images, false, VIEW, &mut kept);
    assert_eq!(kept.last_frame().1, 1, "the first run, which holds the image");
}

/// A font registered between two frames may change how any text comes out,
/// so every run is drawn again.
#[test]
fn a_new_font_draws_everything_again() {
    let (mut text, mut images, mut kept) = (TextEngine::new(), ImageCache::new(), SceneCache::new());
    let items = screen();
    build_scene_within_kept(&items, &mut text, &mut images, false, VIEW, &mut kept);
    let font = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../rux-shell/assets/Inter-Variable.ttf")).unwrap();
    assert!(text.register_font(font));
    build_scene_within_kept(&items, &mut text, &mut images, false, VIEW, &mut kept);
    assert_eq!(kept.last_frame(), (0, 7));
}

/// A transform open across a kept run is replayed: what follows the run is
/// drawn under the same transform as when the run is drawn.
#[test]
fn a_transform_opened_in_a_kept_run_carries_on_after_it() {
    let (mut text, mut images, mut kept) = (TextEngine::new(), ImageCache::new(), SceneCache::new());
    let mut items = screen();
    items[10] = Paint::PushTransform([1.0, 0.0, 0.0, 1.0, 50.0, 0.0]);
    items[30] = Paint::PopTransform;
    build_scene_within_kept(&items, &mut text, &mut images, false, VIEW, &mut kept);
    items[20] = rect(20, 0.9);
    let scene = build_scene_within_kept(&items, &mut text, &mut images, false, VIEW, &mut kept);
    let fresh = build_scene_within(&items, &mut text, &mut images, false, VIEW);
    let moved = |s: &vello::Scene| s.encoding().transforms.iter().any(|t| t.translation[0] == 50.0);
    assert!(moved(&scene) && moved(&fresh), "the second run is drawn moved");
}

#[test]
fn a_layer_spanning_runs_keeps_its_context() {
    let layers = [
        (
            "clip",
            Paint::PushClip {
                x: 0.0,
                y: 0.0,
                width: VIEW.0,
                height: VIEW.1,
                radius: [0.0; 4],
                radius_y: None,
            },
            Paint::PopClip,
        ),
        (
            "opacity",
            Paint::PushOpacity {
                alpha: 0.5,
                blend: BlendMode::Normal,
                width: VIEW.0,
                height: VIEW.1,
            },
            Paint::PopOpacity,
        ),
    ];

    for (name, push, pop) in layers {
        let (mut text, mut images, mut kept) =
            (TextEngine::new(), ImageCache::new(), SceneCache::new());
        let mut items = screen();
        items[0] = push;
        items[33] = pop;

        for frame in 0..2 {
            let scene =
                build_scene_within_kept(&items, &mut text, &mut images, false, VIEW, &mut kept);
            let fresh = build_scene_within(&items, &mut text, &mut images, false, VIEW);
            if frame == 1 {
                assert!(
                    kept.last_frame().0 > 0,
                    "{name} layer boundary must not disable later balanced runs"
                );
            }
            assert!(
                scene.encoding().draw_tags == fresh.encoding().draw_tags,
                "{name} layer tags must match an unsplit scene"
            );
            assert_eq!(
                scene.encoding().draw_data,
                fresh.encoding().draw_data,
                "{name} layer data must match an unsplit scene"
            );
        }
    }
}

#[test]
fn balanced_layer_runs_are_still_cached() {
    let (mut text, mut images, mut kept) =
        (TextEngine::new(), ImageCache::new(), SceneCache::new());
    let mut items = screen();
    items[0] = Paint::PushClip {
        x: 0.0,
        y: 0.0,
        width: VIEW.0,
        height: VIEW.1,
        radius: [0.0; 4],
        radius_y: None,
    };
    items[2] = Paint::PopClip;
    items[3] = Paint::PushOpacity {
        alpha: 0.5,
        blend: BlendMode::Normal,
        width: VIEW.0,
        height: VIEW.1,
    };
    items[5] = Paint::PopOpacity;

    build_scene_within_kept(&items, &mut text, &mut images, false, VIEW, &mut kept);
    let scene = build_scene_within_kept(&items, &mut text, &mut images, false, VIEW, &mut kept);
    if !cfg!(debug_assertions) {
        assert_eq!(kept.last_frame(), (7, 0));
    } else {
        assert_eq!(kept.last_frame().0, 7);
    }
    let fresh = build_scene_within(&items, &mut text, &mut images, false, VIEW);
    assert!(scene.encoding().draw_tags == fresh.encoding().draw_tags);
    assert!(scene.encoding().draw_data == fresh.encoding().draw_data);
}
