//! `<canvas :surface>` (Mava's MS-035): the texture each one is drawn into,
//! and the road its picture takes to the screen.
//!
//! **The same road as a `<video>`'s picture** (`crate::video`): one texture
//! per element in each window, registered with vello, written before the scene
//! that shows it is built, and drawn by the painter as an `<image>` whose
//! `src` is [`rux_layout::CANVAS_FRAME`] and the element's key. So the box
//! clips, scrolls, rounds, fades and layers as an image does. What differs is
//! who writes the texture: the app's own Rust, through
//! `rux_native::gpu::Surface`, on the window's device.
//!
//! **A frame is drawn only when one is wanted** ([`prepare`]): the first, after
//! the box changes size or scale, and after the surface asked for one (it
//! answered `Again`, or `request_frame` was called). **A box out of sight is
//! not drawn**: the painter says which pictures it drew ([`after_scene`]), and
//! one it did not draw keeps what it wants until it is back, then asks for a
//! frame at once.
//!
//! **A texture is per place**: the same surface shown in two windows has two,
//! each with its own `target` number, which the surface is told to forget when
//! the place goes ([`rux_native::gpu::Draw::released`]).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
// `web_time` is `std`'s clock everywhere but the browser, where `Instant` panics.
use web_time::{Duration, Instant};

use rux_layout::Paint;
use rux_runtime::native::gpu::{Frame, Surface};
use rux_runtime::native::Handle;
use vello::wgpu;

/// What one canvas holds in one window.
struct Entry {
    surface: Arc<Surface>,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    image: vello::peniko::ImageData,
    /// Physical pixels.
    size: (u32, u32),
    scale: f64,
    /// Told to the surface in each frame, and to `released` when this goes.
    target: u64,
    /// The painter drew it in the last scene.
    shown: bool,
    /// A frame was wanted while it was out of sight.
    dirty: bool,
    /// Since when it has been missing from the layout: scrolled out of sight
    /// keeps its texture, so scrolling back is not a remake, but one that
    /// stays missing is taken to have left the page.
    missing_since: Option<Instant>,
}

/// How long a canvas may be missing from the layout before its texture is let
/// go. Wall time, not frames: another canvas animating at 60 a second must not
/// age a still one out in two seconds.
const ABSENT_FOR: Duration = Duration::from_secs(30);

thread_local! {
    /// Window, then the element's key.
    static ON_GPU: RefCell<HashMap<(u64, String), Entry>> = RefCell::new(HashMap::new());
}

static NEXT_TARGET: AtomicU64 = AtomicU64::new(1);

/// Seconds since the first frame any canvas was drawn, the same for every
/// surface in a frame.
fn seconds() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

fn src_of(key: &str) -> String {
    format!("{}{key}", rux_layout::CANVAS_FRAME)
}

/// The physical size of a box of `width` by `height` CSS pixels, at least 1
/// and no more than the device holds.
fn physical(width: f32, height: f32, scale: f64, max: u32) -> (u32, u32) {
    let side = |v: f32| ((f64::from(v) * scale).ceil() as u32).clamp(1, max.max(1));
    (side(width), side(height))
}

/// Before a frame is drawn: for each canvas on the page and in sight, draw it
/// if a frame is wanted, and tell the painter what to show. `canvases` is what
/// the document says each key names; `paints` is the layout, which says where
/// each is. One no longer on the page lets its texture go.
#[allow(clippy::too_many_arguments)]
pub(crate) fn prepare(
    window: u64,
    canvases: &[(String, Handle)],
    paints: &[Paint],
    scale: f64,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    renderer: &mut vello::Renderer,
    images: &mut rux_paint::ImageCache,
) {
    // A page with no canvas, and none left to let go, pays nothing: this runs
    // every frame of every window.
    if canvases.is_empty() && !ON_GPU.with(|on| on.borrow().keys().any(|(w, _)| *w == window)) {
        return;
    }
    let mut boxes: HashMap<&str, (f32, f32)> = HashMap::new();
    for p in paints {
        if let Paint::Image(i) = p {
            if let Some(key) = i.content.src.strip_prefix(rux_layout::CANVAS_FRAME) {
                boxes.insert(key, (i.width, i.height));
            }
        }
    }
    let surfaces: HashMap<&str, Arc<Surface>> =
        canvases.iter().filter_map(|(k, h)| Some((k.as_str(), h.get::<Surface>()?))).collect();
    let max = device.limits().max_texture_dimension_2d;
    ON_GPU.with(|on| {
        let mut on = on.borrow_mut();
        // What left the page, or now names another surface, goes. A canvas the
        // document still names but the layout does not show is out of sight:
        // it keeps its texture for a while, and any frame it asks for waits.
        for ((w, key), e) in on.iter_mut() {
            if *w != window {
                continue;
            }
            if boxes.contains_key(key.as_str()) {
                e.missing_since = None;
            } else {
                e.missing_since.get_or_insert_with(Instant::now);
                e.dirty |= e.surface.wants_frame();
            }
        }
        let gone: Vec<(u64, String)> = on
            .iter()
            .filter(|((w, key), e)| {
                *w == window
                    && (e.missing_since.is_some_and(|t| t.elapsed() >= ABSENT_FOR)
                        || !surfaces.get(key.as_str()).is_some_and(|s| s.same(&e.surface)))
            })
            .map(|(k, _)| k.clone())
            .collect();
        for k in gone {
            if let Some(e) = on.remove(&k) {
                renderer.unregister_texture(e.image);
                images.set_frame(&src_of(&k.1), None);
                e.surface.release(e.target);
            }
        }
        for (key, _) in canvases {
            let (Some(&(bw, bh)), Some(surface)) = (boxes.get(key.as_str()), surfaces.get(key.as_str())) else {
                continue;
            };
            let size = physical(bw, bh, scale, max);
            let k = (window, key.clone());
            let fresh = !on.contains_key(&k);
            let changed = on.get(&k).is_some_and(|e| e.size != size || e.scale != scale);
            let wanted = fresh || changed || surface.wants_frame() || on.get(&k).is_some_and(|e| e.dirty);
            if !wanted {
                continue;
            }
            // Out of sight: kept for when it is back.
            if !fresh && on.get(&k).is_some_and(|e| !e.shown) {
                if let Some(e) = on.get_mut(&k) {
                    e.dirty = true;
                }
                continue;
            }
            if fresh || changed {
                if let Some(old) = on.remove(&k) {
                    renderer.unregister_texture(old.image);
                    old.surface.release(old.target);
                }
                let texture = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("rux: canvas"),
                    size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[wgpu::TextureFormat::Rgba8UnormSrgb],
                });
                let view = texture.create_view(&wgpu::TextureViewDescriptor {
                    format: Some(wgpu::TextureFormat::Rgba8UnormSrgb),
                    ..Default::default()
                });
                let image = renderer.register_texture(texture.clone());
                on.insert(
                    k.clone(),
                    Entry {
                        surface: Arc::clone(surface),
                        texture,
                        view,
                        image,
                        size,
                        scale,
                        target: NEXT_TARGET.fetch_add(1, Ordering::Relaxed),
                        shown: true,
                        dirty: false,
                        missing_since: None,
                    },
                );
            }
            let Some(e) = on.get_mut(&k) else { continue };
            let frame = Frame {
                device,
                queue,
                texture: &e.texture,
                view: &e.view,
                width: e.size.0,
                height: e.size.1,
                scale,
                time: seconds(),
                target: e.target,
            };
            if let Err(why) = e.surface.run(&frame) {
                rux_script_warn(format!("a `<canvas>`'s drawing panicked, and it draws no more: {why}"));
            }
            e.dirty = false;
            renderer.mark_override_image_dirty(&e.image);
            images.set_frame(&src_of(key), Some(vello::peniko::ImageBrush::new(e.image.clone())));
        }
    });
}

fn rux_script_warn(message: String) {
    rux_runtime::warn_script(message);
}

/// After a frame's scene is built: each canvas learns whether the painter drew
/// it (`drawn` is [`rux_paint::ImageCache::take_frames_drawn`]). True when
/// another frame is wanted at once: one still drawing, or one that came into
/// sight with a frame owed.
pub(crate) fn after_scene(window: u64, drawn: &HashSet<String>) -> bool {
    let mut more = false;
    ON_GPU.with(|on| {
        for ((w, key), e) in on.borrow_mut().iter_mut() {
            if *w != window {
                continue;
            }
            let shown = drawn.contains(&src_of(key));
            let was = std::mem::replace(&mut e.shown, shown);
            if shown && ((!was && e.dirty) || e.surface.wants_frame()) {
                more = true;
            }
        }
    });
    more
}

/// A window is gone: every canvas it held lets go of its place.
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
pub(crate) fn window_gone(window: u64) {
    ON_GPU.with(|on| {
        let mut on = on.borrow_mut();
        let keys: Vec<(u64, String)> = on.keys().filter(|(w, _)| *w == window).cloned().collect();
        for k in keys {
            if let Some(e) = on.remove(&k) {
                e.surface.release(e.target);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::physical;

    #[test]
    fn the_texture_is_the_box_in_physical_pixels_within_what_the_device_holds() {
        assert_eq!(physical(300.0, 150.0, 1.0, 8192), (300, 150));
        assert_eq!(physical(300.0, 150.0, 1.5, 8192), (450, 225));
        // A fraction rounds up, so the box is never short of a pixel.
        assert_eq!(physical(100.3, 50.0, 1.0, 8192), (101, 50));
        // Nothing is nothing: at least one pixel, so a texture can be made.
        assert_eq!(physical(0.0, 0.0, 2.0, 8192), (1, 1));
        assert_eq!(physical(20_000.0, 10.0, 1.0, 8192), (8192, 10));
    }
}
