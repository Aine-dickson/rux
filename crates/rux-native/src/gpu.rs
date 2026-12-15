//! Pixels the app's own Rust draws on Rux's GPU device, shown by a
//! `<canvas :surface="…">` (Mava's MS-035).
//!
//! An export builds a [`Surface`] from something that is [`Draw`], and
//! returns it to script, which gives it to the element. Rux makes the texture
//! for each place the element is shown, hands the device, the queue and the
//! texture to [`Draw::draw`] before the frame that shows it, and composes the
//! result as it composes a `<video>`'s picture, so the box clips, scrolls,
//! rounds and layers like any other.
//!
//! ```ignore
//! use rux::gpu::{Draw, Frame, Next, Surface};
//!
//! struct Spinner { angle: f32 }
//! impl Draw for Spinner {
//!     fn draw(&mut self, f: &Frame) -> Next {
//!         // render into `f.view`, an `Rgba8UnormSrgb` view of `f.width` x `f.height`
//!         self.angle += 0.01;
//!         Next::Again          // `Next::Wait` once nothing moves: no frames are spent
//!     }
//! }
//!
//! #[rux::export]
//! pub fn spinner() -> Surface { Surface::new(Spinner { angle: 0.0 }) }
//! ```
//!
//! **A frame is drawn only when one is wanted**: the first time, after the box
//! changes size or scale, after a [`Next::Again`], and after
//! [`Surface::request_frame`] (callable from any thread). A box out of sight
//! (scrolled away, in a hidden window) is not drawn, and is drawn once more as
//! it comes back.
//!
//! **The texture is `Rgba8Unorm` with an `Rgba8UnormSrgb` view** ([`Frame::view`]),
//! the format SVF's shaders assume. Its alpha is unpremultiplied. Draw into the
//! view, not the texture's own format.
//!
//! **One surface can be shown in several places** (two windows, two elements),
//! each with its own texture, told apart by [`Frame::target`]. Whatever the
//! code keeps per size (a depth buffer) is kept per target and dropped in
//! [`Draw::released`].
//!
//! A panic in `draw` is caught: the surface stops drawing, the console says
//! why once, and the page lives on.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

pub use wgpu;

use crate::{Any, Error, FromRux, FromRuxRef, Handle, IntoRux, Resource};

/// What a frame is drawn into, and the facts that go with it.
pub struct Frame<'a> {
    /// The device the window draws with.
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    /// The target, `Rgba8Unorm`, with `RENDER_ATTACHMENT`, `TEXTURE_BINDING` and
    /// `COPY_SRC`. Draw through [`Frame::view`].
    pub texture: &'a wgpu::Texture,
    /// An `Rgba8UnormSrgb` view of [`Frame::texture`].
    pub view: &'a wgpu::TextureView,
    /// The box's size in physical pixels: its size in CSS pixels times
    /// [`Frame::scale`], at least 1, and no more than the device allows.
    pub width: u32,
    pub height: u32,
    /// Physical pixels to a CSS pixel.
    pub scale: f64,
    /// Seconds since the app started drawing, the same for every surface in a
    /// frame.
    pub time: f64,
    /// Which place this is: one number for each element in each window, the
    /// same from frame to frame until [`Draw::released`].
    pub target: u64,
}

/// What a frame asks to happen next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// Nothing moves: draw again only when something is asked for.
    Wait,
    /// Draw again as soon as the next frame is due.
    Again,
}

/// `Send` where there are threads to send between, and nothing on the web.
///
/// A browser page runs on one thread, and wgpu's WebGPU backend keeps its
/// buffers and textures behind `Rc`, which are not `Send`: a drawing that keeps
/// them between frames could never be named there if the bound stayed (Mava's
/// MS-039). Nobody writes this bound; it is implemented for every type that
/// meets it.
#[cfg(not(target_arch = "wasm32"))]
pub trait MaybeSend: Send {}
#[cfg(not(target_arch = "wasm32"))]
impl<T: Send> MaybeSend for T {}
#[cfg(target_arch = "wasm32")]
pub trait MaybeSend {}
#[cfg(target_arch = "wasm32")]
impl<T> MaybeSend for T {}

/// What draws a [`Surface`]. It must be `Send` everywhere but the web, where a
/// page has one thread and wgpu's handles are not `Send` (see [`MaybeSend`]).
pub trait Draw: MaybeSend + 'static {
    /// Draw one frame into [`Frame::view`]. Everything the texture held is
    /// gone when it is made anew, so clear or fill it.
    fn draw(&mut self, frame: &Frame) -> Next;

    /// The place `target` is gone (the element left the page, its window was
    /// closed, or it changed size and got a new texture): drop what was kept
    /// for it.
    fn released(&mut self, _target: u64) {}
}

struct Inner {
    draw: Mutex<Box<dyn Draw>>,
    /// A frame has been asked for since the last one was drawn.
    asked: AtomicBool,
    /// The last frame said [`Next::Again`].
    again: AtomicBool,
    /// It panicked, and draws no more.
    failed: AtomicBool,
}

// A page on `wasm32-unknown-unknown` is one thread (Rux builds it without
// shared memory), so nothing here is ever reached from two, and a `Draw` that
// is not `Send` is safe to hold. A `Resource` has to be `Send + Sync`, which
// the `Mutex` would no longer give.
#[cfg(target_arch = "wasm32")]
unsafe impl Send for Inner {}
#[cfg(target_arch = "wasm32")]
unsafe impl Sync for Inner {}

/// Something the app draws, shown by `<canvas :surface>`. Cloning gives
/// another handle to the same drawing.
#[derive(Clone)]
pub struct Surface(Arc<Inner>);

impl Resource for Surface {
    const NAME: &'static str = "Surface";
}

impl crate::__private::Named for Surface {
    const NAME: &'static str = "Surface";
}

impl IntoRux for Surface {
    fn into_rux(self) -> Result<Any, Error> {
        Ok(Any::Resource(Handle::new(self)))
    }
}

impl FromRuxRef for Surface {
    type Holder = Arc<Surface>;
    fn hold(v: Any) -> Result<Self::Holder, Error> {
        <Arc<Surface> as FromRux>::from_rux(v)
    }
}

impl Surface {
    pub fn new(draw: impl Draw) -> Surface {
        Surface(Arc::new(Inner {
            draw: Mutex::new(Box::new(draw)),
            asked: AtomicBool::new(true),
            again: AtomicBool::new(false),
            failed: AtomicBool::new(false),
        }))
    }

    /// Ask for one more frame, from any thread: the window wakes and draws it
    /// if the element is in sight.
    pub fn request_frame(&self) {
        self.0.asked.store(true, Ordering::Release);
        wake();
    }

    /// Whether `other` is the same drawing.
    pub fn same(&self, other: &Surface) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// Whether a frame is wanted now, for the shell: the first, one asked for,
    /// or one the last frame said was coming.
    #[doc(hidden)]
    pub fn wants_frame(&self) -> bool {
        !self.0.failed.load(Ordering::Acquire)
            && (self.0.asked.load(Ordering::Acquire) || self.0.again.load(Ordering::Acquire))
    }

    /// Draw a frame, for the shell. A panic is caught and returned once as
    /// text; the surface then draws no more.
    #[doc(hidden)]
    pub fn run(&self, frame: &Frame) -> Result<Next, String> {
        self.run_with(|d| d.draw(frame))
    }

    fn run_with(&self, f: impl FnOnce(&mut dyn Draw) -> Next) -> Result<Next, String> {
        if self.0.failed.load(Ordering::Acquire) {
            return Ok(Next::Wait);
        }
        self.0.asked.store(false, Ordering::Release);
        let next = {
            let mut d = self.draw();
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&mut **d)))
        };
        match next {
            Ok(n) => {
                self.0.again.store(n == Next::Again, Ordering::Release);
                Ok(n)
            }
            Err(p) => {
                self.0.failed.store(true, Ordering::Release);
                self.0.again.store(false, Ordering::Release);
                Err(crate::panic_text(&*p))
            }
        }
    }

    /// The place `target` is gone, for the shell.
    #[doc(hidden)]
    pub fn release(&self, target: u64) {
        let mut d = self.draw();
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| d.released(target)));
    }

    fn draw(&self) -> MutexGuard<'_, Box<dyn Draw>> {
        self.0.draw.lock().unwrap_or_else(|e| e.into_inner())
    }
}

static WAKER: Mutex<Option<Arc<dyn Fn() + Send + Sync>>> = Mutex::new(None);

/// Call `f` when a surface asks for a frame, from whichever thread asked: how
/// a sleeping window learns it has something to draw. The shell installs it.
#[doc(hidden)]
pub fn set_waker(f: impl Fn() + Send + Sync + 'static) {
    *WAKER.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(f));
}

fn wake() {
    let f = WAKER.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(f) = f {
        f();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    /// A drawing that counts, with no GPU behind it: `Frame` holds wgpu
    /// objects, so the bookkeeping is driven through `run_with`, which is what
    /// `run` wraps.
    struct Count {
        released: Arc<AtomicUsize>,
    }

    impl Draw for Count {
        fn draw(&mut self, _: &Frame) -> Next {
            Next::Wait
        }
        fn released(&mut self, _: u64) {
            self.released.fetch_add(1, Ordering::SeqCst);
        }
    }

    /// On the web a drawing that keeps `Rc` handles (as wgpu's WebGPU
    /// backend does) is a `Draw`: this stays a compile error anywhere else.
    #[cfg(target_arch = "wasm32")]
    #[allow(dead_code)]
    fn a_drawing_that_is_not_send_is_one_on_the_web() {
        struct Holds(std::rc::Rc<u8>);
        impl Draw for Holds {
            fn draw(&mut self, _: &Frame) -> Next {
                Next::Wait
            }
        }
        let _ = Surface::new(Holds(std::rc::Rc::new(0)));
    }

    /// A surface, how many frames its drawing was run for, and how many
    /// releases it was told.
    fn counting() -> (Surface, Arc<AtomicUsize>, Arc<AtomicUsize>) {
        let released = Arc::new(AtomicUsize::new(0));
        let s = Surface::new(Count { released: released.clone() });
        (s, Arc::new(AtomicUsize::new(0)), released)
    }

    /// One frame whose draw says `next`, or panics.
    fn drive(s: &Surface, draws: &AtomicUsize, next: Next, panic: bool) -> Result<Next, String> {
        s.run_with(|_| {
            draws.fetch_add(1, Ordering::SeqCst);
            if panic {
                panic!("the shader failed");
            }
            next
        })
    }

    #[test]
    fn a_new_surface_wants_its_first_frame_then_waits() {
        let (s, draws, _) = counting();
        assert!(s.wants_frame());
        assert_eq!(drive(&s, &draws, Next::Wait, false), Ok(Next::Wait));
        assert_eq!(draws.load(Ordering::SeqCst), 1);
        assert!(!s.wants_frame(), "nothing asked, nothing coming");
    }

    #[test]
    fn again_keeps_a_frame_wanted_until_wait() {
        let (s, draws, _) = counting();
        drive(&s, &draws, Next::Again, false).unwrap();
        assert!(s.wants_frame());
        drive(&s, &draws, Next::Again, false).unwrap();
        assert!(s.wants_frame());
        drive(&s, &draws, Next::Wait, false).unwrap();
        assert!(!s.wants_frame());
    }

    #[test]
    fn a_requested_frame_is_wanted_once() {
        let (s, draws, _) = counting();
        drive(&s, &draws, Next::Wait, false).unwrap();
        assert!(!s.wants_frame());
        s.request_frame();
        assert!(s.wants_frame());
        drive(&s, &draws, Next::Wait, false).unwrap();
        assert!(!s.wants_frame());
    }

    #[test]
    fn a_panic_is_caught_once_and_the_surface_draws_no_more() {
        let (s, draws, _) = counting();
        let said = drive(&s, &draws, Next::Wait, true).unwrap_err();
        assert!(said.contains("the shader failed"), "{said}");
        assert!(!s.wants_frame());
        s.request_frame();
        assert!(!s.wants_frame(), "a failed surface is not asked for again");
        assert_eq!(drive(&s, &draws, Next::Wait, false), Ok(Next::Wait));
        assert_eq!(draws.load(Ordering::SeqCst), 1, "the closure did not run again");
    }

    #[test]
    fn release_reaches_the_drawing() {
        let (s, _, released) = counting();
        s.release(7);
        assert_eq!(released.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_clone_is_the_same_drawing() {
        let (s, _, _) = counting();
        assert!(s.same(&s.clone()));
        let (t, _, _) = counting();
        assert!(!s.same(&t));
    }

    #[test]
    fn it_crosses_as_a_resource_and_back() {
        let (s, _, _) = counting();
        let any = s.clone().into_rux().unwrap();
        let back = <Surface as FromRuxRef>::hold(any).unwrap();
        assert!(back.same(&s));
        assert!(<Surface as FromRuxRef>::hold(Any::Int(3)).is_err());
    }

    #[test]
    fn the_waker_is_called_by_a_request() {
        let hits = Arc::new(AtomicUsize::new(0));
        let h = hits.clone();
        set_waker(move || {
            h.fetch_add(1, Ordering::SeqCst);
        });
        let (s, _, _) = counting();
        s.request_frame();
        assert!(hits.load(Ordering::SeqCst) >= 1);
    }
}
