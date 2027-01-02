//! Rux layout, milestones M1–M4.
//!
//! A styled node tree fed through `taffy` (flexbox) to produce absolute paint
//! items. Boxes come straight from taffy; text leaves are sized through a
//! caller-supplied `measure` callback (so this crate stays free of any font
//! dependency, the shell owns the text engine). See `docs/04-architecture.md`,
//! Stage 4.
//!
//! The crate is mostly its vocabulary. [`Style`] is the honored subset of CSS
//! as the engine actually sees it, and [`Node`] is one styled element with its
//! children. `rux-style` produces that tree; this crate turns it into the flat
//! [`Paint`] list `rux-paint` consumes, in absolute coordinates with the
//! cascade and the box model already collapsed into numbers.
//!
//! Layout emits more than pictures, because a frame's geometry is the only
//! place several other questions can be answered honestly. Alongside the paint
//! items come the regions the shell needs and cannot recompute for itself:
//! [`HitRegion`] for pointer targets, [`ScrollRegion`] for what scrolls and how
//! far, [`FocusRegion`] and [`FocusItem`] for tab order, [`SelectRegion`] for
//! selectable text, [`StateRegion`] for hover and active, and [`AccessNode`]
//! for the accessibility tree. All of them are in the same coordinate space as
//! the paint items, which is the point: two places doing the same coordinate
//! arithmetic eventually disagree, so there is one conversion and everyone
//! reads its output.
//!
//! Both flexbox and grid come from taffy. What does not come from taffy is
//! text sizing, which is why `measure` is a callback: pulling a font
//! stack into this crate would put shaping under layout, and the shell already
//! owns one.

pub mod path;
pub use path::{PathCmd, PathContent};

/// `calc()`, `min()`, `max()`, `clamp()` and the other maths functions.
pub mod calc;

/// `clip-path`: the shapes and the box they are of.
pub mod clip;

/// `filter` and `backdrop-filter`: the steps, and the colour matrices.
pub mod filter;

mod handler;
pub use handler::{Handler, Scope};

mod inline;
pub mod rich;
pub mod white_space;
pub use white_space::WhiteSpace;
pub use rich::{InlineItem, RichText, RunStyle, TextRun, VerticalAlign};

use std::collections::HashMap;

use taffy::prelude::*;
use taffy::geometry::Point;

/// Straight RGBA in the 0..=1 range. Renderer-agnostic.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }
}

/// Per-side box-model lengths (padding / margin / border widths).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sides {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl Sides {
    /// All four zero, the common case for a box with no border.
    pub const ZERO: Self = Self::uniform(0.0);

    /// Whether all four are the same, which is what lets a border be drawn as
    /// one stroke around a rounded rectangle rather than four filled edges.
    pub fn is_uniform(&self) -> bool {
        self.top == self.right && self.right == self.bottom && self.bottom == self.left
    }

    pub const fn uniform(v: f32) -> Self {
        Self {
            top: v,
            right: v,
            bottom: v,
            left: v,
        }
    }
}

/// A CSS length. Percentages are stored as a fraction (`0.0..=1.0`); `vh`/`vw`
/// hold the raw viewport-percentage number (e.g. `100vh` → `Vh(100.0)`). `rem`
/// is resolved to pixels at parse time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Len {
    Px(f32),
    Pct(f32),
    Vw(f32),
    Vh(f32),
    /// `vmin` and `vmax`: of the window's shorter and longer side.
    Vmin(f32),
    Vmax(f32),
    /// `calc()`, `min()`, `max()` or `clamp()` with a percentage in it,
    /// which only the layout can work out. See [`calc::intern`].
    Calc(calc::CalcRef),
}

impl Len {
    /// In pixels, with `of` what a percentage is of.
    pub fn px(self, of: f32, vp: (f32, f32)) -> f32 {
        match self {
            Len::Px(v) => v,
            Len::Pct(f) => f * of,
            Len::Vw(v) => vp.0 * v / 100.0,
            Len::Vh(v) => vp.1 * v / 100.0,
            Len::Vmin(v) => vp.0.min(vp.1) * v / 100.0,
            Len::Vmax(v) => vp.0.max(vp.1) * v / 100.0,
            Len::Calc(c) => c.get().eval(Some(of), Some(vp)).unwrap_or(0.0),
        }
    }
}

/// The edge of an anchor an `anchor()` measures to (CSS anchor positioning).
///
/// `Frac` is a percentage along the anchor from its start edge, so
/// `anchor(50%)` and `anchor(center)` are the same place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AnchorSide {
    Top,
    Bottom,
    Left,
    Right,
    Center,
    Frac(f32),
}

/// `anchor()` in an inset: which anchor (`None` is the box's
/// `position-anchor`), which edge of it, and what to use when there is no
/// such anchor on screen.
#[derive(Clone, Debug, PartialEq)]
pub struct AnchorRef {
    pub name: Option<String>,
    pub side: AnchorSide,
    pub fallback: Option<Len>,
}

/// `anchor-size()` in `width` or `height`: the anchor's width, or with
/// `height` its height.
#[derive(Clone, Debug, PartialEq)]
pub struct AnchorSize {
    pub name: Option<String>,
    pub height: bool,
    pub fallback: Option<Len>,
}

/// A box's anchor-positioning properties. See `Style::anchor`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnchorStyle {
    /// `anchor-name`: what an anchored box calls this one. Document-wide,
    /// and the last box in document order with a name is the one it means.
    pub name: Option<String>,
    /// `position-anchor`: the anchor an `anchor()` naming none measures to.
    pub position_anchor: Option<String>,
    /// An `anchor()` in `top`, `right`, `bottom`, `left`, in `inset` order.
    /// That side's `inset` is `None`: it is placed at paint time, against
    /// where the anchor is drawn, and not by the layout. See `Anchoring`.
    pub inset: [Option<AnchorRef>; 4],
    /// `anchor-size()` in `width` and `height`. Resolved by laying out a
    /// second time once the anchor has a size.
    pub size: [Option<AnchorSize>; 2],
    /// `position-try-fallbacks`: the other places to try, in order, when the
    /// box does not fit where its own insets put it.
    pub tries: Vec<PositionTry>,
    /// `position-try-order`.
    pub try_order: TryOrder,
}

impl AnchorStyle {
    /// Whether the box is placed or sized against an anchor at all.
    pub fn anchored(&self) -> bool {
        self.inset.iter().any(Option::is_some) || self.size.iter().any(Option::is_some) || !self.tries.is_empty()
    }
}

/// One side's inset in a `@position-try` rule.
#[derive(Clone, Debug, PartialEq)]
pub enum TryInset {
    Auto,
    Len(Len),
    Anchor(AnchorRef),
}

/// One entry of `position-try-fallbacks`: a `@position-try` rule's insets,
/// margins and `position-anchor` over the box's own, then the flips.
///
/// Each `None` keeps what the box itself says on that side. A margin is in
/// pixels, or with `margin_pct` a fraction of the containing block's width,
/// as in CSS.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PositionTry {
    pub inset: [Option<TryInset>; 4],
    pub margin: [Option<f32>; 4],
    pub margin_pct: [Option<f32>; 4],
    pub position_anchor: Option<String>,
    /// `flip-block`: top and bottom trade places, insets, margins and the
    /// anchor edges they measure to.
    pub flip_block: bool,
    /// `flip-inline`: left and right do.
    pub flip_inline: bool,
    /// `flip-start`: top with left and bottom with right.
    pub flip_start: bool,
}

/// `position-try-order`: which of the places that fit wins. `MostWidth` is
/// also `most-inline-size`, and `MostHeight` `most-block-size`, since Rux
/// lays out horizontal text only.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TryOrder {
    #[default]
    Normal,
    MostWidth,
    MostHeight,
}

/// `content-visibility`, CSS's way of not paying for what is off screen.
///
/// A box whose contents are **skipped** is laid out with no children, at
/// its `contain-intrinsic-size` (plus its own padding and border), and draws
/// its own background and border but nothing inside it. `Auto` skips while
/// the box is far from the screen, `Hidden` always. Either way the box
/// clips what is inside it, as CSS's paint containment does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ContentVisibility {
    #[default]
    Visible,
    Auto,
    Hidden,
}

/// One axis of `contain-intrinsic-size`: a length in px (`None` is
/// `none`, which is zero), and with `auto` the size the box was last drawn
/// at, once it has been.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct IntrinsicSize {
    pub auto: bool,
    pub len: Option<f32>,
}

/// A grid track size (`grid-template-columns`/`-rows`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Track {
    Px(f32),
    /// A fraction of the grid's own size on that axis.
    Pct(f32),
    Fr(f32),
    Auto,
    MinContent,
    MaxContent,
    /// `fit-content(<length>)`: as wide as its content, up to this.
    FitContent(f32),
    /// `minmax(min, max)`. Its whole point over a bare `1fr` is a `0` (or `px`)
    /// minimum, which lets the track shrink *below* its content's min-content,
    /// so a grid of fixed-size cards squeezes to fit instead of overflowing.
    MinMax(TrackSide, TrackSide),
}

/// One side of a `minmax()`, never itself a `minmax`. A `Fr` is only valid on
/// the max side (a flex minimum is meaningless), and degrades to `auto` if used
/// as a minimum.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TrackSide {
    Px(f32),
    Pct(f32),
    Fr(f32),
    Auto,
    MinContent,
    MaxContent,
}

/// One entry of a grid template: a track, or `repeat()` of some.
#[derive(Clone, Debug, PartialEq)]
pub enum GridTrack {
    One(Track),
    /// `repeat(count, tracks)`, with the names of the lines inside one
    /// repetition (one set per line, both edges included, or none at all).
    Repeat(Repeat, Vec<Track>, Vec<Vec<GridName>>),
}

/// How many times a `repeat()` repeats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    Count(u16),
    /// `auto-fill`: as many as fit, empty ones kept.
    AutoFill,
    /// `auto-fit`: as many as fit, empty ones collapsed.
    AutoFit,
}

/// A grid line or area name, interned so a placement stays small and `Copy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GridName(u32);

impl GridName {
    pub fn new(name: &str) -> GridName {
        let mut t = grid_names().lock().expect("grid names");
        if let Some(&id) = t.1.get(name) {
            return GridName(id);
        }
        let id = t.0.len() as u32;
        t.0.push(name.to_string());
        t.1.insert(name.to_string(), id);
        GridName(id)
    }

    pub fn as_string(self) -> String {
        grid_names().lock().expect("grid names").0[self.0 as usize].clone()
    }
}

/// Every grid name met, by id, and the id of each. Never shrinks: there are
/// as many as a stylesheet writes.
fn grid_names() -> &'static std::sync::Mutex<(Vec<String>, HashMap<String, u32>)> {
    use std::sync::{Mutex, OnceLock};
    static NAMES: OnceLock<Mutex<(Vec<String>, HashMap<String, u32>)>> = OnceLock::new();
    NAMES.get_or_init(Default::default)
}

/// The names in a grid template: of its lines, between the entries of
/// `grid-template-columns` and `-rows` (one set more than entries, or none),
/// and `grid-template-areas`. Boxed in `Style`, as `anchor` is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridNames {
    pub columns: Vec<Vec<GridName>>,
    pub rows: Vec<Vec<GridName>>,
    pub areas: Option<GridAreas>,
}

/// `grid-template-areas`: each named area's rows and columns, as lines from
/// 1 (end exclusive), and the template's size.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridAreas {
    pub areas: Vec<(GridName, u16, u16, u16, u16)>,
    pub rows: u16,
    pub columns: u16,
}

/// How a node lays out its children. Defaults to `Row` to match CSS's
/// `flex-direction` initial value.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Axis {
    #[default]
    Row,
    Column,
}

/// Main-axis distribution (`justify-content`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Justify {
    Start,
    Center,
    End,
    SpaceBetween,
    SpaceAround,
}

/// Cross-axis alignment (`align-items`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Align {
    Start,
    Center,
    End,
    Stretch,
}

/// Horizontal text alignment within a text box (`text-align`). `Start` and
/// `End` follow the text's direction; `Left` and `Right` do not.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum TextAlign {
    #[default]
    Start,
    Center,
    End,
    Justify,
    Left,
    Right,
}

/// `direction`, set by the `dir` attribute or the CSS property, and inherited.
/// Which way a line of text runs, and so which side flex rows, grid columns
/// and `start`/`end` begin from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Direction {
    #[default]
    Ltr,
    Rtl,
}

impl Direction {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "ltr" => Some(Direction::Ltr),
            "rtl" => Some(Direction::Rtl),
            _ => None,
        }
    }
}

/// How a line may break when a word is wider than its box (`overflow-wrap` /
/// `word-break`). CSS's default lets a long word overflow rather than break.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum TextWrap {
    #[default]
    Normal,
    /// `overflow-wrap: break-word`: break inside a word rather than overflow.
    BreakWord,
    /// `word-break: break-all`: break anywhere.
    Anywhere,
}

/// CSS `display`. Defaults to `Block` (strict-CSS fidelity): flex layout,
/// `gap`, and `flex-direction` only apply under `Flex`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Display {
    #[default]
    Block,
    /// Hugs its content and does not stretch to fill (works inside flex parents;
    /// taffy has no true inline text flow).
    Inline,
    Flex,
    Grid,
    /// Removed from layout entirely (no space reserved).
    None,
}

/// Overflow behaviour for content exceeding a box.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Overflow {
    #[default]
    Visible,
    /// Clip the subtree to this box (`hidden` / `clip`).
    Clip,
    /// Clip, and let the wheel move the content (`auto` / `scroll`). The box
    /// keeps its own size; taffy reports how tall the content actually is.
    Scroll,
}

/// What the layout keeps of a scroller's style until its region is made.
#[derive(Clone, Copy, Debug)]
struct ScrollFacts {
    id: NodeId,
    rtl: bool,
    axes: (bool, bool),
    contain: (bool, bool),
    bar: Scrollbar,
    smooth: bool,
    snap: Option<(SnapType, [Len; 4])>,
    resize: Option<(bool, bool)>,
}

impl Style {
    /// Whether the box scrolls sideways: `overflow-x`, else `overflow`.
    pub fn scrolls_x(&self) -> bool {
        self.overflow_x.unwrap_or(self.overflow) == Overflow::Scroll
    }

    /// Whether the box scrolls up and down: `overflow-y`, else `overflow`.
    pub fn scrolls_y(&self) -> bool {
        self.overflow_y.unwrap_or(self.overflow) == Overflow::Scroll
    }
}

/// The mouse cursor shown while the pointer is over a box (`cursor`): every
/// CSS keyword, which the shell maps one for one to a winit `CursorIcon`.
///
/// `Auto` is CSS's initial value and is kept apart from an explicit
/// `default` for one reason: a box no style reached (one Rux builds itself)
/// shows the cursor of the box whose `@tap` it hands taps to, where a box
/// that says `cursor: default` keeps the arrow. See [`cursor_at`]. Over text
/// a browser's `auto` is the I-beam; here it is the arrow, as Rux text
/// outside a field cannot be selected.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Cursor {
    #[default]
    Auto,
    Default,
    /// `none`: no cursor drawn at all.
    None,
    ContextMenu,
    Help,
    /// `cursor: pointer`: the hand, for tappable things.
    Pointer,
    Progress,
    Wait,
    Cell,
    Crosshair,
    Text,
    VerticalText,
    Alias,
    Copy,
    Move,
    NoDrop,
    NotAllowed,
    Grab,
    Grabbing,
    AllScroll,
    ColResize,
    RowResize,
    NResize,
    EResize,
    SResize,
    WResize,
    NeResize,
    NwResize,
    SeResize,
    SwResize,
    EwResize,
    NsResize,
    NeswResize,
    NwseResize,
    ZoomIn,
    ZoomOut,
}

/// `app-region`: whether pressing on a box drags the desktop window, as in
/// Chromium and Electron. Inherited. `drag` makes a custom title bar, and
/// `no-drag` carves out of it what must stay clickable. A box with a handler
/// of its own (a `@tap`, a gesture, a field) is never a drag handle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AppRegion {
    #[default]
    None,
    Drag,
    NoDrag,
}

impl AppRegion {
    /// An `app-region` value; `None` for a word it does not have.
    pub fn parse(v: &str) -> Option<AppRegion> {
        Some(match v.trim() {
            "none" => AppRegion::None,
            "drag" => AppRegion::Drag,
            "no-drag" => AppRegion::NoDrag,
            _ => return None,
        })
    }
}

impl Cursor {
    /// A `cursor` value. Images are not drawn, so `url(...) [x y],` entries
    /// are skipped for the keyword CSS requires at the end of the list.
    /// `None` for a keyword CSS does not have.
    pub fn parse(v: &str) -> Option<Cursor> {
        Some(match v.rsplit(',').next()?.trim() {
            "auto" => Cursor::Auto,
            "default" => Cursor::Default,
            "none" => Cursor::None,
            "context-menu" => Cursor::ContextMenu,
            "help" => Cursor::Help,
            "pointer" => Cursor::Pointer,
            "progress" => Cursor::Progress,
            "wait" => Cursor::Wait,
            "cell" => Cursor::Cell,
            "crosshair" => Cursor::Crosshair,
            "text" => Cursor::Text,
            "vertical-text" => Cursor::VerticalText,
            "alias" => Cursor::Alias,
            "copy" => Cursor::Copy,
            "move" => Cursor::Move,
            "no-drop" => Cursor::NoDrop,
            "not-allowed" => Cursor::NotAllowed,
            "grab" => Cursor::Grab,
            "grabbing" => Cursor::Grabbing,
            "all-scroll" => Cursor::AllScroll,
            "col-resize" => Cursor::ColResize,
            "row-resize" => Cursor::RowResize,
            "n-resize" => Cursor::NResize,
            "e-resize" => Cursor::EResize,
            "s-resize" => Cursor::SResize,
            "w-resize" => Cursor::WResize,
            "ne-resize" => Cursor::NeResize,
            "nw-resize" => Cursor::NwResize,
            "se-resize" => Cursor::SeResize,
            "sw-resize" => Cursor::SwResize,
            "ew-resize" => Cursor::EwResize,
            "ns-resize" => Cursor::NsResize,
            "nesw-resize" => Cursor::NeswResize,
            "nwse-resize" => Cursor::NwseResize,
            "zoom-in" => Cursor::ZoomIn,
            "zoom-out" => Cursor::ZoomOut,
            _ => return None,
        })
    }
}

/// `touch-action`: which axes a finger may still scroll when it starts on this
/// element, and therefore who wins when a `@drag` and a scroller both want the
/// same gesture.
///
/// This exists because a `@drag` used to claim every finger that landed on it,
/// in any direction, which made a draggable row inside a scrolling list a dead
/// zone: a thumb that happened to start on it could not scroll the page at all.
/// Found on a phone, where scrolling is the primary gesture and the failure is
/// immediate.
///
/// The default is **not** "the element wins". It is CSS's `auto`, under which a
/// scroller keeps whichever axis it can actually scroll and the drag takes what
/// is left. An author who wants the element to have the finger outright says so,
/// exactly as on the web.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum TouchAction {
    /// The scroller keeps any axis it can scroll. A drag still starts on an
    /// axis nothing can scroll, which is what makes a horizontal carousel work
    /// inside a vertical page with no CSS at all.
    #[default]
    Auto,
    /// The element takes the finger whatever it does, and nothing scrolls.
    /// The opt-out, for a drag that genuinely owns both axes.
    None,
    /// The scroller keeps the horizontal axis only.
    PanX,
    /// The scroller keeps the vertical axis only.
    PanY,
}

impl TouchAction {
    /// Whether a scroller may take a gesture whose dominant axis is vertical
    /// (`vertical = true`) or horizontal.
    ///
    /// The question is asked once, at the moment the finger passes the slop
    /// threshold, because that is when the dominant axis first means anything
    /// and because no platform hands a gesture back once it has started.
    pub fn scroller_may_take(self, vertical: bool) -> bool {
        match self {
            TouchAction::Auto => true,
            TouchAction::None => false,
            TouchAction::PanX => !vertical,
            TouchAction::PanY => vertical,
        }
    }
}

/// `position`, with CSS's meanings.
///
/// `Static` is the default and the only value that is **not** a containing
/// block: it is the normal in-flow box, and its `inset` is ignored. `Relative`
/// is in flow too but offset by its inset, and it *is* a containing block.
/// `Sticky` is in flow like `relative`, but its inset is a **threshold** rather
/// than an offset: it stays where it was laid out until its scroller reaches
/// that edge, then rides along it, and stops again at the end of its parent.
/// `Absolute` is out of flow, positioned by its inset against the nearest
/// non-static ancestor. `Fixed` is out of flow against the window, and does not
/// move when an ancestor scrolls.
///
/// **The default used to be `Relative`**, which made every box a containing
/// block, which in turn made "against the nearest positioned ancestor" and
/// "against the parent" the same sentence. They are not the same sentence, and
/// an author who wrote `position: relative` on the box they meant, as CSS
/// requires, was being ignored and getting the right answer anyway. Only a
/// wrapper in between revealed it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Position {
    #[default]
    Static,
    Relative,
    Sticky,
    Absolute,
    Fixed,
}

impl Position {
    /// Whether a box with this `position` is a containing block, so an
    /// out-of-flow descendant's insets are measured against it.
    ///
    /// Not the whole rule: a box with a `transform` is a containing block too,
    /// whatever its `position`, and for `fixed` descendants as well as absolute
    /// ones. See the hoisting in `build`.
    pub fn is_containing_block(self) -> bool {
        self != Position::Static
    }

    /// Whether the box is taken out of the flow.
    pub fn is_out_of_flow(self) -> bool {
        matches!(self, Position::Absolute | Position::Fixed)
    }

    /// Whether the box is pinned against its scroller at paint time.
    pub fn is_sticky(self) -> bool {
        self == Position::Sticky
    }
}

/// Corner radii in CSS order, top-left, top-right, bottom-right, bottom-left.
/// A single `border-radius` fills all four; the per-corner longhands override.
pub type Corners = [f32; 4];

/// A 2-D affine `transform`, as the six coefficients `[a, b, c, d, e, f]` (kurbo
/// `Affine` order: `x' = a·x + c·y + e`, `y' = b·x + d·y + f`). Translations are
/// in logical px; the origin is applied at paint time (CSS default: box centre).
pub type Transform = [f32; 6];

/// One `transition` entry: which property animates when it changes, for how
/// long, after what delay, and on which curve.
///
/// The style itself only carries the *declaration*. Nothing here knows what the
/// property's value was a frame ago; that memory belongs to whoever is driving
/// the clock, since it is per-frame state and the style is rebuilt from scratch
/// on every build.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transition {
    pub property: AnimProp,
    /// Milliseconds. A duration of `0` means the change lands immediately, which
    /// is how CSS disables a transition without removing the declaration.
    pub duration: f32,
    pub delay: f32,
    pub easing: Easing,
}

/// A property that can be transitioned.
///
/// One variant per *field* of [`Style`], not per CSS longhand: `padding` is a
/// [`Sides`] and animates as a unit, so `transition: padding-left` is rejected
/// with a diagnostic rather than quietly animating all four sides. The set is
/// deliberately small; everything in it is a value that means something when
/// interpolated halfway.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AnimProp {
    /// `all`: stands for every other variant whose value actually changed.
    All,
    Opacity,
    BackgroundColor,
    /// Text colour, which lives on the node's own text content.
    Color,
    BorderColor,
    BorderWidth,
    BorderRadius,
    Width,
    Height,
    Padding,
    Margin,
    Gap,
    FontSize,
    Transform,
    /// `top`/`right`/`bottom`/`left` as a unit.
    Inset,
    /// `<path>` paint: the colour inside, the colour of the outline, and how
    /// thick the outline is.
    Fill,
    Stroke,
    StrokeWidth,
    /// `z-index`, which CSS animates as an integer: it steps through every
    /// value between the two ends rather than jumping at the end.
    ZIndex,
    /// `box-shadow`: each shadow against the one in its place, the shorter
    /// list padded with clear ones, as CSS does.
    BoxShadow,
    OutlineColor,
    TextDecorationColor,
    /// `filter` and `backdrop-filter`: step by step, when the two lists are
    /// the same steps.
    Filter,
    BackdropFilter,
    /// `d`: the path's geometry itself.
    ///
    /// The one animatable property that is not a style property, because
    /// geometry is an attribute. It is here anyway, and reached through the
    /// node rather than through the style, because an author asking for a
    /// shape to morph is asking for exactly what `transition` means everywhere
    /// else and should not have to learn a second word for it.
    PathData,
}

impl AnimProp {
    /// Every property `all` expands to, in a fixed order so a frame's work is
    /// deterministic.
    pub const EVERY: &'static [AnimProp] = &[
        AnimProp::Opacity,
        AnimProp::BackgroundColor,
        AnimProp::Color,
        AnimProp::BorderColor,
        AnimProp::BorderWidth,
        AnimProp::BorderRadius,
        AnimProp::Width,
        AnimProp::Height,
        AnimProp::Padding,
        AnimProp::Margin,
        AnimProp::Gap,
        AnimProp::FontSize,
        AnimProp::Transform,
        AnimProp::Inset,
        AnimProp::Fill,
        AnimProp::Stroke,
        AnimProp::StrokeWidth,
        AnimProp::ZIndex,
        AnimProp::PathData,
        AnimProp::BoxShadow,
        AnimProp::OutlineColor,
        AnimProp::TextDecorationColor,
        AnimProp::Filter,
        AnimProp::BackdropFilter,
    ];

    /// The CSS name, for diagnostics.
    pub fn name(self) -> &'static str {
        match self {
            AnimProp::All => "all",
            AnimProp::Opacity => "opacity",
            AnimProp::BackgroundColor => "background-color",
            AnimProp::Color => "color",
            AnimProp::BorderColor => "border-color",
            AnimProp::BorderWidth => "border-width",
            AnimProp::BorderRadius => "border-radius",
            AnimProp::Width => "width",
            AnimProp::Height => "height",
            AnimProp::Padding => "padding",
            AnimProp::Margin => "margin",
            AnimProp::Gap => "gap",
            AnimProp::FontSize => "font-size",
            AnimProp::Transform => "transform",
            AnimProp::Inset => "inset",
            AnimProp::Fill => "fill",
            AnimProp::Stroke => "stroke",
            AnimProp::StrokeWidth => "stroke-width",
            AnimProp::ZIndex => "z-index",
            AnimProp::PathData => "d",
            AnimProp::BoxShadow => "box-shadow",
            AnimProp::OutlineColor => "outline-color",
            AnimProp::TextDecorationColor => "text-decoration-color",
            AnimProp::Filter => "filter",
            AnimProp::BackdropFilter => "backdrop-filter",
        }
    }
}

/// A timing function. The named curves are the CSS keywords, and all of them are
/// the same cubic Bézier underneath, so there is one evaluator to be wrong in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Easing {
    Linear,
    /// `cubic-bezier(x1, y1, x2, y2)`; the keywords resolve to these.
    Bezier(f32, f32, f32, f32),
    /// `steps(n, <position>)`, and `step-start` and `step-end`, which are
    /// one step jumping at the start and at the end.
    Steps(u32, StepPosition),
}

/// Where a `steps()` easing jumps: at the start of each interval, at its
/// end, at both ends of the whole, or at neither.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepPosition {
    /// `jump-start`, or `start`.
    Start,
    /// `jump-end`, or `end`, the default.
    End,
    /// `jump-both`.
    Both,
    /// `jump-none`.
    None,
}

impl Easing {
    pub const EASE: Easing = Easing::Bezier(0.25, 0.1, 0.25, 1.0);
    pub const EASE_IN: Easing = Easing::Bezier(0.42, 0.0, 1.0, 1.0);
    pub const EASE_OUT: Easing = Easing::Bezier(0.0, 0.0, 0.58, 1.0);
    pub const EASE_IN_OUT: Easing = Easing::Bezier(0.42, 0.0, 0.58, 1.0);

    /// Map linear progress `t` (0..=1) to eased progress.
    ///
    /// The curve is parametric in a third variable: `x` and `y` are both cubics
    /// in `s`, and `t` is an `x`. So invert `x(s) = t` first (Newton, falling
    /// back to bisection when the derivative goes flat), then read `y(s)`.
    pub fn eval(self, t: f32) -> f32 {
        let (x1, y1, x2, y2) = match self {
            Easing::Linear => return t,
            Easing::Bezier(x1, y1, x2, y2) => (x1, y1, x2, y2),
            Easing::Steps(n, at) => return steps(t, n, at),
        };
        if t <= 0.0 || t >= 1.0 {
            return t;
        }
        let s = solve_bezier_x(t, x1, x2);
        bezier(s, y1, y2)
    }
}

/// CSS Easing's step function: which of the `n` steps progress `t` is on,
/// as a fraction of the jumps the position makes.
fn steps(t: f32, n: u32, at: StepPosition) -> f32 {
    let n = n.max(1) as f32;
    let mut step = (t * n).floor();
    if matches!(at, StepPosition::Start | StepPosition::Both) {
        step += 1.0;
    }
    let jumps = match at {
        StepPosition::Start | StepPosition::End => n,
        StepPosition::Both => n + 1.0,
        StepPosition::None => (n - 1.0).max(1.0),
    };
    if t >= 0.0 && step < 0.0 {
        step = 0.0;
    }
    if t <= 1.0 && step > jumps {
        step = jumps;
    }
    step / jumps
}

/// A unit cubic Bézier's coordinate at parameter `s`, with the endpoints pinned
/// at 0 and 1: `3(1-s)²s·p1 + 3(1-s)s²·p2 + s³`.
fn bezier(s: f32, p1: f32, p2: f32) -> f32 {
    let u = 1.0 - s;
    3.0 * u * u * s * p1 + 3.0 * u * s * s * p2 + s * s * s
}

/// Derivative of [`bezier`] with respect to `s`.
fn bezier_slope(s: f32, p1: f32, p2: f32) -> f32 {
    let u = 1.0 - s;
    3.0 * u * u * p1 + 6.0 * u * s * (p2 - p1) + 3.0 * s * s * (1.0 - p2)
}

/// Find `s` such that `x(s) == t`.
fn solve_bezier_x(t: f32, x1: f32, x2: f32) -> f32 {
    let mut s = t; // x is near-linear for the usual curves, so t is a good start
    for _ in 0..8 {
        let err = bezier(s, x1, x2) - t;
        if err.abs() < 1e-5 {
            return s;
        }
        let slope = bezier_slope(s, x1, x2);
        if slope.abs() < 1e-5 {
            break; // flat: Newton would step off to nowhere
        }
        s -= err / slope;
    }
    // Bisection, which cannot diverge, for the curves Newton gives up on.
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    let mut s = t.clamp(0.0, 1.0);
    for _ in 0..20 {
        let x = bezier(s, x1, x2);
        if (x - t).abs() < 1e-5 {
            break;
        }
        if x > t {
            hi = s;
        } else {
            lo = s;
        }
        s = (lo + hi) / 2.0;
    }
    s
}

/// `grid-auto-flow`: how auto-placed items fill the implicit grid.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum GridFlow {
    #[default]
    Row,
    Column,
    RowDense,
    ColumnDense,
}

/// One endpoint of a `grid-column` / `grid-row` placement.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum GridPlace {
    /// Auto-placed by the grid algorithm.
    #[default]
    Auto,
    /// A specific grid line (1-based; negative counts back from the end).
    Line(i16),
    /// Span this many tracks from the other endpoint.
    Span(u16),
    /// A named line, the `n`th of that name (0 for the first), or an area's
    /// name, which means its `-start` or `-end` line.
    Named(GridName, i16),
    /// `span <name>`: to the `n`th line of that name (0 for the first).
    NamedSpan(GridName, u16),
}

/// A box background: a flat colour, a gradient, or an image.
#[derive(Clone, Debug, PartialEq)]
pub enum Background {
    Color(Rgba),
    Gradient(Gradient),
    /// `url(…)`. The runtime resolves this to an absolute path (like
    /// `<image src>`). As a `mask-image` it is drawn `cover`-sized; as a
    /// background it is always one of [`Background::Layers`].
    Image(String),
    /// Image layers over an optional colour, each sized, placed, repeated
    /// and cut as the `background-*` properties say. Any background with an
    /// image is one of these: a box's border and padding decide where its
    /// layers go, so the painter is handed them in a [`PaintBackground`].
    Layers(std::sync::Arc<BgLayers>),
}

/// A box's background layers. The first is on top, and the colour is under
/// them all, cut to the last layer's `background-clip`, as in CSS.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BgLayers {
    pub color: Option<Rgba>,
    pub layers: Vec<BgLayer>,
}

impl BgLayers {
    /// The box the colour is cut to: the bottom layer's clip.
    pub fn color_clip(&self) -> BgBox {
        self.layers.last().map_or(BgBox::Border, |l| l.clip)
    }
}

/// One background layer.
#[derive(Clone, Debug, PartialEq)]
pub struct BgLayer {
    /// A [`Background::Gradient`] or [`Background::Image`].
    pub image: Background,
    pub size: BgSize,
    /// `background-position`, across then down.
    pub position: [BgPos; 2],
    /// `background-repeat`, across then down.
    pub repeat: [BgRepeat; 2],
    pub clip: BgBox,
    pub origin: BgBox,
    pub attachment: BgAttachment,
}

impl BgLayer {
    /// A layer as CSS has it with nothing but the image written.
    pub fn of(image: Background) -> Self {
        BgLayer {
            image,
            size: BgSize::Sized([BgLen::Auto, BgLen::Auto]),
            position: [BgPos::default(); 2],
            repeat: [BgRepeat::Repeat; 2],
            clip: BgBox::Border,
            origin: BgBox::Padding,
            attachment: BgAttachment::Scroll,
        }
    }
}

/// `background-size`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BgSize {
    Cover,
    Contain,
    /// Width then height.
    Sized([BgLen; 2]),
}

/// One side of a `background-size`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BgLen {
    Auto,
    Px(f32),
    /// Of the positioning area.
    Pct(f32),
}

/// One axis of a `background-position`: `pct` of the room left over (the
/// area less the tile) plus `px`. `right 10px` is `{ pct: 100, px: -10 }`,
/// which is how CSS resolves it too.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BgPos {
    pub pct: f32,
    pub px: f32,
}

/// `background-repeat`, for one axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BgRepeat {
    Repeat,
    NoRepeat,
    /// As many whole tiles as fit, the room left shared out between them.
    Space,
    /// Tiles stretched or squeezed until a whole number fit.
    Round,
}

/// `background-clip` and `background-origin`: which of a box's boxes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BgBox {
    Border,
    Padding,
    Content,
}

/// `background-attachment`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BgAttachment {
    /// With the box: the default.
    Scroll,
    /// Placed against the window, and not moved by any scrolling.
    Fixed,
    /// With the box's own scrolled content.
    Local,
}

/// A CSS gradient reduced to what the painter needs: a shape and colour stops.
#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    pub kind: GradientKind,
    /// Colour stops as `(colour, offset)` with offset in 0..=1, in order.
    /// Shared rather than a `Vec`, which keeps `Style` inside its budget
    /// (watchlist #41) and a cloned style from copying them.
    pub stops: std::sync::Arc<[(Rgba, f32)]>,
    /// `in oklab` and the rest: the colour space the stops are mixed in, and
    /// which way round a hue goes. sRGB unless one is written, which is
    /// CSS's answer for a gradient of ordinary colours.
    pub space: GradientSpace,
    pub hue: HueWay,
}

/// The colour space a gradient mixes its stops in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GradientSpace {
    #[default]
    Srgb,
    LinearSrgb,
    Oklab,
    Oklch,
    Lab,
    Lch,
    Hsl,
    Hwb,
}

/// `shorter hue` (the default) and the other three ways round.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HueWay {
    #[default]
    Shorter,
    Longer,
    Increasing,
    Decreasing,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GradientKind {
    /// `linear-gradient(<angle>, …)`: angle in radians, CSS convention (0 = to
    /// top, increasing clockwise).
    Linear { angle: f32 },
    /// `radial-gradient(…)`: a centred circle out to the nearest edge.
    Radial,
}

/// One `box-shadow`. Offsets, blur and spread are logical px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxShadow {
    pub dx: f32,
    pub dy: f32,
    pub blur: f32,
    pub spread: f32,
    pub color: Rgba,
    /// Drawn inside the padding box, over the background, rather than
    /// outside the border box under it.
    pub inset: bool,
}

/// A box's `box-shadow` list, first written first, which is the one on top.
pub type Shadows = Option<std::sync::Arc<[BoxShadow]>>;

/// The border box an outer shadow is kept out of: `(x, y, width, height)` and
/// its corners.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowCut {
    pub rect: (f32, f32, f32, f32),
    pub radius: Corners,
    pub radius_y: Option<Corners>,
}

/// The paint for a box's shadows on one side of its background: the outer
/// ones, which go under it, or the inset ones, which go over it and under
/// the content. Each list is drawn last first, so the first written is on
/// top, as in CSS.
pub(crate) fn shadow_paints(
    shadows: &[BoxShadow],
    (x, y, w, h): (f32, f32, f32, f32),
    radius: &Corners,
    radius_y: Option<Corners>,
    border: &Sides,
    inset: bool,
    out: &mut Vec<Paint>,
) {
    for sh in shadows.iter().rev().filter(|s| s.inset == inset) {
        if !inset {
            out.push(Paint::Shadow {
                cut: Some(ShadowCut { rect: (x, y, w, h), radius: *radius, radius_y }),
                x: x + sh.dx - sh.spread,
                y: y + sh.dy - sh.spread,
                width: w + 2.0 * sh.spread,
                height: h + 2.0 * sh.spread,
                // vello's blurred rect takes one radius; use the largest
                // corner as a stand-in (per-corner blur isn't supported).
                // The spread grows a round corner by as much, as CSS has it;
                // a square one stays square.
                // An elliptical corner is stood in for by its shorter radius.
                radius: match radius
                    .iter()
                    .zip(radius_y.unwrap_or(*radius))
                    .map(|(x, y)| x.min(y))
                    .fold(0.0, f32::max)
                {
                    r if r > 0.0 => (r + sh.spread).max(0.0),
                    _ => 0.0,
                },
                blur: sh.blur,
                color: sh.color,
            });
            continue;
        }
        // Inside the border: the padding box, its corners rounded by what
        // the border leaves of the outer ones.
        let (px, py) = (x + border.left, y + border.top);
        let (pw, ph) = (w - border.left - border.right, h - border.top - border.bottom);
        if pw <= 0.0 || ph <= 0.0 {
            continue;
        }
        let inner: Corners = [
            (radius[0] - border.top.max(border.left)).max(0.0),
            (radius[1] - border.top.max(border.right)).max(0.0),
            (radius[2] - border.bottom.max(border.right)).max(0.0),
            (radius[3] - border.bottom.max(border.left)).max(0.0),
        ];
        // The shadow is everywhere in there but a hole: the padding box
        // moved by the offset and shrunk by the spread.
        let hole = (
            px + sh.dx + sh.spread,
            py + sh.dy + sh.spread,
            (pw - 2.0 * sh.spread).max(0.0),
            (ph - 2.0 * sh.spread).max(0.0),
        );
        let inner_y = radius_y.map(|ry| -> Corners {
            [
                (ry[0] - border.top.max(border.left)).max(0.0),
                (ry[1] - border.top.max(border.right)).max(0.0),
                (ry[2] - border.bottom.max(border.right)).max(0.0),
                (ry[3] - border.bottom.max(border.left)).max(0.0),
            ]
        });
        out.push(Paint::InsetShadow {
            x: px,
            y: py,
            width: pw,
            height: ph,
            radius: inner,
            radius_y: inner_y,
            hole,
            hole_radius: (inner.iter().copied().fold(0.0, f32::max) - sh.spread).max(0.0),
            blur: sh.blur,
            color: sh.color,
        });
    }
}

/// `outline`: a line drawn outside the border box, over the element's own
/// content, taking no room in the layout.
///
/// It follows the box's `border-radius`, as it does in every current browser:
/// an outline `offset + width` outside a rounded corner is rounded by that much
/// more. A corner with no radius stays square, except in `auto`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outline {
    /// Logical px. The line's thickness, drawn outward from `offset`.
    pub width: f32,
    /// Resolved: `currentColor` has already been replaced by the element's own
    /// `color`. `None` only for `auto` with no colour written, which is the
    /// focus ring's own colour.
    pub color: Option<Rgba>,
    /// `outline-offset`, logical px: the gap between the border edge and the
    /// line. Negative draws it inside the box.
    pub offset: f32,
    /// `outline-style: auto`, the platform's focus ring. It is what the default
    /// stylesheet gives a focused element, so an author's `outline` of any
    /// kind replaces it, and `outline: none` removes it, as in CSS.
    pub auto: bool,
    /// The line: `solid`, or `dashed`, `dotted` and the rest, as a border's.
    pub style: BorderStyle,
}

impl Outline {
    /// The focus ring's colour when an `auto` outline names none.
    pub const RING: Rgba = Rgba { r: 0.54, g: 0.71, b: 0.98, a: 1.0 }; // #89b4fa
}

/// One radius of a corner: a length, or a percentage of the box's side it
/// runs along (its width for the horizontal radius, its height for the vertical).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rad {
    Px(f32),
    Pct(f32),
}

/// `@scroll` and `@scrollend` on a box: what to run when a scroller moves, and
/// when it has come to rest. Layout ignores it; the shell finds it by the
/// node's path, through [`ScrollRegion::path`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScrollEvents {
    pub scroll: Option<Handler>,
    pub end: Option<Handler>,
}

/// The style properties hardly any box sets, kept behind one pointer on
/// [`Style`] so each costs a box nothing until it is written (watchlist #41).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rare {
    /// A browser's top layer, which a fullscreen box is in: a `fixed` box with
    /// this goes to the window past every transform and filter above it, and
    /// takes none of their opacity or clips with it. No property sets it.
    pub top_layer: bool,
    /// `stroke-dasharray` and `stroke-dashoffset` of a `<path>` (Mava's MS-018).
    pub stroke_dash: StrokeDash,
    /// The vertical radius of each corner, when `border-radius` wrote one
    /// (`10px / 20px`, or a longhand with two values). A corner with `None`
    /// takes its horizontal radius: the same in px, or the same percentage of
    /// the box's height.
    pub radius_y: Option<[Option<Rad>; 4]>,
    /// What the element is to dragging and dropping. Layout ignores it; the
    /// shell finds it by the node's path. See [`Dnd`].
    pub dnd: Option<Box<Dnd>>,
    /// `@scroll` and `@scrollend`.
    pub scroll_events: Option<Box<ScrollEvents>>,
    /// `app-region`: whether a press here drags the desktop window. Only an
    /// app with its own title bar sets it.
    pub app_region: AppRegion,
    /// `border-top-color` and the other sides, top, right, bottom, left,
    /// over `border_color`. `None` for a side takes `border_color`.
    pub border_colors: [Option<Rgba>; 4],
    /// `transform-origin`, x then y, against the box's own size. `None` is
    /// the centre, CSS's initial value.
    pub transform_origin: Option<[Len; 2]>,
    /// `animation`: each one named, with its `@keyframes` already worked out
    /// against this box. Empty for almost every box.
    pub animations: Option<std::sync::Arc<[KeyframeAnimation]>>,
    /// `background-clip: text`: the background, taken off the box and drawn
    /// through the glyphs instead, spread over the box as it would have been.
    pub text_fill: Option<Background>,
    /// A translation in a percentage of the box's own size, or maths with
    /// one in it, x then y: `translate: -50%`, Tailwind's `-translate-x-1/2`.
    /// Only the layout knows the size, so it is kept apart from `transform`
    /// and put in front of it at paint, where CSS applies it.
    pub translate: Option<[Len; 2]>,
    /// On the root alone: CSS's canvas, what the window shows behind and
    /// around everything. The root's own background colour, which CSS
    /// propagates there, else its colour scheme's `Canvas`.
    pub canvas: Option<Rgba>,
    /// `scroll-snap-type` on a scroller, with its `scroll-padding` (top,
    /// right, bottom, left), which insets the view its boxes snap to.
    pub snap_type: Option<(SnapType, [Len; 4])>,
    /// `scroll-snap-align` and the rest, on a box a scroller snaps to.
    pub snap: Option<SnapArea>,
    /// A `::before` or `::after` box. See [`Generated`].
    pub generated: Option<Generated>,
    /// `column-count` / `column-width`: a multi-column box. See [`Columns`].
    pub columns: Option<Columns>,
    /// `resize`, as the axes it may be dragged along (x, y). On a scroller
    /// alone, as CSS has it on a box whose overflow is not `visible`.
    pub resize: Option<(bool, bool)>,
    /// The margin sides written `auto`, in `Sides` order (AW-042). In a flex
    /// or grid container such a side takes the free space on its axis, and on
    /// the cross axis keeps the item from stretching; in a block it centres.
    /// It overrides that side's px and percentage.
    pub margin_auto: [bool; 4],
    /// On the root alone: its used `color-scheme` is dark, so what Rux
    /// draws itself (a dropdown, the selection toolbar) is drawn dark too.
    pub dark: bool,
    /// A `<view r-remote>`: the box a document from an address is shown in.
    /// Layout ignores it; the runtime finds the box by it. See [`RemoteMark`].
    pub remote: Option<Box<RemoteMark>>,
}

/// What marks a box as a remote view. The terms it was asked for (address,
/// grants, props) are the runtime's and ride beside the build, by this key,
/// since they are values and not layout.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RemoteMark {
    /// The view's identity: the instance it is written in, where, and which
    /// `r-for` row, as a `<boundary>`'s is.
    pub key: String,
}

/// A multi-column box, as CSS has it: `column-count`, `column-width` or
/// both decide how many columns its width holds, `column-gap` (`normal` is
/// `1em`) goes between them, and its children are set one after another in
/// them, a column ending where the next child would pass the height that
/// evens them out (`column-fill: balance`), or the box's own height with
/// `column-fill: auto`. A child is never split across two columns.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Columns {
    pub count: Option<u32>,
    pub width: Option<f32>,
    pub gap: f32,
    /// `column-rule`: drawn down the middle of each gap.
    pub rule: Option<ColumnRule>,
    /// `column-fill: auto`.
    pub fill_auto: bool,
}

/// `column-rule`: its width, style and colour (`None` is the text's).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColumnRule {
    pub width: f32,
    pub style: BorderStyle,
    pub color: Option<Rgba>,
}

impl Columns {
    /// How many columns `inner` (the content width) holds, and how wide each
    /// is: CSS's pseudo-algorithm (css-multicol-1, 3.4).
    pub fn fit(&self, inner: f32) -> (u32, f32) {
        let g = self.gap;
        let by_width = self.width.map(|w| (((inner + g) / (w.max(1.0) + g)).floor() as u32).max(1));
        let n = match (self.count, by_width) {
            (Some(c), Some(w)) => c.min(w).max(1),
            (Some(c), None) => c.max(1),
            (None, Some(w)) => w,
            (None, None) => 1,
        };
        (n, ((inner - g * (n - 1) as f32) / n as f32).max(0.0))
    }
}

/// Where each child of a multi-column box goes: which column, and how far
/// down it. Heights are the children's outer heights, in order. With `fill`
/// the columns are filled to that height one after another; without, to the
/// least height that still fits them all into `n` columns, which evens them.
/// Returns the column of each child and the height each column reaches.
pub fn column_spread(heights: &[f32], n: u32, fill: Option<f32>) -> (Vec<u32>, Vec<f32>) {
    let pack = |limit: f32| -> (Vec<u32>, Vec<f32>) {
        let mut at = Vec::with_capacity(heights.len());
        let mut tops = vec![0.0f32];
        for &h in heights {
            let col = tops.len() - 1;
            if tops[col] > 0.0 && tops[col] + h > limit + 0.01 && (col as u32) + 1 < n {
                tops.push(0.0);
            }
            let col = tops.len() - 1;
            at.push(col as u32);
            tops[col] += h;
        }
        (at, tops)
    };
    if let Some(limit) = fill {
        return pack(limit);
    }
    let total: f32 = heights.iter().sum();
    let tallest = heights.iter().copied().fold(0.0, f32::max);
    let (mut lo, mut hi) = ((total / n as f32).max(tallest), total.max(tallest));
    let fits = |limit: f32| pack(limit).1.len() as u32 <= n && pack(limit).1.iter().all(|t| *t <= limit + 0.01);
    if fits(lo) {
        return pack(lo);
    }
    while hi - lo > 0.5 {
        let mid = (lo + hi) / 2.0;
        if fits(mid) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    pack(hi)
}

/// A box CSS's `::before` or `::after` made, not an element. It sits at the
/// end of its parent's children, after every element, so a child's index is
/// still its element's; the layout puts a `::before` first. Its path ends in
/// [`Generated::index`], which no element's can.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Generated {
    Before,
    After,
}

impl Generated {
    /// The last step of its path: past any index a child can have.
    pub fn index(self) -> usize {
        match self {
            Generated::Before => usize::MAX - 1,
            Generated::After => usize::MAX,
        }
    }

    pub fn of(node: &Node) -> Option<Generated> {
        node.style.rare.as_ref().and_then(|r| r.generated)
    }
}

/// One `animation` on a box, as the build worked it out: its timing, and its
/// keyframes as styles of their own.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyframeAnimation {
    /// The `@keyframes` name, which is its identity: a box that keeps the
    /// name keeps the animation running, and a new name starts it again.
    pub name: String,
    /// ms.
    pub duration: f32,
    pub delay: f32,
    pub easing: Easing,
    /// `infinite` is `f32::INFINITY`.
    pub iterations: f32,
    pub direction: AnimationDirection,
    pub fill: AnimationFill,
    /// `animation-play-state: paused`.
    pub paused: bool,
    pub steps: Vec<KeyframeStep>,
    /// The box's own transform, as its functions, for the keyframes that
    /// leave the transform to it: `none` is empty.
    pub base_transform: Vec<TransformFn>,
    /// And its translation in a percentage of its size. See [`Rare::translate`].
    pub base_translate: Option<[Len; 2]>,
}

/// One keyframe: where it sits, from 0 to 1, the properties it sets, and the
/// box's style with them set.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyframeStep {
    pub offset: f32,
    /// `animation-timing-function` inside the keyframe: the easing from here
    /// to the next one.
    pub easing: Option<Easing>,
    pub props: Vec<AnimProp>,
    pub style: Box<Style>,
    /// The text's colour and size here, for a box with text.
    pub color: Option<Rgba>,
    pub font_size: Option<f32>,
    /// `transform` as its functions, so `rotate(0)` to `rotate(360deg)`
    /// turns all the way round rather than standing still between two
    /// identical matrices.
    pub transform: Vec<TransformFn>,
    /// Its translation in a percentage of the box's size, as
    /// [`Rare::translate`]: `animate-bounce`'s `translateY(-25%)`.
    pub translate: Option<[Len; 2]>,
}

/// A transform function and its arguments in px, radians or plain numbers.
#[derive(Clone, Debug, PartialEq)]
pub struct TransformFn {
    pub name: String,
    pub args: Vec<f32>,
}

/// `animation-direction`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AnimationDirection {
    #[default]
    Normal,
    Reverse,
    Alternate,
    AlternateReverse,
}

/// `animation-fill-mode`: whether the first keyframe holds before the start,
/// and the last after the end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AnimationFill {
    #[default]
    None,
    Forwards,
    Backwards,
    Both,
}

impl Style {
    /// Each side's own border colour, `None` where it takes `border_color`.
    pub fn border_colors(&self) -> [Option<Rgba>; 4] {
        self.rare.as_ref().map_or([None; 4], |r| r.border_colors)
    }

    /// `transform-origin`, `None` for the centre.
    pub fn transform_origin(&self) -> Option<[Len; 2]> {
        self.rare.as_ref().and_then(|r| r.transform_origin)
    }

    /// The box's `animation`s, none for almost every box.
    pub fn animations(&self) -> Option<&std::sync::Arc<[KeyframeAnimation]>> {
        self.rare.as_ref().and_then(|r| r.animations.as_ref())
    }

    /// The translation in a percentage of the box's size, `None` for none.
    pub fn translate_pct(&self) -> Option<[Len; 2]> {
        self.rare.as_ref().and_then(|r| r.translate)
    }

    /// `app-region`, `None` for almost every box.
    pub fn app_region(&self) -> AppRegion {
        self.rare.as_ref().map_or(AppRegion::None, |r| r.app_region)
    }

    /// The vertical radii `border-radius` wrote, `None` when it wrote none.
    pub fn radius_y(&self) -> Option<[Option<Rad>; 4]> {
        self.rare.as_ref().and_then(|r| r.radius_y)
    }

    /// The margin sides written `auto` (top, right, bottom, left).
    pub fn margin_auto(&self) -> [bool; 4] {
        self.rare.as_ref().map_or([false; 4], |r| r.margin_auto)
    }

    /// A `<path>`'s dash pattern, solid for almost every one.
    pub fn stroke_dash(&self) -> StrokeDash {
        self.rare.as_ref().map_or_else(StrokeDash::default, |r| r.stroke_dash)
    }

    /// The rarely set properties, made to write into.
    pub fn rare_mut(&mut self) -> &mut Rare {
        self.rare.get_or_insert_with(Default::default)
    }
}

/// The style subset M-series understands (a stand-in for the CSS `ComputedStyle`).
#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    pub display: Display,
    pub width: Option<Len>,
    pub height: Option<Len>,
    pub min_width: Option<Len>,
    pub max_width: Option<Len>,
    pub min_height: Option<Len>,
    pub max_height: Option<Len>,
    pub grid_columns: Vec<GridTrack>,
    pub grid_rows: Vec<GridTrack>,
    /// The line names and areas of a grid template, `None` for almost every
    /// box.
    pub grid_names: Option<Box<GridNames>>,
    /// `grid-column` / `grid-row` placement for a grid item: `(start, end)`.
    pub grid_column: (GridPlace, GridPlace),
    pub grid_row: (GridPlace, GridPlace),
    /// `grid-auto-flow` and the implicit-track sizes `grid-auto-rows`/`-columns`.
    pub grid_auto_flow: GridFlow,
    pub grid_auto_rows: Vec<Track>,
    pub grid_auto_columns: Vec<Track>,
    pub grow: f32,
    /// `flex-shrink`. CSS defaults to 1: a flex item gives up space to fit its
    /// container. `0` keeps the item's size and lets it overflow, which is the
    /// author's call, and what `overflow: clip` is for.
    pub shrink: f32,
    /// `flex-basis`. `None` = `auto` (size from width/content).
    pub basis: Option<Len>,
    /// `flex-wrap: wrap`: items that don't fit start a new line.
    pub wrap: bool,
    /// `opacity`, 0.0–1.0. Applies to the whole subtree.
    pub opacity: f32,
    /// `overflow-wrap` / `word-break`, applied to a text node's own content.
    pub text_wrap: TextWrap,
    /// `vertical-align`, for an `<image>` or `<path>` sitting in a line of text.
    pub vertical_align: VerticalAlign,
    /// `direction`: which side rows, grid columns and the text start from.
    pub direction: Direction,
    pub padding: Sides,
    pub margin: Sides,
    /// `padding` and `margin` sides written as a **percentage**, in `Sides`
    /// order (top, right, bottom, left). `Some(10.0)` is `10%` of the
    /// containing block's width, as CSS has it for all four sides, resolved
    /// by the layout; it overrides that side's px. Watchlist #6.
    pub padding_pct: [Option<f32>; 4],
    pub margin_pct: [Option<f32>; 4],
    pub border: Sides,
    pub border_color: Option<Rgba>,
    /// What is rarely set, boxed together (watchlist #41): see [`Rare`].
    pub rare: Option<Box<Rare>>,
    /// `border-style` per side, top, right, bottom, left. The cascade gives a
    /// side whose style is `none` no width, as CSS does; a `Style` built in
    /// code with a width and no style is drawn solid.
    pub border_style: [BorderStyle; 4],
    pub gap: f32,
    /// `row-gap` / `column-gap` overrides for the shorthand `gap`. `None` keeps
    /// the shorthand (`gap`) value on that axis.
    pub row_gap: Option<f32>,
    pub column_gap: Option<f32>,
    /// The gap per axis, `(column, row)`, when written as a percentage of the
    /// box's own content size on that axis; overrides the px gap there.
    pub gap_pct: [Option<f32>; 2],
    pub axis: Axis,
    pub justify: Option<Justify>,
    pub align: Option<Align>,
    /// `align-self` (flex/grid cross-axis) and `justify-self` (grid inline-axis)
    /// for this item, overriding the parent's `align-items`/`justify-items`.
    pub align_self: Option<Align>,
    pub justify_self: Option<Align>,
    /// `justify-items` (grid) and `align-content` (multi-line flex / grid).
    pub justify_items: Option<Align>,
    pub align_content: Option<Justify>,
    /// What the box does with content past its edges, taken as a whole: it
    /// clips if either axis does, and is a scroller if either axis scrolls.
    pub overflow: Overflow,
    /// An axis that differs from `overflow`: `overflow-x: hidden;
    /// overflow-y: auto` is a scroller (`overflow`) that does not scroll
    /// sideways (`overflow_x`). `None` is `overflow`. See [`Style::scrolls_x`].
    pub overflow_x: Option<Overflow>,
    pub overflow_y: Option<Overflow>,
    /// `overscroll-behavior`, per axis (x, y): `contain` or `none` keeps a
    /// scroller's leftover movement from passing to the one around it.
    pub overscroll_contain: (bool, bool),
    pub scrollbar_width: ScrollbarWidth,
    /// `scrollbar-color`: thumb, then track. Boxed, as the rarely set
    /// fields of `Style` are, to keep it small (watchlist #41).
    pub scrollbar_color: Option<Box<(Rgba, Rgba)>>,
    pub background: Option<Background>,
    /// `border-radius`, per corner (top-left, top-right, bottom-right, bottom-left).
    pub radius: Corners,
    /// The same four corners when written as a **percentage**, which cannot be
    /// resolved here: the cascade runs before there is a box. `Some(50.0)` on a
    /// corner means "half the shorter side", worked out at paint time, and
    /// overrides that corner's `radius`. As in CSS it is a percentage of the
    /// width across and of the height down, so `50%` on an oblong is an
    /// ellipse; the vertical half is in [`Rare::radius_y`].
    pub radius_pct: [Option<f32>; 4],
    /// `box-shadow`: the outer ones drawn behind the box's own background,
    /// the inset ones over it.
    pub box_shadow: Shadows,
    /// `outline`. `None` for `outline-style: none`, the initial value, and for
    /// a width of zero.
    pub outline: Option<Outline>,
    /// `transform`: an affine applied to this box and its subtree at paint time.
    /// Visual only: hit regions are not transformed.
    pub transform: Option<Transform>,
    /// `cursor`: the pointer shape over this box.
    pub cursor: Cursor,
    /// `touch-action`: which axes a scroller may still take from a finger that
    /// starts here. Read only where a gesture handler exists, since it only
    /// arbitrates between a `@drag` and a scroller.
    pub touch_action: TouchAction,
    /// `position` and its `inset` (top, right, bottom, left). `None` per side =
    /// `auto`. Only meaningful when `position: absolute`.
    pub position: Position,
    pub inset: [Option<Len>; 4],
    /// `z-index`. `None` is `auto`. CSS's rule for when it counts: on a
    /// positioned box, and on a flex or grid item whatever its `position`. On
    /// anything else it is ignored, as a browser ignores it. See `Stack`.
    pub z_index: Option<i32>,
    /// `isolation: isolate`: a stacking context and nothing else.
    pub isolate: bool,
    /// `mix-blend-mode`: how the box and its subtree, drawn as one layer,
    /// combine with what is under them.
    pub blend: BlendMode,
    /// `clip-path`, boxed: few boxes have one (watchlist #41).
    pub clip_path: Option<Box<clip::ClipPath>>,
    /// `mask-image`, boxed for the same reason.
    pub mask: Option<Box<Mask>>,
    /// `filter` and `backdrop-filter`, boxed together, likewise.
    pub filters: Option<Box<filter::Filters>>,
    /// Anchor positioning, `None` for almost every box.
    ///
    /// **Boxed on purpose.** Laid out flat it made every `Style` some 300
    /// bytes bigger, and a debug build keeps one per level of a deep
    /// recursion on the stack: `rux check` on a fresh project overflowed the
    /// main thread's (watchlist #41).
    pub anchor: Option<Box<AnchorStyle>>,
    /// `content-visibility`: whether this box's contents are laid out and
    /// drawn while it is off screen. See [`ContentVisibility`].
    pub content_visibility: ContentVisibility,
    /// `visibility: hidden` (or `collapse`): the box keeps its place and
    /// draws nothing, a tap passes through it, and it is not focusable.
    /// Inherited in the cascade, so its children are hidden too unless one
    /// says `visible`.
    pub invisible: bool,
    /// `pointer-events: none`: a pointer goes through the box to whatever is
    /// under it, and `:hover` and `:active` do not take it. A keyboard still
    /// reaches it. Inherited in the cascade.
    pub no_pointer: bool,
    /// `scroll-behavior: smooth`, on a scroller. See [`ScrollRegion::smooth`].
    pub scroll_smooth: bool,
    /// `contain-intrinsic-size`, width then height: the size a box whose
    /// contents are skipped takes in their place. Boxed, as `anchor` is.
    pub contain_intrinsic: Option<Box<[IntrinsicSize; 2]>>,
    /// `aspect-ratio` (width / height).
    pub aspect_ratio: Option<f32>,
    /// `box-sizing`: what `width` and `height` measure.
    pub box_sizing: BoxSizing,
    /// `transition`: which of this node's properties animate when they change,
    /// and how. Empty for almost every node, and free when it is: the animator
    /// only remembers nodes that declare one.
    pub transitions: Vec<Transition>,
    /// How far through an enter/leave swap this element is, when something
    /// other than the clock is driving it (a finger, normally).
    ///
    /// It rides on the node rather than being looked up because the animator
    /// identifies nodes by key-path and swaps are identified by template path;
    /// carrying the value with the element it belongs to avoids having to keep
    /// those two agreeing.
    pub swap_progress: Option<f32>,
    /// `fill`: the colour inside a `<path>`. `None` is `fill: none`.
    ///
    /// It defaults to opaque black rather than to nothing, which is SVG's rule
    /// and is the right first-five-minutes behaviour: a `<path>` written with
    /// geometry and no paint at all draws, instead of leaving an author staring
    /// at an empty box wondering which of the two they got wrong.
    pub fill: Option<Rgba>,
    /// `stroke`: the colour of the outline. `None` is no outline, which is the
    /// default, again as SVG has it.
    pub stroke: Option<Rgba>,
    /// `stroke-width`, in px.
    pub stroke_width: f32,
    /// `stroke-linecap` / `stroke-linejoin`: how an open end and a corner are
    /// finished.
    pub stroke_linecap: LineCap,
    pub stroke_linejoin: LineJoin,
    /// `fill-rule`: how a self-overlapping path decides what is inside.
    pub fill_rule: FillRule,
}

/// How the open end of a stroke is finished.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum LineCap {
    #[default]
    Butt,
    Round,
    Square,
}

/// `stroke-dasharray` and `stroke-dashoffset` of a `<path>`: the lengths of
/// the dashes and the gaps between them, in px, taken in turn and repeated
/// (an odd number of them repeats as an even number would, as in SVG). Kept
/// in place and `Copy`, so a path's paint stays so: at most [`DASH_MAX`]
/// lengths, the rest dropped. None is a solid line.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StrokeDash {
    pub len: u8,
    pub lengths: [f32; DASH_MAX],
    pub offset: f32,
}

/// How many lengths a `stroke-dasharray` keeps.
pub const DASH_MAX: usize = 8;

impl StrokeDash {
    /// The lengths in use.
    pub fn pattern(&self) -> &[f32] {
        &self.lengths[..self.len as usize]
    }
}

/// How a corner between two stroked segments is finished.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum LineJoin {
    #[default]
    Miter,
    Round,
    Bevel,
}

/// How a path that overlaps itself decides what counts as inside.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum FillRule {
    #[default]
    NonZero,
    EvenOdd,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            display: Display::Block,
            width: None,
            height: None,
            min_width: None,
            max_width: None,
            min_height: None,
            max_height: None,
            grid_columns: Vec::new(),
            grid_rows: Vec::new(),
            grid_names: None,
            grid_column: (GridPlace::Auto, GridPlace::Auto),
            grid_row: (GridPlace::Auto, GridPlace::Auto),
            grid_auto_flow: GridFlow::Row,
            grid_auto_rows: Vec::new(),
            grid_auto_columns: Vec::new(),
            grow: 0.0,
            shrink: 1.0,
            basis: None,
            wrap: false,
            opacity: 1.0,
            text_wrap: TextWrap::Normal,
            vertical_align: VerticalAlign::Baseline,
            direction: Direction::Ltr,
            padding: Sides::default(),
            margin: Sides::default(),
            padding_pct: [None; 4],
            margin_pct: [None; 4],
            border: Sides::default(),
            border_color: None,
            rare: None,
            border_style: [BorderStyle::None; 4],
            gap: 0.0,
            row_gap: None,
            column_gap: None,
            gap_pct: [None; 2],
            axis: Axis::Row,
            justify: None,
            align: None,
            align_self: None,
            justify_self: None,
            justify_items: None,
            align_content: None,
            overflow: Overflow::Visible,
            overflow_x: None,
            overflow_y: None,
            overscroll_contain: (false, false),
            scrollbar_width: ScrollbarWidth::Auto,
            scrollbar_color: None,
            background: None,
            radius: [0.0; 4],
            radius_pct: [None; 4],
            box_shadow: None,
            outline: None,
            transform: None,
            cursor: Cursor::Auto,
            touch_action: TouchAction::Auto,
            position: Position::Static,
            inset: [None; 4],
            z_index: None,
            isolate: false,
            blend: BlendMode::Normal,
            clip_path: None,
            mask: None,
            filters: None,
            anchor: None,
            content_visibility: ContentVisibility::Visible,
            invisible: false,
            no_pointer: false,
            scroll_smooth: false,
            contain_intrinsic: None,
            aspect_ratio: None,
            box_sizing: BoxSizing::ContentBox,
            transitions: Vec::new(),
            swap_progress: None,
            fill: Some(Rgba::new(0.0, 0.0, 0.0, 1.0)),
            stroke: None,
            stroke_width: 1.0,
            stroke_linecap: LineCap::Butt,
            stroke_linejoin: LineJoin::Miter,
            fill_rule: FillRule::NonZero,
        }
    }
}

/// An image carried by a leaf node. `src` is resolved to a path the painter can
/// open; the intrinsic size is filled in by the runtime (it reads the file's
/// header) and sizes the box when CSS gives no width/height.
#[derive(Clone, Debug, PartialEq)]
pub struct ImageContent {
    pub src: String,
    pub intrinsic: (f32, f32),
    /// `object-fit`: how the picture fills the content box.
    pub fit: ObjectFit,
    /// `object-position`, across then down: where it sits in the room the
    /// fit leaves. The centre unless set.
    pub position: [BgPos; 2],
    /// `@load` and `@error`, when either is written: most images have
    /// neither, so they carry one empty pointer.
    pub events: Option<Box<ImageEvents>>,
    /// `loading="lazy"`: a network picture is fetched only once its box comes
    /// within [`LAZY_MARGIN`] of the window.
    pub lazy: bool,
}

/// How near the window a `loading="lazy"` image's box must come before its
/// picture is fetched, in logical pixels: Chromium's distance on a fast
/// connection, so it is usually there by the time it is scrolled to.
pub const LAZY_MARGIN: f32 = 1250.0;

/// An `<image>`'s `@load` and `@error`, and which element it is from one
/// build to the next, so each fires once for each `src`.
#[derive(Clone, Debug, PartialEq)]
pub struct ImageEvents {
    pub key: String,
    /// `@load`, `@error`, in that order.
    pub on: [Option<Handler>; 2],
}

impl ImageEvents {
    /// The events [`ImageEvents::on`] holds, in its order.
    pub const EVENTS: [&'static str; 2] = ["load", "error"];
}

impl ImageContent {
    /// An image as CSS has it with nothing said: stretched to its box.
    pub fn new(src: String) -> Self {
        let centre = BgPos { pct: 50.0, px: 0.0 };
        ImageContent { src, intrinsic: (0.0, 0.0), fit: ObjectFit::Fill, position: [centre; 2], events: None, lazy: false }
    }

    /// Where the picture goes, `(x, y, width, height)`, in a content box at
    /// `(x, y)` `w` by `h`, for a picture `natural` pixels: sized by the fit
    /// and placed by the position. It may be larger than the box (`cover`,
    /// `none`), which then cuts it.
    pub fn placed(&self, (x, y, w, h): (f32, f32, f32, f32), natural: (f32, f32)) -> (f32, f32, f32, f32) {
        let (iw, ih) = natural;
        if iw <= 0.0 || ih <= 0.0 {
            return (x, y, w, h);
        }
        let (sx, sy) = (w / iw, h / ih);
        let (dw, dh) = match self.fit {
            ObjectFit::Fill => (w, h),
            ObjectFit::Contain => (iw * sx.min(sy), ih * sx.min(sy)),
            ObjectFit::Cover => (iw * sx.max(sy), ih * sx.max(sy)),
            ObjectFit::None => (iw, ih),
            ObjectFit::ScaleDown => {
                let s = sx.min(sy).min(1.0);
                (iw * s, ih * s)
            }
        };
        let at = |p: BgPos, room: f32| p.pct / 100.0 * room + p.px;
        (x + at(self.position[0], w - dw), y + at(self.position[1], h - dh), dw, dh)
    }
}

/// `object-fit`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ObjectFit {
    /// Stretched to the box, its proportions lost: CSS's default.
    #[default]
    Fill,
    /// As large as fits whole, its proportions kept.
    Contain,
    /// As small as covers the box, its proportions kept; the rest is cut.
    Cover,
    /// Its own size.
    None,
    /// `none` or `contain`, whichever is smaller.
    ScaleDown,
}

/// How the painter gets an image's bytes.
///
/// `rux-paint` used to call `image::open(src)`, which is a filesystem read, and
/// that is the one thing an embedded build cannot do: `rux build --release`
/// puts the documents inside the executable, where a path names nothing. The
/// layout was right and the picture was an empty box.
///
/// It could not be fixed where it was. The runtime resolves everything else
/// through its `Source`, but `rux-paint` and `rux-runtime` share no dependency
/// edge, so the provider cannot reach the painter. Both depend on this crate,
/// which is why the hook lives here: it is the only place the two can meet.
///
/// The runtime installs a reader when it loads a document, so a path becomes a
/// key resolved the same way a component or a stylesheet is. Nothing installs
/// one in a bare `rux-layout` or `rux-paint` test, and the painter falls back
/// to reading the path, which is what it always did.
///
/// Thread-local and lazy, deliberately. The alternative was carrying the bytes
/// in `ImageContent`, which would read every image on every load whether or not
/// it is ever drawn, and clone them through every rebuild of the tree. The
/// painter already caches what it decodes, so it asks once.
type ImageReader = std::rc::Rc<dyn Fn(&str) -> Option<Vec<u8>>>;

thread_local! {
    static IMAGE_READER: std::cell::RefCell<Option<ImageReader>> =
        const { std::cell::RefCell::new(None) };
}

/// The bullet a masked character is painted as.
///
/// U+2022, which is what every platform uses and what a font is certain to
/// have. Not an asterisk: that reads as a footnote and as a required-field
/// marker.
pub const SECRET_BULLET: char = '\u{2022}';

/// Replace every character of a `type="password"` value with a bullet.
///
/// **By `char`, because that is what the caret counts.** A grapheme is the
/// better unit in the abstract, but the shell steps the caret and Backspace by
/// scalar, so a grapheme mask would paint one bullet where the caret has two
/// places to stand. A second way of counting inside one field is worse than a
/// coarse one used everywhere. Whether editing should be grapheme-aware is a
/// codebase-wide question, and when it is answered this follows it.
///
/// **Lives here because both sides of the split need it.** `rux-style` masks
/// what is painted; `rux-shell` has to measure the same string to put a caret
/// in it, and the two crates share only this one. Measuring the real text
/// while painting bullets is what put the caret a third of the way along a
/// password on a phone.
pub fn mask(text: &str) -> String {
    text.chars().map(|_| SECRET_BULLET).collect()
}

/// A byte offset into a value, as a byte offset into [`mask`] of that value.
///
/// One bullet per `char`, and a bullet is three bytes in UTF-8, so this is a
/// character count rather than anything to do with the original widths.
pub fn masked_offset(value: &str, byte: usize) -> usize {
    let byte = byte.min(value.len());
    let chars = value[..byte].chars().count();
    chars * SECRET_BULLET.len_utf8()
}

/// The inverse of [`masked_offset`]: a byte offset into a mask, back into the
/// value it was made from.
///
/// Needed because a tap lands on a bullet and has to become a caret in the real
/// text.
pub fn unmasked_offset(value: &str, masked_byte: usize) -> usize {
    let chars = masked_byte / SECRET_BULLET.len_utf8();
    value.char_indices().nth(chars).map(|(i, _)| i).unwrap_or(value.len())
}

/// The most pixels one image may decode to: 48 megapixels, a 50 MP phone
/// camera's photo with room to spare, and 192 MB once it is RGBA.
///
/// An image's header says how large it is before any pixel is decoded, and a
/// small file can claim to be enormous: a PNG of one colour compresses a
/// 30000 by 30000 image into a few hundred kilobytes, and decoding it takes
/// 3.6 GB. Harmless while every image is the author's own file; a way to end
/// the app once images come from the network. The `image` crate caps one
/// allocation at 512 MiB, but the conversion to RGBA after it is unbounded.
pub const MAX_IMAGE_PIXELS: u64 = 48_000_000;

/// The longest side one image may have, whatever its area. A GPU texture has a
/// ceiling too, 16384 on current desktops and often 8192 on phones.
pub const MAX_IMAGE_SIDE: u32 = 16_384;

/// Why an image of `width` by `height` will not be drawn, or `None` if it will.
pub fn image_too_large(width: u32, height: u32) -> Option<String> {
    if width > MAX_IMAGE_SIDE || height > MAX_IMAGE_SIDE {
        return Some(format!(
            "it is {width} by {height} pixels, and a side longer than {MAX_IMAGE_SIDE} is \
             refused; scale it down"
        ));
    }
    if u64::from(width) * u64::from(height) > MAX_IMAGE_PIXELS {
        return Some(format!(
            "it is {width} by {height} pixels, over the {} megapixel limit; scale it down",
            MAX_IMAGE_PIXELS / 1_000_000
        ));
    }
    None
}

/// Install the reader the painter asks for image bytes.
pub fn set_image_reader(reader: ImageReader) {
    IMAGE_READER.with(|r| *r.borrow_mut() = Some(reader));
}

/// Forget the reader, so the painter reads paths again.
pub fn clear_image_reader() {
    IMAGE_READER.with(|r| *r.borrow_mut() = None);
}

/// How many times an image has arrived from the network. The painter keeps
/// what it could not draw as a miss, and drops those when this moves, so a
/// picture that came late is drawn rather than remembered as missing.
static IMAGES_ARRIVED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Say that an image arrived. See [`images_arrived`].
pub fn image_arrived() {
    IMAGES_ARRIVED.fetch_add(1, std::sync::atomic::Ordering::Release);
}

/// The count [`image_arrived`] moves.
pub fn images_arrived() -> u64 {
    IMAGES_ARRIVED.load(std::sync::atomic::Ordering::Acquire)
}

/// The `src` of a `<video>`'s picture, before the element's key: drawn from
/// the frame the shell last put up for it ([`rux_paint`'s `set_frame`]),
/// never read from anywhere.
pub const VIDEO_FRAME: &str = "rux-video:";

/// The `src` of a `<canvas>`'s picture, before the element's key: drawn from
/// the texture the shell puts up for it, as a `<video>`'s frame is (Mava's
/// MS-035).
pub const CANVAS_FRAME: &str = "rux-canvas:";

/// Whether `src` is a picture the shell puts up each frame (a `<video>`'s or
/// a `<canvas>`'s) rather than one read from anywhere.
pub fn is_frame(src: &str) -> bool {
    src.starts_with(VIDEO_FRAME) || src.starts_with(CANVAS_FRAME)
}

/// Whether `src` is fetched from the network (`http:` or `https:`) rather than
/// read, so the painter waits for it instead of looking on the disk.
pub fn is_remote(src: &str) -> bool {
    let lower = src.get(..8).unwrap_or(src).to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// Whether `bytes` are an SVG rather than pixels: its text, after any byte
/// order mark, white space, `<?xml …?>` declaration, comment or doctype,
/// opens with `<svg`. Read from the bytes and not the name, as a browser
/// reads a `data:` URL or a server's answer.
pub fn is_svg(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(4096)];
    let text = match std::str::from_utf8(head) {
        Ok(text) => text,
        Err(e) => std::str::from_utf8(&head[..e.valid_up_to()]).unwrap_or_default(),
    };
    let mut rest = text.trim_start_matches('\u{feff}').trim_start();
    loop {
        if rest.starts_with("<svg") {
            return true;
        }
        let Some(open) = ["<!--", "<?", "<!"].into_iter().find(|open| rest.starts_with(open)) else {
            return false;
        };
        let close = if open == "<!--" { "-->" } else { ">" };
        match rest.find(close) {
            Some(end) => rest = rest[end + close.len()..].trim_start(),
            None => return false,
        }
    }
}

/// The bytes for `src`, or `None` when no reader is installed or it has none.
///
/// `None` and "installed but empty-handed" are deliberately the same answer:
/// the painter's fallback is to read the path, and a reader that cannot find a
/// file is in no better position than the painter to say why.
pub fn read_image_bytes(src: &str) -> Option<Vec<u8>> {
    // Cloned out of the cell before the call so a reader cannot find the cell
    // already borrowed.
    let reader = IMAGE_READER.with(|r| r.borrow().clone())?;
    reader(src)
}

/// The text properties set rarely, kept together and shared, so a text that
/// sets none of them carries one empty pointer (watchlist #41).
#[derive(Clone, Debug, Default)]
pub struct TextLook {
    /// `text-decoration-color`; `None` is `currentColor`.
    pub decoration_color: Option<Rgba>,
    pub decoration_style: DecorationStyle,
    /// `text-decoration-thickness` in px; `None` is the font's own.
    pub decoration_thickness: Option<f32>,
    /// `text-underline-offset` in px below the baseline; `None` is the font's.
    pub underline_offset: Option<f32>,
    /// `text-decoration-line: overline`.
    pub overline: bool,
    /// `text-transform`. Inherits.
    pub transform: TextTransform,
    /// `text-indent` of the first line, in px, or as a percentage of the
    /// text's width. Inherits.
    pub indent: f32,
    pub indent_pct: Option<f32>,
    /// `text-indent: … each-line`: after every hard break too.
    pub indent_each_line: bool,
    /// `text-indent: … hanging`: every line but the first.
    pub indent_hanging: bool,
    /// `text-overflow: ellipsis`: a line cut by the box ends in `…`.
    pub ellipsis: bool,
    /// `line-clamp`: no more than this many lines, the last ending in `…`.
    /// Not inherited.
    pub line_clamp: Option<u32>,
    /// `text-wrap: balance`: lines of even length, as many as wrapping makes.
    /// Inherits.
    pub balance: bool,
    /// `tab-size`; `None` is CSS's 8 spaces. Inherits.
    pub tab_size: Option<TabSize>,
    /// The OpenType features `font-variant` and its longhands ask for, in
    /// `font-feature-settings` form. Inherits.
    pub variant: Option<String>,
    /// `font-feature-settings` as written, after the variant's, so it wins
    /// where they meet, as in CSS. Inherits on its own.
    pub feature_settings: Option<String>,
    /// `font-variation-settings` as written. Inherits.
    pub variation_settings: Option<String>,
    /// `font-stretch` as a percentage; `None` is 100%. Inherits.
    pub stretch: Option<f32>,
    /// `caret-color`; `None` is the text's colour. Inherits.
    pub caret_color: Option<Rgba>,
}

/// `tab-size`: how wide a tab in kept white space is, as a number of spaces
/// or a length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TabSize {
    Spaces(f32),
    Px(f32),
}

impl TabSize {
    fn bits(self) -> (bool, u32) {
        match self {
            TabSize::Spaces(n) => (true, n.to_bits()),
            TabSize::Px(px) => (false, px.to_bits()),
        }
    }
}

impl TextLook {
    /// Every field, floats by their bits, for equality and hashing.
    #[allow(clippy::type_complexity)]
    fn key(&self) -> impl PartialEq + std::hash::Hash + '_ {
        let f = |v: Option<f32>| v.map(f32::to_bits);
        let c = |v: Option<Rgba>| v.map(|c| [c.r, c.g, c.b, c.a].map(f32::to_bits));
        (
            (c(self.decoration_color), self.decoration_style, f(self.decoration_thickness), f(self.underline_offset)),
            (self.overline, self.transform, self.indent.to_bits(), f(self.indent_pct), self.indent_each_line, self.indent_hanging),
            (self.ellipsis, self.line_clamp, self.balance, self.tab_size.map(TabSize::bits)),
            (&self.variant, &self.feature_settings, &self.variation_settings, f(self.stretch), c(self.caret_color)),
        )
    }
}

impl TextLook {
    /// Every OpenType feature asked for, in `font-feature-settings` form.
    pub fn features(&self) -> Option<String> {
        match (&self.variant, &self.feature_settings) {
            (Some(v), Some(s)) => Some(format!("{v}, {s}")),
            (v, s) => v.clone().or_else(|| s.clone()),
        }
    }
}

impl PartialEq for TextLook {
    fn eq(&self, o: &Self) -> bool {
        self.key() == o.key()
    }
}

impl Eq for TextLook {}

impl std::hash::Hash for TextLook {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.key().hash(h);
    }
}

/// `text-decoration-style`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DecorationStyle {
    #[default]
    Solid,
    Double,
    Dotted,
    Dashed,
    Wavy,
}

/// `text-transform`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextTransform {
    #[default]
    None,
    Uppercase,
    Lowercase,
    Capitalize,
}

impl TextTransform {
    /// `text` in this case, letter for letter, with every byte where it was:
    /// a letter whose other case is not one letter of the same size (`ß`,
    /// whose capital is `SS`) stays as written, so carets, selections and
    /// runs keep their places. CSS would write `SS`.
    pub fn apply(self, text: &str) -> std::borrow::Cow<'_, str> {
        if self == TextTransform::None {
            return std::borrow::Cow::Borrowed(text);
        }
        let mut out = String::with_capacity(text.len());
        let mut start = true;
        for c in text.chars() {
            let up = match self {
                TextTransform::Uppercase => true,
                TextTransform::Lowercase => false,
                TextTransform::Capitalize => start,
                TextTransform::None => unreachable!(),
            };
            let changed: String = if up && (self != TextTransform::Capitalize || start) {
                c.to_uppercase().collect()
            } else if self == TextTransform::Lowercase {
                c.to_lowercase().collect()
            } else {
                c.to_string()
            };
            // One letter for one letter of the same size, or the letter as
            // written: `ß` would be the two letters `SS` in the same two
            // bytes, and a caret placed between them would be in the middle
            // of a letter of the real text.
            if changed.chars().count() == 1 && changed.len() == c.len_utf8() {
                out.push_str(&changed);
            } else {
                out.push(c);
            }
            // A word starts after anything that is not a letter or a digit.
            start = !c.is_alphanumeric() && c != '\'' && c != '\u{2019}';
        }
        std::borrow::Cow::Owned(out)
    }
}

/// One `text-shadow`: the glyphs again, moved, softened, in one colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextShadow {
    pub dx: f32,
    pub dy: f32,
    /// A blur radius, as `box-shadow`'s is: twice the Gaussian's deviation.
    pub blur: f32,
    /// `None` is `currentColor`: the colour of the text it shadows.
    pub color: Option<Rgba>,
}

/// Text carried by a leaf node.
#[derive(Clone, Debug, PartialEq)]
pub struct TextContent {
    pub text: String,
    pub font_size: f32,
    pub weight: u16,
    pub color: Rgba,
    pub align: TextAlign,
    pub wrap: TextWrap,
    /// `font-family` as a raw CSS list (e.g. `"Inter, sans-serif"`). `None` uses
    /// the system default. Inherits, like `color` and `font-size`.
    pub font_family: Option<String>,
    /// `letter-spacing` / `word-spacing`, extra px between letters / words.
    pub letter_spacing: Option<f32>,
    pub word_spacing: Option<f32>,
    /// `line-height` as an absolute pixel value; `None` uses the font metrics.
    pub line_height: Option<f32>,
    /// `font-style: italic`.
    pub italic: bool,
    /// `text-decoration: underline` / `line-through`.
    pub underline: bool,
    pub strikethrough: bool,
    /// `white-space: nowrap`: never wrap, even past the box width.
    pub nowrap: bool,
    /// Byte index of the caret, when this text is inside the focused input.
    pub caret: Option<usize>,
    /// The selected byte range (start < end, normalized), when this text is
    /// inside the focused input and its selection isn't collapsed. The painter
    /// highlights it behind the glyphs.
    pub selection: Option<(usize, usize)>,
    /// The byte range holding an in-progress IME composition, when this text is
    /// inside the focused input and something is being composed. The painter
    /// underlines it.
    ///
    /// The composed text is already inside `text`: the shell writes it into the
    /// bound signal as it is typed, exactly as a browser does to an `<input>`'s
    /// value during composition. This range only says which part of it is not
    /// committed yet, so it can be drawn as provisional rather than as text the
    /// author typed and meant.
    pub preedit: Option<(usize, usize)>,
    /// What `::selection` said for this text: the highlight behind the
    /// selected range and the colour of the glyphs inside it. `None` in either
    /// leaves that half to the platform, which is what CSS does when no rule
    /// names it.
    pub selection_style: SelectionStyle,
    /// `text-shadow`, first written on top. Inherited in the cascade.
    pub shadows: Option<std::sync::Arc<Vec<TextShadow>>>,
    /// The runs and inline boxes of a `<text>` with more than one run, `None`
    /// for plain text, which is nearly all of it. Shared, because a text is
    /// cloned into the frame's paint list every frame.
    pub rich: Option<std::sync::Arc<RichText>>,
    /// The text properties set rarely: decoration colour and style,
    /// `text-transform`, `text-indent`, `text-overflow`, font features and
    /// width, `caret-color`. `None` when none is set, which is nearly always.
    pub look: Option<std::sync::Arc<TextLook>>,
    /// `white-space`. A plain text arrives collapsed already; a run of a
    /// sentence arrives as written, and is collapsed with the runs beside it
    /// when the layout joins them.
    pub white_space: WhiteSpace,
    /// The paragraph's base direction, which decides where its lines start and
    /// how text of both directions in it is ordered. `None` takes it from the
    /// first letter with a direction, which is `dir="auto"`, and what a text
    /// field does.
    pub direction: Option<Direction>,
    /// For a run of a sentence with a `dir` of its own: its words are set
    /// apart from the sentence's, as HTML sets apart an inline element with
    /// `dir` (`unicode-bidi: isolate`). See [`Isolate`].
    pub isolate: Isolate,
}

/// How a run's words stand in the sentence's bidirectional order. An
/// isolated run is ordered on its own, in its own direction, and is one
/// neutral piece to the words around it: a Hebrew name in an English sentence
/// cannot drag the comma after it to the wrong end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Isolate {
    #[default]
    None,
    Ltr,
    Rtl,
    /// `dir="auto"`: the run's first letter with a direction decides.
    Auto,
}

impl Isolate {
    /// The Unicode isolate control that opens it, `None` for no isolation.
    /// Closed by U+2069 POP DIRECTIONAL ISOLATE.
    pub fn opener(self) -> Option<&'static str> {
        match self {
            Isolate::None => None,
            Isolate::Ltr => Some("\u{2066}"),
            Isolate::Rtl => Some("\u{2067}"),
            Isolate::Auto => Some("\u{2068}"),
        }
    }
}

/// What closes an isolate.
pub const POP_ISOLATE: &str = "\u{2069}";

/// How a field's selection is drawn: the two properties `::selection`
/// honours, and the colour of the handles a finger drags.
///
/// `::selection` gets a background and a text colour and nothing else, which
/// matches what browsers apply to a highlight: nothing that would move the
/// text.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SelectionStyle {
    pub background: Option<Rgba>,
    pub color: Option<Rgba>,
    /// The field's own `accent-color`, which CSS defines as the accent of the
    /// controls an element generates. Selection handles are exactly that.
    /// `None` leaves them the platform's accent.
    pub handle: Option<Rgba>,
}

/// What an element *is*, for assistive technology. Deliberately a small enum
/// owned by the layout rather than an `accesskit` type: the layout stays free of
/// the platform a11y crate, and only the shell translates these.
///
/// Resolved during the build, where the tag, the `type=` and the `role=`
/// attribute are all still in hand, deriving it later from painted output would
/// be guesswork.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AccessRole {
    /// Not interesting to a screen reader on its own (a plain layout box).
    #[default]
    None,
    /// Static text.
    Label,
    Heading,
    Button,
    CheckBox,
    RadioButton,
    /// `type="switch"`: on or off, announced as a switch rather than a box.
    Switch,
    /// `type="slider"`: a number chosen along a track.
    Slider,
    /// `type="date"`.
    DateInput,
    TextInput,
    /// `type="textarea"`.
    MultilineTextInput,
    /// `type="select"`.
    ComboBox,
    Image,
    /// A navigation target: `to="/path"`, or an explicit `role="link"`. Distinct
    /// from a button because a screen reader announces it differently, and
    /// because the distinction is what tells someone they are moving rather than
    /// acting.
    Link,
    /// A box that scrolls its content.
    ScrollView,
    /// A meaningful grouping (an explicit `role=` we don't map more precisely).
    Group,
}

impl AccessRole {
    /// Does this element carry meaning worth exposing at all?
    pub fn is_meaningful(self) -> bool {
        self != Self::None
    }
}

/// The accessibility facts about one node: what it is, what it's called, and what
/// state it's in. Attached during the build and carried through layout so the
/// shell can publish a tree with real geometry.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Access {
    pub role: AccessRole,
    /// The accessible *name*, what a screen reader announces. For a control this
    /// is its label, not its value.
    pub label: Option<String>,
    /// An input's placeholder. Kept apart from `label` because it is only a
    /// *fallback* name: a real label (authored `label=`, or a `<text for="…">`)
    /// must win, and labels are linked after the build, so baking the placeholder
    /// into `label` would let a hint outrank the actual label.
    pub placeholder: Option<String>,
    /// Current value, for inputs and selects.
    pub value: Option<String>,
    /// Checked state, for checkboxes and radios.
    pub checked: Option<bool>,
    /// Where `label` came from, so a patch that changes the words it was
    /// taken from can take it again. See [`NameFrom`].
    pub name_from: NameFrom,
}

/// Where an accessible name came from: written on the element, or taken from
/// the words it shows, which a patch can change without building the node.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NameFrom {
    /// An authored `label=`, a `for=` label, or anything else the words
    /// under the node do not decide.
    #[default]
    Given,
    /// A text's own words, as a sentence reads them.
    Words,
    /// All the text under a box that is a button, a link or a scroller.
    Subtree,
}

impl Access {
    /// What to announce as this element's name: its label, else its placeholder.
    pub fn name(&self) -> Option<&str> {
        self.label.as_deref().or(self.placeholder.as_deref())
    }
}

/// Which text field an `<input>` is, from its `type=`.
///
/// **One value, not a bool per type.** It was three bools (`multiline`,
/// `secret`, `search`), each added on its own, and three bools make eight
/// states of which four were ever chosen: nothing stopped a field from being a
/// password *and* a textarea, and the shell's answer to that depended on which
/// `if` it happened to check first. The spec's list of types grows by several
/// in the same release (number, and the keyboard hints beside it), which is the
/// point past which the combinations stop being hypothetical.
///
/// Only the fields a person types into. A `type="select"` is told apart by its
/// `options`, and becomes a region of its own in the layout; for one of those
/// this reads `Text` and nothing consults it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputKind {
    /// A one-line field, the default.
    #[default]
    Text,
    /// `type="textarea"`: wraps, scrolls, and `Enter` inserts a newline.
    Textarea,
    /// `type="password"`: the shown text is bullets and the clipboard is
    /// refused. The bound signal still holds the real value.
    Password,
    /// `type="search"`: only the keyboard differs, a Search key for its action.
    Search,
    /// `type="number"`: the bound signal holds a number, never text.
    ///
    /// While what is typed is not yet a number (`-`, `1.`, nothing at all)
    /// the signal keeps the last number it had, and the half-typed text lives
    /// only in the field, the way a composition does. Nothing typed is
    /// refused: a keystroke that vanishes reads as a broken keyboard.
    Number,
    /// `type="date"`: the bound signal holds `YYYY-MM-DD`, as HTML's does, or
    /// nothing. A phone opens the platform's date picker; elsewhere it is
    /// typed, with the same rule as a number: only a real date reaches the
    /// signal.
    Date,
    /// `type="datetime-local"`: `YYYY-MM-DDTHH:mm`, local time, no seconds and
    /// no zone, as HTML's holds it. A phone opens its date picker and then
    /// its time picker; elsewhere it is typed, like a date.
    DateTimeLocal,
    /// `type="time"`: `HH:mm`, 24-hour, as HTML's holds it.
    Time,
}

impl InputKind {
    /// The kind a `type=` attribute names. Anything that is not a text field of
    /// its own, `select` and an absent `type` included, is `Text`.
    pub fn from_type(ty: Option<&str>) -> Self {
        match ty {
            Some("textarea") => Self::Textarea,
            Some("password") => Self::Password,
            Some("search") => Self::Search,
            Some("number") => Self::Number,
            Some("date") => Self::Date,
            Some("datetime-local") => Self::DateTimeLocal,
            Some("time") => Self::Time,
            _ => Self::Text,
        }
    }

    /// Whether the text runs over several lines, and `Enter` breaks one.
    pub fn multiline(self) -> bool {
        self == Self::Textarea
    }

    /// Whether the text is masked, and may not leave by the clipboard.
    pub fn secret(self) -> bool {
        self == Self::Password
    }

    /// Whether the field's signal holds something narrower than text, so
    /// that what is typed reaches it only once it is one: a number, a date.
    pub fn typed(self) -> bool {
        matches!(self, Self::Number | Self::Date | Self::DateTimeLocal | Self::Time)
    }

    /// Whether a phone answers a tap with a platform picker, not a keyboard:
    /// a day, a day and a time, or a time.
    pub fn picker(self) -> bool {
        matches!(self, Self::Date | Self::DateTimeLocal | Self::Time)
    }

    /// The `type=` this kind is written as: what a picker is told to be.
    pub fn type_name(self) -> &'static str {
        match self {
            Self::Date => "date",
            Self::DateTimeLocal => "datetime-local",
            Self::Time => "time",
            Self::Number => "number",
            Self::Textarea => "textarea",
            Self::Password => "password",
            Self::Search => "search",
            Self::Text => "text",
        }
    }
}

/// A point in time to the minute, `(year, month, day, hour, minute)`, which
/// orders as time does. A date has `(0, 0)` for its time and a time of day has
/// `(0, 0, 0)` for its date, so one `min` and `max` type serves all three of
/// the date and time inputs, each kind comparing only what it has.
pub type Moment = (i32, u32, u32, u32, u32);

/// A time of day written `HH:mm`, 24-hour, as HTML writes one: `(hour,
/// minute)`. One or two digits are taken for the hour, so `9:30` typed by hand
/// is a time. Seconds are not part of it: `09:30:15` is not one yet.
pub fn parse_time(text: &str) -> Option<(u32, u32)> {
    let mut parts = text.trim().split(':');
    let (h, m) = (parts.next()?, parts.next()?);
    let digits = |s: &str, min: usize, max: usize| {
        (min..=max).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
    };
    if parts.next().is_some() || !digits(h, 1, 2) || !digits(m, 2, 2) {
        return None;
    }
    let (hour, minute): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (hour < 24 && minute < 60).then_some((hour, minute))
}

/// A date and a time, `YYYY-MM-DDTHH:mm`, as `datetime-local` holds it. A
/// space for the `T` is taken too, as a browser's field takes one.
pub fn parse_datetime(text: &str) -> Option<Moment> {
    let text = text.trim();
    let at = text.find(['T', ' '])?;
    let (y, m, d) = parse_date(&text[..at])?;
    let (hour, minute) = parse_time(&text[at + 1..])?;
    Some((y, m, d, hour, minute))
}

/// What `text` means for a field of `kind`, if it is a whole one yet.
pub fn parse_moment(kind: InputKind, text: &str) -> Option<Moment> {
    match kind {
        InputKind::Date => parse_date(text).map(|(y, m, d)| (y, m, d, 0, 0)),
        InputKind::DateTimeLocal => parse_datetime(text),
        InputKind::Time => parse_time(text).map(|(h, m)| (0, 0, 0, h, m)),
        _ => None,
    }
}

/// A moment written the way a field of `kind` holds it: the inverse of
/// [`parse_moment`].
pub fn format_moment(kind: InputKind, (y, mo, d, h, mi): Moment) -> String {
    match kind {
        InputKind::Time => format!("{h:02}:{mi:02}"),
        InputKind::DateTimeLocal => format!("{}T{h:02}:{mi:02}", format_date((y, mo, d))),
        _ => format_date((y, mo, d)),
    }
}

/// A calendar date written `YYYY-MM-DD`, as HTML writes one: `(year, month,
/// day)` if it is a day that exists, month and day counting from 1.
///
/// One or two digits are taken for the month and day, so a date typed by hand
/// as `2026-9-3` is still a date; [`format_date`] writes it back padded.
pub fn parse_date(text: &str) -> Option<(i32, u32, u32)> {
    let mut parts = text.trim().split('-');
    let (y, m, d) = (parts.next()?, parts.next()?, parts.next()?);
    let digits = |s: &str, min: usize, max: usize| {
        (min..=max).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
    };
    if parts.next().is_some() || !digits(y, 4, 4) || !digits(m, 1, 2) || !digits(d, 1, 2) {
        return None;
    }
    let (year, month, day): (i32, u32, u32) = (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    (year >= 1 && (1..=days).contains(&day)).then_some((year, month, day))
}

/// A date as `YYYY-MM-DD`, the inverse of [`parse_date`].
pub fn format_date((year, month, day): (i32, u32, u32)) -> String {
    format!("{year:04}-{month:02}-{day:02}")
}

/// Which keyboard a text field asks for: `inputmode=`, named and valued as
/// HTML names it.
///
/// **A keyboard, not a control.** An email field is a text field that happens
/// to want an `@` key, and nothing about its value, binding or rendering is
/// different. That is why these are not `type=` values: a type is a different
/// control, and claiming `email` was one would promise a distinction that
/// exists nowhere but the keyboard. Phone numbers, card numbers and one-time
/// codes are digit *strings*, which is `inputmode="numeric"` on a text field
/// and never a `number`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Keyboard {
    /// The platform's ordinary text keyboard, the default.
    #[default]
    Text,
    /// Digits only: PINs, codes, card numbers.
    Numeric,
    /// Digits and the locale's decimal separator.
    Decimal,
    /// A telephone keypad.
    Tel,
    /// A text keyboard with `@` and `.` to hand.
    Email,
    /// A text keyboard with `/` and `.` to hand.
    Url,
    /// A text keyboard whose action key searches.
    Search,
    /// No on-screen keyboard at all: the app draws its own keys.
    None,
}

impl Keyboard {
    /// Every value `inputmode=` accepts, for the error that names them.
    pub const NAMES: [&'static str; 8] =
        ["text", "numeric", "decimal", "tel", "email", "url", "search", "none"];

    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "text" => Self::Text,
            "numeric" => Self::Numeric,
            "decimal" => Self::Decimal,
            "tel" => Self::Tel,
            "email" => Self::Email,
            "url" => Self::Url,
            "search" => Self::Search,
            "none" => Self::None,
            _ => return None,
        })
    }
    /// The `inputmode` value that names it, the inverse of [`Self::parse`].
    pub fn name(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Numeric => "numeric",
            Self::Decimal => "decimal",
            Self::Tel => "tel",
            Self::Email => "email",
            Self::Url => "url",
            Self::Search => "search",
            Self::None => "none",
        }
    }
}

/// What the keyboard's action key says: `enterkeyhint=`, as HTML names it.
///
/// A label, and for two of them a behaviour: `next` and `previous` move focus
/// the way Tab does, and `done` closes the field. The rest only name what the
/// app is about to do with Enter, which is the app's business.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EnterKey {
    /// Whatever the platform shows when nobody says.
    #[default]
    Default,
    Enter,
    Done,
    Go,
    Next,
    Previous,
    Search,
    Send,
}

impl EnterKey {
    /// Every value `enterkeyhint=` accepts, for the error that names them.
    pub const NAMES: [&'static str; 7] =
        ["enter", "done", "go", "next", "previous", "search", "send"];

    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "enter" => Self::Enter,
            "done" => Self::Done,
            "go" => Self::Go,
            "next" => Self::Next,
            "previous" => Self::Previous,
            "search" => Self::Search,
            "send" => Self::Send,
            _ => return None,
        })
    }
    /// The `enterkeyhint` value that names it; `None` when it was not given.
    pub fn name(self) -> Option<&'static str> {
        Some(match self {
            Self::Default => return None,
            Self::Enter => "enter",
            Self::Done => "done",
            Self::Go => "go",
            Self::Next => "next",
            Self::Previous => "previous",
            Self::Search => "search",
            Self::Send => "send",
        })
    }
}

/// Whether the keyboard starts letters in capitals: `autocapitalize=`, as HTML
/// names it. A hint to the keyboard, never a change to what was typed; a
/// password, email or URL field takes none, as in a browser.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Autocapitalize {
    /// Whatever the keyboard does when nobody says.
    #[default]
    Default,
    /// `off` or `none`.
    Off,
    /// `on` or `sentences`: the first letter of each sentence.
    Sentences,
    /// The first letter of each word.
    Words,
    /// Every letter: number plates, codes.
    Characters,
}

impl Autocapitalize {
    /// Every value `autocapitalize=` accepts, for the error that names them.
    pub const NAMES: [&'static str; 6] = ["off", "none", "on", "sentences", "words", "characters"];

    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "off" | "none" => Self::Off,
            "on" | "sentences" => Self::Sentences,
            "words" => Self::Words,
            "characters" => Self::Characters,
            _ => return None,
        })
    }

    /// The `autocapitalize` value that names it; `None` when it was not given.
    pub fn name(self) -> Option<&'static str> {
        Some(match self {
            Self::Default => return None,
            Self::Off => "off",
            Self::Sentences => "sentences",
            Self::Words => "words",
            Self::Characters => "characters",
        })
    }
}

/// What an `<input>` says about itself beyond its type: the attributes that
/// constrain editing, what its keyboard looks like, and who to tell when
/// something happens to it.
///
/// Carried from the build to the shell on the field's [`FocusRegion`], because
/// the shell is where every one of them is enforced: it owns the keystrokes,
/// the focus and the input method. Default is an ordinary editable field that
/// tells nobody anything.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Field {
    /// `disabled`: cannot be focused, tapped or edited. A disabled field has no
    /// focus region at all, so the shell never sees one.
    pub disabled: bool,
    /// `readonly`: can be focused, selected and copied, but not changed, and
    /// raises no keyboard.
    pub readonly: bool,
    /// `maxlength`: the most text the field accepts, in UTF-16 code units as
    /// HTML counts them. Typing past it is refused; a paste is cut short.
    pub maxlength: Option<usize>,
    /// `inputmode`.
    pub keyboard: Keyboard,
    /// `enterkeyhint`.
    pub enter_key: EnterKey,
    /// `autocapitalize`.
    pub autocapitalize: Autocapitalize,
    /// `autofocus`: takes focus when it first appears, if nothing has it.
    pub autofocus: bool,
    /// `@input`: after every change to the text, however it was made.
    pub on_input: Option<Handler>,
    /// `@change`: when a changed value is committed, by leaving the field or
    /// by Enter in a one-line field.
    pub on_change: Option<Handler>,
    /// `@focus`.
    pub on_focus: Option<Handler>,
    /// `@blur`.
    pub on_blur: Option<Handler>,
    /// `@select`: the caret moved or the selection changed, by any means.
    pub on_select: Option<Handler>,
    /// A date, date-time or time field's earliest and latest value, in the
    /// field's own format. One outside them is not offered by the picker and
    /// does not reach the signal.
    pub min: Option<Moment>,
    pub max: Option<Moment>,
    /// `name=`: the key its value is sent under in a form's `event.values`.
    /// Without one, the `r-model` is.
    pub name: Option<String>,
    /// The tree path of the `role="form"` around it, the nearest one. `None`
    /// for a field in no form.
    pub form: Option<Vec<usize>>,
    /// What a submission checks. See [`Checks`].
    pub checks: Checks,
    /// The `r-model` a submission reads the value from. Set on every kind of
    /// input, the tap-toggles included, which carry no `model` of their own.
    pub bind: Option<String>,
    /// What kind of value that is. See [`Shape`].
    pub shape: Shape,
    /// `autocomplete=`: what the field holds, for the platform's autofill,
    /// as HTML's tokens. `off` keeps the field away from autofill entirely.
    pub autocomplete: Option<String>,
    /// `type="file"`: what its picker offers, and its `@cancel`. Boxed, as
    /// every input but this one has none.
    pub file: Option<Box<FileInput>>,
    /// `<audio>` and `<video>`: what the shell loads and plays for it.
    /// Boxed, as every element but these has none.
    pub media: Option<Box<Media>>,
}

/// An `<audio>` or `<video>` (`docs/13-file-input-and-media-plan.md`, B.3
/// and C.2), as the shell reads it after every build: the sound or video to
/// hold for it, how to play it, and what to run as it does. Layout ignores
/// it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Media {
    /// Which element this is from one build to the next: its sound is kept
    /// under this, and its drawn controls read it by it.
    pub key: String,
    /// `src`, as the author wrote it, or `:src` as it last read.
    pub src: String,
    pub autoplay: bool,
    pub looping: bool,
    pub muted: bool,
    /// `preload="none"`: nothing is read until the first `play()`.
    pub lazy: bool,
    /// A `<video>`: held as a `Video`, its pictures drawn by the shell.
    pub video: bool,
    /// `@play`, `@pause`, `@ended`, `@timeupdate`, `@error`,
    /// `@loadedmetadata`, in that order.
    pub on: [Option<Handler>; 6],
}

impl Media {
    /// The events [`Media::on`] holds, in its order.
    pub const EVENTS: [&'static str; 6] = ["play", "pause", "ended", "timeupdate", "error", "loadedmetadata"];
}

/// What an `<input type="file">` asks of the platform's picker
/// (`docs/12-file-input-proposal.md`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileInput {
    /// `accept=`, as written: extensions, media types and `image/*`-style
    /// families, comma-separated. Empty for any file.
    pub accept: String,
    /// `multiple`: the model holds a list of files.
    pub multiple: bool,
    /// `capture=`: on a phone, the camera or recorder instead of the picker.
    pub capture: Option<String>,
    /// `@cancel`: the picker closed with nothing chosen.
    pub on_cancel: Option<Handler>,
}

/// HTML's `autocomplete` field names Rux passes on, with the Android autofill
/// hint each one becomes. Android's own names where the platform has one,
/// and AndroidX's `HintConstants` where only it does; autofill services read
/// both.
pub const AUTOCOMPLETE: &[(&str, &str)] = &[
    ("username", "username"),
    ("current-password", "password"),
    ("new-password", "newPassword"),
    ("email", "emailAddress"),
    ("tel", "phone"),
    ("tel-national", "phoneNational"),
    ("name", "name"),
    ("given-name", "personGivenName"),
    ("family-name", "personFamilyName"),
    ("street-address", "postalAddress"),
    ("address-line1", "streetAddress"),
    ("address-level1", "addressRegion"),
    ("address-level2", "addressLocality"),
    ("country-name", "addressCountry"),
    ("postal-code", "postalCode"),
    ("cc-name", "personName"),
    ("cc-number", "creditCardNumber"),
    ("cc-exp", "creditCardExpirationDate"),
    ("cc-exp-month", "creditCardExpirationMonth"),
    ("cc-exp-year", "creditCardExpirationYear"),
    ("cc-csc", "creditCardSecurityCode"),
    ("bday", "birthDateFull"),
    ("one-time-code", "smsOTPCode"),
];

/// Tokens that may come before a field name and change nothing on a phone:
/// which address, which phone. `on` says only that autofill is welcome.
pub const AUTOCOMPLETE_MODIFIERS: &[&str] =
    &["on", "shipping", "billing", "home", "work", "mobile", "fax", "pager"];

/// The Android autofill hints for a field, from its `autocomplete` or, with
/// none, from what it is: a password, or an email or phone keyboard.
/// Empty for `autocomplete="off"`, which [`Field::autofill`] also refuses.
impl Field {
    /// For [`Node::field`]: `None` when every attribute is the default.
    pub fn boxed(self) -> Option<Box<Field>> {
        (self != Field::default()).then(|| Box::new(self))
    }
}

impl Node {
    /// This element's control attributes, the defaults for anything that is
    /// not a control.
    pub fn field(&self) -> &Field {
        // One for each thread, since a field's handlers belong to theirs.
        thread_local! {
            static NONE: &'static Field = Box::leak(Box::default());
        }
        self.field.as_deref().unwrap_or_else(|| NONE.with(|none| *none))
    }
}

pub fn autofill_hints(field: &Field, kind: InputKind) -> Vec<&'static str> {
    if let Some(tokens) = &field.autocomplete {
        let hints: Vec<&'static str> = tokens
            .split_whitespace()
            .filter_map(|t| AUTOCOMPLETE.iter().find(|(name, _)| name.eq_ignore_ascii_case(t)))
            .map(|(_, hint)| *hint)
            .collect();
        if !hints.is_empty() || tokens.trim().eq_ignore_ascii_case("off") {
            return hints;
        }
    }
    match (kind, field.keyboard) {
        (InputKind::Password, _) => vec!["password"],
        (_, Keyboard::Email) => vec!["emailAddress"],
        (_, Keyboard::Tel) => vec!["phone"],
        _ => Vec::new(),
    }
}

impl Field {
    /// Whether the platform's autofill may see and fill this field: not
    /// `autocomplete="off"`, and something a person could type into.
    pub fn autofill(&self) -> bool {
        !self.disabled
            && !self.readonly
            && !self.autocomplete.as_deref().is_some_and(|a| a.trim().eq_ignore_ascii_case("off"))
    }
}

/// What kind of value a field holds, which decides how its checks read it and
/// what `event.values` carries for it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    /// Text, as every text field, a select and a radio group hold.
    #[default]
    Text,
    /// On or off: a checkbox or a switch.
    Flag,
    /// A number field or a slider.
    Number,
    /// `type="file"`: a `File`, or a list of them, or nothing.
    File,
}

/// The constraints a field states about its value, checked when its form is
/// submitted and matched by `:invalid` once the person has been through it.
///
/// An empty field fails only `required`: every other check is about a value
/// that is there, as HTML has it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Checks {
    /// `required`: not empty; for a checkbox or switch, on.
    pub required: bool,
    /// `minlength`, in UTF-16 code units like `maxlength`.
    pub minlength: Option<usize>,
    /// `pattern`: a regular expression the *whole* value matches.
    pub pattern: Option<String>,
    /// A number field's `min` and `max`.
    pub low: Option<f64>,
    pub high: Option<f64>,
}

/// A node in the view tree: a style, optional text, children, and an optional
/// `@tap` handler (raw handler source, run by the shell on tap).
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub style: Style,
    /// Boxed: a `TextContent` is some 300 bytes and most nodes have none,
    /// and a `Node` is held at every level of a build (watchlist #41).
    pub text: Option<Box<TextContent>>,
    /// `<image src=…>`.
    pub image: Option<ImageContent>,
    /// `<path d=…>`: vector geometry in the element's own box, drawn with the
    /// `fill` and `stroke` its style resolved to.
    pub path: Option<PathContent>,
    /// A checkmark stroked to fill this box, in the given colour. Drawn as a
    /// path rather than a font glyph, since ✓ is whatever the system font happens to
    /// ship, which is not a control mark.
    pub tick: Option<Rgba>,
    pub children: Vec<Node>,
    pub on_tap: Option<Handler>,
    /// `@press`, `@release`, `@longpress`, `@swipe`, `@drag`. Empty for almost
    /// every node, so a `Vec` rather than five more `Option<String>` fields.
    pub gestures: Vec<(Gesture, Handler)>,
    /// `@key`: runs on a key press while focus is on this element or inside
    /// it. See the shell's `dispatch_key`.
    pub on_key: Option<Handler>,
    /// `r-model` signal name for `<input>` nodes (focus target + edit binding).
    pub model: Option<String>,
    /// Which text field an `<input>` is. See [`InputKind`].
    pub kind: InputKind,
    /// An `<input>`'s attributes and handlers, `None` where they are all the
    /// defaults, which is every element but a control: a `Field` is 328
    /// bytes, and a `Node` is held by value at every level of the recursive
    /// build (watchlist #41). Read it through [`Node::field`]; write it with
    /// [`Field::boxed`].
    pub field: Option<Box<Field>>,
    /// `type="select"`: the bound `:options`, so the shell can open a dropdown.
    pub options: Option<Vec<String>>,
    /// Labels, disabled rows and a numeric model, for options written as
    /// `{ value, label, disabled }`.
    pub option_meta: Option<std::sync::Arc<OptionMeta>>,
    /// `r-show="false"`: laid out (space reserved) but not painted.
    pub hidden: bool,
    /// `id="…"`: a stable identifier a label's `for=` can target.
    pub id: Option<String>,
    /// `for="…"` on a label, the `id` of the input it labels. Resolved at build
    /// time (the label inherits its target's `@tap`), so tapping the label toggles
    /// the target the same way tapping the target would.
    pub label_for: Option<String>,
    /// A label whose `for=` targets a *text* input: the target input's `r-model`.
    /// The layout emits a `FocusRegion` here so tapping the label focuses that input
    /// (the caret lands in the input itself, matched by model).
    pub focus_model: Option<String>,
    /// This node's tree path, set only when some `:hover`/`:active` rule could
    /// match it. The layout emits a [`StateRegion`] for such nodes so the shell can
    /// tell what the pointer is over and hand the path back as interaction state.
    /// `None`: the common case, costs nothing.
    pub state_path: Option<Vec<usize>>,
    /// This node's tree path, set on anything keyboard focus can land on that
    /// is not a text field (a `@tap` box, a select). The layout hands it to
    /// the [`FocusItem`], and the shell hands it back as the focused path, so
    /// `:focus` can match an element that has no `r-model` to be known by.
    pub focus_path: Option<Vec<usize>>,
    /// What this element is, for assistive technology.
    pub access: Access,
    /// Which component instance this node belongs to, when it is inside one.
    ///
    /// A component's own state is private to the instance, so a handler written
    /// in a component has to say which instance it is running in: two `<panel>`
    /// elements are two separate sets of state, and the handler text is
    /// identical in both.
    pub instance: Option<String>,
    /// `r-key` on an `r-for` row: which *item* this node stands for, rather than
    /// which slot it happens to occupy.
    ///
    /// Without it a list is identified by position, so reordering the data moves
    /// every row's identity by one and anything attached to a row (the caret,
    /// most visibly) stays behind with the slot. The runtime uses this to follow
    /// a row across a reorder. Layout itself ignores it.
    pub key: Option<String>,
    /// `role="form"`: what submitting this form runs. See [`Form`]. Layout
    /// ignores it; the runtime finds it by the node's path.
    pub form: Option<Form>,
}

/// A `<view role="form">`: the handlers its submission runs.
///
/// The role only says which fields belong together. What happens when they
/// are sent is the `@submit` the author wrote, and a submission whose fields
/// fail their checks runs `@invalid` instead, as HTML refuses to submit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Form {
    /// `@submit`, handed `event.values`.
    pub on_submit: Option<Handler>,
    /// `@invalid`, handed `event.errors` and `event.values`.
    pub on_invalid: Option<Handler>,
}

impl Node {
    /// What this element is to dragging and dropping, if anything.
    pub fn dnd(&self) -> Option<&Dnd> {
        self.style.rare.as_ref().and_then(|r| r.dnd.as_deref())
    }

    /// What `@scroll` and `@scrollend` run on this element, if it has either.
    pub fn scroll_events(&self) -> Option<&ScrollEvents> {
        self.style.rare.as_ref().and_then(|r| r.scroll_events.as_deref())
    }

    pub fn new(style: Style) -> Self {
        Self {
            style,
            text: None,
            image: None,
            path: None,
            tick: None,
            children: Vec::new(),
            on_tap: None,
            gestures: Vec::new(),
            on_key: None,
            model: None,
            kind: InputKind::Text,
            field: None,
            options: None,
            option_meta: None,
            hidden: false,
            id: None,
            label_for: None,
            focus_model: None,
            state_path: None,
            focus_path: None,
            access: Access::default(),
            instance: None,
            key: None,
            form: None,
        }
    }

    pub fn text(style: Style, text: TextContent) -> Self {
        Self {
            style,
            text: Some(Box::new(text)),
            image: None,
            path: None,
            tick: None,
            children: Vec::new(),
            on_tap: None,
            gestures: Vec::new(),
            on_key: None,
            model: None,
            kind: InputKind::Text,
            field: None,
            options: None,
            option_meta: None,
            hidden: false,
            id: None,
            label_for: None,
            focus_model: None,
            state_path: None,
            focus_path: None,
            access: Access::default(),
            instance: None,
            key: None,
            form: None,
        }
    }

    pub fn image(style: Style, image: ImageContent) -> Self {
        Self {
            style,
            text: None,
            image: Some(image),
            path: None,
            tick: None,
            children: Vec::new(),
            on_tap: None,
            gestures: Vec::new(),
            on_key: None,
            model: None,
            kind: InputKind::Text,
            field: None,
            options: None,
            option_meta: None,
            hidden: false,
            id: None,
            label_for: None,
            focus_model: None,
            state_path: None,
            focus_path: None,
            access: Access::default(),
            instance: None,
            key: None,
            form: None,
        }
    }

    /// A `<path>` leaf.
    ///
    /// Its geometry is in the element's own coordinates, so the box CSS gives
    /// it is what the drawing sits in. Nothing about the path changes the box:
    /// see the note on `PaintKind::Path` for why that is the whole design.
    pub fn path(style: Style, path: PathContent) -> Self {
        Self {
            style,
            text: None,
            image: None,
            path: Some(path),
            tick: None,
            children: Vec::new(),
            on_tap: None,
            gestures: Vec::new(),
            on_key: None,
            model: None,
            kind: InputKind::Text,
            field: None,
            options: None,
            option_meta: None,
            hidden: false,
            id: None,
            label_for: None,
            focus_model: None,
            state_path: None,
            focus_path: None,
            access: Access::default(),
            instance: None,
            key: None,
            form: None,
        }
    }

    pub fn with(mut self, child: Node) -> Self {
        self.children.push(child);
        self
    }
}

/// A resolved, absolutely-positioned box: an optional fill and an optional
/// border, sharing one rounded-rect geometry.
#[derive(Clone, Debug, PartialEq)]
pub struct PaintRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub background: Option<Background>,
    pub radius: Corners,
    /// The vertical radius of each corner when any is not circular; `None`
    /// takes `radius` for both.
    pub radius_y: Option<Corners>,
    /// Border width **per side** (all zero = none).
    ///
    /// This used to be one `f32` filled from `style.border.top`, so the three
    /// other sides were computed by the cascade and then thrown away here. A
    /// `border-bottom: 6px` drew nothing at all, and a `border-top: 6px` drew a
    /// box on all four sides. Both were silent, and `border-bottom` is offered
    /// by the editor's completion list, which is supposed to mean it works.
    pub border: Sides,
    pub border_color: Option<Rgba>,
}

/// A resolved, absolutely-positioned text block.
#[derive(Clone, Debug, PartialEq)]
pub struct PaintText {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub content: TextContent,
}

/// A checkmark stroked inside its laid-out box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaintTick {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub color: Rgba,
}

/// Vector geometry, positioned at its laid-out box's content corner.
#[derive(Clone, Debug, PartialEq)]
pub struct PaintPath {
    pub x: f32,
    pub y: f32,
    pub content: PathContent,
    pub paint: PathPaint,
}

/// An image scaled to fill its laid-out box.
#[derive(Clone, Debug, PartialEq)]
pub struct PaintImage {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub content: ImageContent,
}

/// A drawable item in painter's order (parents before children).
#[derive(Clone, Debug, PartialEq)]
pub enum Paint {
    Rect(PaintRect),
    /// A background with image layers. See [`PaintBackground`].
    Background(PaintBackground),
    /// A dashed, dotted, double or 3D border. See [`PaintBorder`].
    Border(PaintBorder),
    Text(PaintText),
    /// A text's glyphs in one colour, whatever its runs' colours: a
    /// `text-shadow`.
    Ink(PaintText, Rgba),
    Image(PaintImage),
    Path(PaintPath),
    Tick(PaintTick),
    /// A blurred `box-shadow`, drawn behind its box. Geometry already has the
    /// offset and spread applied. `cut` is the box itself: CSS draws an outer
    /// shadow only outside it, so a box with no background shows a ring and
    /// not a filled block.
    Shadow {
        cut: Option<ShadowCut>,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        radius: f32,
        blur: f32,
        color: Rgba,
    },
    /// An `inset` `box-shadow`: `color` over the padding box (`x`, `y`,
    /// `width`, `height`, rounded by `radius`), except for a blurred hole,
    /// `hole` as `(x, y, width, height)` rounded by `hole_radius`.
    InsetShadow {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        radius: Corners,
        radius_y: Option<Corners>,
        hole: (f32, f32, f32, f32),
        hole_radius: f32,
        blur: f32,
        color: Rgba,
    },
    /// Begin clipping subsequent items to this rounded rect (overflow: clip).
    PushClip {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        radius: Corners,
        radius_y: Option<Corners>,
    },
    /// Begin clipping subsequent items to this outline (`clip-path`), in
    /// absolute coordinates. Ended by [`Paint::PopClip`] like any clip.
    PushShapeClip {
        commands: std::sync::Arc<[PathCmd]>,
        evenodd: bool,
    },
    /// Keep what the open layer holds only where `image`, laid over this
    /// box, is opaque (or light, for `luminance`): `mask-image`. Comes just
    /// before the [`Paint::PopOpacity`] that closes the layer.
    MaskWith {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        image: Background,
        luminance: bool,
        /// The window, which the mask's layer covers: outside the box, the
        /// mask is transparent, so nothing there shows.
        view: (f32, f32),
    },
    /// Draw everything up to the matching [`Paint::PopFilter`] apart, then
    /// put it through these steps (`filter`) and draw the result in its
    /// place. A renderer that cannot draw apart draws it unfiltered.
    PushFilter {
        ops: std::sync::Arc<[filter::FilterOp]>,
        /// Where everything inside is drawn, `(x, y, width, height)`, when
        /// that is known to be less than the window: a blurred
        /// `text-shadow` is drawn apart in its own small corner.
        bounds: Option<(f32, f32, f32, f32)>,
    },
    PopFilter,
    /// `backdrop-filter`: what is drawn so far, put through these steps, in
    /// this box with its corners rounded, under the box's own paint.
    Backdrop {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        radius: Corners,
        radius_y: Option<Corners>,
        ops: std::sync::Arc<[filter::FilterOp]>,
    },
    /// End the most recent clip.
    PopClip,
    /// `background-clip: text`: `fill` drawn through the glyphs of `text`,
    /// spread over `rect`, the box, as the box's background would have been.
    TextFill {
        text: PaintText,
        fill: Background,
        rect: (f32, f32, f32, f32),
    },
    /// Begin an affine `transform` on the subtree. The matrix already has the
    /// transform-origin baked in, so it applies directly to absolute coords.
    PushTransform(Transform),
    /// End the most recent transform.
    PopTransform,
    /// Begin a layer over the subtree, faded by `alpha` (`opacity`) and
    /// combined with what is under it by `blend` (`mix-blend-mode`). The shape
    /// is the whole viewport, so the layer fades without also clipping.
    PushOpacity {
        alpha: f32,
        blend: BlendMode,
        width: f32,
        height: f32,
    },
    /// End the most recent opacity layer.
    PopOpacity,
}

/// `mask-image`: how much of the box and its subtree shows, at each point,
/// from an image or a gradient laid over its border box.
#[derive(Clone, Debug, PartialEq)]
pub struct Mask {
    pub image: Background,
    /// `mask-mode: luminance`: how light the mask is, rather than how
    /// opaque, which is what an image or a gradient means by default.
    pub luminance: bool,
}

/// `border-style`, one side's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BorderStyle {
    #[default]
    None,
    Hidden,
    Solid,
    Dashed,
    Dotted,
    Double,
    Groove,
    Ridge,
    Inset,
    Outset,
}

impl BorderStyle {
    pub fn parse(s: &str) -> Option<BorderStyle> {
        Some(match s {
            "none" => BorderStyle::None,
            "hidden" => BorderStyle::Hidden,
            "solid" => BorderStyle::Solid,
            "dashed" => BorderStyle::Dashed,
            "dotted" => BorderStyle::Dotted,
            "double" => BorderStyle::Double,
            "groove" => BorderStyle::Groove,
            "ridge" => BorderStyle::Ridge,
            "inset" => BorderStyle::Inset,
            "outset" => BorderStyle::Outset,
            _ => return None,
        })
    }

    /// Drawn as a plain solid line: `solid` itself, and the styles that are
    /// no line at all, which only a `Style` built in code reaches with a width.
    pub fn is_solid(self) -> bool {
        matches!(self, BorderStyle::None | BorderStyle::Hidden | BorderStyle::Solid)
    }
}

/// A background with image layers, drawn under the box's border. The box is
/// its border box; `border` and `padding` find its other two inside it.
#[derive(Clone, Debug, PartialEq)]
pub struct PaintBackground {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub radius: Corners,
    /// The vertical radius of each corner when any is not circular; `None`
    /// takes `radius` for both.
    pub radius_y: Option<Corners>,
    pub border: Sides,
    pub padding: Sides,
    /// Where a `fixed` layer is placed: the window.
    pub view: (f32, f32, f32, f32),
    /// Where a `local` layer is placed: the box's scrolled content, its
    /// padding box moved by the scroll and as large as what it scrolls.
    pub local: (f32, f32, f32, f32),
    pub layers: std::sync::Arc<BgLayers>,
}

/// A border that is not plain solid on every side, drawn over the box's
/// background on its own.
#[derive(Clone, Debug, PartialEq)]
pub struct PaintBorder {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub radius: Corners,
    /// The vertical radius of each corner when any is not circular; `None`
    /// takes `radius` for both.
    pub radius_y: Option<Corners>,
    pub border: Sides,
    pub styles: [BorderStyle; 4],
    /// Per side, top, right, bottom, left.
    pub colors: [Rgba; 4],
}

/// `box-sizing`, `content-box` by default as in CSS. Until 2026-10-23 the
/// default was Taffy's `border-box`, taken without a decision.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BoxSizing {
    /// `width` is the border box: padding and border are inside it.
    BorderBox,
    /// `width` is the content box, CSS's initial value.
    #[default]
    ContentBox,
}

/// `mix-blend-mode`: CSS's separable and non-separable blend modes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BlendMode {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
}

/// How far a scroller's content has travelled, in logical pixels. Positive
/// moves the content up / left, i.e. `y` is "how far down the content we are".
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Offset {
    pub x: f32,
    pub y: f32,
}

/// Which scroller a box belongs to, for `scrollIntoView`.
///
/// **By content, not by what is currently on screen.** The obvious test is
/// whether the scroller's visible rectangle contains the box, and it is wrong in
/// exactly the case the call exists for: an element scrolled past the bottom
/// sits *outside* that rectangle, so no scroller claims it and nothing moves.
/// A message list that reveals its newest row silently did nothing, and the only
/// reveals that worked were the ones already a nudge away from being visible.
///
/// So the comparison is against the scroller's content extent, which is where
/// its children actually are. `x`/`y` on a region are already shifted by the
/// current offset, so the content starts one offset *above* the visible edge.
///
/// The innermost match wins, `scrolls` being in tree order, which is the one
/// whose offset moves this box.
pub fn containing_scroller(
    scrolls: &[ScrollRegion],
    offsets: &[Offset],
    x: f32,
    y: f32,
) -> Option<usize> {
    scrolls.iter().rposition(|s| {
        let off = offsets.get(s.id).copied().unwrap_or_default();
        // A right-to-left box's content ends at its right edge, plus the offset.
        let cx = if s.rtl { s.x + s.width + off.x - s.content_width } else { s.x - off.x };
        let cy = s.y - off.y;
        x >= cx && y >= cy && x <= cx + s.content_width && y <= cy + s.content_height
    })
}

impl Offset {
    pub fn clamp_to(self, max: Offset) -> Offset {
        Offset {
            x: self.x.clamp(0.0, max.x),
            y: self.y.clamp(0.0, max.y),
        }
    }
}

/// A box with `resize`: where it is, which way it may be dragged, and its
/// path, by which the shell keeps the size it was dragged to. Drawn through
/// its box's transform and opacity, as a scrollbar is.
#[derive(Clone, Debug)]
pub struct ResizeRegion {
    pub path: Vec<usize>,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub axes: (bool, bool),
    pub transform: Option<Transform>,
    pub alpha: f32,
}

/// A scrollable box. `id` is its index in tree order, stable across rebuilds
/// as long as the tree's shape is, which is what the shell keys offsets by.
#[derive(Clone, Debug)]
pub struct ScrollRegion {
    /// The box's child-index path, which is how the shell finds its node (for
    /// `@scroll`) and a script's `el.scrollLeft` finds this region.
    pub path: std::sync::Arc<[usize]>,
    /// The accumulated `transform` in force where this box sits, and the
    /// accumulated `opacity`.
    ///
    /// Scrollbars are drawn *outside* the paint list, over the content,
    /// because a scroller clips its own children and would eat them.
    /// That means they do not inherit the transform and opacity stack the paint
    /// list carries, and until these were recorded they did not follow at all:
    /// a page transitioning at `opacity: 0` still showed its scrollbar at full
    /// strength, sitting over whatever it was transitioning away from.
    pub transform: Option<Transform>,
    pub alpha: f32,
    pub id: usize,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// The size of the content inside, which may exceed the box on either axis.
    pub content_width: f32,
    pub content_height: f32,
    /// How far the content can travel on each axis: content - visible (>= 0).
    pub max: Offset,
    /// The id of the scroller this one sits inside, if any. With
    /// [`FocusItem::scroll`] it is the chain of scrollers that hold an
    /// element, which is the only chain that should move to show it.
    pub within: Option<usize>,
    /// Whether its content starts at the right (`direction: rtl`). Its offset
    /// is still how far it has scrolled from its start, so a larger `x` shows
    /// more of what lies to the left; whatever moves it by the pointer or the
    /// keyboard turns the sign round on that axis, and its thumb starts at the
    /// right.
    pub rtl: bool,
    /// Per axis (x, y), whether movement it cannot take stays with it rather
    /// than passing to the scroller around it: `overscroll-behavior: contain`
    /// or `none`.
    pub contain: (bool, bool),
    /// How its scrollbars are drawn: `scrollbar-width` and `scrollbar-color`.
    pub bar: Scrollbar,
    /// `scroll-behavior: smooth`: a scroll a script or the keyboard's focus
    /// asks for glides there rather than jumps. A wheel or a finger is
    /// never smoothed, as in CSS.
    pub smooth: bool,
    /// Where it comes to rest, with `scroll-snap-type`. See [`Snap`].
    pub snap: Option<std::sync::Arc<Snap>>,
}

/// `scrollbar-width` and `scrollbar-color` for one scroller.
#[derive(Clone, Copy, Debug, Default)]
pub struct Scrollbar {
    pub width: ScrollbarWidth,
    /// The thumb's colour and the track's, as `scrollbar-color` writes them.
    /// `None` is `auto`: the shell's own.
    pub color: Option<(Rgba, Rgba)>,
}

/// `scroll-snap-type`: which axes of a scroller come to rest on its snap
/// points, and whether they always do (`mandatory`) or only when one is near
/// (`proximity`, CSS's default).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SnapType {
    pub x: bool,
    pub y: bool,
    pub mandatory: bool,
}

/// One axis of `scroll-snap-align`: which edge of a box meets the same edge
/// of its scroller's view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SnapAlign {
    #[default]
    None,
    Start,
    Center,
    End,
}

/// A box its scroller can come to rest on: `scroll-snap-align` (block, then
/// inline), `scroll-snap-stop: always`, and `scroll-margin`, which grows the
/// box for snapping alone.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SnapArea {
    pub align: [SnapAlign; 2],
    pub always: bool,
    pub margin: Sides,
}

/// Where a scroller can come to rest, as offsets it can take, worked out from
/// the snap areas inside it. See [`SnapType`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snap {
    pub mandatory: bool,
    /// Per axis, sorted; `true` beside one that a fling may not pass.
    pub x: Vec<(f32, bool)>,
    pub y: Vec<(f32, bool)>,
}

/// `scrollbar-width`: `auto`, `thin`, or `none`, which draws no bar and still
/// scrolls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScrollbarWidth {
    #[default]
    Auto,
    Thin,
    None,
}

impl ScrollRegion {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.width && py >= self.y && py <= self.y + self.height
    }

    /// Whether this box scrolls at all on either axis.
    pub fn scrollable(&self) -> bool {
        self.max.x > 0.0 || self.max.y > 0.0
    }
}

/// One thing a finger can do to an element, beyond tapping it.
///
/// `@tap` stays separate because it is not a pointer event: it is the finished
/// gesture, it is what a keyboard activation produces, and it is what `tap()`
/// from script synthesises. Everything here is raw pointer traffic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Gesture {
    /// A finger or button went down on this element.
    Press,
    /// It came up again, whether or not it stayed still enough to be a tap.
    Release,
    /// It stayed down, and still, for long enough.
    LongPress,
    /// It travelled far enough in one direction and left. Discrete: it reports
    /// once, at the end, with a direction.
    Swipe,
    /// It is moving with the button or finger down. Reports at the start, on
    /// every move, and at the end.
    Drag,
    /// The secondary button went down and came up, or a long press on touch,
    /// or the Menu key. A finished event like `@tap`, not raw pointer traffic.
    ContextMenu,
    /// Two taps close in time and place. Reports after the second `@tap`.
    DoubleTap,
    /// The wheel (or a touchpad's two-finger scroll) turned with the pointer
    /// over the box. Goes to the nearest element above the pointer with
    /// `@wheel`; one that answers `false` takes the wheel, and the page does
    /// not also scroll (Mava's MS-019).
    Wheel,
    /// Two fingers have landed on the box: a pinch, a rotate or a pan begins.
    /// `@gesturestart`, `@gesturechange` and `@gestureend` are one two-finger
    /// gesture and never start a press.
    GestureStart,
    /// Either finger moved: how far the pair has scaled and turned.
    GestureChange,
    /// One of the two fingers lifted, or the system took them.
    GestureEnd,
    /// The pointer moved over the box, whatever button is or is not held.
    /// Raw traffic like `@wheel`: it goes to the nearest element above the
    /// pointer with `@pointermove` and never starts a press (Mava's MS-036 and
    /// MS-038).
    PointerMove,
}

impl Gesture {
    /// Whether this is part of a press (`@press` to `@drag`). The two finished
    /// events are routed by their own owners and never start a press.
    pub fn starts_press(self) -> bool {
        !matches!(
            self,
            Gesture::ContextMenu | Gesture::DoubleTap | Gesture::Wheel | Gesture::GestureStart | Gesture::GestureChange | Gesture::GestureEnd | Gesture::PointerMove
        )
    }

    /// Whether this is one of the three of the two-finger gesture.
    pub fn is_two_finger(self) -> bool {
        matches!(self, Gesture::GestureStart | Gesture::GestureChange | Gesture::GestureEnd)
    }

    /// The attribute that declares it, without the `@`.
    pub fn from_attr(name: &str) -> Option<Self> {
        match name {
            "press" => Some(Gesture::Press),
            "release" => Some(Gesture::Release),
            "longpress" => Some(Gesture::LongPress),
            "swipe" => Some(Gesture::Swipe),
            "drag" => Some(Gesture::Drag),
            "contextmenu" => Some(Gesture::ContextMenu),
            "doubletap" => Some(Gesture::DoubleTap),
            "wheel" => Some(Gesture::Wheel),
            "gesturestart" => Some(Gesture::GestureStart),
            "gesturechange" => Some(Gesture::GestureChange),
            "gestureend" => Some(Gesture::GestureEnd),
            "pointermove" => Some(Gesture::PointerMove),
            _ => None,
        }
    }
}

/// One of the events of a drag that carries something from one box to another.
///
/// Apart from [`Gesture`] because these are not raw pointer traffic on the
/// element that was pressed: they go to the source and to the box it is over,
/// and none of them starts a press.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DragEvent {
    /// On the source, when the drag is picked up.
    Start,
    /// On the source, at every pointer move of the drag.
    Move,
    /// On a target, when the dragged thing comes over it.
    Enter,
    /// On a target, on entering and again each time the slot changes.
    Over,
    /// On a target, when the dragged thing leaves it, or the drag ends over it
    /// without a drop.
    Leave,
    /// On a target, when the dragged thing is let go over it.
    Drop,
    /// On the source, when the drag is over, dropped or not.
    End,
}

impl DragEvent {
    /// In the order they are dispatched and listed.
    pub const ALL: [DragEvent; 7] = [
        DragEvent::Start,
        DragEvent::Move,
        DragEvent::Enter,
        DragEvent::Over,
        DragEvent::Leave,
        DragEvent::Drop,
        DragEvent::End,
    ];

    /// The attribute that declares it, without the `@`.
    pub fn name(self) -> &'static str {
        match self {
            DragEvent::Start => "dragstart",
            DragEvent::Move => "dragmove",
            DragEvent::Enter => "dragenter",
            DragEvent::Over => "dragover",
            DragEvent::Leave => "dragleave",
            DragEvent::Drop => "drop",
            DragEvent::End => "dragend",
        }
    }

    pub fn from_attr(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|e| e.name() == name)
    }
}

/// What an element is to dragging and dropping: a source of something, a
/// handle that picks its source up, a place something can be put, or several.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dnd {
    /// `drag-data`: this element can be picked up, and this is what it carries,
    /// as a literal of the script language. Equal values are equal text, which
    /// is how `:dragging` finds the thing being dragged again after a list has
    /// been rebuilt around it.
    pub data: Option<String>,
    /// `drag-group`, on a source.
    pub group: Option<String>,
    /// `drag-handle`: a press here picks up the source this is inside. A
    /// source with a handle anywhere inside it is picked up by a handle only.
    pub handle: bool,
    /// `drop-group`, on a target: the group of source it takes. With none, a
    /// source with no group.
    pub accepts: Option<String>,
    /// `@dragstart` and the rest, by event.
    pub handlers: Vec<(DragEvent, Handler)>,
}

impl Dnd {
    /// Whether this element can be picked up.
    pub fn is_source(&self) -> bool {
        self.data.is_some()
    }

    /// Whether something can be put on this element: it listens for a drop
    /// or for what comes before one, or it names a group.
    pub fn is_target(&self) -> bool {
        self.accepts.is_some()
            || self.handlers.iter().any(|(e, _)| {
                matches!(e, DragEvent::Enter | DragEvent::Over | DragEvent::Leave | DragEvent::Drop)
            })
    }

    pub fn handler(&self, event: DragEvent) -> Option<&Handler> {
        self.handlers.iter().find(|(e, _)| *e == event).map(|(_, h)| h)
    }
}

/// An absolutely-positioned tappable region, carrying its `@tap` handler.
#[derive(Clone, Debug)]
pub struct HitRegion {
    /// The `transform` in force where this box sits.
    ///
    /// The rect itself is untransformed, because that is what the layout
    /// produced. Testing a point against it without undoing the transform means
    /// a tap on a sliding element lands where the element *used* to be, which
    /// is a correctness bug rather than a cosmetic one: mid-transition the
    /// wrong thing responds, or nothing does.
    pub transform: Option<Transform>,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// The box as laid out, before the clips it is inside cut `x`, `y`, `width`
    /// and `height` down to what can be pointed at: `(x, y, width, height)`.
    /// A tap's `event.x` and `event.y` are measured from this corner, not from
    /// the cut one, so a tall element in a scroller reports where in itself
    /// the tap fell (Mava MS-030).
    pub frame: (f32, f32, f32, f32),
    /// The `@tap` body, if the element has one. A region may exist without it:
    /// an element with only `@drag` still has to be found by a hit test.
    pub on_tap: Option<Handler>,
    /// The pointer handlers this element declared, by gesture.
    pub gestures: Vec<(Gesture, Handler)>,
    /// The `cursor` for this region, so the shell can set the pointer shape when
    /// it hovers here. Carried on the hit region because that is the geometry the
    /// shell already hit-tests. Every box has one, tappable or not.
    pub cursor: Cursor,
    /// The `app-region` for this region, for the same reason as `cursor`.
    pub app_region: AppRegion,
    /// The `touch-action` for this region, carried for the same reason as
    /// `cursor`: the shell arbitrates the gesture against the geometry it
    /// already hit-tests, and the answer has to travel with it.
    pub touch_action: TouchAction,
    /// The component instance this handler was written in, if any. Its state is
    /// what the handler reads and writes, and two instances of one component
    /// carry identical handler text, so the text alone cannot say which.
    pub instance: Option<String>,
    /// The box's place in the document, which is what [`Owners`] names.
    /// `u32::MAX` for a part of a sentence, which nothing names.
    pub seq: u32,
    /// Where a tap that lands here goes when this box does not answer it.
    pub owners: Owners,
    /// Clips the box is inside that are in another `transform` than its own,
    /// each as the rectangle and the transform it is in. A tap is tested
    /// against them after the box's own rectangle: they cannot be folded into
    /// it, because the two are in different coordinates (an `overflow` outside
    /// a `transform`, whose box is inside).
    pub outside: Vec<((f32, f32, f32, f32), Option<Transform>)>,
}

/// The boxes a pointer event on a box reaches, by its place in the document:
/// the box itself or its nearest ancestor with a `@tap`, with a gesture, and
/// whether it is a text field or inside one.
///
/// CSS gives an event to the topmost box under the pointer and then to each
/// of its ancestors, so a box with no handler still *takes* the event: a
/// backdrop drawn over a button keeps the tap from it. Rux once hit-tested
/// only the boxes with a handler, and a tap went straight through a backdrop
/// to whatever was under it (watchlist #46). Every box a pointer can reach
/// now has a region, and this says where its taps go.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Owners {
    pub tap: Option<u32>,
    pub gesture: Option<u32>,
    /// The nearest element above with `@contextmenu`, and with `@doubletap`.
    pub context: Option<u32>,
    pub double: Option<u32>,
    /// The nearest element above with `@wheel`.
    pub wheel: Option<u32>,
    /// The nearest element above with `@pointermove`.
    pub moved: Option<u32>,
    /// The nearest element above with any of `@gesturestart`, `@gesturechange`
    /// and `@gestureend`.
    pub pinch: Option<u32>,
    /// A text field, a select or a field's label, or something inside one.
    pub field: bool,
}

impl Owners {
    /// What a node's children inherit, given what its parent passed down.
    fn of(node: &Node, seq: u32, above: Owners) -> Owners {
        // A field under `pointer-events: none` is not one to the pointer, and
        // nor is the text drawn inside it, which a press lands on first.
        let field = ((node.model.is_some() && !node.field().disabled) || node.focus_model.is_some())
            && !node.style.no_pointer;
        Owners {
            tap: if node.on_tap.is_some() { Some(seq) } else { above.tap },
            gesture: if node.gestures.iter().any(|(g, _)| g.starts_press()) {
                Some(seq)
            } else {
                above.gesture
            },
            context: if node.gestures.iter().any(|(g, _)| *g == Gesture::ContextMenu) {
                Some(seq)
            } else {
                above.context
            },
            double: if node.gestures.iter().any(|(g, _)| *g == Gesture::DoubleTap) {
                Some(seq)
            } else {
                above.double
            },
            wheel: if node.gestures.iter().any(|(g, _)| *g == Gesture::Wheel) {
                Some(seq)
            } else {
                above.wheel
            },
            moved: if node.gestures.iter().any(|(g, _)| *g == Gesture::PointerMove) {
                Some(seq)
            } else {
                above.moved
            },
            pinch: if node.gestures.iter().any(|(g, _)| g.is_two_finger()) {
                Some(seq)
            } else {
                above.pinch
            },
            field: above.field || field,
        }
    }
}

impl HitRegion {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        let (wx, wy) = (px, py);
        // Undo the transform on the *point* rather than transforming the rect:
        // a rotated or skewed box is no longer a rectangle, and the inverse
        // point test stays correct for every affine.
        let (px, py) = match self.transform {
            Some(m) => match invert(m) {
                Some(inv) => apply(inv, px, py),
                // Collapsed to nothing: there is no area left to hit.
                None => return false,
            },
            None => (px, py),
        };
        if !(px >= self.x && px <= self.x + self.width && py >= self.y && py <= self.y + self.height) {
            return false;
        }
        // Cut by the clips that are in another space, in theirs.
        self.outside.iter().all(|((cx, cy, cw, ch), space)| {
            let (qx, qy) = match space {
                Some(m) => match invert(*m) {
                    Some(inv) => apply(inv, wx, wy),
                    None => return false,
                },
                None => (wx, wy),
            };
            qx >= *cx && qx <= cx + cw && qy >= *cy && qy <= cy + ch
        })
    }
}

/// The topmost region at a point: the box a pointer event there goes to
/// first. Later in the list is drawn on top.
pub fn hit_at(hits: &[HitRegion], x: f32, y: f32) -> Option<&HitRegion> {
    hits.iter().rev().find(|h| h.contains(x, y))
}

/// The point `(x, y)` as a box drawn under `transform` has it, where the
/// layout put the box: what a handler's `event.x` is measured in, so that
/// `event.x / event.width` is how far across the drawn box the pointer is.
/// As given when there is no transform, or one that flattens the box.
pub fn untransformed(transform: Option<Transform>, x: f32, y: f32) -> (f32, f32) {
    match transform.and_then(invert) {
        Some(inverse) => apply(inverse, x, y),
        None => (x, y),
    }
}

/// The region whose `@tap` a tap at a point runs: the topmost box's own, or
/// its nearest ancestor's, as a CSS click bubbles. `None` when nothing on the
/// way up has one, which is a tap on a backdrop with no handler.
pub fn tap_at(hits: &[HitRegion], x: f32, y: f32) -> Option<&HitRegion> {
    let top = hit_at(hits, x, y)?;
    if top.on_tap.is_some() {
        return Some(top);
    }
    let owner = top.owners.tap?;
    hits.iter().rev().find(|h| h.seq == owner && h.on_tap.is_some())
}

/// The region whose gestures a press at a point starts, found as [`tap_at`]
/// finds a tap's.
pub fn gesture_at(hits: &[HitRegion], x: f32, y: f32) -> Option<&HitRegion> {
    let top = hit_at(hits, x, y)?;
    if top.gestures.iter().any(|(g, _)| g.starts_press()) {
        return Some(top);
    }
    let owner = top.owners.gesture?;
    hits.iter().rev().find(|h| h.seq == owner && h.gestures.iter().any(|(g, _)| g.starts_press()))
}

/// The region whose `@contextmenu` a right-click, long press or Menu key at a
/// point reaches: the topmost box's own, else the nearest ancestor's.
pub fn context_at(hits: &[HitRegion], x: f32, y: f32) -> Option<&HitRegion> {
    finished_at(hits, x, y, Gesture::ContextMenu, |o| o.context)
}

/// The region whose `@gesture*` two fingers landing around a point reach: the
/// topmost box's own, else the nearest ancestor's.
pub fn pinch_at(hits: &[HitRegion], x: f32, y: f32) -> Option<&HitRegion> {
    let top = hit_at(hits, x, y)?;
    let has = |h: &HitRegion| h.gestures.iter().any(|(g, _)| g.is_two_finger());
    if has(top) {
        return Some(top);
    }
    let seq = top.owners.pinch?;
    hits.iter().rev().find(|h| h.seq == seq && has(h))
}

/// The region whose `@doubletap` a second tap at a point reaches.
pub fn double_at(hits: &[HitRegion], x: f32, y: f32) -> Option<&HitRegion> {
    finished_at(hits, x, y, Gesture::DoubleTap, |o| o.double)
}

/// The region whose `@wheel` a turn of the wheel at a point reaches: the
/// topmost box's own, else the nearest ancestor's.
pub fn wheel_at(hits: &[HitRegion], x: f32, y: f32) -> Option<&HitRegion> {
    finished_at(hits, x, y, Gesture::Wheel, |o| o.wheel)
}

/// The region whose `@pointermove` a pointer move at a point reaches: the
/// topmost box's own, else the nearest ancestor's.
pub fn move_at(hits: &[HitRegion], x: f32, y: f32) -> Option<&HitRegion> {
    finished_at(hits, x, y, Gesture::PointerMove, |o| o.moved)
}

fn finished_at(
    hits: &[HitRegion],
    x: f32,
    y: f32,
    kind: Gesture,
    owner: impl Fn(&Owners) -> Option<u32>,
) -> Option<&HitRegion> {
    let top = hit_at(hits, x, y)?;
    let has = |h: &HitRegion| h.gestures.iter().any(|(g, _)| *g == kind);
    if has(top) {
        return Some(top);
    }
    let seq = owner(&top.owners)?;
    hits.iter().rev().find(|h| h.seq == seq && has(h))
}

/// The cursor over a point: the topmost box's. `cursor` is inherited, so a
/// box inside a button already carries the button's hand when styles built
/// it; one still at `auto` shows the cursor of the box that would answer the
/// tap or the gesture, which covers the boxes Rux makes itself.
pub fn cursor_at(hits: &[HitRegion], x: f32, y: f32) -> Cursor {
    let Some(top) = hit_at(hits, x, y) else { return Cursor::Auto };
    if top.cursor != Cursor::Auto {
        return top.cursor;
    }
    [tap_at(hits, x, y), gesture_at(hits, x, y)]
        .into_iter()
        .flatten()
        .map(|h| h.cursor)
        .find(|c| *c != Cursor::Auto)
        .unwrap_or(Cursor::Auto)
}

/// The `app-region` under a point, if the box there answers nothing of its
/// own: a box with a `@tap`, a gesture or a field is a control, not a handle,
/// whatever its parent says. `None` when the point is not in a drag region.
pub fn window_drag_at(hits: &[HitRegion], x: f32, y: f32) -> bool {
    let Some(top) = hit_at(hits, x, y) else { return false };
    top.app_region == AppRegion::Drag
        && tap_at(hits, x, y).is_none()
        && gesture_at(hits, x, y).is_none()
        && !top.owners.field
}

/// Whether a press at a point reaches a text field, a select or a field's
/// label, rather than a box drawn over one or a field under
/// `pointer-events: none`. A layout with no regions at all blocks nothing.
pub fn field_reachable(hits: &[HitRegion], x: f32, y: f32) -> bool {
    hits.is_empty() || hit_at(hits, x, y).is_some_and(|h| h.owners.field)
}

/// An absolutely-positioned focusable region for an `<input>`, carrying its
/// `r-model` signal name.
#[derive(Clone, Debug)]
pub struct FocusRegion {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub model: String,
    /// The `r-key` of the `r-for` row this input sits in, when it sits in one.
    ///
    /// `model` alone does not identify an input: `r-model` is stored as written,
    /// so every row of a list carries the *same* model text. Without this, two
    /// inputs in one list are indistinguishable and the caret lands in the first
    /// of them whichever one was tapped.
    pub row: Option<String>,
    /// The component instance this input was written in, when it is inside one.
    ///
    /// The third part of its identity, and the one that says *where the model
    /// means anything*. An `r-model` inside a component names that instance's
    /// own state, which the document knows nothing about: read it in the
    /// document's scope and the name resolves to nothing, so the field shows
    /// empty and every keystroke is written somewhere nobody reads.
    pub instance: Option<String>,
    /// The input's text box (its laid-out child). The shell needs it to turn a
    /// click into a caret position.
    pub text: Option<PaintText>,
    /// Which text field this is. See [`InputKind`].
    pub kind: InputKind,
    /// Its attributes and handlers. See [`Field`].
    pub field: Field,
    /// If this input scrolls (a textarea), the index of its `ScrollRegion` in
    /// `Layout.scrolls`, so the shell can scroll the caret into view.
    pub scroll_id: Option<usize>,
    /// The scroller it sits in, which moves to show it when it is focused.
    /// See `NodeMetrics::scroll`.
    pub within: Option<usize>,
}

impl FocusRegion {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.width && py >= self.y && py <= self.y + self.height
    }
}

/// An `<input type="file">`: the shell opens the platform's picker on a tap
/// and writes what was chosen to `model`.
#[derive(Clone, Debug)]
pub struct FileRegion {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub model: String,
    /// See [`SelectRegion::row`].
    pub row: Option<String>,
    /// See [`SelectRegion::instance`].
    pub instance: Option<String>,
    /// Its attributes; `field.file` is never `None` here.
    pub field: Field,
}

impl FileRegion {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.width && py >= self.y && py <= self.y + self.height
    }
}

/// What a select's options carry besides the text the model is compared with:
/// what each shows, which cannot be picked, and whether the model is a number.
/// Present only for options written as `{ value, label, disabled }`; plain
/// text options have none, and are their own labels.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OptionMeta {
    /// What each option shows, in the order of the options.
    pub labels: Vec<String>,
    /// Which cannot be picked.
    pub disabled: Vec<bool>,
    /// Every option's value is a number: a pick writes a number to the model.
    pub numeric: bool,
}

impl OptionMeta {
    /// What the option whose value is `value` shows.
    pub fn label_for(&self, options: &[String], value: &str) -> Option<&str> {
        let at = options.iter().position(|o| o == value)?;
        self.labels.get(at).map(String::as_str)
    }
}

/// An absolutely-positioned `type="select"`, carrying its bound options so the
/// shell can open a dropdown and write the chosen value back to `model`.
#[derive(Clone, Debug)]
pub struct SelectRegion {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub model: String,
    /// The `r-key` of the `r-for` row this select is in, when it is in one. The
    /// model repeats across a list's rows, so without this the shell opens the
    /// first row's dropdown wherever you tapped, draws it over that row, and
    /// writes the chosen option into it.
    pub row: Option<String>,
    /// The component instance this select was written in. Same reason as
    /// [`FocusRegion::instance`]: choosing an option writes the model, and a
    /// write in the wrong scope lands nowhere.
    pub instance: Option<String>,
    /// The options' values as text: what the model is compared with.
    pub options: Vec<String>,
    /// Labels, disabled rows and a numeric model, when the options had them.
    pub meta: Option<std::sync::Arc<OptionMeta>>,
    /// Its attributes; the shell reads `@change` off it. See [`Field`].
    pub field: Field,
}

impl SelectRegion {
    /// What option `i` shows.
    pub fn label(&self, i: usize) -> &str {
        self.meta
            .as_ref()
            .and_then(|m| m.labels.get(i))
            .or_else(|| self.options.get(i))
            .map_or("", String::as_str)
    }

    /// Whether option `i` cannot be picked.
    pub fn is_disabled(&self, i: usize) -> bool {
        self.meta.as_ref().is_some_and(|m| m.disabled.get(i).copied().unwrap_or(false))
    }

    /// Whether a pick writes a number to the model.
    pub fn numeric(&self) -> bool {
        self.meta.as_ref().is_some_and(|m| m.numeric)
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.width && py >= self.y && py <= self.y + self.height
    }
}

/// An absolutely-positioned box whose styling depends on pointer state
/// (`:hover` / `:active`), carrying the tree path that identifies it to the
/// builder. Emitted only for nodes some pointer-state rule could match, so a
/// document with no such rules produces none.
#[derive(Clone, Debug)]
pub struct StateRegion {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// The node's child-index path from the root, the same identity the binding
    /// registry uses.
    pub path: Vec<usize>,
}

impl StateRegion {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.width && py >= self.y && py <= self.y + self.height
    }
}

/// One element exposed to assistive technology, with the geometry it ended up
/// occupying. Emitted in document order, and only for nodes whose role is
/// meaningful, a plain layout box contributes nothing.
///
/// Flat rather than nested: the shell publishes these as children of the window,
/// which is enough for a screen reader to enumerate and hit-test the UI. Nesting
/// (landmarks, grouping) can layer on later without changing what is collected.
#[derive(Clone, Debug)]
pub struct AccessNode {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// Shared with the layout that made it, not copied: a long list has one
    /// for every line of text, on every frame.
    pub access: std::sync::Arc<Access>,
    /// `r-model`, when this element is an input, lets the shell match it against
    /// the focused model and report focus to the platform.
    pub model: Option<String>,
}

/// One keyboard-focusable element, in document (Tab) order. Carries its box,
/// for a tap to find it and for scrolling it into view, and how the shell
/// should act on it. Its focus ring is not drawn from here: it is the
/// element's own `outline`, painted with the element.
#[derive(Clone, Debug)]
pub struct FocusItem {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub kind: FocusKind,
    /// The element's tree path, for anything that is not a text field. See
    /// [`Node::focus_path`]. A text field is known by its model instead.
    pub path: Option<Vec<usize>>,
    /// The innermost scroller this element sits in, as an index into
    /// [`Layout::scrolls`]. A scroller that is itself focusable is held by its
    /// parent, not by itself. See [`ScrollRegion::within`].
    pub scroll: Option<usize>,
}

impl FocusItem {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.width && py >= self.y && py <= self.y + self.height
    }
}

#[derive(Clone, Debug)]
pub enum FocusKind {
    /// A text / textarea input: focusing it starts caret editing.
    Text {
        model: String,
        row: Option<String>,
        /// The component instance the input was written in: the scope its model
        /// is read and written in. See [`FocusRegion::instance`].
        instance: Option<String>,
        /// Which text field. See [`InputKind`].
        kind: InputKind,
        text: Option<PaintText>,
    },
    /// A button / checkbox / radio: Space or Enter runs its handler.
    Activate { on_tap: Handler, instance: Option<String> },
    /// A file input: Space or Enter opens its picker.
    File { model: String, row: Option<String>, instance: Option<String> },
    /// A select: Space or Enter opens its dropdown.
    Select {
        model: String,
        row: Option<String>,
        /// The component instance the select was written in.
        instance: Option<String>,
        options: Vec<String>,
    },
}

/// The result of laying out a tree: paint items, hit regions, and focus regions,
/// all in painter's/topmost-last order.
#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub paints: Vec<Paint>,
    pub hits: Vec<HitRegion>,
    pub focuses: Vec<FocusRegion>,
    pub selects: Vec<SelectRegion>,
    /// `<input type="file">`s, which open a picker rather than take a caret.
    pub files: Vec<FileRegion>,
    /// Keyboard-focusable elements in document (Tab) order.
    pub focusables: Vec<FocusItem>,
    pub scrolls: Vec<ScrollRegion>,
    /// Boxes a pointer can resize by their corner (`resize`). See
    /// [`ResizeRegion`].
    pub resizes: Vec<ResizeRegion>,
    /// Boxes with `:hover`/`:active` styling, in painter's order (topmost last).
    pub states: Vec<StateRegion>,
    /// Elements exposed to assistive technology, in document order.
    pub access: Vec<AccessNode>,
    /// Where every laid-out node ended up, for `query()` to read back.
    pub metrics: Vec<NodeMetrics>,
    /// Anchor names an `anchor()` asked for that nothing on screen has, for
    /// the shell to warn about. An empty name is an `anchor()` that names no
    /// anchor on a box with no `position-anchor`.
    pub anchor_misses: Vec<String>,
    /// Each anchored box drawn at one of its `position-try-fallbacks` rather
    /// than its own place: its path, which fallback, from 1, and its
    /// `position-anchor`. Kept by [`LayoutState`] so the next frame tries
    /// that one first, as CSS does, until the box is anchored elsewhere.
    pub position_tries: Vec<(Vec<usize>, u8, Option<String>)>,
    /// Every box with `content-visibility` other than `visible`, as this
    /// frame found it. Kept by [`LayoutState`] to decide next frame which to
    /// skip, and what size a skipped one takes.
    pub contained: Vec<Contained>,
}

/// One node's laid-out box, keyed by the same child-index path the binding
/// registry and the element index use.
///
/// Absolute window pixels with any scroll offset already applied, which is what
/// a script asking "where is this" means. A node hidden by `r-show="false"` has
/// no entry: it reserves layout space but is not on screen, and geometry is a
/// property of what is actually shown.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeMetrics {
    /// Shared, not owned: every box has one, on every frame, and the shell
    /// keeps copies of the list.
    pub path: std::sync::Arc<[usize]>,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// The id of the scroller whose offset moves it, if any: the one
    /// `scrollIntoView()` moves. Known here, where the walk is inside it,
    /// rather than guessed later from where the box landed, which picked the
    /// wrong scroller for a box scrolled out under another one.
    pub scroll: Option<usize>,
    /// What a `<text>` shows and where its glyphs sit in the box, for a script
    /// asking which character is under a point (`el.indexAt`). `None` for
    /// every other node.
    pub text: Option<std::sync::Arc<MetricText>>,
}

/// A text node's content as it was laid out: the text and its style, the
/// offset of its content box from the node's border box, and the width it
/// wraps to.
#[derive(Debug, PartialEq)]
pub struct MetricText {
    pub content: TextContent,
    pub dx: f32,
    pub dy: f32,
    pub width: f32,
}

/// A node's content box, as an offset from its border-box origin plus a size.
///
/// Taffy resolves padding and border against the container during layout, so
/// these are already absolute pixels: percentage padding and `em` borders are
/// handled by the time this is asked. Clamped at zero, because padding wider
/// than the box itself is arithmetic, not a crash.
/// How far a box's content reaches, from its border box's top-left corner and
/// out through its far border: what a scroller scrolls across.
///
/// Taffy's scrollable overflow rectangle is measured from the padding box and
/// takes in the end padding (css-overflow-3), so only the borders are added.
fn scroll_extent(layout: &taffy::Layout, rtl: bool) -> (f32, f32) {
    let (rect, border) = (layout.scrollable_overflow_rect, layout.border);
    // A right-to-left box overflows to its left, past its own origin: that is
    // where the content it scrolls to lies, so it counts as far as it goes.
    let left = if rtl { rect.left.min(0.0) } else { 0.0 };
    (border.left + rect.right - left + border.right, border.top + rect.bottom + border.bottom)
}

/// [`scroll_extent`] for a scroller with a `transform` somewhere inside it.
///
/// Taffy measures every box where layout put it. CSS measures them where they
/// are drawn, and keeps one thing from layout: an in-flow child's own box and
/// the end padding past it. So a page scaled down inside a frame of the scaled
/// size scrolls nowhere, while the same page as the scroller's own child still
/// scrolls its full size, as in browsers (Mava MS-056).
fn drawn_scroll_extent(
    tree: &TaffyTree<TextContent>,
    id: NodeId,
    at: &At,
    b: &Built,
    layout: &taffy::Layout,
    vp: (f32, f32),
) -> (f32, f32) {
    // Asked from the transforms up rather than from the scroller down, so a
    // long list beside a turned icon is not walked on every frame.
    let within = |mut n: NodeId| {
        while let Some(parent) = tree.parent(n) {
            if parent == id {
                return true;
            }
            n = parent;
        }
        false
    };
    if !b.transforms.iter().any(|t| within(t.0)) {
        return scroll_extent(layout, at.scroll_rtl);
    }
    let (padding, border) = (layout.padding, layout.border);
    // Never less than the box's own padding box.
    let mut reach = [0.0, 0.0, layout.size.width - border.right, layout.size.height - border.bottom];
    for child in (0..tree.child_count(id)).map(|i| tree.child_at_index(id, i).expect("child")) {
        let ca = b.at(child);
        // A `fixed` box does not ride the root's scroll, so adds none to it.
        if ca.hidden || at.stack.seq == 0 && ca.stack.position == Position::Fixed {
            continue;
        }
        reach = union(reach, drawn_in_parent(tree, child, b, vp));
        if tree.style(child).expect("style").position != taffy::Position::Absolute {
            let l = tree.layout(child).expect("layout");
            let (x, y) = (l.location.x, l.location.y);
            reach = union(reach, [
                x - l.margin.left - padding.left,
                y,
                x + l.size.width + l.margin.right + padding.right,
                y + l.size.height + l.margin.bottom + padding.bottom,
            ]);
        }
    }
    let left = if at.scroll_rtl { reach[0] } else { 0.0 };
    (reach[2] - left + border.right, reach[3] + border.bottom)
}

/// What a box and its subtree cover, `[left, top, right, bottom]` from its
/// parent's border-box corner, with its own `transform` applied.
fn drawn_in_parent(tree: &TaffyTree<TextContent>, id: NodeId, b: &Built, vp: (f32, f32)) -> [f32; 4] {
    let layout = tree.layout(id).expect("layout");
    let (w, h) = (layout.size.width, layout.size.height);
    let mut reach = [0.0, 0.0, w, h];
    let overflow = tree.style(id).expect("style").overflow;
    // What a box clips or scrolls goes no further than the box.
    if overflow.x == taffy::Overflow::Visible && overflow.y == taffy::Overflow::Visible {
        if tree.child_count(id) == 0 {
            let (r, bd) = (layout.scrollable_overflow_rect, layout.border);
            reach = union(reach, [bd.left + r.left, bd.top + r.top, bd.left + r.right, bd.top + r.bottom]);
        }
        for child in (0..tree.child_count(id)).map(|i| tree.child_at_index(id, i).expect("child")) {
            if !b.at(child).hidden {
                reach = union(reach, drawn_in_parent(tree, child, b, vp));
            }
        }
    }
    if let Some((m, [origin_x, origin_y])) = transform_of(&b.at(id), b, layout, vp) {
        let [a, b2, c, d, e, f] = centre_transform(m, origin_x.px(w, vp), origin_y.px(h, vp));
        let [l, t, r, bt] = reach;
        let at = |x: f32, y: f32| (a * x + c * y + e, b2 * x + d * y + f);
        let corners = [at(l, t), at(r, t), at(l, bt), at(r, bt)];
        reach = corners.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |m, &(x, y)| union(m, [x, y, x, y]));
    }
    let (x, y) = (layout.location.x, layout.location.y);
    [reach[0] + x, reach[1] + y, reach[2] + x, reach[3] + y]
}

/// The smallest rectangle holding both, each `[left, top, right, bottom]`.
fn union(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

/// A box's own `transform` and its origin, now that the box has a size to take
/// a percentage of.
fn transform_of(at: &At, b: &Built, layout: &taffy::Layout, vp: (f32, f32)) -> Option<(Transform, [Len; 2])> {
    at.transform.map(|i| {
        let (_, m, origin, pct) = b.transforms[i as usize];
        // A translation in a percentage of the box goes in front of the rest,
        // where CSS applies it.
        let m = match pct {
            Some([tx, ty]) => {
                let [a, b2, c, d, e, f] = m;
                [a, b2, c, d, e + tx.px(layout.size.width, vp), f + ty.px(layout.size.height, vp)]
            }
            None => m,
        };
        (m, origin)
    })
}

/// How far a scroller can travel on each axis. An axis that only clips has
/// nowhere to travel, so nothing (wheel, finger, scrollbar) moves it.
fn scroll_max(layout: &taffy::Layout, at: &At, (content_width, content_height): (f32, f32)) -> Offset {
    let (sx, sy) = at.scroll_axes;
    Offset {
        x: if sx { (content_width - layout.size.width).max(0.0) } else { 0.0 },
        y: if sy { (content_height - layout.size.height).max(0.0) } else { 0.0 },
    }
}

/// Where a `background-attachment: local` layer is placed: the padding box,
/// and for a scroller, the padding box of all it scrolls, moved by the
/// scroll, so the layer goes with the content.
fn local_area(layout: &taffy::Layout, at: &At, (cw, ch): (f32, f32), x: f32, y: f32, shift: Offset) -> (f32, f32, f32, f32) {
    let bd = layout.border;
    let (w, h) = if at.scroll {
        (cw.max(layout.size.width), ch.max(layout.size.height))
    } else {
        (layout.size.width, layout.size.height)
    };
    let sx = if at.scroll_rtl { -shift.x } else { shift.x };
    (x + bd.left - sx, y + bd.top - shift.y, (w - bd.left - bd.right).max(0.0), (h - bd.top - bd.bottom).max(0.0))
}

fn content_box(layout: &taffy::Layout) -> (f32, f32, f32, f32) {
    let (p, b) = (layout.padding, layout.border);
    (
        p.left + b.left,
        p.top + b.top,
        (layout.size.width - p.left - p.right - b.left - b.right).max(0.0),
        (layout.size.height - p.top - p.bottom - b.top - b.bottom).max(0.0),
    )
}

/// Callback that measures a text block to `(width, height)` given an optional
/// max width. Takes the whole [`TextContent`] so new text properties (family,
/// spacing, style…) don't each widen this signature.
pub type Measure<'a> = dyn FnMut(&TextContent, Option<f32>) -> (f32, f32) + 'a;

/// What the layout asks the text engine, which it does not own: see the crate
/// doc. A [`Measure`] closure answers only the size, which is all a document
/// without inline runs needs; the shell's engine answers
/// [`TextMeasure::inline`] as well, through [`LayoutState::lay_out_text`].
pub trait TextMeasure {
    /// A text block's `(width, height)` given an optional max width. Takes the
    /// whole [`TextContent`] so new text properties (family, spacing, style…)
    /// don't each widen this signature.
    fn measure(&mut self, text: &TextContent, max_width: Option<f32>) -> (f32, f32);

    /// Where the parts of a sentence landed, laid out `width` wide: see
    /// [`InlineGeometry`]. Asked only of a text with [`TextContent::rich`],
    /// on every frame, so an engine that keeps the answer hands out a share
    /// of it rather than a copy.
    fn inline(&mut self, text: &TextContent, width: f32) -> std::sync::Arc<InlineGeometry> {
        let _ = (text, width);
        std::sync::Arc::default()
    }
}

/// A [`Measure`] closure as a [`TextMeasure`] that knows only sizes.
struct SizeOnly<'m, 'a>(&'m mut Measure<'a>);

impl TextMeasure for SizeOnly<'_, '_> {
    fn measure(&mut self, text: &TextContent, max_width: Option<f32>) -> (f32, f32) {
        (self.0)(text, max_width)
    }
}

/// Where the parts of a sentence are, from its content box's top-left: each
/// inline box's `(x, y)` in the order of [`RichText::items`], and the
/// rectangles `(x, y, width, height)` each run covers, one per line it is on,
/// in the order of [`RichText::runs`]. Empty when the engine was not asked or
/// cannot say, which leaves boxes at the text's corner and runs untappable
/// rather than anywhere wrong.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InlineGeometry {
    pub items: Vec<(f32, f32)>,
    pub runs: Vec<Vec<(f32, f32, f32, f32)>>,
}

/// A box's corners in pixels, now that it has a size: the horizontal radius of
/// each, and the vertical one when any corner is not circular (`None` when
/// every corner is, which is almost every box).
///
/// A percentage is of the width across and of the height down, so `50%` on a
/// 200 by 100 box is an ellipse, as in CSS. A vertical radius that
/// `border-radius` wrote (`10px / 20px`) takes the place of that; a corner
/// written in px with none is circular.
///
/// Nothing is clamped here. A radius too long for its side is scaled down at
/// paint, which is also what makes `9999px` a reliable way to say "as round
/// as it goes".
fn resolve_radius(
    radius: Corners,
    pct: [Option<f32>; 4],
    vertical: Option<[Option<Rad>; 4]>,
    width: f32,
    height: f32,
) -> (Corners, Option<Corners>) {
    if vertical.is_none() && pct.iter().all(Option::is_none) {
        return (radius, None);
    }
    let (w, h) = (width.max(0.0), height.max(0.0));
    let mut x = radius;
    let mut y = radius;
    for i in 0..4 {
        if let Some(p) = pct[i] {
            x[i] = w * p / 100.0;
            y[i] = h * p / 100.0;
        }
        match vertical.and_then(|v| v[i]) {
            Some(Rad::Px(v)) => y[i] = v,
            Some(Rad::Pct(p)) => y[i] = h * p / 100.0,
            None => {}
        }
    }
    (x, if x == y { None } else { Some(y) })
}

/// What each taffy node paints.
enum PaintKind {
    Box {
        bg: Option<Background>,
        radius: Corners,
        /// Percentage corners, resolved against this box once it has a size.
        radius_pct: [Option<f32>; 4],
        /// The vertical radii `border-radius` wrote, if it wrote any.
        radius_y: Option<[Option<Rad>; 4]>,
        border: Sides,
        border_color: Option<Rgba>,
        border_colors: [Option<Rgba>; 4],
        border_style: [BorderStyle; 4],
        clip: bool,
        shadow: Shadows,
    },
    Text(TextContent),
    /// `background-clip: text`, ahead of the text it fills.
    TextFill(Background, TextContent),
    Image(ImageContent),
    Tick(Rgba),
    /// `clip-path`, read by the walk around the box rather than drawn.
    ClipPath(std::sync::Arc<clip::ClipPath>),
    /// `mask-image`, likewise.
    Mask(std::sync::Arc<Mask>),
    /// `filter` and `backdrop-filter`, likewise.
    Filters(std::sync::Arc<filter::Filters>),
    /// Vector geometry with the paint properties its style resolved to.
    ///
    /// The paint travels with the geometry rather than being looked up later
    /// because `fill` and `stroke` are ordinary cascaded properties: they can
    /// come from a `:hover`, from a `:class`, or from halfway through a
    /// `transition`, and the value that matters is the one this frame computed.
    Path(PathContent, PathPaint),
    /// Drawn after the node's subtree, not with its box. See [`Outline`].
    Outline(Outline),
    /// The elements of a sentence, placed against its glyphs once the text
    /// engine says where they landed. Follows the node's `Text`.
    Inline(std::sync::Arc<Vec<inline::InlinePart>>),
}

/// The resolved paint for one `<path>`, lifted off the style at build time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathPaint {
    pub fill: Option<Rgba>,
    pub fill_rule: FillRule,
    pub stroke: Option<Rgba>,
    pub stroke_width: f32,
    pub cap: LineCap,
    pub join: LineJoin,
    pub dash: StrokeDash,
}

fn to_dim<T: FromLength + FromPercent + FromCalc>(l: Len, vp: (f32, f32)) -> T {
    match l {
        Len::Pct(p) => percent(p),
        // Taffy works it out when it knows what the percentage is of.
        Len::Calc(c) => T::from_calc(calc::handle(c)),
        l => length(l.px(0.0, vp)),
    }
}

/// The Taffy length types that take a `calc()`.
trait FromCalc {
    fn from_calc(handle: *const ()) -> Self;
}

impl FromCalc for Dimension {
    fn from_calc(handle: *const ()) -> Self {
        Dimension::calc(handle)
    }
}

impl FromCalc for LengthPercentageAuto {
    fn from_calc(handle: *const ()) -> Self {
        LengthPercentageAuto::calc(handle)
    }
}

fn to_placement(p: GridPlace) -> GridPlacement {
    match p {
        GridPlace::Auto => auto(),
        GridPlace::Line(i) => line(i),
        GridPlace::Span(n) => span(n),
        GridPlace::Named(name, n) => GridPlacement::NamedLine(name.as_string(), n),
        GridPlace::NamedSpan(name, n) => GridPlacement::NamedSpan(name.as_string(), n),
    }
}

fn to_track(t: Track) -> TrackSizingFunction {
    let min = |s: TrackSide| match s {
        TrackSide::Px(v) => MinTrackSizingFunction::length(v),
        TrackSide::Pct(p) => MinTrackSizingFunction::percent(p),
        // A flex minimum is invalid; fall back to `auto` (min-content).
        TrackSide::Fr(_) | TrackSide::Auto => MinTrackSizingFunction::auto(),
        TrackSide::MinContent => MinTrackSizingFunction::min_content(),
        TrackSide::MaxContent => MinTrackSizingFunction::max_content(),
    };
    let max = |s: TrackSide| match s {
        TrackSide::Px(v) => MaxTrackSizingFunction::length(v),
        TrackSide::Pct(p) => MaxTrackSizingFunction::percent(p),
        TrackSide::Fr(f) => MaxTrackSizingFunction::fr(f),
        TrackSide::Auto => MaxTrackSizingFunction::auto(),
        TrackSide::MinContent => MaxTrackSizingFunction::min_content(),
        TrackSide::MaxContent => MaxTrackSizingFunction::max_content(),
    };
    match t {
        Track::Px(v) => length(v),
        Track::Pct(p) => percent(p),
        Track::Fr(f) => fr(f),
        Track::Auto => auto(),
        Track::MinContent => min_content(),
        Track::MaxContent => max_content(),
        Track::FitContent(px) => fit_content(LengthPercentage::length(px)),
        Track::MinMax(lo, hi) => minmax(min(lo), max(hi)),
    }
}

fn to_component(t: &GridTrack) -> taffy::GridTemplateComponent<String> {
    match t {
        GridTrack::One(t) => to_track(*t).into(),
        GridTrack::Repeat(count, tracks, names) => taffy::GridTemplateComponent::Repeat(taffy::GridTemplateRepetition {
            count: match count {
                Repeat::Count(n) => taffy::RepetitionCount::Count(*n),
                Repeat::AutoFill => taffy::RepetitionCount::AutoFill,
                Repeat::AutoFit => taffy::RepetitionCount::AutoFit,
            },
            tracks: tracks.iter().copied().map(to_track).collect(),
            line_names: names.iter().map(|set| set.iter().map(|n| n.as_string()).collect()).collect(),
        }),
    }
}

/// Line names as taffy takes them: owned strings.
fn to_names(names: &[Vec<GridName>]) -> Vec<Vec<String>> {
    names.iter().map(|set| set.iter().map(|n| n.as_string()).collect()).collect()
}

/// Like [`to_track`] but for `grid-auto-rows`/`-columns`, whose tracks can't hold
/// a `repeat(…)` and so use taffy's non-repeated track type.
fn to_taffy(style: &Style, vp: (f32, f32)) -> taffy::Style {
    taffy::Style {
        box_sizing: match style.box_sizing {
            BoxSizing::BorderBox => taffy::BoxSizing::BorderBox,
            BoxSizing::ContentBox => taffy::BoxSizing::ContentBox,
        },
        // Taffy mirrors flex rows, grid columns and a block's start side.
        direction: match style.direction {
            Direction::Ltr => taffy::Direction::Ltr,
            Direction::Rtl => taffy::Direction::Rtl,
        },
        display: match style.display {
            // Inline is a normal (block) box; the hug comes from width:auto plus
            // not stretching (taffy has no true inline flow).
            Display::Block | Display::Inline => taffy::Display::Block,
            Display::Flex => taffy::Display::Flex,
            Display::Grid => taffy::Display::Grid,
            Display::None => taffy::Display::None,
        },
        grid_template_columns: style.grid_columns.iter().map(to_component).collect(),
        grid_template_rows: style.grid_rows.iter().map(to_component).collect(),
        grid_template_column_names: style.grid_names.as_ref().map(|n| to_names(&n.columns)).unwrap_or_default(),
        grid_template_row_names: style.grid_names.as_ref().map(|n| to_names(&n.rows)).unwrap_or_default(),
        grid_template_areas: style.grid_names.as_ref().and_then(|n| n.areas.as_ref()).map(|a| taffy::GridTemplateAreas {
            areas: a
                .areas
                .iter()
                .map(|&(name, row_start, row_end, column_start, column_end)| taffy::GridTemplateArea {
                    name: name.as_string(),
                    row_start,
                    row_end,
                    column_start,
                    column_end,
                })
                .collect(),
            row_count: a.rows,
            column_count: a.columns,
        }),
        grid_column: Line {
            start: to_placement(style.grid_column.0),
            end: to_placement(style.grid_column.1),
        },
        grid_row: Line {
            start: to_placement(style.grid_row.0),
            end: to_placement(style.grid_row.1),
        },
        grid_auto_flow: match style.grid_auto_flow {
            GridFlow::Row => taffy::GridAutoFlow::Row,
            GridFlow::Column => taffy::GridAutoFlow::Column,
            GridFlow::RowDense => taffy::GridAutoFlow::RowDense,
            GridFlow::ColumnDense => taffy::GridAutoFlow::ColumnDense,
        },
        grid_auto_rows: style.grid_auto_rows.iter().copied().map(to_track).collect(),
        grid_auto_columns: style.grid_auto_columns.iter().copied().map(to_track).collect(),
        flex_direction: match style.axis {
            Axis::Column => FlexDirection::Column,
            Axis::Row => FlexDirection::Row,
        },
        // Unset is `normal`, which taffy 0.15 names rather than spelling `None`.
        justify_content: style.justify.map(to_align_content).unwrap_or(JustifyContent::NORMAL),
        align_items: style.align.map(to_align_items).unwrap_or(AlignItems::NORMAL),
        align_self: style.align_self.map(to_align_items),
        justify_self: style.justify_self.map(to_align_items),
        justify_items: style.justify_items.map(to_align_items).unwrap_or(AlignItems::NORMAL),
        align_content: style.align_content.map(to_align_content).unwrap_or(AlignContent::NORMAL),
        position: match style.position {
            Position::Static | Position::Relative | Position::Sticky => taffy::Position::Relative,
            Position::Absolute | Position::Fixed => taffy::Position::Absolute,
        },
        // A static box ignores its insets, which is the rule that makes `static`
        // worth having rather than being a synonym for `relative`. A sticky box
        // ignores them *here* for a different reason: its insets say where it
        // stops, not where it starts, and applying them as offsets would move it
        // before anything had scrolled.
        inset: if matches!(style.position, Position::Static | Position::Sticky) {
            Rect { left: auto(), right: auto(), top: auto(), bottom: auto() }
        } else {
            // An axis placed by `anchor()` is held at its containing block's
            // start edge for the layout, which only has to find the box's
            // size, and is moved against the anchor at paint time.
            let a = |i: usize| style.anchor.as_ref().is_some_and(|a| a.inset[i].is_some());
            let (x_anchored, y_anchored) = (a(1) || a(3), a(0) || a(2));
            let held = Some(Len::Px(0.0));
            Rect {
                left: to_inset(if x_anchored { held } else { style.inset[3] }, vp),
                right: to_inset(if x_anchored { None } else { style.inset[1] }, vp),
                top: to_inset(if y_anchored { held } else { style.inset[0] }, vp),
                bottom: to_inset(if y_anchored { None } else { style.inset[2] }, vp),
            }
        },
        aspect_ratio: style.aspect_ratio,
        // taffy needs to know the box scrolls: it then sizes the box from its own
        // width/height (not its content) and reports its scrollable overflow,
        // which is how far we can scroll (`scroll_extent`).
        // A clipping box is `Hidden` to taffy, which is what gives a flex or
        // grid item that clips an automatic minimum size of 0, as CSS does
        // for `overflow: hidden`: an ellipsised title beside a fixed column
        // shrinks instead of squeezing the column (Tracer's AW-036).
        overflow: {
            let axis = |o: Overflow| match o {
                Overflow::Scroll => taffy::Overflow::Scroll,
                Overflow::Clip => taffy::Overflow::Hidden,
                Overflow::Visible => taffy::Overflow::Visible,
            };
            Point {
                x: axis(style.overflow_x.unwrap_or(style.overflow)),
                y: axis(style.overflow_y.unwrap_or(style.overflow)),
            }
        },
        flex_grow: style.grow,
        flex_shrink: style.shrink,
        flex_basis: style.basis.map(|l| to_dim(l, vp)).unwrap_or(auto()),
        flex_wrap: if style.wrap {
            FlexWrap::Wrap
        } else {
            FlexWrap::NoWrap
        },
        size: Size {
            // `flex-wrap` + a percentage width + a `max-width` once had its
            // percentage dropped to `auto` here: Taffy 0.7 measured the rows
            // at the uncapped width and sized the box for one row while two
            // were drawn. Fixed in Taffy by 0.15: tests/wrap.rs
            // (`wrapped_grid_reserves_height_for_every_row`) fails on 0.7
            // without the exception and passes on 0.15 without it.
            width: style.width.map(|l| to_dim(l, vp)).unwrap_or(auto()),
            height: style.height.map(|l| to_dim(l, vp)).unwrap_or(auto()),
        },
        min_size: Size {
            width: style.min_width.map(|l| to_dim(l, vp)).unwrap_or(auto()),
            height: style.min_height.map(|l| to_dim(l, vp)).unwrap_or(auto()),
        },
        max_size: Size {
            // A box with no width hugs its content. Hug means CSS `fit-content`
            //, min(max-content, available), so clamp it to the parent's inner
            // width. Without this, taffy hands a hugging box its full max-content
            // size and it bursts out of a narrower parent. An explicit width or
            // max-width is the author's call and is left alone.
            width: match (style.max_width, style.width) {
                (Some(l), _) => to_dim(l, vp),
                // `flex-shrink: 0` says "keep my size", don't clamp behind the
                // author's back; let it overflow and let the parent clip it.
                // `1.0_f32` spelled out: an unsuffixed float literal here makes
                // rustc fall back to f32 through a trait bound it warns about,
                // and that fallback is due to become a hard error. Only newer
                // toolchains than the one used on Windows report it, so it
                // surfaced from CI rather than locally.
                (None, None) if style.shrink != 0.0 => percent(1.0_f32),
                (None, _) => auto(),
            },
            height: style.max_height.map(|l| to_dim(l, vp)).unwrap_or(auto()),
        },
        padding: Rect {
            left: or_pct(style.padding.left, style.padding_pct[3]),
            right: or_pct(style.padding.right, style.padding_pct[1]),
            top: or_pct(style.padding.top, style.padding_pct[0]),
            bottom: or_pct(style.padding.bottom, style.padding_pct[2]),
        },
        margin: {
            let autos = style.margin_auto();
            let side = |i: usize, px: f32| -> LengthPercentageAuto {
                if autos[i] { auto() } else { or_pct(px, style.margin_pct[i]) }
            };
            Rect {
                left: side(3, style.margin.left),
                right: side(1, style.margin.right),
                top: side(0, style.margin.top),
                bottom: side(2, style.margin.bottom),
            }
        },
        border: Rect {
            left: length(style.border.left),
            right: length(style.border.right),
            top: length(style.border.top),
            bottom: length(style.border.bottom),
        },
        // taffy's gap is (column, row): width is the inline gap, height the block
        // gap. `column-gap`/`row-gap` override the `gap` shorthand per axis.
        gap: Size {
            width: or_pct(style.column_gap.unwrap_or(style.gap), style.gap_pct[0]),
            height: or_pct(style.row_gap.unwrap_or(style.gap), style.gap_pct[1]),
        },
        ..Default::default()
    }
}

/// A length, or a percentage for Taffy to resolve when one was written: what
/// CSS resolves `padding`, `margin` and `gap` percentages against is a box
/// that exists only once Taffy is laying it out.
fn or_pct<T: taffy::style_helpers::FromLength + taffy::style_helpers::FromPercent>(px: f32, pct: Option<f32>) -> T {
    match pct {
        Some(p) => percent(p / 100.0),
        None => length(px),
    }
}

fn to_align_items(a: Align) -> AlignItems {
    match a {
        Align::Start => AlignItems::FLEX_START,
        Align::Center => AlignItems::CENTER,
        Align::End => AlignItems::FLEX_END,
        Align::Stretch => AlignItems::STRETCH,
    }
}

fn to_align_content(j: Justify) -> AlignContent {
    match j {
        Justify::Start => AlignContent::FLEX_START,
        Justify::Center => AlignContent::CENTER,
        Justify::End => AlignContent::FLEX_END,
        Justify::SpaceBetween => AlignContent::SPACE_BETWEEN,
        Justify::SpaceAround => AlignContent::SPACE_AROUND,
    }
}

/// Every absolutely positioned box that has no insets of its own, with its
/// parent, so its static position can be discovered and then pinned.
///
/// A box that *does* name an inset is asking to be placed against its parent
/// and is left alone: that is what `top: 0` means and it already works.
/// Where a scroller with `scroll-snap-type` can come to rest: for each box
/// inside it that says `scroll-snap-align` (and is not inside a scroller of
/// its own), the offset that lines the box's edge or centre up with the same
/// one of the scroller's view, inset by `scroll-padding` and grown by the
/// box's `scroll-margin`, as CSS has it. Offsets it cannot take are clamped to
/// the ones it can, which is how the first and last boxes snap at all.
#[allow(clippy::too_many_arguments)]
fn snap_points(
    tree: &TaffyTree<TextContent>,
    scroller: NodeId,
    layout: &taffy::Layout,
    b: &Built,
    kind: SnapType,
    pad: [Len; 4],
    max: Offset,
    rtl: bool,
    vp: (f32, f32),
) -> Option<std::sync::Arc<Snap>> {
    let port_w = (layout.size.width - layout.border.left - layout.border.right).max(0.0);
    let port_h = (layout.size.height - layout.border.top - layout.border.bottom).max(0.0);
    let pad = [pad[0].px(port_h, vp), pad[1].px(port_w, vp), pad[2].px(port_h, vp), pad[3].px(port_w, vp)];
    let mut snap = Snap { mandatory: kind.mandatory, ..Default::default() };
    // One axis: the box from `lo` to `hi` against a view `port` long, inset
    // by `before` and `after`.
    let at = |align: SnapAlign, lo: f32, hi: f32, port: f32, before: f32, after: f32| -> Option<f32> {
        Some(match align {
            SnapAlign::None => return None,
            SnapAlign::Start => lo - before,
            SnapAlign::End => hi - (port - after),
            SnapAlign::Center => (lo + hi) / 2.0 - (before + (port - before - after) / 2.0),
        })
    };
    let mut stack = vec![(scroller, -layout.border.left, -layout.border.top)];
    while let Some((id, ox, oy)) = stack.pop() {
        for child in tree.children(id).expect("children") {
            let l = tree.layout(child).expect("layout");
            let (x, y) = (ox + l.location.x, oy + l.location.y);
            let a = b.at(child);
            if a.hidden {
                continue;
            }
            if let Some((_, area)) = a.snap.map(|i| &b.snaps[i as usize]) {
                let m = area.margin;
                let (top, bottom) = (y - m.top, y + l.size.height + m.bottom);
                let (left, right) = (x - m.left, x + l.size.width + m.right);
                if kind.y {
                    if let Some(v) = at(area.align[0], top, bottom, port_h, pad[0], pad[2]) {
                        snap.y.push((v.clamp(0.0, max.y), area.always));
                    }
                }
                if kind.x {
                    if let Some(v) = at(area.align[1], left, right, port_w, pad[3], pad[1]) {
                        // A right-to-left scroller counts its offset from the right.
                        let v = v.clamp(0.0, max.x);
                        snap.x.push((if rtl { max.x - v } else { v }, area.always));
                    }
                }
            }
            // A scroller inside is the one its own boxes snap to.
            if !a.scroll {
                stack.push((child, x, y));
            }
        }
    }
    for axis in [&mut snap.x, &mut snap.y] {
        axis.sort_by(|a, b| a.0.total_cmp(&b.0));
        axis.dedup_by(|a, b| {
            let same = (a.0 - b.0).abs() < 0.5;
            if same {
                b.1 |= a.1;
            }
            same
        });
    }
    (!snap.x.is_empty() || !snap.y.is_empty()).then(|| std::sync::Arc::new(snap))
}

fn collect_statics(
    tree: &TaffyTree<TextContent>,
    id: NodeId,
    out: &mut Vec<(NodeId, NodeId)>,
) {
    for child in tree.children(id).expect("children") {
        if static_absolute(tree.style(child).expect("style")) {
            out.push((id, child));
        }
        collect_statics(tree, child, out);
    }
}

/// An absolute box that names no inset, and so keeps its static position.
fn static_absolute(st: &taffy::Style) -> bool {
    st.position == taffy::Position::Absolute
        && st.inset.left == auto()
        && st.inset.right == auto()
        && st.inset.top == auto()
        && st.inset.bottom == auto()
}

/// Where a `sticky` box actually paints, given where it was laid out.
///
/// Sticky is the one `position` that is not answered by the layout: the box
/// keeps its place in the flow, and its insets are **thresholds** rather than
/// offsets. It sits where it was put until its scroller's edge reaches that
/// threshold, then travels along the edge, and stops again when its parent runs
/// out from under it. That last clamp is the half that makes a list of sections
/// work: a heading rides the top of the scroller until the next section arrives
/// and pushes it off, rather than sitting there over the wrong rows.
///
/// Nothing else moves, which is also CSS: a sticky box occupies its original
/// space the whole time, so its siblings do not reflow as it travels.
///
/// `view` is the scroller's visible rectangle, `holder` the box the sticky one
/// sits in, and both are in the same window coordinates as `rect`.
fn stick(
    rect: (f32, f32, f32, f32),
    inset: [Option<f32>; 4],
    view: (f32, f32, f32, f32),
    holder: (f32, f32, f32, f32),
) -> (f32, f32) {
    let (x, y, w, h) = rect;
    let (vx, vy, vw, vh) = view;
    let (hx, hy, hw, hh) = holder;
    let (mut nx, mut ny) = (x, y);

    if let Some(top) = inset[0] {
        ny = ny.max(vy + top);
    }
    if let Some(bottom) = inset[2] {
        ny = ny.min(vy + vh - bottom - h);
    }
    if let Some(left) = inset[3] {
        nx = nx.max(vx + left);
    }
    if let Some(right) = inset[1] {
        nx = nx.min(vx + vw - right - w);
    }

    // Never outside the box it belongs to. The `max` after the `min` matters:
    // when the holder is shorter than the sticky box there is no valid position
    // and the top edge is the least surprising answer.
    ny = ny.min(hy + hh - h).max(hy);
    nx = nx.min(hx + hw - w).max(hx);
    (nx, ny)
}

/// Whether this box has to be laid out under its **containing block** rather
/// than under its parent, and whether it is `fixed` (so only the window will do).
///
/// Only when at least one inset is named. With all four `auto` the box keeps its
/// **static position**, which is defined as where it would have sat in its
/// parent's flow, so its parent is exactly where it has to be laid out and
/// moving it would lose the very thing it is asking for.
/// How far an out-of-flow box goes looking for its containing block.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Lift {
    /// `absolute`: to the nearest non-static or transformed box.
    Absolute,
    /// `fixed`: to the nearest transformed box, or the window.
    Fixed,
    /// `fixed` in the top layer: to the window.
    Top,
}

fn hoists(style: &Style) -> Option<Lift> {
    if !style.position.is_out_of_flow() {
        return None;
    }
    let named = style.inset.iter().any(Option::is_some)
        || style.anchor.as_ref().is_some_and(|a| a.inset.iter().any(Option::is_some));
    named.then_some(match style.position {
        Position::Fixed if style.rare.as_ref().is_some_and(|r| r.top_layer) => Lift::Top,
        Position::Fixed => Lift::Fixed,
        _ => Lift::Absolute,
    })
}

/// The inverse of an affine, or `None` when it collapses (zero determinant).
fn invert(m: Transform) -> Option<Transform> {
    let [a, b, c, d, e, f] = m;
    let det = a * d - b * c;
    if det.abs() < 1e-9 {
        return None;
    }
    let inv = 1.0 / det;
    Some([
        d * inv,
        -b * inv,
        -c * inv,
        a * inv,
        (c * f - d * e) * inv,
        (b * e - a * f) * inv,
    ])
}

/// A point through an affine.
fn apply(m: Transform, x: f32, y: f32) -> (f32, f32) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

/// `outer * inner`, both as kurbo's `[a, b, c, d, e, f]`.
///
/// Needed because a transform is now *accumulated* as well as pushed: the paint
/// list nests its matrices, but a scrollbar drawn outside that list has to be
/// handed one matrix that already means the same thing.
fn compose(outer: Transform, inner: Transform) -> Transform {
    let [a1, b1, c1, d1, e1, f1] = outer;
    let [a2, b2, c2, d2, e2, f2] = inner;
    [
        a1 * a2 + c1 * b2,
        b1 * a2 + d1 * b2,
        a1 * c2 + c1 * d2,
        b1 * c2 + d1 * d2,
        a1 * e2 + c1 * f2 + e1,
        b1 * e2 + d1 * f2 + f1,
    ]
}

fn to_inset(l: Option<Len>, vp: (f32, f32)) -> LengthPercentageAuto {
    match l {
        None => auto(),
        Some(Len::Pct(p)) => percent(p),
        Some(Len::Calc(c)) => LengthPercentageAuto::calc(calc::handle(c)),
        Some(l) => length(l.px(0.0, vp)),
    }
}

/// A laid-out `<input>`: its model plus what kind it is. Becomes either a
/// `FocusRegion` (text/textarea) or a `SelectRegion` (select) in `collect`.
/// A node a pointer can reach: its `@tap`, its gestures, its cursor, its
/// `touch-action`, its component instance, and its [`Node::focus_path`].
type Reach = (
    NodeId,
    Option<Handler>,
    Vec<(Gesture, Handler)>,
    Cursor,
    TouchAction,
    Option<String>,
    Option<Vec<usize>>,
    // Whether a pointer can reach it: false under `pointer-events: none`,
    // which keeps the keyboard's way in.
    bool,
);

struct Bound {
    id: NodeId,
    model: String,
    /// The enclosing `r-for` row's key, the other half of an input's identity.
    row: Option<String>,
    /// The component instance the input was written in, the scope its model is
    /// resolved in. See [`FocusRegion::instance`].
    instance: Option<String>,
    /// Which text field. See [`InputKind`].
    kind: InputKind,
    field: Field,
    options: Option<Vec<String>>,
    option_meta: Option<std::sync::Arc<OptionMeta>>,
    /// See [`Node::focus_path`]. Only a select's is ever read.
    focus_path: Option<Vec<usize>>,
}

/// Hashes a taffy `NodeId`, which is a `u64` whose low half is a dense slot
/// index, by one multiply. The default hasher cost more than the lookups it
/// served: `collect` and the measure hook ask once per node every frame.
#[derive(Default)]
struct IdHasher(u64);

impl std::hash::Hasher for IdHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0.rotate_left(8) ^ b as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
    }
    fn write_u64(&mut self, n: u64) {
        self.0 = n.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

type IdMap<V> = HashMap<NodeId, V, std::hash::BuildHasherDefault<IdHasher>>;

/// Where one node's entries sit in the lists `build` fills.
///
/// `collect` used to find them by walking each list from the start for every
/// node, so a layout cost the square of its size: 5 ms of a 300-row list's
/// 12 ms went there (docs/archive/language-build-log.md, track (g)). Found once per layout here.
#[derive(Default, Clone, Copy)]
struct At {
    /// A node's paints are pushed one after another, so they are a range.
    paint: (u32, u32),
    handler: Option<u32>,
    model: Option<u32>,
    focus_label: Option<u32>,
    access: Option<u32>,
    path: Option<u32>,
    state: Option<u32>,
    sticky: Option<u32>,
    opacity: Option<u32>,
    transform: Option<u32>,
    hidden: bool,
    /// `visibility: hidden`: this box draws nothing and answers nothing, but
    /// its children are walked, since one may be `visible` again.
    invisible: bool,
    scroll: bool,
    /// A scroller whose content starts at its right: see `ScrollRegion::rtl`.
    scroll_rtl: bool,
    /// Which axes a scroller scrolls: the other has no range to travel.
    scroll_axes: (bool, bool),
    scroll_contain: (bool, bool),
    scroll_bar: Scrollbar,
    scroll_smooth: bool,
    scroll_snap: Option<(SnapType, [Len; 4])>,
    scroll_resize: Option<(bool, bool)>,
    /// Into `Built::snaps`, when a scroller can snap to this box.
    snap: Option<u32>,
    stack: Stack,
    /// Into `Anchoring::names`, when this box is an anchor.
    anchor_name: Option<u32>,
    /// Into `Anchoring::boxes`, when this box is placed against one.
    anchored: Option<u32>,
    /// Into `Built::contained`, when this box has `content-visibility`.
    contained: Option<u32>,
}

/// The lists `build` fills and the index into them, which is everything
/// `collect` reads about a node besides its box.
struct Built {
    paint: Vec<(NodeId, PaintKind)>,
    handlers: Vec<Reach>,
    models: Vec<Bound>,
    focus_labels: Vec<(NodeId, String, Option<String>)>,
    transforms: Vec<(NodeId, Transform, [Len; 2], Option<[Len; 2]>)>,
    opacities: Vec<(NodeId, f32, BlendMode)>,
    states: Vec<(NodeId, Vec<usize>)>,
    access: Vec<(NodeId, std::sync::Arc<Access>, Option<String>)>,
    paths: Vec<(NodeId, std::sync::Arc<[usize]>)>,
    stickies: Vec<(NodeId, [Option<f32>; 4])>,
    /// The boxes a scroller can snap to. See `SnapArea`.
    snaps: Vec<(NodeId, SnapArea)>,
    /// Each multi-column box's rule: how it is drawn, where across, and from
    /// where down how far. See `Columns`.
    rules: IdMap<(ColumnRule, Vec<f32>, f32, f32)>,
    /// The boxes with `content-visibility`, and whether each was skipped.
    contained: Vec<(NodeId, bool)>,
    at: IdMap<At>,
    /// Each visible scroller's id. See `number_scrollers`.
    scroll_ids: IdMap<usize>,
    anchoring: Anchoring,
    /// Where each subtree the walk may pass over can draw. See `fold`.
    folds: IdMap<[f32; 4]>,
    /// What each subtree passed over answers for, made the first time it is
    /// passed over. See `Folded`.
    folded: std::cell::RefCell<IdMap<Folded>>,
    /// Overflow containers a hoisted absolute child passes through on the way
    /// from its original DOM position to its containing block. The containing
    /// block stops the hoisting, so its own overflow clip is applied via the
    /// normal clip stack; only the intermediate overflow containers are listed
    /// here. Used by `collect` to cut hit regions that are otherwise unclipped
    /// because the taffy tree no longer carries the intermediate ancestry.
    /// See MS-043.
    hoisted_clips: IdMap<Box<[NodeId]>>,
    /// The rest of what the build filled, kept for the next frame to take
    /// the subtrees nothing touched from. See [`LayoutState::lay_out_touched`].
    hidden: Vec<(NodeId, bool)>,
    scroll_facts: Vec<ScrollFacts>,
    stacks: Vec<(NodeId, Stack)>,
    caps: IdMap<f32>,
}

/// What a subtree passed over answers for (see `collect_folded`), made once
/// for the prepared layout as if its parent's content corner were at the
/// origin, and moved to where the scroll has put it on each frame.
///
/// Walking a list's rows on every frame for nothing but this cost 170 ns a
/// box even so, nearly all of it in finding each box's entries, scattered
/// over the tree: 2,000 rows of four boxes, 1.4 ms a frame.
///
/// Every layout passes a subtree over this way, kept or laid out whole, so
/// the two agree to the bit, though a box's place is then its offset from
/// the parent's corner plus that corner, not the sum taken from the top.
#[derive(Default)]
struct Folded {
    /// The scroller it was made inside.
    inside: Option<usize>,
    /// Made by walking it on every frame instead: it holds a field, whose
    /// regions carry the text drawn in it, placed and all.
    walked: bool,
    metrics: Vec<NodeMetrics>,
    access: Vec<(u32, AccessNode)>,
    focusables: Vec<(u32, FocusItem)>,
    contained: Vec<(Contained, Rect4)>,
}

impl Built {
    fn at(&self, id: NodeId) -> At {
        self.at.get(&id).copied().unwrap_or_default()
    }

    fn paints(&self, id: NodeId) -> &[(NodeId, PaintKind)] {
        self.paints_at(self.at(id))
    }

    fn paints_at(&self, at: At) -> &[(NodeId, PaintKind)] {
        let (start, len) = at.paint;
        &self.paint[start as usize..(start + len) as usize]
    }
}

#[allow(clippy::too_many_arguments)]
fn index(
    paint: &[(NodeId, PaintKind)],
    handlers: &[Reach],
    models: &[Bound],
    focus_labels: &[(NodeId, String, Option<String>)],
    hidden: &[(NodeId, bool)],
    opacities: &[(NodeId, f32, BlendMode)],
    scrolls: &[ScrollFacts],
    transforms: &[(NodeId, Transform, [Len; 2], Option<[Len; 2]>)],
    states: &[(NodeId, Vec<usize>)],
    access: &[(NodeId, std::sync::Arc<Access>, Option<String>)],
    paths: &[(NodeId, std::sync::Arc<[usize]>)],
    stickies: &[(NodeId, [Option<f32>; 4])],
    snaps: &[(NodeId, SnapArea)],
    stacks: &[(NodeId, Stack)],
    anchoring: &Anchoring,
) -> IdMap<At> {
    let mut at: IdMap<At> = IdMap::default();
    at.reserve(paths.len());
    for (i, (id, _)) in paint.iter().enumerate() {
        let e = at.entry(*id).or_default();
        if e.paint.1 == 0 {
            e.paint.0 = i as u32;
        }
        debug_assert_eq!(e.paint.0 + e.paint.1, i as u32, "a node's paints are pushed together");
        e.paint.1 += 1;
    }
    // Each list is indexed by its *first* entry for a node, which is what the
    // `find` it replaces returned.
    fn first(at: &mut IdMap<At>, ids: impl Iterator<Item = NodeId>, slot: fn(&mut At) -> &mut Option<u32>) {
        for (i, id) in ids.enumerate() {
            slot(at.entry(id).or_default()).get_or_insert(i as u32);
        }
    }
    first(&mut at, handlers.iter().map(|h| h.0), |a| &mut a.handler);
    first(&mut at, models.iter().map(|b| b.id), |a| &mut a.model);
    first(&mut at, focus_labels.iter().map(|f| f.0), |a| &mut a.focus_label);
    first(&mut at, access.iter().map(|a| a.0), |a| &mut a.access);
    first(&mut at, paths.iter().map(|p| p.0), |a| &mut a.path);
    first(&mut at, states.iter().map(|s| s.0), |a| &mut a.state);
    first(&mut at, stickies.iter().map(|s| s.0), |a| &mut a.sticky);
    first(&mut at, opacities.iter().map(|o| o.0), |a| &mut a.opacity);
    first(&mut at, transforms.iter().map(|t| t.0), |a| &mut a.transform);
    for &(id, whole) in hidden {
        let a = at.entry(id).or_default();
        if whole {
            a.hidden = true;
        } else {
            a.invisible = true;
        }
    }
    for f in scrolls {
        let a = at.entry(f.id).or_default();
        a.scroll = true;
        a.scroll_rtl = f.rtl;
        a.scroll_axes = f.axes;
        a.scroll_contain = f.contain;
        a.scroll_bar = f.bar;
        a.scroll_smooth = f.smooth;
        a.scroll_snap = f.snap;
        a.scroll_resize = f.resize;
    }
    first(&mut at, snaps.iter().map(|s| s.0), |a| &mut a.snap);
    for (id, stack) in stacks {
        at.entry(*id).or_default().stack = *stack;
    }
    first(&mut at, anchoring.names.iter().map(|n| n.0), |a| &mut a.anchor_name);
    first(&mut at, anchoring.boxes.iter().map(|b| b.0), |a| &mut a.anchored);
    at
}

/// The widest a box can ever be, given its own CSS and everything above it.
///
/// `parent` is the parent's *inner* width bound, `None` when nothing above has
/// pinned one down. A `%` resolves against it; `vw`/`vh` against the viewport.
/// `min-width` wins over `max-width`, as in CSS.
fn width_cap(style: &Style, parent: Option<f32>, vp: (f32, f32)) -> Option<f32> {
    // Under `content-box` a width leaves the padding and border out, so the
    // box is that much wider than it says.
    let extra = match style.box_sizing {
        BoxSizing::BorderBox => 0.0,
        BoxSizing::ContentBox => horizontal_frame(style, parent),
    };
    let resolve = |l: Len| match l {
        Len::Pct(_) | Len::Calc(_) => parent.map(|b| l.px(b, vp) + extra),
        l => Some(l.px(0.0, vp) + extra),
    };
    let capped = match (style.width.and_then(resolve), style.max_width.and_then(resolve)) {
        (Some(w), Some(m)) => Some(w.min(m)),
        (Some(w), None) => Some(w),
        (None, Some(m)) => Some(parent.map_or(m, |p| p.min(m))),
        (None, None) => parent,
    };
    match style.min_width.and_then(resolve) {
        Some(min) => Some(capped.map_or(min, |c| c.max(min))),
        None => capped,
    }
}

/// The cap to hand this box's children: its own, less what its padding and
/// border take out of it. A percentage padding is of the containing block's
/// width, which `parent` stands for; with none known it takes nothing out.
fn inner_cap(style: &Style, own: Option<f32>, parent: Option<f32>) -> Option<f32> {
    own.map(|w| (w - horizontal_frame(style, parent)).max(0.0))
}

/// The padding and border across a box, left and right.
fn horizontal_frame(style: &Style, parent: Option<f32>) -> f32 {
    let side = |px: f32, pct: Option<f32>| match pct {
        Some(p) => parent.map_or(0.0, |b| b * p / 100.0),
        None => px,
    };
    side(style.padding.left, style.padding_pct[3])
        + side(style.padding.right, style.padding_pct[1])
        + style.border.left
        + style.border.right
}

/// A node as the last frame laid it out: its Taffy node, and what it takes to
/// match it to the node that stands in its place this frame.
///
/// Kept so Taffy keeps its cache (track (g).4): a node handed the same style,
/// text and children as before is left alone, and Taffy answers for it, and
/// everything under it, from what it worked out last time.
///
/// **Which old node a new one is given only decides how much is reused, never
/// what is laid out.** Whatever a node is matched to, [`node_for`] makes its
/// style, text and children what this frame says they are, and marks it dirty
/// when any of them differ. So a key that collides, or a row that swaps places
/// with an unkeyed sibling, costs a layout of that part and nothing worse.
struct Kept {
    id: NodeId,
    /// The `r-key`, hashed. A hash is enough for the reason above.
    key: Option<u64>,
    /// The width cap the measure hook wrapped this text at. Taffy cannot see it,
    /// so a change to it has to mark the node dirty by hand.
    cap: Option<f32>,
    /// The size a skipped box took in place of its contents, which the
    /// measure hook answers with and Taffy cannot see either.
    intrinsic: Option<(f32, f32)>,
    children: Vec<Kept>,
    /// What this node and everything inside it added to each of the lists a
    /// build fills (see [`Lens`]): where it started, from where its parent
    /// started, and how much. So a subtree the document did not touch is
    /// taken from last frame's lists whole, without building it. See
    /// [`LayoutState::lay_out_touched`].
    rel: Lens,
    len: Lens,
    /// What else it was built from: its place among the stacking entries,
    /// the cap and row it was handed, where its taps went, and its path.
    seq: u32,
    cap_in: Option<f32>,
    row_in: Option<u64>,
    above: Owners,
    path: std::sync::Arc<[usize]>,
    /// Whether it can be taken whole: nothing inside it waits for a
    /// containing block outside it, and nothing in it is a multi-column box,
    /// an anchor or anchored, or skipped by `content-visibility`, whose
    /// answers are kept elsewhere.
    whole: bool,
}

/// How long each list a build fills was, at one point in the build, in the
/// order of [`Lists`]: paint, handlers, models, focus labels, hidden,
/// opacities, scrollers, transforms, states, access, paths, stickies, snaps
/// and stacking entries.
type Lens = [u32; 14];

fn lens_sub(a: Lens, b: Lens) -> Lens {
    std::array::from_fn(|i| a[i].wrapping_sub(b[i]))
}

fn lens_add(a: Lens, b: Lens) -> Lens {
    std::array::from_fn(|i| a[i].wrapping_add(b[i]))
}

/// Last frame's lists, read in order by the subtrees taken from them. A
/// subtree that was not touched sits where it was in the document, so the
/// ones taken come in the order they were built; one that would mean
/// reading back is built instead.
struct Lists {
    /// How many subtrees were taken whole.
    taken: usize,
    paint: Given<(NodeId, PaintKind)>,
    handlers: Given<Reach>,
    models: Given<Bound>,
    focus_labels: Given<(NodeId, String, Option<String>)>,
    hidden: Given<(NodeId, bool)>,
    opacities: Given<(NodeId, f32, BlendMode)>,
    scrolls: Given<ScrollFacts>,
    transforms: Given<Transformed>,
    states: Given<(NodeId, Vec<usize>)>,
    access: Given<(NodeId, std::sync::Arc<Access>, Option<String>)>,
    paths: Given<(NodeId, std::sync::Arc<[usize]>)>,
    stickies: Given<(NodeId, [Option<f32>; 4])>,
    snaps: Given<(NodeId, SnapArea)>,
    stacks: Given<(NodeId, Stack)>,
}

/// A box drawn through a transform: the matrix, its origin, and a translate
/// in percentages of its own size.
type Transformed = (NodeId, Transform, [Len; 2], Option<[Len; 2]>);

/// One of last frame's lists, given up in order.
struct Given<T> {
    items: std::vec::IntoIter<T>,
    at: u32,
}

impl<T> Given<T> {
    fn new(v: Vec<T>) -> Self {
        Self { items: v.into_iter(), at: 0 }
    }

    /// Whether `len` items from `from` can still be given.
    fn can(&self, from: u32, len: u32) -> bool {
        from >= self.at && (from - self.at) as usize + len as usize <= self.items.len()
    }

    /// Give `len` items from `from` to `out`, leaving what comes before.
    fn take(&mut self, from: u32, len: u32, out: &mut Vec<T>) {
        let skip = (from - self.at) as usize;
        if skip > 0 {
            self.items.nth(skip - 1);
        }
        out.extend(self.items.by_ref().take(len as usize));
        self.at = from + len;
    }
}

/// What the document says it changed since the last frame, for one node:
/// nothing in it, the node and everything in it, or something somewhere
/// inside it, at these paths from here.
enum Touch<'a> {
    Nothing,
    All,
    Inside(Vec<&'a [usize]>),
}

impl<'a> Touch<'a> {
    /// What it says for the child at `i`.
    fn child(&self, i: usize) -> Touch<'a> {
        match self {
            Touch::Nothing => Touch::Nothing,
            Touch::All => Touch::All,
            Touch::Inside(paths) => {
                let mut inside = Vec::new();
                for p in paths {
                    if p.first() == Some(&i) {
                        if p.len() == 1 {
                            return Touch::All;
                        }
                        inside.push(&p[1..]);
                    }
                }
                if inside.is_empty() {
                    Touch::Nothing
                } else {
                    Touch::Inside(inside)
                }
            }
        }
    }
}

fn key_hash(key: &str) -> u64 {
    use std::hash::Hasher;
    let mut h = IdHasher::default();
    h.write(key.as_bytes());
    h.finish()
}

/// A node no longer in the document: it and everything under it are removed
/// once the frame's tree is built. See [`LayoutState`].
fn bury(kept: Kept, garbage: &mut Vec<NodeId>) {
    garbage.push(kept.id);
    for child in kept.children {
        bury(child, garbage);
    }
}

/// Whether two texts measure the same: everything `measure` is handed that can
/// change a size. Colour, alignment, caret and selection cannot.
fn measures_alike(a: &TextContent, b: &TextContent) -> bool {
    a.text == b.text
        && a.font_size == b.font_size
        && a.weight == b.weight
        && a.wrap == b.wrap
        && a.font_family == b.font_family
        && a.letter_spacing == b.letter_spacing
        && a.word_spacing == b.word_spacing
        && a.line_height == b.line_height
        && a.italic == b.italic
        && a.underline == b.underline
        && a.strikethrough == b.strikethrough
        && a.nowrap == b.nowrap
        && a.rich == b.rich
        && a.direction == b.direction
        && a.isolate == b.isolate
}

/// The Taffy node for one of this frame's nodes: `old` brought up to date, or a
/// new one when there is nothing to reuse.
///
/// Each setter marks the node and its ancestors dirty, so each is called only
/// when something differs; an unchanged node keeps its cache.
fn node_for(
    tree: &mut TaffyTree<TextContent>,
    old: Option<NodeId>,
    style: taffy::Style,
    text: Option<&TextContent>,
    children: &[NodeId],
) -> NodeId {
    let Some(id) = old else {
        let id = match text {
            Some(tc) => tree.new_leaf_with_context(style, tc.clone()),
            None if children.is_empty() => tree.new_leaf(style),
            None => tree.new_with_children(style, children),
        }
        .expect("taffy node");
        return id;
    };
    if *tree.style(id).expect("taffy style") != style {
        tree.set_style(id, style).expect("taffy style");
    }
    match (tree.get_node_context_mut(id), text) {
        (Some(have), Some(tc)) => {
            // What measure is never asked about is left as it was: the
            // context is read by the measure hook alone.
            if !measures_alike(have, tc) {
                *have = tc.clone();
                tree.mark_dirty(id).expect("taffy dirty");
            }
        }
        (None, None) => {}
        (_, tc) => tree.set_node_context(id, tc.cloned()).expect("taffy context"),
    }
    if !TraversePartialTree::child_ids(tree, id).eq(children.iter().copied()) {
        tree.set_children(id, children).expect("taffy children");
    }
    id
}

#[allow(clippy::too_many_arguments)]
fn build(
    tree: &mut TaffyTree<TextContent>,
    node: &Node,
    paint: &mut Vec<(NodeId, PaintKind)>,
    handlers: &mut Vec<Reach>,
    models: &mut Vec<Bound>,
    focus_labels: &mut Vec<(NodeId, String, Option<String>)>,
    // `r-show="false"` and `display: none` as `(id, true)`, the whole subtree
    // gone; `visibility: hidden` as `(id, false)`, the box alone.
    hidden: &mut Vec<(NodeId, bool)>,
    // `opacity` below 1 or a `mix-blend-mode`: the box is drawn as a layer.
    opacities: &mut Vec<(NodeId, f32, BlendMode)>,
    scrolls: &mut Vec<ScrollFacts>,
    transforms: &mut Vec<(NodeId, Transform, [Len; 2], Option<[Len; 2]>)>,
    states: &mut Vec<(NodeId, Vec<usize>)>,
    access: &mut Vec<(NodeId, std::sync::Arc<Access>, Option<String>)>,
    // Where this node sits, and where every node's path is collected.
    //
    // Computed here rather than in `collect` on purpose: this walker recurses
    // over `node.children` directly, so a child's index is its index. `collect`
    // walks taffy ids, where the same assumption is only *probably* true, and a
    // mismatch there would hand back confident, wrong geometry.
    path: &[usize],
    paths: &mut Vec<(NodeId, std::sync::Arc<[usize]>)>,
    vp: (f32, f32),
    // `cap` is the widest this node can end up, from the constraint chain above
    // it; `caps` is where each text leaf's own cap is left for the measure hook.
    cap: Option<f32>,
    caps: &mut IdMap<f32>,
    // The `r-key` of the row this node is inside, inherited by everything under
    // it. A keyed node starts a new row; nothing else changes it.
    row: Option<&str>,
    // Sticky boxes and their thresholds, resolved to px, in `inset` order.
    stickies: &mut Vec<(NodeId, [Option<f32>; 4])>,
    // Boxes a scroller can come to rest on. See `SnapArea`.
    snaps: &mut Vec<(NodeId, SnapArea)>,
    // Multi-column boxes. See `Columns`.
    multicols: &mut Vec<(NodeId, Columns)>,
    // Out-of-flow boxes waiting for their containing block, as `(id, fixed)`.
    //
    // taffy positions an absolute child against its *parent*, and CSS positions
    // it against the nearest non-static ancestor, so the two agree only when
    // those are the same box. They are made the same box here: such a child is
    // built but withheld from its parent's child list, carried up this vector,
    // and handed to the first ancestor that is a containing block. A `fixed` box
    // is withheld from all of them and taken by the root.
    //
    // Doing it in the tree rather than by correcting coordinates afterwards is
    // what makes the *size* right too: `left: 0; right: 0` means "as wide as the
    // containing block", which is a question only the layout can answer.
    hoisted: &mut Vec<(NodeId, Lift)>,
    // For each hoisted child still in `hoisted` after a node with an overflow
    // clip has been processed: the taffy id of that overflow node. These are
    // the clips the child passes through on the way to its containing block.
    // Used by `collect` to cut hit regions. See `Built::hoisted_clips`.
    hoisted_clips: &mut IdMap<Vec<NodeId>>,
    // What decides where each node paints among the others, in document order.
    // A node's index here is its place in the document, which `collect` sorts
    // on: see `Stack`.
    stacks: &mut Vec<(NodeId, Stack)>,
    // Named anchors and the boxes placed against them. See `Anchoring`.
    anchoring: &mut Anchoring,
    // `content-visibility`: which boxes skip their contents. See `Skipping`.
    skipping: &mut Skipping,
    // What this node was last frame, when one was matched to it. See `Kept`.
    old: Option<Kept>,
    // The viewport, for the root alone: it is forced to fill it, so a `screen`
    // always covers the window, and it takes every out-of-flow box still
    // looking for a containing block.
    root: Option<(f32, f32)>,
    // Where a tap on this node goes when it has no handler of its own: what
    // its parent's children inherit. See `Owners`.
    above: Owners,
    // Taffy nodes nothing matched this frame, removed once the tree is built.
    garbage: &mut Vec<NodeId>,
    // Last frame's lists, when a subtree the document did not touch may be
    // taken from them; what the document says it touched here; where this
    // node's entries started in last frame's lists; and where its parent's
    // start in this frame's. See `Kept::rel`.
    lists: &mut Option<Lists>,
    touch: Touch<'_>,
    prev_at: Lens,
    parent_now: Lens,
) -> (NodeId, Kept) {
    let now: Lens = [
        paint.len() as u32,
        handlers.len() as u32,
        models.len() as u32,
        focus_labels.len() as u32,
        hidden.len() as u32,
        opacities.len() as u32,
        scrolls.len() as u32,
        transforms.len() as u32,
        states.len() as u32,
        access.len() as u32,
        paths.len() as u32,
        stickies.len() as u32,
        snaps.len() as u32,
        stacks.len() as u32,
    ];
    let row_in = row.map(key_hash);
    // Nothing in it touched, and handed what it was handed last frame: it is
    // what it was, and so is everything it added to the lists, which are
    // taken from last frame's as they are.
    if let (Some(l), Touch::Nothing, Some(k)) = (lists.as_mut(), &touch, old.as_ref()) {
        let fits = k.whole
            && root.is_none()
            && k.seq == now[13]
            && prev_at[13] == k.seq
            && k.cap_in == cap
            && k.row_in == row_in
            && k.above == above
            && *k.path == *path
            && l.paint.can(prev_at[0], k.len[0])
            && l.handlers.can(prev_at[1], k.len[1])
            && l.models.can(prev_at[2], k.len[2])
            && l.focus_labels.can(prev_at[3], k.len[3])
            && l.hidden.can(prev_at[4], k.len[4])
            && l.opacities.can(prev_at[5], k.len[5])
            && l.scrolls.can(prev_at[6], k.len[6])
            && l.transforms.can(prev_at[7], k.len[7])
            && l.states.can(prev_at[8], k.len[8])
            && l.access.can(prev_at[9], k.len[9])
            && l.paths.can(prev_at[10], k.len[10])
            && l.stickies.can(prev_at[11], k.len[11])
            && l.snaps.can(prev_at[12], k.len[12])
            && l.stacks.can(prev_at[13], k.len[13]);
        if fits {
            let len = k.len;
            l.paint.take(prev_at[0], len[0], paint);
            l.handlers.take(prev_at[1], len[1], handlers);
            l.models.take(prev_at[2], len[2], models);
            l.focus_labels.take(prev_at[3], len[3], focus_labels);
            l.hidden.take(prev_at[4], len[4], hidden);
            l.opacities.take(prev_at[5], len[5], opacities);
            l.scrolls.take(prev_at[6], len[6], scrolls);
            l.transforms.take(prev_at[7], len[7], transforms);
            l.states.take(prev_at[8], len[8], states);
            l.access.take(prev_at[9], len[9], access);
            l.paths.take(prev_at[10], len[10], paths);
            l.stickies.take(prev_at[11], len[11], stickies);
            l.snaps.take(prev_at[12], len[12], snaps);
            l.stacks.take(prev_at[13], len[13], stacks);
            l.taken += 1;
            let mut k = old.expect("matched above");
            k.rel = lens_sub(now, parent_now);
            return (k.id, k);
        }
    }
    let multicols_before = multicols.len();
    let anchoring_before = (anchoring.names.len(), anchoring.boxes.len());
    let skipping_before = skipping.boxes.len();
    // Claimed on the way down, so a parent comes before its children.
    let seq = stacks.len() as u32;
    stacks.push((NodeId::from(u64::MAX), Stack::default()));
    let owners = Owners::of(node, seq, above);
    let own_cap = width_cap(&node.style, cap, vp);
    let child_cap = inner_cap(&node.style, own_cap, cap);
    let row = node.key.as_deref().or(row);
    let (old_id, old_cap, old_intrinsic, mut old_children) = match old {
        Some(k) => (Some(k.id), k.cap, k.intrinsic, k.children),
        None => (None, None, None, Vec::new()),
    };
    // Each kept child's entries started this far into last frame's lists.
    let child_prev = |k: &Kept| lens_add(prev_at, k.rel);
    // Whether this box's contents are laid out at all, and if not the size
    // that stands in for them.
    let skip = match node.style.content_visibility {
        ContentVisibility::Visible => None,
        cv => {
            let near = cv == ContentVisibility::Auto && skipping.shown.get(path).copied().unwrap_or(false);
            (!near).then(|| {
                let ci = node.style.contain_intrinsic.as_deref().copied().unwrap_or_default();
                let last = skipping.sizes.get(path).copied();
                let axis = |a: IntrinsicSize, last: Option<f32>| {
                    a.auto.then_some(last).flatten().or(a.len).unwrap_or(0.0)
                };
                (axis(ci[0], last.map(|l| l.0)), axis(ci[1], last.map(|l| l.1)))
            })
        }
    };
    let mut ts = to_taffy(&node.style, vp);
    let mut child_ids: Vec<NodeId> = Vec::new();
    let mut kept_children: Vec<Kept> = Vec::new();
    // The text's own cap: it wraps inside this box, so its own padding and
    // border come out of the width available to the glyphs.
    let mut text_cap = None;
    // Snapshot of the hoisted queue before this node's subtree is processed,
    // so we can identify items that are still hoisting past this node after
    // the containing-block drain. Used for MS-043 hoisted_clips tracking.
    let mark = hoisted.len();
    if skip.is_some() {
        // Nothing inside is built: no children, no text to measure.
    } else if node.text.is_some() {
        text_cap = child_cap;
    } else if node.tick.is_some() {
    } else if let Some(ic) = &node.image {
        // An image with no CSS size falls back to its intrinsic pixel size, the
        // way a browser sizes an <img>. Given one side only, the other follows
        // the image's own proportions, as an <img> with `width` alone does:
        // forcing its pixel height there made a 120px-wide photo 1856px tall.
        let (iw, ih) = ic.intrinsic;
        match (node.style.width.is_none(), node.style.height.is_none()) {
            (true, true) => {
                ts.size.width = length(iw);
                ts.size.height = length(ih);
            }
            (false, false) => {}
            _ => {
                if ts.aspect_ratio.is_none() && iw > 0.0 && ih > 0.0 {
                    ts.aspect_ratio = Some(iw / ih);
                }
            }
        }
    } else if let Some(pc) = &node.path {
        // A path given no CSS size takes the size of its own geometry, the way
        // an <image> takes its intrinsic pixels. That makes the common case
        // (paste some path data, see it) work with no box to write, and the
        // geometry is in the element's own coordinates either way: naming a
        // width does not rescale the drawing, it changes the box the drawing
        // sits in. Scaling is `transform`, which every other element already
        // uses for the same thing.
        let bounds = pc.bounds();
        if node.style.width.is_none() {
            ts.size.width = length(bounds.map_or(0.0, |b| b.2.max(0.0)));
        }
        if node.style.height.is_none() {
            ts.size.height = length(bounds.map_or(0.0, |b| b.3.max(0.0)));
        }
    } else {
        // Each child is matched to last frame's child with the same key, or,
        // unkeyed, to the unkeyed one at the same index. Rotating a list then
        // reuses every row and changes only the order under its parent.
        let mut olds: Vec<Option<Kept>> = std::mem::take(&mut old_children).into_iter().map(Some).collect();
        let mut by_key: Option<HashMap<u64, usize, std::hash::BuildHasherDefault<IdHasher>>> = None;
        kept_children.reserve(node.children.len());
        let mut before: Vec<NodeId> = Vec::new();
        for (i, c) in node.children.iter().enumerate() {
            let want = c.key.as_deref().map(key_hash);
            let here = olds.get(i).and_then(Option::as_ref).is_some_and(|o| o.key == want);
            let at = if here {
                Some(i)
            } else if let Some(h) = want {
                let by_key = by_key.get_or_insert_with(|| {
                    olds.iter()
                        .enumerate()
                        .filter_map(|(j, o)| Some((o.as_ref()?.key?, j)))
                        .collect()
                });
                by_key.get(&h).copied()
            } else {
                None
            };
            let prev = at.and_then(|j| olds[j].take());
            let mut cp = path.to_vec();
            cp.push(Generated::of(c).map_or(i, Generated::index));
            // Text in a block box once took no automatic `max-width: 100%`
            // here: Taffy 0.7 resolved the percentage against a parent size
            // from an earlier pass and kept a one-line height for text that
            // then wrapped onto two (watchlist #32). Taffy 0.12 keys its
            // cache on the parent size, and tests/stretch_text.rs, which
            // fails on 0.7 without that exception, passes on 0.15 without
            // it, so the exception is gone.
            let pa = prev.as_ref().map_or([0; 14], child_prev);
            let (cid, kept) = build(tree, c, paint, handlers, models, focus_labels, hidden, opacities, scrolls, transforms, states, access, &cp, paths, vp, child_cap, caps, row, stickies, snaps, multicols, hoisted, hoisted_clips, stacks, anchoring, skipping, prev, None, owners, garbage, lists, touch.child(i), pa, now);
            kept_children.push(kept);
            match hoists(&c.style) {
                Some(lift) => hoisted.push((cid, lift)),
                None => child_ids.push(cid),
            }
            if Generated::of(c) == Some(Generated::Before) {
                before.push(cid);
            }
        }
        // A `::before` is the first thing in its parent, though it was built
        // last. See `Generated`.
        if !before.is_empty() {
            child_ids.sort_by_key(|id| !before.contains(id));
        }
        for gone in olds.into_iter().flatten() {
            bury(gone, garbage);
        }
        // This box is a containing block, so the out-of-flow descendants that
        // came up from its subtree stop here.
        //
        // **A `transform` makes a containing block for both kinds**, whatever
        // the box's own `position` says, which is CSS's rule and the reason
        // `position: fixed` famously stops being fixed inside a transformed
        // parent. It is not an oddity to work around: a transform moves the
        // whole subtree, so there is no way to hold a descendant still against
        // the window while its ancestor slides, and pretending otherwise would
        // mean drawing it somewhere the transform says it is not.
        //
        // Without a transform, only a non-static box claims anything, and only
        // the absolute ones: `fixed` carries on to the root.
        //
        // They go on the end, which is also where CSS paints them: a positioned
        // descendant is drawn over its containing block's in-flow content.
        // `content-visibility` other than `visible` contains layout, which
        // makes a containing block for both kinds, as a transform does.
        // A filter, or a backdrop filter, makes one as well, as in CSS.
        let transformed = node.style.transform.is_some()
            || node.style.content_visibility != ContentVisibility::Visible
            || node.style.filters.is_some();
        if transformed || node.style.position.is_containing_block() {
            let mut i = mark;
            while i < hoisted.len() {
                let carries_on = hoisted[i].1 == Lift::Top || (hoisted[i].1 == Lift::Fixed && !transformed);
                if carries_on {
                    i += 1;
                } else {
                    child_ids.push(hoisted.remove(i).0);
                }
            }
        }
        // The root is the initial containing block, so it takes whatever is
        // still looking for one: every `fixed` box, and any absolute box with
        // no non-static ancestor. It is also the window, which is what makes
        // `fixed` mean fixed, since a box parented to the root is outside every
        // scroller and so is never shifted by one.
        if root.is_some() {
            child_ids.extend(hoisted.drain(..).map(|(id, _)| id));
        }
    }
    // A node that was a box last frame and is a leaf now leaves its children.
    for gone in old_children {
        bury(gone, garbage);
    }
    if let Some((w, h)) = root {
        ts.size = Size {
            width: length(w),
            height: length(h),
        };
        // The viewport is the root's outside, as an `auto` width fills it in
        // CSS, so its padding and border sit inside whatever `box-sizing` says.
        ts.box_sizing = taffy::BoxSizing::BorderBox;
    }
    // A `<text>` of pieces is laid out as the one sentence they make.
    let joined = (skip.is_none() && inline::is_sentence(node)).then(|| inline::join(node, path));
    let text = if skip.is_some() { None } else { joined.as_ref().map(|(tc, _)| tc).or(node.text.as_deref()) };
    // An absolute box with no inset is pinned at its static position after
    // the build, in its Taffy style, which only a build puts back.
    let pinned = static_absolute(&ts);
    let id = node_for(tree, old_id, ts, text, &child_ids);
    // Any hoisted item still in `hoisted[mark..]` at this point is continuing
    // past this node toward a higher containing block. If this node clips its
    // overflow, those items will never see this clip via the normal stack, so
    // record it here for `collect` to add back when it defers them.
    if clips(&node.style, skip.is_some()) {
        for &(hid, _) in &hoisted[mark..] {
            hoisted_clips.entry(hid).or_default().push(id);
        }
    }
    if old_id.is_some() && (text_cap != old_cap || skip != old_intrinsic) {
        tree.mark_dirty(id).expect("taffy dirty");
    }
    if let Some(sz) = skip {
        skipping.intrinsic.insert(id, sz);
    }
    if node.style.content_visibility != ContentVisibility::Visible {
        skipping.boxes.push((id, skip.is_some()));
    }
    // Last frame's caps are kept for the subtrees taken whole, so a node
    // built that has none takes its old one out.
    match text_cap {
        Some(c) => {
            caps.insert(id, c);
        }
        None => {
            caps.remove(&id);
        }
    }
    let whole = kept_children.iter().all(|k| k.whole)
        && hoisted.len() == mark
        && multicols.len() == multicols_before
        && (anchoring.names.len(), anchoring.boxes.len()) == anchoring_before
        && skipping.boxes.len() == skipping_before
        && node.style.anchor.is_none()
        && !pinned;
    let mut kept = Kept {
        id,
        key: node.key.as_deref().map(key_hash),
        cap: text_cap,
        intrinsic: skip,
        children: kept_children,
        rel: lens_sub(now, parent_now),
        len: [0; 14],
        seq,
        cap_in: cap,
        row_in,
        above,
        path: path.into(),
        whole,
    };
    if let Some(tc) = text {
        // A text node is a box too: its background and border paint under the
        // glyphs. (collect() walks every paint entry for a node, in order.)
        paint.push((
            id,
            PaintKind::Box {
                bg: node.style.background.clone(),
                radius: node.style.radius,
                radius_pct: node.style.radius_pct,
                radius_y: node.style.radius_y(),
                border: node.style.border,
                border_color: node.style.border_color,
                border_colors: node.style.border_colors(),
                border_style: node.style.border_style,
                clip: clips(&node.style, skip.is_some()),
                shadow: node.style.box_shadow.clone(),
            },
        ));
        if let Some(fill) = node.style.rare.as_ref().and_then(|r| r.text_fill.clone()) {
            paint.push((id, PaintKind::TextFill(fill, tc.clone())));
        }
        paint.push((id, PaintKind::Text(tc.clone())));
        if let Some((_, parts)) = joined {
            paint.push((id, PaintKind::Inline(std::sync::Arc::new(parts))));
        }
    } else if let Some(color) = node.tick {
        paint.push((id, PaintKind::Tick(color)));
    } else if let Some(ic) = &node.image {
        paint.push((
            id,
            PaintKind::Box {
                bg: node.style.background.clone(),
                radius: node.style.radius,
                radius_pct: node.style.radius_pct,
                radius_y: node.style.radius_y(),
                border: node.style.border,
                border_color: node.style.border_color,
                border_colors: node.style.border_colors(),
                border_style: node.style.border_style,
                clip: clips(&node.style, skip.is_some()),
                shadow: node.style.box_shadow.clone(),
            },
        ));
        paint.push((id, PaintKind::Image(ic.clone())));
    } else if let Some(pc) = &node.path {
        paint.push((
            id,
            PaintKind::Box {
                bg: node.style.background.clone(),
                radius: node.style.radius,
                radius_pct: node.style.radius_pct,
                radius_y: node.style.radius_y(),
                border: node.style.border,
                border_color: node.style.border_color,
                border_colors: node.style.border_colors(),
                border_style: node.style.border_style,
                clip: clips(&node.style, skip.is_some()),
                shadow: node.style.box_shadow.clone(),
            },
        ));
        paint.push((
            id,
            PaintKind::Path(
                pc.clone(),
                PathPaint {
                    fill: node.style.fill,
                    fill_rule: node.style.fill_rule,
                    stroke: node.style.stroke,
                    stroke_width: node.style.stroke_width,
                    cap: node.style.stroke_linecap,
                    join: node.style.stroke_linejoin,
                    dash: node.style.stroke_dash(),
                },
            ),
        ));
    } else {
        paint.push((
            id,
            PaintKind::Box {
                bg: node.style.background.clone(),
                radius: node.style.radius,
                radius_pct: node.style.radius_pct,
                radius_y: node.style.radius_y(),
                // Uniform border for rendering (top width is representative).
                border: node.style.border,
                border_color: node.style.border_color,
                border_colors: node.style.border_colors(),
                border_style: node.style.border_style,
                clip: clips(&node.style, skip.is_some()),
                shadow: node.style.box_shadow.clone(),
            },
        ));
    }
    // Last of the node's own paint, and read after its children: see
    // `PaintKind::Outline` in `collect`.
    if let Some(c) = &node.style.clip_path {
        paint.push((id, PaintKind::ClipPath(std::sync::Arc::new((**c).clone()))));
    }
    if let Some(m) = &node.style.mask {
        paint.push((id, PaintKind::Mask(std::sync::Arc::new((**m).clone()))));
    }
    if let Some(f) = &node.style.filters {
        paint.push((id, PaintKind::Filters(std::sync::Arc::new((**f).clone()))));
    }
    if let Some(outline) = node.style.outline {
        paint.push((id, PaintKind::Outline(outline)));
    }
    // A hit region is needed for anything a pointer can reach, not only for a
    // `@tap`: an element with just `@drag` still has to be found by a hit test.
    if node.on_tap.is_some() || !node.gestures.is_empty() {
        handlers.push((
            id,
            node.on_tap.clone(),
            node.gestures.clone(),
            node.style.cursor,
            node.style.touch_action,
            node.instance.clone(),
            node.focus_path.clone(),
            !node.style.no_pointer,
        ));
    }
    // A disabled field is not a field as far as focus is concerned: no region
    // to tap, nothing for Tab to land on, no label that can focus it. What it
    // shows still paints, from the node, like any other box.
    if let Some(model) = node.model.as_ref().filter(|_| !node.field().disabled) {
        models.push(Bound {
            id,
            model: model.clone(),
            row: row.map(str::to_string),
            instance: node.instance.clone(),
            kind: node.kind,
            field: node.field().clone(),
            options: node.options.clone(),
            option_meta: node.option_meta.clone(),
            focus_path: node.focus_path.clone(),
        });
    }
    if let Some(fm) = node.focus_model.as_ref().filter(|_| !node.style.no_pointer) {
        focus_labels.push((id, fm.clone(), row.map(str::to_string)));
    }
    // `display: none` reached taffy, which gave the box no size and no slot,
    // but nothing stopped it being *painted*: a text node with no box still
    // drew its glyphs, at its parent's origin, on top of whatever was really
    // there. It takes the same road as `r-show="false"` from here, because
    // "paints nothing, hit-tests as nothing, and takes its subtree with it" is
    // exactly what both mean. The one difference between them, whether a slot
    // is reserved, is already settled in the layout above.
    if node.hidden || node.style.display == Display::None {
        hidden.push((id, true));
    } else if node.style.invisible {
        hidden.push((id, false));
    }
    // A filter makes a stacking context too, and draws as a group.
    if node.style.opacity < 1.0
        || node.style.blend != BlendMode::Normal
        || node.style.mask.is_some()
        || node.style.filters.is_some()
    {
        opacities.push((id, node.style.opacity.max(0.0), node.style.blend));
    }
    if node.style.transform.is_some() || node.style.translate_pct().is_some() {
        let tf = node.style.transform.unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        let origin = node.style.transform_origin().unwrap_or([Len::Pct(0.5); 2]);
        transforms.push((id, tf, origin, node.style.translate_pct()));
    }
    if node.style.overflow == Overflow::Scroll {
        scrolls.push(ScrollFacts {
            id,
            rtl: node.style.direction == Direction::Rtl,
            axes: (node.style.scrolls_x(), node.style.scrolls_y()),
            contain: node.style.overscroll_contain,
            bar: Scrollbar {
                width: node.style.scrollbar_width,
                color: node.style.scrollbar_color.as_deref().copied(),
            },
            smooth: node.style.scroll_smooth,
            snap: node.style.rare.as_ref().and_then(|r| r.snap_type),
            resize: node.style.rare.as_ref().and_then(|r| r.resize),
        });
    }
    if let Some(area) = node.style.rare.as_ref().and_then(|r| r.snap) {
        snaps.push((id, area));
    }
    if let Some(cols) = node.style.rare.as_ref().and_then(|r| r.columns).filter(|_| node.text.is_none()) {
        multicols.push((id, cols));
    }
    if node.style.position.is_sticky() {
        // Resolved to px here, where the viewport is in hand, so `collect` can
        // compare them against window coordinates without carrying units.
        // A percentage is of the window's height here. A fraction already:
        // `10%` is 0.1. Divided by a hundred again until 2026-10-15, so a
        // sticky `top: 10%` stuck at a thousandth.
        let px = |l: Option<Len>| l.map(|l| l.px(vp.1, vp));
        stickies.push((
            id,
            [px(node.style.inset[0]), px(node.style.inset[1]), px(node.style.inset[2]), px(node.style.inset[3])],
        ));
    }
    if let Some(path) = node.state_path.as_ref().filter(|_| !node.style.no_pointer) {
        states.push((id, path.clone()));
    }
    paths.push((id, std::sync::Arc::clone(&kept.path)));
    if let Some(a) = &node.style.anchor {
        if let Some(name) = &a.name {
            anchoring.names.push((id, name.clone(), seq));
        }
        // `anchor()` belongs to an absolutely positioned box, as in CSS; on
        // any other it means nothing.
        if node.style.position.is_out_of_flow() && a.anchored() {
            anchoring.boxes.push((
                id,
                Anchored {
                    inset: a.inset.clone(),
                    plain: node.style.inset,
                    size: a.size.clone(),
                    default: a.position_anchor.clone(),
                    fixed: node.style.position == Position::Fixed,
                    tries: a.tries.clone(),
                    try_order: a.try_order,
                    path: path.to_vec(),
                },
            ));
        }
    }
    stacks[seq as usize] = (
        id,
        Stack {
            seq,
            z: node.style.z_index,
            position: node.style.position,
            // Contained, as `content-visibility` contains paint: whatever is
            // inside is sorted inside, as with `isolation: isolate`.
            isolate: node.style.isolate || node.style.content_visibility != ContentVisibility::Visible,
            reach: (!node.style.no_pointer).then_some(owners),
            cursor: node.style.cursor,
            app_region: node.style.app_region(),
        },
    );
    if node.access.role.is_meaningful() {
        access.push((id, std::sync::Arc::new(node.access.clone()), node.model.clone()));
    }
    let end: Lens = [
        paint.len() as u32,
        handlers.len() as u32,
        models.len() as u32,
        focus_labels.len() as u32,
        hidden.len() as u32,
        opacities.len() as u32,
        scrolls.len() as u32,
        transforms.len() as u32,
        states.len() as u32,
        access.len() as u32,
        paths.len() as u32,
        stickies.len() as u32,
        snaps.len() as u32,
        stacks.len() as u32,
    ];
    kept.len = lens_sub(end, now);
    (id, kept)
}

/// Whether a box clips what is inside it: `overflow` other than `visible`,
/// or the paint containment `content-visibility` brings, which a box whose
/// contents were skipped has nothing to apply to.
fn clips(style: &Style, skipped: bool) -> bool {
    style.overflow != Overflow::Visible || style.content_visibility != ContentVisibility::Visible && !skipped
}

/// What `content-visibility` needs across one layout: which boxes were near
/// the screen last frame and the size each was last drawn at (both by
/// path), and, filled by `build`, what was skipped.
struct Skipping<'a> {
    shown: &'a HashMap<std::sync::Arc<[usize]>, bool>,
    sizes: &'a HashMap<std::sync::Arc<[usize]>, (f32, f32)>,
    /// Each skipped box's content size, answered by the measure hook.
    intrinsic: IdMap<(f32, f32)>,
    /// Every box with `content-visibility` other than `visible`, and whether
    /// its contents were skipped.
    boxes: Vec<(NodeId, bool)>,
}

/// A box with `content-visibility` other than `visible`, as one layout
/// found it. See [`LayoutState`].
#[derive(Clone, Debug, PartialEq)]
pub struct Contained {
    pub path: std::sync::Arc<[usize]>,
    /// Whether its contents were skipped this frame.
    pub skipped: bool,
    /// Whether any of it is on screen, inside every clip it sits in.
    pub on_screen: bool,
    /// Whether it is near enough to the screen that its contents should be
    /// there: on screen with half the window's size to spare on every side.
    pub near: bool,
    /// Whether it is within a window and a half of the screen on every side:
    /// what is shown, all at once, when a box first comes near. See
    /// `LayoutState::lay_out_text`.
    pub ahead: bool,
    /// Its content box, when its contents were laid out: what
    /// `contain-intrinsic-size: auto` remembers.
    pub size: Option<(f32, f32)>,
}

/// What decides where a node paints among the others: CSS's stacking rules.
///
/// **Paint order is not tree order.** Inside a stacking context CSS paints the
/// context's own box, then the boxes with a negative `z-index`, then the
/// in-flow content, then the positioned boxes with `z-index: auto` or `0` in
/// document order, then the positive ones from lowest up (CSS 2, appendix E).
/// A box with a `z-index` makes a context of its own, and so do `fixed`,
/// `sticky`, `opacity` below 1, `transform` and `isolation: isolate`: whatever
/// is inside one of those is sorted against its neighbours there and is drawn
/// all together, never interleaved with anything outside it.
///
/// Before this was built Rux had two hand-written cases, a positioned box over
/// its in-flow *siblings* and every `fixed` box over everything, and an author
/// had no way to say anything else. A dropdown opened under the next card.
#[derive(Clone, Copy, Debug, Default)]
struct Stack {
    /// The node's place in the document. Ties paint in this order, and Tab
    /// and the accessibility tree are put back in it after painting reorders
    /// them, since neither should follow where a box happens to be drawn.
    seq: u32,
    z: Option<i32>,
    position: Position,
    isolate: bool,
    /// Not painting: where a tap on the box goes, `None` under
    /// `pointer-events: none`. Kept here because every node has exactly one
    /// of these and `collect` reads it where it draws the box.
    reach: Option<Owners>,
    /// `cursor`, for the box's hit region, which every box has: the handler
    /// record that used to carry it exists only for `@tap` and gestures.
    cursor: Cursor,
    /// `app-region`, for the same hit region.
    app_region: AppRegion,
}

/// How a child is painted relative to its stacking context: `None` in flow,
/// in the walk, or `Some((z, makes_its_own))` held back and drawn later.
///
/// `parent_items` is whether the parent lays its children out as flex or grid
/// items, the one case where `z-index` counts on a box that is not positioned.
fn layer(at: &At, parent_items: bool) -> Option<(i32, bool)> {
    let st = at.stack;
    let positioned = st.position != Position::Static;
    let item = parent_items && !st.position.is_out_of_flow();
    let z = st.z.filter(|_| positioned || item);
    let context = z.is_some()
        || matches!(st.position, Position::Fixed | Position::Sticky)
        || at.opacity.is_some()
        || at.transform.is_some()
        || st.isolate;
    (positioned || context).then_some((z.unwrap_or(0), context))
}

/// A clip between a stacking context and a box it paints later, which has to
/// be put back around that box: the box is still inside it.
///
/// Only clips. A `transform` or an `opacity` in between would itself be a
/// stacking context, and the box would belong to that one instead.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Clip {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    radius: Corners,
    radius_y: Option<Corners>,
    /// The `transform` the clip's rectangle is in: that of the box that made
    /// it, as its children see it. A region in another one tests the tap
    /// against this clip in the clip's own space (Mava MS-043 follow-up).
    space: Option<Transform>,
}

/// A box held back until its stacking context reaches its layer, with
/// everything `collect` would have been called with where it was found.
struct Deferred {
    z: i32,
    seq: u32,
    context: bool,
    id: NodeId,
    origin: (f32, f32),
    holder: (f32, f32, f32, f32),
    inside_scroll: Option<usize>,
    xform: Option<Transform>,
    dim: f32,
    /// Shared by the boxes held back from one parent, which are all inside
    /// the same ones: a list of 2,000 rows that are each a context made a
    /// copy for every row on every frame.
    clips: std::rc::Rc<[Clip]>,
}

impl Deferred {
    fn key(&self) -> (i32, u32) {
        (self.z, self.seq)
    }
}


/// The lengths of the lists painting order decides: paints, and every region
/// a pointer finds by taking the topmost (last) one. Scrollers, Tab order and
/// the accessibility tree are not among them, on purpose.
type Marks = [usize; 5];

fn marks(out: &Layout) -> Marks {
    [out.paints.len(), out.hits.len(), out.focuses.len(), out.selects.len(), out.states.len()]
}

/// One stacking context while it is being painted.
struct Stacking {
    /// Where its children start, after its own box: where negative layers go.
    mark: Marks,
    /// How deep the clip stack was there. The clips above it are the ones a
    /// held-back box has to be drawn inside.
    clip_base: usize,
    pending: Pending,
    /// The negative layers already moved under the in-flow content, in order,
    /// with how much of each list they took.
    below: Vec<((i32, u32), Marks)>,
}

impl Stacking {
    fn new(out: &Layout, clip_base: usize) -> Self {
        Stacking {
            mark: marks(out),
            clip_base,
            pending: Default::default(),
            below: Vec::new(),
        }
    }
}

/// The boxes a stacking context holds back, taken lowest layer first.
///
/// The heap holds only each box's key and where it is kept: a list of 2,000
/// rows that are each a context moved every row's whole record a dozen
/// levels down the heap as each was taken.
#[derive(Default)]
struct Pending {
    order: std::collections::BinaryHeap<std::cmp::Reverse<((i32, u32), usize)>>,
    held: Vec<Option<Deferred>>,
}

impl Pending {
    fn push(&mut self, d: Deferred) {
        self.order.push(std::cmp::Reverse((d.key(), self.held.len())));
        self.held.push(Some(d));
    }

    fn pop(&mut self) -> Option<Deferred> {
        let std::cmp::Reverse((_, i)) = self.order.pop()?;
        let d = self.held[i].take();
        if self.order.is_empty() {
            self.held.clear();
        }
        d
    }

    fn is_empty(&self) -> bool {
        self.order.is_empty()
    }
}

/// CSS anchor positioning: the boxes named as anchors, and the boxes placed
/// against them.
///
/// **Placed at paint time, as `sticky` is**, because where an anchor is on
/// screen is a question about scroll offsets, which the layout does not know.
/// So `collect` runs twice when anything is anchored: once to find where each
/// anchor is drawn, and once to draw, with every anchored box moved against
/// that. The first walk is thrown away. A menu therefore follows its button
/// when the panel under it scrolls, and its hit region goes with it.
///
/// Size is the layout's: `anchor-size()`, and an axis with both insets on the
/// same anchor, are given to it in a second layout pass once the anchors have
/// been measured. See `size_anchored`.
#[derive(Default)]
struct Anchoring {
    /// Every `anchor-name`, with its node's place in the document: when two
    /// boxes share a name the later one is the anchor, as in CSS.
    names: Vec<(NodeId, String, u32)>,
    boxes: Vec<(NodeId, Anchored)>,
}

impl Anchoring {
    /// The node a name means for sizing: the last one in the document.
    fn node(&self, name: &str) -> Option<NodeId> {
        self.names.iter().filter(|n| n.1 == name).max_by_key(|n| n.2).map(|n| n.0)
    }
}

/// An absolutely positioned box with an `anchor()` or `anchor-size()`.
#[derive(Clone, Debug)]
struct Anchored {
    inset: [Option<AnchorRef>; 4],
    /// The insets that are lengths, which the layout placed.
    plain: [Option<Len>; 4],
    size: [Option<AnchorSize>; 2],
    /// `position-anchor`.
    default: Option<String>,
    fixed: bool,
    /// `position-try-fallbacks` and `position-try-order`.
    tries: Vec<PositionTry>,
    try_order: TryOrder,
    /// Where the box is in the document, which is what the place it last
    /// fitted is remembered by. See `LayoutState::tried`.
    path: Vec<usize>,
}

impl Anchored {
    fn name<'a>(&'a self, own: &'a Option<String>) -> Option<&'a str> {
        own.as_deref().or(self.default.as_deref())
    }
}

/// Where an anchor was drawn, in window pixels, and whether any of it was
/// left inside the clips it sits in.
#[derive(Clone, Copy, Debug)]
struct AnchorBox {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    visible: bool,
    seq: u32,
}

/// How far along an anchor of length `len` starting at `start` a side is.
fn anchor_edge(side: AnchorSide, start: f32, len: f32) -> f32 {
    start
        + len
            * match side {
                AnchorSide::Top | AnchorSide::Left => 0.0,
                AnchorSide::Bottom | AnchorSide::Right => 1.0,
                AnchorSide::Center => 0.5,
                AnchorSide::Frac(f) => f,
            }
}

fn len_px(l: Len, of: f32, vp: (f32, f32)) -> f32 {
    l.px(of, vp)
}

/// The size `a` takes from its anchor on one axis, if it takes one: its
/// `anchor-size()`, or both insets on that axis measured to one anchor.
fn anchored_size(
    a: &Anchored,
    vertical: bool,
    anchoring: &Anchoring,
    tree: &TaffyTree<TextContent>,
    vp: (f32, f32),
) -> Option<f32> {
    let measured = |name: Option<&str>, height: bool| {
        let id = anchoring.node(name?)?;
        let size = tree.layout(id).ok()?.size;
        Some(if height { size.height } else { size.width })
    };
    if let Some(s) = &a.size[vertical as usize] {
        return measured(a.name(&s.name), s.height).or_else(|| {
            s.fallback.map(|f| len_px(f, if vertical { vp.1 } else { vp.0 }, vp))
        });
    }
    let (start, end) = if vertical { (&a.inset[0], &a.inset[2]) } else { (&a.inset[3], &a.inset[1]) };
    let (start, end) = (start.as_ref()?, end.as_ref()?);
    let name = a.name(&start.name)?;
    if a.name(&end.name)? != name {
        return None;
    }
    let len = measured(Some(name), vertical)?;
    Some((anchor_edge(end.side, 0.0, len) - anchor_edge(start.side, 0.0, len)).max(0.0))
}

/// What an anchored box does this frame.
enum Placement {
    /// Drawn with its top-left corner here (each `None` axis where the layout
    /// put it).
    At(Option<f32>, Option<f32>),
    /// Its anchor is entirely clipped away, so the box is not drawn: CSS's
    /// default `position-visibility: anchors-visible`. A menu does not float
    /// on alone after its button has scrolled out of the panel.
    Hidden,
}

/// One side of a place to try: what its inset measures to.
#[derive(Clone, Debug)]
enum Edge {
    Auto,
    Len(Len),
    Anchor(AnchorRef),
}

/// A place to try: the box's own insets and margins, or a fallback's over
/// them, in `inset` order, and the anchor an `anchor()` naming none means.
#[derive(Clone, Debug)]
struct Spot {
    edge: [Edge; 4],
    margin: [f32; 4],
    default: Option<String>,
}

impl Spot {
    /// The box's own place. `margin` is the layout's, already resolved.
    fn own(a: &Anchored, margin: [f32; 4]) -> Spot {
        let edge = std::array::from_fn(|i| match (&a.inset[i], a.plain[i]) {
            (Some(r), _) => Edge::Anchor(r.clone()),
            (None, Some(l)) => Edge::Len(l),
            (None, None) => Edge::Auto,
        });
        Spot { edge, margin, default: a.default.clone() }
    }

    /// `t` over this place: its rule's sides, then its flips.
    fn tried(&self, t: &PositionTry, cb_width: f32) -> Spot {
        let mut s = self.clone();
        for i in 0..4 {
            if let Some(e) = &t.inset[i] {
                s.edge[i] = match e {
                    TryInset::Auto => Edge::Auto,
                    TryInset::Len(l) => Edge::Len(*l),
                    TryInset::Anchor(r) => Edge::Anchor(r.clone()),
                };
            }
            if let Some(f) = t.margin_pct[i] {
                s.margin[i] = f * cb_width;
            } else if let Some(m) = t.margin[i] {
                s.margin[i] = m;
            }
        }
        if t.position_anchor.is_some() {
            s.default = t.position_anchor.clone();
        }
        // In CSS's order: block, then inline, then start.
        if t.flip_block {
            s.swap(0, 2, |side| match side {
                AnchorSide::Top => AnchorSide::Bottom,
                AnchorSide::Bottom => AnchorSide::Top,
                AnchorSide::Frac(f) => AnchorSide::Frac(1.0 - f),
                other => other,
            });
        }
        if t.flip_inline {
            s.swap(3, 1, |side| match side {
                AnchorSide::Left => AnchorSide::Right,
                AnchorSide::Right => AnchorSide::Left,
                AnchorSide::Frac(f) => AnchorSide::Frac(1.0 - f),
                other => other,
            });
        }
        if t.flip_start {
            // Top goes to left and bottom to right, each anchor edge to the
            // matching one on the other axis.
            let turn = |side| match side {
                AnchorSide::Top => AnchorSide::Left,
                AnchorSide::Left => AnchorSide::Top,
                AnchorSide::Bottom => AnchorSide::Right,
                AnchorSide::Right => AnchorSide::Bottom,
                other => other,
            };
            s.swap(0, 3, turn);
            s.swap(2, 1, turn);
        }
        s
    }

    fn swap(&mut self, i: usize, j: usize, side: impl Fn(AnchorSide) -> AnchorSide) {
        self.edge.swap(i, j);
        self.margin.swap(i, j);
        for k in [i, j] {
            if let Edge::Anchor(r) = &mut self.edge[k] {
                r.side = side(r.side);
            }
        }
    }
}

/// Where a place puts the box on one axis, and the room it leaves.
struct Fit {
    /// The box's start, `None` where the layout put it.
    at: Option<f32>,
    /// The inset-modified containing block on this axis: from the start
    /// inset (or the containing block's edge) to the end one.
    room: (f32, f32),
}

/// Where a place puts a box, and the names it asked for that nothing
/// answered.
struct Placed {
    x: Fit,
    y: Fit,
    hidden: bool,
    misses: Vec<String>,
}

impl Placed {
    /// Whether the margin box stays inside the room its insets leave it.
    /// `laid` is where the layout put the box, for an axis the layout places.
    fn fits(&self, s: &Spot, width: f32, height: f32, laid: (f32, f32)) -> bool {
        const SLACK: f32 = 0.5;
        let axis = |f: &Fit, laid: f32, len: f32, m0: f32, m1: f32| {
            let at = f.at.unwrap_or(laid);
            at - m0 >= f.room.0 - SLACK && at + len + m1 <= f.room.1 + SLACK
        };
        axis(&self.x, laid.0, width, s.margin[3], s.margin[1]) && axis(&self.y, laid.1, height, s.margin[0], s.margin[2])
    }
}

/// Where place `s` puts a box laid out `width` x `height`, against the
/// anchors drawn last walk.
fn put(
    s: &Spot,
    width: f32,
    height: f32,
    cb: (f32, f32, f32, f32),
    vp: (f32, f32),
    known: &HashMap<String, AnchorBox>,
) -> Placed {
    let mut hidden = false;
    let mut misses = Vec::new();
    // One axis: `start` is the top or left side, `end` the bottom or right.
    let mut axis = |start: usize, end: usize, size: f32, vertical: bool| -> Fit {
        let (cb_at, cb_len) = if vertical { (cb.1, cb.3) } else { (cb.0, cb.2) };
        // Where a side's inset puts that edge of the box, in window pixels.
        let mut edge = |i: usize, from_end: bool| -> Option<f32> {
            let from_cb = |px: f32| if from_end { cb_at + cb_len - px } else { cb_at + px };
            match &s.edge[i] {
                Edge::Auto => None,
                Edge::Len(l) => Some(from_cb(len_px(*l, cb_len, vp))),
                Edge::Anchor(r) => {
                    let Some(name) = r.name.as_deref().or(s.default.as_deref()) else {
                        misses.push(String::new());
                        return None;
                    };
                    match known.get(name) {
                        Some(b) if !b.visible => {
                            hidden = true;
                            None
                        }
                        Some(b) => {
                            let (at, len) = if vertical { (b.y, b.height) } else { (b.x, b.width) };
                            Some(anchor_edge(r.side, at, len))
                        }
                        None => match r.fallback {
                            Some(fb) => Some(from_cb(len_px(fb, cb_len, vp))),
                            None => {
                                misses.push(name.to_string());
                                None
                            }
                        },
                    }
                }
            }
        };
        let (a, b) = (edge(start, false), edge(end, true));
        let at = match (a, b) {
            (Some(a), _) => Some(a + s.margin[start]),
            (None, Some(b)) => Some(b - s.margin[end] - size),
            (None, None) => None,
        };
        Fit { at, room: (a.unwrap_or(cb_at), b.unwrap_or(cb_at + cb_len)) }
    };
    let x = axis(3, 1, width, false);
    let y = axis(0, 2, height, true);
    Placed { x, y, hidden, misses }
}

/// Where `a` goes this frame, and which of its places that is (0 its own,
/// `n` its `n`th fallback), to be tried first next frame.
///
/// The box's own place wins when it fits. Otherwise the first fallback that
/// does, in `position-try-order`; with none, the one that last fitted, or
/// its own. A place that fitted last frame and still does is kept, so a
/// menu that flipped does not flip back and forth as its panel scrolls.
/// `laid` is where the layout drew the box and `margin` its margins.
#[allow(clippy::too_many_arguments)]
fn place(
    a: &Anchored,
    width: f32,
    height: f32,
    laid: (f32, f32),
    margin: [f32; 4],
    cb: (f32, f32, f32, f32),
    vp: (f32, f32),
    known: &HashMap<String, AnchorBox>,
    last: Option<u8>,
    misses: &mut Vec<String>,
) -> (Placement, u8) {
    let own = Spot::own(a, margin);
    let spots: Vec<Spot> =
        std::iter::once(own.clone()).chain(a.tries.iter().map(|t| own.tried(t, cb.2))).collect();
    let placed: Vec<Placed> = spots.iter().map(|s| put(s, width, height, cb, vp, known)).collect();
    let fits = |i: usize| !placed[i].hidden && placed[i].fits(&spots[i], width, height, laid);
    let chosen = if spots.len() == 1 {
        0
    } else {
        let mut order: Vec<usize> = (0..spots.len()).collect();
        let room = |f: &Fit| f.room.1 - f.room.0;
        match a.try_order {
            TryOrder::Normal => {}
            TryOrder::MostWidth => order.sort_by(|&i, &j| room(&placed[j].x).total_cmp(&room(&placed[i].x))),
            TryOrder::MostHeight => order.sort_by(|&i, &j| room(&placed[j].y).total_cmp(&room(&placed[i].y))),
        }
        let last = last.map(usize::from).filter(|&i| i < spots.len());
        match last.filter(|&i| fits(i)) {
            Some(i) => i,
            None => order.into_iter().find(|&i| fits(i)).or(last).unwrap_or(0),
        }
    };
    let p = &placed[chosen];
    misses.extend(p.misses.iter().cloned());
    if p.hidden {
        return (Placement::Hidden, chosen as u8);
    }
    // The box's own place moves only an axis an `anchor()` places, which the
    // layout held at the containing block's start; the layout's answer for
    // any other axis is already right. A fallback is placed whole.
    let (x, y) = if chosen == 0 {
        let anchored = |i: usize| matches!(own.edge[i], Edge::Anchor(_));
        (p.x.at.filter(|_| anchored(1) || anchored(3)), p.y.at.filter(|_| anchored(0) || anchored(2)))
    } else {
        (p.x.at, p.y.at)
    };
    (Placement::At(x, y), chosen as u8)
}

/// What lives for the whole walk rather than for one node.
#[derive(Default)]
struct Walk {
    /// The clips pushed on the way down to where the walk is now.
    clips: Vec<Clip>,
    /// Each scroller's region, by id. Ids are given out before painting (see
    /// `number_scrollers`), so the order painting reaches them in is free to
    /// differ from their ids.
    scrolls: Vec<Option<ScrollRegion>>,
    /// The `seq` of each entry in `Layout::focusables` and `Layout::access`.
    focus_seq: Vec<u32>,
    access_seq: Vec<u32>,
    /// Where each anchor was drawn by the walk before this one, when
    /// something is anchored. `None` on that first walk itself.
    known: Option<HashMap<String, AnchorBox>>,
    /// Where each anchor is drawn by this walk.
    seen: HashMap<String, AnchorBox>,
    /// Names asked for that nothing on screen answered.
    misses: Vec<String>,
    /// Whether this is the walk that only finds the anchors, whose paints and
    /// regions are thrown away, so it makes none.
    dry: bool,
    /// The fallback each anchored box was drawn at last frame, by its path.
    /// See `place`.
    tried_before: std::rc::Rc<HashMap<Vec<usize>, (u8, Option<String>)>>,
    /// The fallback each is drawn at this frame, where not its own place.
    tried: Vec<(Vec<usize>, u8, Option<String>)>,
    /// The boxes with `content-visibility`, as this walk drew them.
    contained: Vec<Contained>,
    /// Where the parts of each sentence landed, asked of the text engine once
    /// the sentence had a width. See [`TextMeasure::inline`].
    inline: std::rc::Rc<IdMap<std::sync::Arc<InlineGeometry>>>,
    /// How many `filter`s the walk is inside, which can draw a box's ink
    /// away from the box: none, and a box out of view can be passed over.
    filters: u32,
    /// Where each box in `contained` is.
    contained_at: Vec<Rect4>,
    /// See [`LayoutState::set_nudges`].
    nudges: std::rc::Rc<HashMap<Vec<usize>, (f32, f32)>>,
    /// Window-space clip rects for every overflow box seen so far this walk,
    /// by taffy NodeId. Set when the clip is pushed (before it is ever popped),
    /// so it is available after the box has been fully painted. Used by
    /// `collect` to include missing clips for hoisted absolute children that
    /// were moved out of an overflow container during the taffy tree build.
    /// See MS-043 and `Built::hoisted_clips`.
    overflow_boxes: IdMap<Clip>,
}

/// A rectangle as `(x, y, width, height)`.
type Rect4 = (f32, f32, f32, f32);

/// What the clips leave in view, `None` when there are none.
fn seen_through(clips: &[Clip]) -> Option<Rect4> {
    let mut clips = clips.iter();
    let first = clips.next()?;
    let (mut l, mut t, mut r, mut b) = (first.x, first.y, first.x + first.width, first.y + first.height);
    for c in clips {
        (l, t, r, b) = (l.max(c.x), t.max(c.y), r.min(c.x + c.width), b.min(c.y + c.height));
    }
    Some((l, t, r - l, b - t))
}

/// `rect` cut to `view`, or `None` when nothing of it is inside. A box that
/// only touches the view's edge is not inside: it would win a pointer on
/// that edge from the box it is hidden behind. One with no width or height
/// of its own keeps its line.
fn cut(rect: Rect4, view: Rect4) -> Option<Rect4> {
    let (l, t) = (rect.0.max(view.0), rect.1.max(view.1));
    let (r, b) = ((rect.0 + rect.2).min(view.0 + view.2), (rect.1 + rect.3).min(view.1 + view.3));
    let across = r > l || rect.2 == 0.0 && r >= l;
    let down = b > t || rect.3 == 0.0 && b >= t;
    (across && down).then_some((l, t, r - l, b - t))
}

/// Give every scroller that will be drawn an id, in tree order.
///
/// **Not in the order painting reaches them.** The shell keeps each scroller's
/// offset by id from one frame to the next, and painting order moves whenever
/// a box starts or stops being its own stacking context, which a fading page
/// does twice per route change. Numbered by painting, two scrollers swapped
/// offsets for the length of the fade.
fn number_scrollers(tree: &TaffyTree<TextContent>, id: NodeId, at: &IdMap<At>, ids: &mut IdMap<usize>) {
    let a = at.get(&id).copied().unwrap_or_default();
    if a.hidden {
        return;
    }
    if a.scroll {
        let n = ids.len();
        ids.insert(id, n);
    }
    for kid in tree.children(id).expect("children") {
        number_scrollers(tree, kid, at, ids);
    }
}

/// `items` sorted by `seq`, keeping the order of equal ones.
fn in_order<T>(items: Vec<T>, seq: &[u32]) -> Vec<T> {
    debug_assert_eq!(items.len(), seq.len());
    if seq.windows(2).all(|w| w[0] <= w[1]) {
        return items;
    }
    let mut keyed: Vec<(u32, T)> = seq.iter().copied().zip(items).collect();
    keyed.sort_by_key(|(k, _)| *k);
    keyed.into_iter().map(|(_, t)| t).collect()
}

/// Draw the boxes a stacking context held back, in CSS's order.
///
/// The heap gives them lowest first. A negative one is drawn at the end and
/// then moved down under the in-flow content, which was drawn before it was
/// known: one can be found late, inside a positioned box that is not a
/// context of its own and so is only walked here. Everything else is drawn
/// where it falls.
#[allow(clippy::too_many_arguments)]
fn drain(
    tree: &TaffyTree<TextContent>,
    b: &Built,
    offsets: &[Offset],
    vp: (f32, f32),
    out: &mut Layout,
    walk: &mut Walk,
    ctx: &mut Stacking,
) {
    // The clips put back around the last member drawn, left open while the
    // next one sits inside the same ones: a list of rows that are each a
    // context (`content-visibility`, say) is one clip around them all, not
    // a clip layer per row.
    let mut open: Option<std::rc::Rc<[Clip]>> = None;
    let close = |open: &mut Option<std::rc::Rc<[Clip]>>, out: &mut Layout, walk: &mut Walk| {
        for _ in open.take().iter().flat_map(|c| c.iter()) {
            out.paints.push(Paint::PopClip);
            walk.clips.pop();
        }
    };
    while let Some(d) = ctx.pending.pop() {
        // A negative one is moved afterwards, so it carries its own clips.
        let shared = d.z >= 0 && open.as_ref().is_some_and(|c| std::rc::Rc::ptr_eq(c, &d.clips) || *c == d.clips);
        if !shared {
            close(&mut open, out, walk);
        }
        let start = marks(out);
        if !shared {
            for c in d.clips.iter() {
                out.paints.push(Paint::PushClip { x: c.x, y: c.y, width: c.width, height: c.height, radius: c.radius, radius_y: c.radius_y });
                walk.clips.push(*c);
            }
            open = Some(d.clips.clone());
        }
        // Passed over when the clips cut it wholly away, as in `collect`:
        // a list of rows that are each a context (`content-visibility`,
        // `position: relative`) is drawn from here.
        if passed_over(tree, d.id, d.origin, b, d.xform, walk) {
            if !walk.dry {
                pass_over(tree, d.id, d.origin, b, vp, d.inside_scroll, out, walk);
            }
        } else {
            collect(
                tree, d.id, d.origin.0, d.origin.1, b, offsets, vp, d.holder, d.inside_scroll, d.xform, d.dim,
                d.context, out, walk, ctx,
            );
        }
        if d.z >= 0 {
            continue;
        }
        close(&mut open, out, walk);
        let end = marks(out);
        let took: Marks = std::array::from_fn(|i| end[i] - start[i]);
        let at = ctx.below.partition_point(|(k, _)| *k < d.key());
        let before: Marks = std::array::from_fn(|i| ctx.below[..at].iter().map(|(_, m)| m[i]).sum());
        let to: Marks = std::array::from_fn(|i| ctx.mark[i] + before[i]);
        out.paints[to[0]..end[0]].rotate_right(took[0]);
        out.hits[to[1]..end[1]].rotate_right(took[1]);
        out.focuses[to[2]..end[2]].rotate_right(took[2]);
        out.selects[to[3]..end[3]].rotate_right(took[3]);
        out.states[to[4]..end[4]].rotate_right(took[4]);
        ctx.below.insert(at, (d.key(), took));
    }
    close(&mut open, out, walk);
}

#[allow(clippy::too_many_arguments)]
fn collect(
    tree: &TaffyTree<TextContent>,
    id: NodeId,
    origin_x: f32,
    origin_y: f32,
    b: &Built,
    offsets: &[Offset],
    vp: (f32, f32),
    // The box this node sits in, as `(x, y, width, height)` in window
    // coordinates. Only `sticky` reads it, to stop travelling when its parent
    // runs out from under it.
    holder: (f32, f32, f32, f32),
    // The nearest scroller above this node: what holds a focusable, and what
    // holds a scroller, so focus scrolls only the boxes an element is in.
    inside_scroll: Option<usize>,
    // The `transform` and `opacity` accumulated from the ancestors, so anything
    // drawn outside the paint list can be drawn through the same lens.
    xform: Option<Transform>,
    dim: f32,
    // Whether this box is a stacking context: what its positioned descendants
    // are sorted in. When it is not, they go to `ctx`, the one it is inside.
    context: bool,
    out: &mut Layout,
    walk: &mut Walk,
    ctx: &mut Stacking,
) {
    let layout = tree.layout(id).expect("layout");
    let at = b.at(id);
    let own = b.paints_at(at);
    let mut x = origin_x + layout.location.x;
    let mut y = origin_y + layout.location.y;

    // `sticky` is resolved here rather than in the layout, because it is a
    // question about the scroll offset and the layout does not know one. Done
    // before anything is recorded, so the box's paint, its hit region, its
    // metrics and its children all move together: a sticky header you can see
    // but cannot tap would be worse than one that does not stick.
    if let Some((_, inset)) = at.sticky.map(|i| &b.stickies[i as usize]) {
        // Against the scroller it is inside; with none, against the window,
        // which is what a sticky box in an unscrolled document sits in.
        let view = match inside_scroll.and_then(|sid| walk.scrolls.get(sid)).and_then(Option::as_ref) {
            Some(s) => (s.x, s.y, s.width, s.height),
            None => (0.0, 0.0, vp.0, vp.1),
        };
        let (nx, ny) = stick(
            (x, y, layout.size.width, layout.size.height),
            *inset,
            view,
            holder,
        );
        x = nx;
        y = ny;
    }

    // A box sliding to its place (see `LayoutState::set_nudges`), moved here
    // for the same reason sticky is: before anything is recorded.
    if !walk.nudges.is_empty() {
        if let Some((_, path)) = at.path.map(|i| &b.paths[i as usize]) {
            if let Some((dx, dy)) = walk.nudges.get(&path[..]) {
                x += dx;
                y += dy;
            }
        }
    }

    // r-show=false: the node kept its layout slot but paints nothing (nor its
    // subtree, nor its hit regions).
    if at.hidden {
        return;
    }

    // Anchored, so placed against where its anchor was drawn: before anything
    // is recorded, for the same reason as sticky above. See `Anchoring`.
    if let (Some(i), Some(known)) = (at.anchored, walk.known.as_ref()) {
        let a = &b.anchoring.boxes[i as usize].1;
        let cb = if a.fixed { (0.0, 0.0, vp.0, vp.1) } else { holder };
        let m = layout.margin;
        // Forgotten once the box is anchored to something else.
        let last = walk.tried_before.get(&a.path).filter(|(_, d)| *d == a.default).map(|(n, _)| *n);
        let (placement, chosen) = place(
            a,
            layout.size.width,
            layout.size.height,
            (x, y),
            [m.top, m.right, m.bottom, m.left],
            cb,
            vp,
            known,
            last,
            &mut walk.misses,
        );
        if chosen != 0 {
            walk.tried.push((a.path.clone(), chosen, a.default.clone()));
        }
        match placement {
            Placement::Hidden => return,
            Placement::At(nx, ny) => {
                x = nx.unwrap_or(x);
                y = ny.unwrap_or(y);
            }
        }
    }
    let x = x;
    let y = y;

    if !walk.dry {
        contained_record(&at, b, x, y, layout, vp, walk);
    }

    if let Some(i) = at.anchor_name {
        let (_, name, seq) = &b.anchoring.names[i as usize];
        // Visible unless the clips it is inside leave nothing of it.
        let (mut l, mut t, mut r, mut bt) = (x, y, x + layout.size.width, y + layout.size.height);
        for c in &walk.clips {
            l = l.max(c.x);
            t = t.max(c.y);
            r = r.min(c.x + c.width);
            bt = bt.min(c.y + c.height);
        }
        let visible = r > l && bt > t || (layout.size.width == 0.0 || layout.size.height == 0.0) && r >= l && bt >= t;
        let here = AnchorBox { x, y, width: layout.size.width, height: layout.size.height, visible, seq: *seq };
        match walk.seen.get(name) {
            Some(had) if had.seq > *seq => {}
            _ => {
                walk.seen.insert(name.clone(), here);
            }
        }
    }

    // opacity fades this node and everything under it, so the layer opens
    // before the node paints its own background.
    // So does a blend mode, which combines the whole of it with what is under.
    let (alpha, blend) = at.opacity.map_or((1.0, BlendMode::Normal), |i| {
        let (_, alpha, blend) = b.opacities[i as usize];
        (alpha, blend)
    });
    // And a mask, which keeps only some of the layer before it is closed.
    let mask = own.iter().find_map(|(_, k)| match k {
        PaintKind::Mask(m) => Some(m),
        _ => None,
    });
    let layered = alpha < 1.0 || blend != BlendMode::Normal || mask.is_some();
    if layered {
        out.paints.push(Paint::PushOpacity {
            alpha,
            blend,
            width: vp.0,
            height: vp.1,
        });
    }

    // `transform` wraps the box and its subtree. The parsed matrix is in local
    // coords; bake in the origin (CSS default: the box centre) so it applies to
    // absolute coordinates directly.
    let transform = transform_of(&at, b, layout, vp);
    // How far this box's content reaches, for its scroll and what goes with it.
    let extent = match at.scroll {
        true => drawn_scroll_extent(tree, id, &at, b, layout, vp),
        false => scroll_extent(layout, at.scroll_rtl),
    };
    // What the subtree, and anything drawn on its behalf outside the paint
    // list, is seen through.
    let mut child_xform = xform;
    if let Some((m, [origin_x, origin_y])) = transform {
        let (ox, oy) = (x + origin_x.px(layout.size.width, vp), y + origin_y.px(layout.size.height, vp));
        let baked = centre_transform(m, ox, oy);
        out.paints.push(Paint::PushTransform(baked));
        child_xform = Some(match xform {
            Some(outer) => compose(outer, baked),
            None => baked,
        });
    }
    let child_dim = dim * alpha;
    // `clip-path` cuts the box and everything in it, its shadow and outline
    // included, to a shape over one of its boxes.
    let shape_clip = own.iter().find_map(|(_, k)| match k {
        PaintKind::ClipPath(c) => Some(c),
        _ => None,
    });
    if let Some(c) = shape_clip {
        let (bd, pd, m) = (layout.border, layout.padding, layout.margin);
        let (w, h) = (layout.size.width, layout.size.height);
        let reference = match c.reference {
            clip::RefBox::Border => (x, y, w, h),
            clip::RefBox::Padding => (x + bd.left, y + bd.top, w - bd.left - bd.right, h - bd.top - bd.bottom),
            clip::RefBox::Content => (
                x + bd.left + pd.left,
                y + bd.top + pd.top,
                w - bd.left - bd.right - pd.left - pd.right,
                h - bd.top - bd.bottom - pd.top - pd.bottom,
            ),
            clip::RefBox::Margin => (x - m.left, y - m.top, w + m.left + m.right, h + m.top + m.bottom),
        };
        out.paints.push(Paint::PushShapeClip { commands: c.commands(reference, vp).into(), evenodd: c.evenodd() });
    }
    // `backdrop-filter` under the box's own paint, and `filter` around all of
    // it, inside the shape it is cut to, as CSS orders them.
    let filters = own.iter().find_map(|(_, k)| match k {
        PaintKind::Filters(f) => Some(f),
        _ => None,
    });
    let filtered = filters.is_some_and(|f| !f.filter.is_empty());
    if let Some(f) = filters.filter(|f| !f.backdrop.is_empty()) {
        let radius = own.iter().find_map(|(_, k)| match k {
            PaintKind::Box { radius, radius_pct, radius_y, .. } => {
                Some(resolve_radius(*radius, *radius_pct, *radius_y, layout.size.width, layout.size.height))
            }
            _ => None,
        });
        out.paints.push(Paint::Backdrop {
            x,
            y,
            width: layout.size.width,
            height: layout.size.height,
            radius: radius.map_or([0.0; 4], |r| r.0),
            radius_y: radius.and_then(|r| r.1),
            ops: f.backdrop.clone().into(),
        });
    }
    if let Some(f) = filters.filter(|_| filtered) {
        out.paints.push(Paint::PushFilter { ops: f.filter.clone().into(), bounds: None });
        walk.filters += 1;
    }

    let mut clip = false;
    let mut clip_radius = [0.0; 4];
    let mut clip_radius_y: Option<Corners> = None;
    // The parts of a sentence and where they landed, for their regions.
    let mut placed: Vec<(inline::InlinePart, Vec<Rect4>)> = Vec::new();
    // A node can emit more than one paint (a text node paints its box, then its
    // glyphs), so walk every entry it owns, in order.
    // Where this box's own paint starts, for `visibility: hidden` to take
    // back once its clip is known.
    let own_paint = out.paints.len();
    // The walk that only finds where anchors are drawn (see `Anchoring`) needs
    // a box's clip and nothing it paints or answers taps with.
    if walk.dry {
        for (_, kind) in own {
            if let PaintKind::Box { radius, radius_pct, radius_y, clip: c, .. } = kind {
                clip = *c;
                (clip_radius, clip_radius_y) =
                    resolve_radius(*radius, *radius_pct, *radius_y, layout.size.width, layout.size.height);
            }
        }
    } else {
        for (_, kind) in own {
            match kind {
                PaintKind::Box {
                    bg,
                    radius,
                    radius_pct,
                    radius_y,
                    border,
                    border_color,
                    border_colors,
                    border_style,
                    clip: c,
                    shadow,
                } => {
                    clip = *c;
                    // Here, and not in the cascade, is the first moment a
                    // percentage has a box to be a percentage of.
                    let (radius, ry) =
                        resolve_radius(*radius, *radius_pct, *radius_y, layout.size.width, layout.size.height);
                    let radius = &radius;
                    (clip_radius, clip_radius_y) = (*radius, ry);
                    // The outer shadows go down first, so the box's own fill
                    // sits on top of them; the inset ones go over it.
                    let rect = (x, y, layout.size.width, layout.size.height);
                    let shadows = shadow.as_deref().unwrap_or_default();
                    shadow_paints(shadows, rect, radius, ry, border, false, &mut out.paints);
                    let widest = border.top.max(border.right).max(border.bottom).max(border.left);
                    // Each side's colour: its own, else the box's.
                    let colors: [Option<Rgba>; 4] = std::array::from_fn(|i| border_colors[i].or(*border_color));
                    let has_border = widest > 0.0 && colors.iter().any(Option::is_some);
                    // A border that is not solid all round, or not one colour
                    // all round, is drawn on its own, over the background.
                    let styled = has_border
                        && (!border_style.iter().all(|s| s.is_solid()) || colors.iter().any(|c| *c != colors[0]));
                    // Image layers go down on their own, where the box's own
                    // boxes and its scroll are known, and the rect keeps only
                    // the border.
                    let bg = match bg {
                        Some(Background::Layers(layers)) => {
                            let shift = match at.scroll {
                                true => offsets
                                    .get(b.scroll_ids[&id])
                                    .copied()
                                    .unwrap_or_default()
                                    .clamp_to(scroll_max(layout, &at, extent)),
                                false => Offset::default(),
                            };
                            let side = |r: taffy::Rect<f32>| Sides { top: r.top, right: r.right, bottom: r.bottom, left: r.left };
                            out.paints.push(Paint::Background(PaintBackground {
                                x,
                                y,
                                width: layout.size.width,
                                height: layout.size.height,
                                radius: *radius,
                                radius_y: ry,
                                border: side(layout.border),
                                padding: side(layout.padding),
                                view: (0.0, 0.0, vp.0, vp.1),
                                local: local_area(layout, &at, extent, x, y, shift),
                                layers: layers.clone(),
                            }));
                            &None
                        }
                        other => other,
                    };
                    if bg.is_some() || has_border {
                        out.paints.push(Paint::Rect(PaintRect {
                            x,
                            y,
                            width: layout.size.width,
                            height: layout.size.height,
                            background: bg.clone(),
                            radius: *radius,
                            radius_y: ry,
                            border: *border,
                            border_color: if styled { None } else { *border_color },
                        }));
                    }
                    if styled {
                        // A side with no colour at all is not drawn.
                        let transparent = Rgba::new(0.0, 0.0, 0.0, 0.0);
                        let mut border = *border;
                        for (i, side) in [&mut border.top, &mut border.right, &mut border.bottom, &mut border.left].into_iter().enumerate() {
                            if colors[i].is_none() {
                                *side = 0.0;
                            }
                        }
                        out.paints.push(Paint::Border(PaintBorder {
                            x,
                            y,
                            width: layout.size.width,
                            height: layout.size.height,
                            radius: *radius,
                            radius_y: ry,
                            border,
                            styles: *border_style,
                            colors: colors.map(|c| c.unwrap_or(transparent)),
                        }));
                    }
                    shadow_paints(shadows, rect, radius, ry, border, true, &mut out.paints);
                }
                // Glyphs go in the *content* box, inside this node's own padding and
                // border. Painting them at the border box put a padded label flush
                // against the edge of its own background: the box grew, the words
                // did not move. The size matters as much as the origin, since it is
                // what the run is aligned and wrapped within.
                //
                // **`overflow` clips a text's own glyphs, not only its children.**
                // The clip below is pushed after a node's own paints, which is
                // right for a box (it bounds what is inside it) and left a `<text>`
                // with `height` and `overflow: clip` spilling its lines over
                // everything under it: a text has no children, its content *is*
                // the glyphs. Found on the phone, an event log written with
                // exactly that CSS running down over the page.
                // `background-clip: text`: the background through the glyphs,
                // under them, spread over the box as it would have been.
                PaintKind::TextFill(fill, tc) => {
                    let (cx, cy, cw, ch) = content_box(layout);
                    let mut ghost = tc.clone();
                    (ghost.caret, ghost.selection, ghost.preedit, ghost.shadows) = (None, None, None, None);
                    out.paints.push(Paint::TextFill {
                        text: PaintText { x: x + cx, y: y + cy, width: cw, height: ch, content: ghost },
                        fill: fill.clone(),
                        rect: (x, y, layout.size.width, layout.size.height),
                    });
                }
                PaintKind::Text(tc) => {
                    let (cx, cy, cw, ch) = content_box(layout);
                    if clip {
                        out.paints.push(Paint::PushClip {
                            x,
                            y,
                            width: layout.size.width,
                            height: layout.size.height,
                            radius: clip_radius,
                            radius_y: clip_radius_y,
                        });
                    }
                    // Shadows go under the glyphs, the last written lowest.
                    for sh in tc.shadows.iter().flat_map(|s| s.iter().rev()) {
                        let mut ghost = tc.clone();
                        (ghost.caret, ghost.selection, ghost.preedit, ghost.shadows) = (None, None, None, None);
                        let (gx, gy) = (x + cx + sh.dx, y + cy + sh.dy);
                        let color = sh.color.unwrap_or(tc.color);
                        let ink = Paint::Ink(PaintText { x: gx, y: gy, width: cw, height: ch, content: ghost }, color);
                        if sh.blur > 0.0 {
                            // Drawn apart only as far as the blur reaches.
                            let reach = 1.5 * sh.blur + 2.0;
                            let bounds = Some((gx - reach, gy - reach, cw + 2.0 * reach, ch + 2.0 * reach));
                            let ops = vec![filter::FilterOp::Blur(sh.blur / 2.0)].into();
                            out.paints.push(Paint::PushFilter { ops, bounds });
                            out.paints.push(ink);
                            out.paints.push(Paint::PopFilter);
                        } else {
                            out.paints.push(ink);
                        }
                    }
                    out.paints.push(Paint::Text(PaintText {
                        x: x + cx,
                        y: y + cy,
                        width: cw,
                        height: ch,
                        content: tc.clone(),
                    }));
                    if clip {
                        out.paints.push(Paint::PopClip);
                    }
                }
                PaintKind::Tick(color) => out.paints.push(Paint::Tick(PaintTick {
                    x,
                    y,
                    width: layout.size.width,
                    height: layout.size.height,
                    color: *color,
                })),
                // The picture goes in the content box, inside the image's
                // own padding and border, as CSS puts replaced content.
                PaintKind::Image(ic) => {
                    let (cx, cy, cw, ch) = content_box(layout);
                    out.paints.push(Paint::Image(PaintImage {
                        x: x + cx,
                        y: y + cy,
                        width: cw,
                        height: ch,
                        content: ic.clone(),
                    }))
                }
                // Drawn after the children, below.
                PaintKind::Outline(_) | PaintKind::ClipPath(_) | PaintKind::Mask(_) | PaintKind::Filters(_) => {}
                // Each box of a sentence where its glyphs left room for it, and
                // each part's rectangles kept for its regions, made below
                // after the sentence's own so the part is found first.
                PaintKind::Inline(parts) => {
                    let (cx, cy, _, _) = content_box(layout);
                    let geo = walk.inline.get(&id).map(|g| &**g);
                    for part in parts.iter() {
                        let rects = inline::place_part(part, x + cx, y + cy, geo, &mut out.paints);
                        placed.push((part.clone(), rects));
                    }
                }
                // From the content corner, not the border corner, so padding moves
                // the drawing the way it moves text rather than being ignored.
                PaintKind::Path(pc, pp) => {
                    let (cx, cy, _, _) = content_box(layout);
                    out.paints.push(Paint::Path(PaintPath {
                        x: x + cx,
                        y: y + cy,
                        content: pc.clone(),
                        paint: *pp,
                    }))
                }
            }
        }
    }

    // `visibility: hidden` draws none of this box and answers nothing with it,
    // but it is still where it is: `query()` measures it, as a browser does.
    if at.invisible {
        out.paints.truncate(own_paint);
        placed.clear();
    }
    if !walk.dry {
        node_records(tree, id, &at, b, x, y, layout, inside_scroll, out, walk);
    }
    let (hits_from, states_from) = (out.hits.len(), out.states.len());
    if !walk.dry && !at.invisible {
        // Emitted for any box a `:hover`/`:active` rule could style, tappable or not,
        // unlike `cursor`, pointer-state styling is not limited to `@tap` boxes.
        if let Some((_, path)) = at.state.map(|i| &b.states[i as usize]) {
            out.states.push(StateRegion {
                x,
                y,
                width: layout.size.width,
                height: layout.size.height,
                path: path.clone(),
            });
        }

        // Every box a pointer can reach, with a handler or not: one with none
        // still takes the tap, and hands it to its owner. See `Owners`.
        if let Some(owners) = at.stack.reach {
            let own = at.handler.map(|i| &b.handlers[i as usize]);
            out.hits.push(HitRegion {
                transform: child_xform,
                x,
                y,
                width: layout.size.width,
                height: layout.size.height,
                frame: (x, y, layout.size.width, layout.size.height),
                on_tap: own.and_then(|h| h.1.clone()),
                gestures: own.map(|h| h.2.clone()).unwrap_or_default(),
                cursor: at.stack.cursor,
                app_region: at.stack.app_region,
                touch_action: own.map(|h| h.4).unwrap_or_default(),
                instance: own.and_then(|h| h.5.clone()),
                seq: at.stack.seq,
                owners,
                outside: Vec::new(),
            });
        }

        // A sentence's parts answer for themselves, after the sentence, so a
        // tappable run inside a tappable sentence is the one a tap finds.
        for (part, rects) in &placed {
            let owners = at.stack.reach.unwrap_or_default();
            inline::part_regions(part, rects, child_xform, at.stack.seq, owners, inside_scroll, out, walk);
        }

        // **What `overflow` cuts away cannot be pointed at**, as in CSS. A
        // row scrolled up out of its list lay over the header above it,
        // invisible, and took the header's taps and its hover. Cut to the
        // clips the box is inside, and dropped where none of it is left.
        // Only where nothing above is transformed: a clip pushed outside a
        // transform is in other coordinates than the box.
        // Clips in another transform's space than the box are not cut into
        // it but kept on the region, to be tested in their own (they were
        // dropped altogether, so a transformed node took taps in the pane
        // below the scroller it is in).
        let same: Vec<Clip> = walk.clips.iter().filter(|c| c.space == child_xform).copied().collect();
        let outside: Vec<(Rect4, Option<Transform>)> =
            walk.clips.iter().filter(|c| c.space != child_xform).map(|c| ((c.x, c.y, c.width, c.height), c.space)).collect();
        if let Some(seen) = seen_through(&same) {
            let mut kept = hits_from;
            for i in hits_from..out.hits.len() {
                let h = &out.hits[i];
                if let Some((x, y, width, height)) = cut((h.x, h.y, h.width, h.height), seen) {
                    out.hits.swap(kept, i);
                    let h = &mut out.hits[kept];
                    (h.x, h.y, h.width, h.height) = (x, y, width, height);
                    kept += 1;
                }
            }
            out.hits.truncate(kept);
        }
        if !outside.is_empty() {
            for h in &mut out.hits[hits_from..] {
                h.outside = outside.clone();
            }
        }
        if let Some(seen) = seen_through(&walk.clips).filter(|_| xform.is_none()) {
            let mut kept = states_from;
            for i in states_from..out.states.len() {
                let r = &out.states[i];
                if let Some((x, y, width, height)) = cut((r.x, r.y, r.width, r.height), seen) {
                    out.states.swap(kept, i);
                    let r = &mut out.states[kept];
                    (r.x, r.y, r.width, r.height) = (x, y, width, height);
                    kept += 1;
                }
            }
            out.states.truncate(kept);
        }
    }

    // `column-rule`, over the box's background and under its children.
    if let (false, Some((rule, xs, top, height))) = (walk.dry, b.rules.get(&id)) {
        let color = rule.color.unwrap_or(Rgba::new(0.0, 0.0, 0.0, 1.0));
        for cx in xs {
            out.paints.push(Paint::Rect(PaintRect {
                x: x + cx - rule.width / 2.0,
                y: y + top,
                width: rule.width,
                height: *height,
                background: Some(Background::Color(color)),
                radius: Corners::default(),
                radius_y: None,
                border: Sides::default(),
                border_color: None,
            }));
        }
    }

    // overflow: clip/scroll, bound the subtree to this box (following its corners).
    if clip {
        let c = Clip { x, y, width: layout.size.width, height: layout.size.height, radius: clip_radius, radius_y: clip_radius_y, space: child_xform };
        out.paints.push(Paint::PushClip { x: c.x, y: c.y, width: c.width, height: c.height, radius: c.radius, radius_y: c.radius_y });
        walk.clips.push(c);
        // Record window coords for hoisted absolute children that escaped this
        // box during tree build (MS-043). The clip is kept until it is looked up
        // from drain; walk.clips itself pops it once this subtree is done.
        walk.overflow_boxes.insert(id, c);
    }

    // A scroller shifts its children by the current offset and registers itself
    // so the wheel, the scrollbars and the keyboard can find it.
    let mut shift = Offset::default();
    // What the children are clipped by: this box if it scrolls, otherwise
    // whatever was clipping us.
    let mut child_scroll = inside_scroll;
    if at.scroll {
        let sid = b.scroll_ids[&id];
        child_scroll = Some(sid);
        // **The end padding is part of what scrolls.** Taffy's content size
        // stops at the far edge of the last child, so without this a scroller
        // could not travel far enough to show its own bottom padding, and the
        // last line of a textarea stayed half under it however far it was
        // scrolled. Reported from the phone while typing past the bottom.
        // CSS counts the padding (css-overflow-3, scrollable overflow), and so
        // does every current browser. The border is added because the clip is
        // the border box.
        //
        //
        // Taffy 0.14 on counts it in every layout mode, as CSS does (before,
        // block layout stopped at the last child and this added the padding
        // for block alone). Its rectangle starts at the padding box, so the
        // border goes on both ends here: see `scroll_extent`.
        let (content_width, content_height) = extent;
        let max = scroll_max(layout, &at, extent);
        shift = offsets.get(sid).copied().unwrap_or_default().clamp_to(max);
        walk.scrolls[sid] = Some(ScrollRegion {
            path: at.path.map(|i| b.paths[i as usize].1.clone()).unwrap_or_else(|| std::sync::Arc::from(Vec::new())),
            transform: child_xform,
            alpha: child_dim,
            id: sid,
            x,
            y,
            width: layout.size.width,
            height: layout.size.height,
            // The same extent `max` was measured against, end padding in, so
            // the scrollbar's thumb and its travel agree.
            content_width,
            content_height,
            max,
            within: inside_scroll,
            rtl: at.scroll_rtl,
            contain: at.scroll_contain,
            bar: at.scroll_bar,
            smooth: at.scroll_smooth,
            snap: at.scroll_snap.and_then(|(kind, pad)| snap_points(tree, id, layout, b, kind, pad, max, at.scroll_rtl, vp)),
        });
        if let (false, Some(axes), Some((_, path))) =
            (walk.dry, at.scroll_resize, at.path.map(|i| &b.paths[i as usize]))
        {
            out.resizes.push(ResizeRegion {
                path: path.to_vec(),
                x,
                y,
                width: layout.size.width,
                height: layout.size.height,
                axes,
                transform: child_xform,
                alpha: child_dim,
            });
        }
    }

    // **Positioned children are held back**, along with anything that makes a
    // stacking context, and drawn when the context they belong to reaches
    // their layer: see `Stack`. Everything else is drawn here, in tree order.
    //
    // This replaced two partitions of a box's own children, positioned after
    // in-flow and sticky after those. Both were the right answer for siblings,
    // found by looking: a sticky heading drawn before its rows had them scroll
    // straight through it, and a row leaving with `:leave-to { position:
    // absolute }` was drawn under the row sliding into its place (watchlist
    // #42). CSS asks the same question of the whole context rather than of
    // one parent, and both still come out as they did.
    //
    // Hit testing takes the topmost region, which is the last one, so a box
    // drawn later is also the one a tap finds.
    let mut fresh = context.then(|| Stacking::new(out, walk.clips.len()));
    let ctx = match fresh.as_mut() {
        Some(own) => own,
        None => ctx,
    };
    let items = matches!(
        tree.style(id).expect("style").display,
        taffy::Display::Flex | taffy::Display::Grid
    );
    // A right-to-left scroller starts at its right end, and scrolling moves its
    // content rightwards, bringing in what lies to the left.
    let origin = (if at.scroll_rtl { x + shift.x } else { x - shift.x }, y - shift.y);
    // The box this node's children are held by, measured where the scroll
    // has put it.
    //
    // For a **scroller** that is its *content* box, not the visible one: its
    // children live down the whole scrollable length, and clamping a sticky
    // one to the 200px on screen would pin it to a band that is itself
    // sliding, so it would drift instead of sticking. Everywhere else the two
    // are the same box.
    let holder = (
        origin.0,
        origin.1,
        extent.0.max(layout.size.width),
        extent.1.max(layout.size.height),
    );
    // By index: `children` hands back a copy of the list, one allocation per
    // box per frame.
    // The clips every box held back from here is inside, made once.
    let mut held: Option<std::rc::Rc<[Clip]>> = None;
    for child in (0..tree.child_count(id)).map(|i| tree.child_at_index(id, i).expect("child")) {
        let ca = b.at(child);
        if ca.hidden {
            continue;
        }
        // **A `fixed` box is not moved by the root's own scroll.** Every fixed
        // box is handed to the root, and when the `<screen>` itself is the
        // scroller its offset moved them all, so a header written there
        // scrolled out of view (watchlist #43). The root is the window, and a
        // window scrolling is CSS's viewport scrolling, which a fixed box
        // ignores. One under a `transform` is that box's child instead, and
        // goes with it, as CSS says.
        let pinned = at.stack.seq == 0 && ca.stack.position == Position::Fixed;
        match layer(&ca, items) {
            Some((z, own)) => {
                // A hoisted absolute child may have been moved in the taffy tree
                // past one or more overflow containers whose clips it should still
                // be cut by (MS-043). Look up any such containers and append their
                // window-space clips to the normal stack slice.
                // A `fixed` box is not: escaping those clips is what `fixed` is for.
                let extra: Option<Vec<Clip>> = b.hoisted_clips.get(&child).filter(|_| ca.stack.position != Position::Fixed).and_then(|ids| {
                    let v: Vec<Clip> = ids.iter()
                        .filter_map(|hid| walk.overflow_boxes.get(hid))
                        .copied()
                        .collect();
                    if v.is_empty() { None } else { Some(v) }
                });
                let d_clips: std::rc::Rc<[Clip]> = if let Some(extra) = extra {
                    walk.clips[ctx.clip_base..].iter().copied().chain(extra).collect::<Vec<_>>().into()
                } else {
                    std::rc::Rc::clone(held.get_or_insert_with(|| walk.clips[ctx.clip_base..].into()))
                };
                ctx.pending.push(Deferred {
                    z,
                    seq: ca.stack.seq,
                    context: own,
                    id: child,
                    origin: if pinned { (x, y) } else { origin },
                    holder,
                    inside_scroll: if pinned { inside_scroll } else { child_scroll },
                    xform: child_xform,
                    dim: child_dim,
                    clips: d_clips,
                })
            },
            // **A box the clips cut wholly away is passed over** (AW-018):
            // its paint and its pointer regions would all be thrown away, by
            // the scene and by the cut above, and making them was what a
            // scrolled frame of a long list spent its time on. Only where its
            // ink is known (see `fold`) and nothing above could carry ink
            // into view: a transform, or a filter, which can move it.
            None if passed_over(tree, child, origin, b, child_xform, walk) => {
                // The walk that only finds anchors has nothing to find here.
                if !walk.dry {
                    pass_over(tree, child, origin, b, vp, child_scroll, out, walk);
                }
            }
            None => collect(
                tree, child, origin.0, origin.1, b, offsets, vp, holder, child_scroll, child_xform,
                child_dim, false, out, walk, ctx,
            ),
        }
    }
    if context {
        drain(tree, b, offsets, vp, out, walk, ctx);
    }
    if clip {
        out.paints.push(Paint::PopClip);
        walk.clips.pop();
    }
    // **The outline goes over everything the element contains**, as CSS paints
    // it, and after its own clip is popped, because an outline sits outside
    // the box and `overflow` on the element does not cut it. It is still
    // inside the element's transform and opacity, and inside every ancestor's
    // clip, so it slides, fades and scrolls out of view with the element: the
    // focus ring used to be drawn by the shell as a separate layer and had to
    // be taught each of those one at a time.
    for (_, kind) in own.iter().filter(|_| !at.invisible) {
        if let PaintKind::Outline(o) = kind {
            out.paints.push(outline_paint(o, x, y, layout.size.width, layout.size.height, clip_radius, clip_radius_y));
        }
    }
    if filtered {
        out.paints.push(Paint::PopFilter);
        walk.filters -= 1;
    }
    if shape_clip.is_some() {
        out.paints.push(Paint::PopClip);
    }
    if let Some(m) = mask {
        out.paints.push(Paint::MaskWith {
            x,
            y,
            width: layout.size.width,
            height: layout.size.height,
            image: m.image.clone(),
            luminance: m.luminance,
            view: vp,
        });
    }
    if transform.is_some() {
        out.paints.push(Paint::PopTransform);
    }
    if layered {
        out.paints.push(Paint::PopOpacity);
    }
}


/// Where the subtree at `id` can draw, from its own corner, as `[left, top,
/// right, bottom]`, when that is known without drawing it; `None` when not.
/// Each such subtree is entered in `folds`, for the walk to pass over when
/// the clips it is inside cut all of that away (AW-018: a scrolled frame of
/// 2,000 rows spent 7 ms making paint and regions for rows nobody could see).
///
/// Known for boxes, their shadows and outlines, pictures, and text, whose
/// glyphs never rise above its box or start left of it (as the scene's
/// `text_reaches` says), and spill only where the box is given a size its
/// lines do not fit: sideways then without limit, and downwards as far as
/// the lines measure. Not known, and never passed over, for anything placed
/// by the scroll offset or by another box (sticky, anchored, a scroller,
/// anything held back for its layer), drawn through a transform, opacity,
/// filter, clip-path or mask, a `<path>` (in a sentence too), or an inline
/// box with a shadow. `items` is whether the parent lays
/// its children out as flex or grid items, and whether as grid.
fn fold(
    tree: &TaffyTree<TextContent>,
    id: NodeId,
    b: &Built,
    (items, grid): (bool, bool),
    measure: &mut dyn TextMeasure,
    folds: &mut IdMap<[f32; 4]>,
) -> Option<[f32; 4]> {
    let at = b.at(id);
    // Draws nothing, and the walk never goes inside.
    if at.hidden {
        return Some([0.0; 4]);
    }
    let layout = tree.layout(id).expect("layout");
    let style = tree.style(id).expect("style");
    let (w, h) = (layout.size.width, layout.size.height);
    let mut ink = [0.0, 0.0, w, h];
    let grow = |ink: &mut [f32; 4], r: [f32; 4]| {
        *ink = [ink[0].min(r[0]), ink[1].min(r[1]), ink[2].max(r[2]), ink[3].max(r[3])];
    };
    let mut known = at.sticky.is_none()
        && at.anchored.is_none()
        && at.anchor_name.is_none()
        && !at.scroll
        && at.transform.is_none()
        && at.opacity.is_none();
    let mut clipped = false;
    for (_, kind) in b.paints_at(at) {
        match kind {
            PaintKind::Box { shadow, clip, .. } => {
                clipped = *clip;
                // As far as the scene counts a shadow's blur reaching.
                for s in shadow.iter().flat_map(|s| s.iter()).filter(|s| !s.inset) {
                    let r = 2.0 * s.blur + 1.0 + s.spread.max(0.0);
                    grow(&mut ink, [s.dx - r, s.dy - r, w + s.dx + r, h + s.dy + r]);
                }
            }
            PaintKind::Outline(o) => {
                let r = (o.offset + o.width).max(0.0) + 4.0;
                grow(&mut ink, [-r, -r, w + r, h + r]);
            }
            PaintKind::Text(tc) | PaintKind::TextFill(_, tc) => {
                let (cx, cy, cw, ch) = content_box(layout);
                // Room for a glyph's overhang, as the scene allows.
                let slack = tc.font_size.max(tc.line_height.unwrap_or(0.0));
                let mut t = [cx - slack, cy - slack, cx + cw + slack, cy + ch + slack];
                if !clipped {
                    let (size, min, max) = (style.size, style.min_size, style.max_size);
                    if tc.nowrap || !size.width.is_auto() || !min.width.is_auto() || !max.width.is_auto() {
                        (t[0], t[2]) = (f32::NEG_INFINITY, f32::INFINITY);
                    }
                    if grid || !size.height.is_auto() || !min.height.is_auto() || !max.height.is_auto() {
                        let (_, lines) = measure.measure(tc, Some(cw));
                        t[3] = t[3].max(cy + lines + slack);
                    }
                }
                for sh in tc.shadows.iter().flat_map(|s| s.iter()) {
                    let r = 2.0 * sh.blur + 2.0;
                    grow(&mut ink, [t[0] + sh.dx - r, t[1] + sh.dy - r, t[2] + sh.dx + r, t[3] + sh.dy + r]);
                }
                grow(&mut ink, t);
            }
            PaintKind::Image(_) | PaintKind::Tick(_) => {}
            // Placed among the sentence's own lines, which its text bounds.
            PaintKind::Inline(parts) => known &= parts.iter().all(inline::ink_known),
            PaintKind::Path(..) | PaintKind::ClipPath(_) | PaintKind::Mask(_) | PaintKind::Filters(_) => {
                known = false
            }
        }
    }
    let kids = (
        matches!(style.display, taffy::Display::Flex | taffy::Display::Grid),
        matches!(style.display, taffy::Display::Grid),
    );
    // Every child is asked, known or not, so the rows inside a box that is
    // not known are still entered for themselves.
    for kid in (0..tree.child_count(id)).map(|i| tree.child_at_index(id, i).expect("child")) {
        match fold(tree, kid, b, kids, measure, folds) {
            Some(r) => {
                let loc = tree.layout(kid).expect("layout").location;
                grow(&mut ink, [loc.x + r[0], loc.y + r[1], loc.x + r[2], loc.y + r[3]]);
            }
            None => known = false,
        }
    }
    // Entered whatever its own layer, which only decides where it is drawn
    // from (see `drain`), but known to its parent only when it is drawn in
    // the parent's walk.
    if known {
        folds.insert(id, ink);
    }
    (known && layer(&at, items).is_none()).then_some(ink)
}

/// Whether the subtree at `id`, its parent's content corner at `origin`, can
/// be passed over: its ink is known (see `fold`), the clips it is inside cut
/// all of it away, and nothing above could carry ink into view, as a
/// transform or a filter can.
fn passed_over(
    tree: &TaffyTree<TextContent>,
    id: NodeId,
    origin: (f32, f32),
    b: &Built,
    xform: Option<Transform>,
    walk: &Walk,
) -> bool {
    if xform.is_some() || walk.filters > 0 || !PASSING_OVER.with(|p| p.get()) {
        return false;
    }
    let (Some(ink), Some((vx, vy, vw, vh))) = (b.folds.get(&id), seen_through(&walk.clips)) else {
        return false;
    };
    let loc = tree.layout(id).expect("layout").location;
    let (x, y) = (origin.0 + loc.x, origin.1 + loc.y);
    // As far outside as the scene still counts as seen: the edge of a
    // shape spills into the pixel beside it.
    const EDGE: f32 = 2.0;
    x + ink[2] <= vx - EDGE || x + ink[0] >= vx + vw + EDGE || y + ink[3] <= vy - EDGE || y + ink[1] >= vy + vh + EDGE
}

/// Pass over the subtree at `id`, its parent's content corner at `origin`:
/// what it answers for off screen, from what it was found to the first time
/// (see `Folded`).
#[allow(clippy::too_many_arguments)]
fn pass_over(
    tree: &TaffyTree<TextContent>,
    id: NodeId,
    (ox, oy): (f32, f32),
    b: &Built,
    vp: (f32, f32),
    inside_scroll: Option<usize>,
    out: &mut Layout,
    walk: &mut Walk,
) {
    let mut cache = b.folded.borrow_mut();
    let fresh = cache.get(&id).is_none_or(|f| f.inside != inside_scroll);
    if fresh {
        let mut own = Layout::default();
        let mut alone = Walk { inline: std::rc::Rc::clone(&walk.inline), ..Walk::default() };
        collect_folded(tree, id, 0.0, 0.0, b, vp, inside_scroll, &mut own, &mut alone);
        let walked = !(own.focuses.is_empty() && own.selects.is_empty() && own.files.is_empty());
        cache.insert(
            id,
            Folded {
                inside: inside_scroll,
                walked,
                metrics: own.metrics,
                access: alone.access_seq.into_iter().zip(own.access).collect(),
                focusables: alone.focus_seq.into_iter().zip(own.focusables).collect(),
                contained: alone.contained.into_iter().zip(alone.contained_at).collect(),
            },
        );
    }
    let f = &cache[&id];
    if f.walked {
        drop(cache);
        collect_folded(tree, id, ox, oy, b, vp, inside_scroll, out, walk);
        return;
    }
    out.metrics.extend(f.metrics.iter().map(|m| NodeMetrics { x: m.x + ox, y: m.y + oy, ..m.clone() }));
    for (seq, a) in &f.access {
        walk.access_seq.push(*seq);
        out.access.push(AccessNode { x: a.x + ox, y: a.y + oy, ..a.clone() });
    }
    for (seq, item) in &f.focusables {
        walk.focus_seq.push(*seq);
        out.focusables.push(FocusItem { x: item.x + ox, y: item.y + oy, ..item.clone() });
    }
    for (c, (x, y, w, h)) in &f.contained {
        let rect = (x + ox, y + oy, *w, *h);
        let (on_screen, near, ahead) = bands(rect, vp, &walk.clips);
        walk.contained.push(Contained { on_screen, near, ahead, ..c.clone() });
        walk.contained_at.push(rect);
    }
}

/// The walk past a subtree the clips cut wholly away (see `fold`): what it
/// answers for off screen, by the same arithmetic `collect` places it with,
/// and none of what it draws or points with.
#[allow(clippy::too_many_arguments)]
fn collect_folded(
    tree: &TaffyTree<TextContent>,
    id: NodeId,
    origin_x: f32,
    origin_y: f32,
    b: &Built,
    vp: (f32, f32),
    inside_scroll: Option<usize>,
    out: &mut Layout,
    walk: &mut Walk,
) {
    let at = b.at(id);
    if at.hidden {
        return;
    }
    let layout = tree.layout(id).expect("layout");
    let (x, y) = (origin_x + layout.location.x, origin_y + layout.location.y);
    contained_record(&at, b, x, y, layout, vp, walk);
    node_records(tree, id, &at, b, x, y, layout, inside_scroll, out, walk);
    // A sentence's parts, where they would have been drawn.
    if !at.invisible {
        for (_, kind) in b.paints_at(at) {
            if let PaintKind::Inline(parts) = kind {
                let (cx, cy, _, _) = content_box(layout);
                let geo = walk.inline.get(&id).cloned();
                for part in parts.iter() {
                    let rects = inline::part_rects(part, x + cx, y + cy, geo.as_deref());
                    inline::part_records(part, &rects, at.stack.seq, inside_scroll, out, walk);
                }
            }
        }
    }
    for child in (0..tree.child_count(id)).map(|i| tree.child_at_index(id, i).expect("child")) {
        collect_folded(tree, child, x, y, b, vp, inside_scroll, out, walk);
    }
}

/// What a box answers for besides its paint and its pointer regions, which
/// must exist whether or not it can be seen: where it is, for `query()` and
/// `scrollIntoView()`; how Tab reaches it; what assistive technology reads.
/// A box scrolled out of its list makes these and nothing else: see `fold`.
#[allow(clippy::too_many_arguments)]
fn node_records(
    tree: &TaffyTree<TextContent>,
    id: NodeId,
    at: &At,
    b: &Built,
    x: f32,
    y: f32,
    layout: &taffy::Layout,
    inside_scroll: Option<usize>,
    out: &mut Layout,
    walk: &mut Walk,
) {
    // `visibility: hidden`: still where it is, and nothing else.
    if at.invisible {
        if let Some((_, path)) = at.path.map(|i| &b.paths[i as usize]) {
            out.metrics.push(NodeMetrics {
                path: path.clone(),
                x,
                y,
                width: layout.size.width,
                height: layout.size.height,
                scroll: inside_scroll,
                text: None,
            });
        }
        return;
    }

    if let Some((_, model, row)) = at.focus_label.map(|i| &b.focus_labels[i as usize]) {
        // The scope comes from the input the label points at, not from the
        // label: `for=` names a model, and a model only means anything where it
        // was written. A label that finds no such input carries no instance,
        // which is the same answer as before this field existed.
        let target = b.models.iter().find(|m| m.model == *model && m.row == *row);
        let instance = target.and_then(|b| b.instance.clone());
        // The target's attributes too, because the shell reads them off
        // whichever region shares the field's identity, and a label's region
        // can come first. A `readonly` field focused from its label must still
        // refuse the keyboard.
        let field = target.map(|t| t.field.clone()).unwrap_or_default();
        out.focuses.push(FocusRegion {
            x,
            y,
            width: layout.size.width,
            height: layout.size.height,
            model: model.clone(),
            row: row.clone(),
            instance,
            text: None,
            kind: target.map_or(InputKind::Text, |b| b.kind),
            field,
            scroll_id: None,
            within: inside_scroll,
        });
    }

    // Assistive technology needs the same geometry the pointer uses, so this rides
    // the same walk. `hidden` nodes returned above, so an `r-show="false"` element
    // is absent from the a11y tree too, not merely invisible.
    if let Some((_, node_access, model)) = at.access.map(|i| &b.access[i as usize]) {
        walk.access_seq.push(at.stack.seq);
        out.access.push(AccessNode {
            x,
            y,
            width: layout.size.width,
            height: layout.size.height,
            access: node_access.clone(),
            model: model.clone(),
        });
    }

    // Emitted after the `hidden` check above, so an `r-show="false"` subtree has
    // no metrics at all rather than metrics nobody can see.
    if let Some((_, path)) = at.path.map(|i| &b.paths[i as usize]) {
        let text = b.paints_at(*at).iter().find_map(|(_, kind)| match kind {
            PaintKind::Text(tc) | PaintKind::TextFill(_, tc) => {
                let (cx, cy, cw, _) = content_box(layout);
                Some(std::sync::Arc::new(MetricText { content: tc.clone(), dx: cx, dy: cy, width: cw }))
            }
            _ => None,
        });
        out.metrics.push(NodeMetrics {
            path: path.clone(),
            x,
            y,
            width: layout.size.width,
            height: layout.size.height,
            scroll: inside_scroll,
            text,
        });
    }
    let (fw, fh) = (layout.size.width, layout.size.height);
    if let Some(bound) = at.model.map(|i| &b.models[i as usize]) {
        if bound.field.file.is_some() {
            // A file input: no caret either, a box that opens a picker.
            out.files.push(FileRegion {
                x,
                y,
                width: fw,
                height: fh,
                model: bound.model.clone(),
                row: bound.row.clone(),
                instance: bound.instance.clone(),
                field: bound.field.clone(),
            });
            walk.focus_seq.push(at.stack.seq);
            out.focusables.push(FocusItem {
                x,
                y,
                width: fw,
                height: fh,
                kind: FocusKind::File {
                    model: bound.model.clone(),
                    row: bound.row.clone(),
                    instance: bound.instance.clone(),
                },
                path: bound.focus_path.clone(),
                scroll: inside_scroll,
            });
        } else if let Some(options) = &bound.options {
            // A select: no caret, just a tappable box that opens a dropdown.
            out.selects.push(SelectRegion {
                x,
                y,
                width: fw,
                height: fh,
                model: bound.model.clone(),
                row: bound.row.clone(),
                instance: bound.instance.clone(),
                options: options.clone(),
                meta: bound.option_meta.clone(),
                field: bound.field.clone(),
            });
            walk.focus_seq.push(at.stack.seq);
            out.focusables.push(FocusItem {
                x,
                y,
                width: fw,
                height: fh,
                kind: FocusKind::Select {
                    model: bound.model.clone(),
                    row: bound.row.clone(),
                    instance: bound.instance.clone(),
                    options: options.clone(),
                },
                path: bound.focus_path.clone(),
                scroll: inside_scroll,
            });
        } else {
            // A text/textarea input: its value is rendered by its single text
            // child; find that child's box so a tap resolves to a caret index.
            let text = tree
                .children(id)
                .ok()
                .and_then(|kids| kids.first().copied())
                .and_then(|kid| {
                    let child = tree.layout(kid).ok()?;
                    let content = b.paints(kid).iter().find_map(|(_, k)| match k {
                        PaintKind::Text(tc) => Some(tc.clone()),
                        _ => None,
                    })?;
                    // The same content box the glyphs are painted in, or the
                    // caret would sit at the border box while the text it is
                    // supposed to be inside sits within the padding.
                    let (cx, cy, cw, ch) = content_box(child);
                    Some(PaintText {
                        x: x + child.location.x + cx,
                        y: y + child.location.y + cy,
                        width: cw,
                        height: ch,
                        content,
                    })
                });
            out.focuses.push(FocusRegion {
                x,
                y,
                width: fw,
                height: fh,
                model: bound.model.clone(),
                row: bound.row.clone(),
                instance: bound.instance.clone(),
                text: text.clone(),
                kind: bound.kind,
                field: bound.field.clone(),
                // Ids are given out before the walk: see `number_scrollers`.
                scroll_id: b.scroll_ids.get(&id).copied(),
                within: inside_scroll,
            });
            walk.focus_seq.push(at.stack.seq);
            out.focusables.push(FocusItem {
                x,
                y,
                width: fw,
                height: fh,
                kind: FocusKind::Text {
                    model: bound.model.clone(),
                    row: bound.row.clone(),
                    instance: bound.instance.clone(),
                    kind: bound.kind,
                    text,
                },
                path: None,
                scroll: inside_scroll,
            });
        }
    } else if let Some((_, Some(handler), _, _, _, instance, focus_path, _)) =
        at.handler.map(|i| &b.handlers[i as usize])
    {
        // A button / checkbox / radio (anything with a `@tap` handler) is
        // keyboard-reachable: Space or Enter runs the same handler as a tap.
        //
        // Only `@tap`. A keyboard has no pointer, so an element that declares
        // only `@drag` has nothing a key could stand in for, and offering Enter
        // as a fake drag would be worse than leaving it alone.
        walk.focus_seq.push(at.stack.seq);
        out.focusables.push(FocusItem {
            x,
            y,
            width: fw,
            height: fh,
            kind: FocusKind::Activate { on_tap: handler.clone(), instance: instance.clone() },
            path: focus_path.clone(),
            scroll: inside_scroll,
        });
    }

}

/// `content-visibility`: whether this box is on screen, or near it, for
/// the next pass or frame to decide whether its contents are there.
fn contained_record(at: &At, b: &Built, x: f32, y: f32, layout: &taffy::Layout, vp: (f32, f32), walk: &mut Walk) {
    let Some(i) = at.contained else { return };
    let (_, skipped) = b.contained[i as usize];
    let path = at.path.map(|p| b.paths[p as usize].1.clone()).unwrap_or_else(|| std::sync::Arc::from([]));
    let rect = (x, y, layout.size.width, layout.size.height);
    let (on_screen, near, ahead) = bands(rect, vp, &walk.clips);
    let (_, _, cw, ch) = content_box(layout);
    walk.contained.push(Contained { path, skipped, on_screen, near, ahead, size: (!skipped).then_some((cw, ch)) });
    walk.contained_at.push(rect);
}

/// Whether `(x, y, w, h)` meets what can be seen from inside `clips`: the
/// window inside every clip; the same with half the window to spare on
/// every side of each; and with a window and a half.
fn bands((x, y, w, h): Rect4, vp: (f32, f32), clips: &[Clip]) -> (bool, bool, bool) {
    let meets = |k: f32| {
        let (mx, my) = (vp.0 * k, vp.1 * k);
        let mut r = (-mx, -my, vp.0 + mx, vp.1 + my);
        for c in clips {
            r = (r.0.max(c.x - mx), r.1.max(c.y - my), r.2.min(c.x + c.width + mx), r.3.min(c.y + c.height + my));
        }
        x <= r.2 && x + w >= r.0 && y <= r.3 && y + h >= r.1 && r.2 > r.0 && r.3 > r.1
    };
    (meets(0.0), meets(0.5), meets(1.5))
}

/// An outline as a stroked rect around a `width` x `height` box at `(x, y)`
/// whose corners are `radius`.
///
/// Drawn as a border on the rect `offset + width` outside the box, since a
/// border is drawn inward. Each rounded corner grows by the same distance, so
/// the line stays parallel to the curve; a square corner stays square. An
/// `auto` ring is always a little round, as a platform's focus ring is.
fn outline_paint(o: &Outline, x: f32, y: f32, width: f32, height: f32, radius: Corners, radius_y: Option<Corners>) -> Paint {
    let out = o.offset + o.width;
    let corner = |r: f32| {
        let grown = if r > 0.0 { (r + out).max(0.0) } else { 0.0 };
        if o.auto {
            grown.max(4.0)
        } else {
            grown
        }
    };
    let (x, y, width, height) = (x - out, y - out, (width + 2.0 * out).max(0.0), (height + 2.0 * out).max(0.0));
    let radius = radius.map(corner);
    let radius_y = radius_y.map(|r| r.map(corner));
    let color = o.color.unwrap_or(Outline::RING);
    if !o.style.is_solid() {
        let (border, styles) = (Sides::uniform(o.width), [o.style; 4]);
        return Paint::Border(PaintBorder { x, y, width, height, radius, radius_y, border, styles, colors: [color; 4] });
    }
    Paint::Rect(PaintRect {
        x,
        y,
        width,
        height,
        background: None,
        radius,
        radius_y,
        border: Sides::uniform(o.width),
        border_color: Some(color),
    })
}

/// Bake a transform-origin at `(ox, oy)` into a local transform matrix `m`, so
/// the result maps absolute coordinates: `p ↦ M·(p − o) + o`.
fn centre_transform(m: Transform, ox: f32, oy: f32) -> Transform {
    let [a, b, c, d, e, f] = m;
    [
        a,
        b,
        c,
        d,
        e + ox - a * ox - c * oy,
        f + oy - b * ox - d * oy,
    ]
}

/// Lay out `root` into an `avail_w` x `avail_h` viewport, returning paint items
/// and hit regions. Text leaves are sized via `measure`.
pub fn layout(root: &Node, avail_w: f32, avail_h: f32, measure: &mut Measure) -> Layout {
    layout_scrolled(root, avail_w, avail_h, &[], measure)
}

/// Lay out with the shell's current scroll offsets (one per scrollable box, in
/// tree order). A missing entry is 0.
///
/// Builds the whole Taffy tree and lays it all out. A caller laying out frame
/// after frame keeps a [`LayoutState`] instead.
pub fn layout_scrolled(
    root: &Node,
    avail_w: f32,
    avail_h: f32,
    offsets: &[Offset],
    measure: &mut Measure,
) -> Layout {
    LayoutState::new().lay_out(root, avail_w, avail_h, offsets, &mut SizeOnly(measure))
}

/// The Taffy tree kept from one frame to the next, so a frame lays out only
/// what changed (track (g).4 of `docs/07-script.md`).
///
/// Each frame's nodes are matched to the last frame's (see `Kept`), and a node
/// whose style, text, text cap and children are all as they were keeps its
/// Taffy node and Taffy's cache. Rotating a list of 300 rows then dirties the
/// list and its ancestors, and Taffy answers for every row from its cache.
///
/// Debug builds lay every frame out again from scratch and panic if the two
/// differ in anything, paints, regions or metrics, while [`self_checking`].
pub struct LayoutState {
    tree: TaffyTree<TextContent>,
    kept: Option<Kept>,
    /// Taffy nodes found unmatched while building, removed after.
    garbage: Vec<NodeId>,
    /// Each anchored box drawn at a fallback last frame, by its path. See
    /// [`Layout::position_tries`].
    tried: HashMap<Vec<usize>, (u8, Option<String>)>,
    /// `content-visibility: auto`: whether each such box was near the
    /// screen last frame, and the content size each was last drawn at, for
    /// `contain-intrinsic-size: auto`. By path. See [`Layout::contained`].
    shown: HashMap<std::sync::Arc<[usize]>, bool>,
    sizes: HashMap<std::sync::Arc<[usize]>, (f32, f32)>,
    /// The last frame's laid-out tree, kept whole with what it was laid out
    /// from, for a frame that only scrolls (AW-018).
    prepared: Option<Prepared>,
    /// The revision of the tree this call lays out, when the caller keeps
    /// one. See [`LayoutState::lay_out_revision`].
    revision: Option<u64>,
    /// Boxes drawn away from where they were laid out, by path: a keyed row
    /// sliding to its new place. An input of the walk and not of the layout,
    /// so setting it re-places the boxes without laying anything out again.
    /// See [`LayoutState::set_nudges`].
    nudges: std::rc::Rc<HashMap<Vec<usize>, (f32, f32)>>,
    /// What the caller says changed since the revision it names, for the
    /// next layout. See [`LayoutState::lay_out_touched`].
    touched: Option<(u64, Vec<Vec<usize>>)>,
    /// How many subtrees the last layout took whole. See
    /// [`LayoutState::taken_whole`].
    taken_whole: usize,
    /// How long the last frame's paint, hit, metrics, focus, state and
    /// access lists came out, so the next frame's start that long and are
    /// not grown a push at a time.
    lens: [usize; 6],
}

/// A frame's layout short of where the scroll offsets put it: the boxes
/// Taffy placed and what the walk reads off them, with the inputs that
/// decided them. When the next frame's inputs are equal, its layout is the
/// same, and only `collect` runs again.
///
/// Before this, a list of 1,000 rows laid itself out from the top on every
/// frame of a scroll: 16.8 ms a frame in a release build, nearly all of it
/// in rebuilding the Taffy tree and the text geometry nothing had changed.
struct Prepared {
    /// What it was laid out from: the tree's revision when the caller gave
    /// one, and otherwise a copy of the tree to compare with.
    revision: Option<u64>,
    root: Option<Node>,
    vp: (f32, f32),
    shown: HashMap<std::sync::Arc<[usize]>, bool>,
    sizes: HashMap<std::sync::Arc<[usize]>, (f32, f32)>,
    root_id: NodeId,
    built: Built,
    geometry: std::rc::Rc<IdMap<std::sync::Arc<InlineGeometry>>>,
}

static SELF_CHECKS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Turn Rux's own proofs on or off in a debug build: each kept layout laid
/// out again whole, each list built alone built again with the document,
/// each reused row built again from nothing, and the two compared.
///
/// On by default, so Rux's tests prove every frame and every reconcile they
/// drive. The window turns them off unless `RUX_SELF_CHECK` is set: each is
/// the whole document again, and an app's debug build with a list of 1,000
/// rows spent 400 ms a frame scrolling it and 10 s loading it (AW-018).
pub fn set_self_checks(on: bool) {
    SELF_CHECKS.store(on, std::sync::atomic::Ordering::Relaxed);
}

thread_local! {
    static PASSING_OVER: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// Turn off passing over what the clips cut away (see `fold`) on this
/// thread, so a test can lay the same document out both ways and compare
/// what is seen.
#[doc(hidden)]
pub fn set_passing_over(on: bool) {
    PASSING_OVER.with(|p| p.set(on));
}

/// Whether a debug build proves what it kept. Always false in a release
/// build, which proves nothing. See [`set_self_checks`].
pub fn self_checking() -> bool {
    cfg!(debug_assertions) && SELF_CHECKS.load(std::sync::atomic::Ordering::Relaxed)
}

impl Default for LayoutState {
    fn default() -> Self {
        Self::new()
    }
}

impl LayoutState {
    pub fn new() -> Self {
        let mut tree: TaffyTree<TextContent> = TaffyTree::new();
        // Taffy works a percentage `calc()` out itself, once it knows the
        // basis, and asks this what one comes to. See vendor/README.md.
        tree.set_calc_resolver(calc::resolve);
        // Taffy rounds boxes to whole pixels by default, which can shave a
        // fraction off a text box and make paint re-wrap the last word into a
        // line the box has no height for. Keep the exact sizes measure asked for.
        tree.disable_rounding();
        Self {
            tree,
            kept: None,
            garbage: Vec::new(),
            tried: HashMap::new(),
            shown: HashMap::new(),
            sizes: HashMap::new(),
            prepared: None,
            revision: None,
            nudges: Default::default(),
            touched: None,
            taken_whole: 0,
            lens: [0; 6],
        }
    }

    /// Draw the boxes at these paths `(dx, dy)` away from where they were
    /// laid out, in logical px, for every frame after this until it is set
    /// again. The box, what is inside it, its hit region and its metrics all
    /// move together, as a `sticky` box's do; nothing around it reflows.
    /// What the shell uses to slide a keyed row from its old place to its new
    /// one, since only the shell knows where the row was.
    pub fn set_nudges(&mut self, nudges: HashMap<Vec<usize>, (f32, f32)>) {
        self.nudges = std::rc::Rc::new(nudges);
    }

    /// Drop everything kept, so the next frame is laid out whole.
    ///
    /// For when `measure` would now answer differently for the same text, as
    /// it does once a font is registered: Taffy's cache holds the old answers
    /// and has no way to know.
    pub fn forget(&mut self) {
        *self = Self::new();
    }

    /// [`layout_scrolled`], reusing what the last call laid out.
    ///
    /// `measure` must answer the same for the same text, font and width from
    /// one call to the next (see [`LayoutState::forget`]); it is asked again
    /// only about a text that changed in something a size can depend on.
    pub fn layout_scrolled(
        &mut self,
        root: &Node,
        avail_w: f32,
        avail_h: f32,
        offsets: &[Offset],
        measure: &mut Measure,
    ) -> Layout {
        self.lay_out_text(root, avail_w, avail_h, offsets, &mut SizeOnly(measure))
    }

    /// [`LayoutState::layout_scrolled`] with a text engine that can say where
    /// the parts of a sentence land, so a `<text>` with runs and inline boxes
    /// is placed and hit-tested part by part. The shell lays out through this.
    pub fn lay_out_text(
        &mut self,
        root: &Node,
        avail_w: f32,
        avail_h: f32,
        offsets: &[Offset],
        measure: &mut dyn TextMeasure,
    ) -> Layout {
        let out = self.lay_out(root, avail_w, avail_h, offsets, measure);
        #[cfg(debug_assertions)]
        if self_checking() {
            let mut fresh = LayoutState::new();
            fresh.tried = self.tried.clone();
            fresh.shown = self.shown.clone();
            fresh.sizes = self.sizes.clone();
            fresh.nudges = self.nudges.clone();
            let whole = fresh.lay_out(root, avail_w, avail_h, offsets, measure);
            let (kept, whole) = (format!("{out:#?}"), format!("{whole:#?}"));
            if kept != whole {
                let at = kept.lines().zip(whole.lines()).position(|(a, b)| a != b);
                let line = |s: &str| at.and_then(|n| s.lines().nth(n)).unwrap_or("").to_string();
                panic!(
                    "a kept layout differs from a whole one at line {at:?}: kept `{}`, whole `{}`",
                    line(&kept),
                    line(&whole)
                );
            }
        }
        self.tried = out.position_tries.iter().map(|(p, n, a)| (p.clone(), (*n, a.clone()))).collect();
        // **What is shown changes only when a box first comes near**, and
        // then to everything within a window and a half. Kept to the boxes
        // near the screen, it changed on nearly every frame of a scroll, as
        // each next row came within half a window, and each change lays the
        // whole document out again: a list of 2,000 `content-visibility:
        // auto` rows scrolled slower than the same list without it. A box
        // that leaves stays shown until the next change, which is at most
        // about a window of scrolling away. How near is near is the
        // browser's to say in CSS.
        let arrived = out.contained.iter().any(|c| c.near && !self.shown.get(&c.path).copied().unwrap_or(false));
        if arrived || self.shown.is_empty() {
            self.shown = out.contained.iter().map(|c| (c.path.clone(), c.ahead)).collect();
        }
        // A size is remembered while its box is in the document, drawn or not.
        // By a set: asking every box of every size was 4 million comparisons
        // a frame for a list of 2,000 rows.
        let present: std::collections::HashSet<&std::sync::Arc<[usize]>> = out.contained.iter().map(|c| &c.path).collect();
        self.sizes.retain(|p, _| present.contains(p));
        for c in &out.contained {
            if let Some(size) = c.size {
                self.sizes.insert(c.path.clone(), size);
            }
        }
        out
    }

    /// [`LayoutState::lay_out_text`] for a caller that numbers its tree: the
    /// same `revision` promises the same tree, so a frame that only scrolled
    /// is known for one without comparing the trees. The shell lays out
    /// through this, with the revision of the document's `Root`.
    pub fn lay_out_revision(
        &mut self,
        root: &Node,
        revision: u64,
        avail_w: f32,
        avail_h: f32,
        offsets: &[Offset],
        measure: &mut dyn TextMeasure,
    ) -> Layout {
        self.revision = Some(revision);
        let out = self.lay_out_text(root, avail_w, avail_h, offsets, measure);
        self.revision = None;
        out
    }

    /// [`LayoutState::lay_out_revision`] for a caller that also says what it
    /// changed: `touched` is the revision this state last laid out (see
    /// [`LayoutState::laid_out_revision`]) and the paths of the boxes written
    /// since, each with everything inside it. A subtree none of them reaches
    /// is not built again: what it added to the frame is taken from the last
    /// one, and Taffy answers for it from its cache as before.
    ///
    /// Before this, every frame that changed anything converted all 1,462
    /// boxes of the editor screen in `rux-runtime/tests/frame_cost.rs` again,
    /// to find the one the playhead had moved: 8.5 M of the 15 M instructions
    /// its layout took.
    ///
    /// `None`, or a revision this state did not lay out last, lays out
    /// everything as [`LayoutState::lay_out_revision`] does. Debug builds
    /// check every layout against a whole one, as for any kept layout.
    #[allow(clippy::too_many_arguments)]
    pub fn lay_out_touched(
        &mut self,
        root: &Node,
        revision: u64,
        touched: Option<(u64, Vec<Vec<usize>>)>,
        avail_w: f32,
        avail_h: f32,
        offsets: &[Offset],
        measure: &mut dyn TextMeasure,
    ) -> Layout {
        self.touched = touched;
        let out = self.lay_out_revision(root, revision, avail_w, avail_h, offsets, measure);
        self.touched = None;
        out
    }

    /// How many subtrees the last layout that built anything took from the
    /// frame before without building them. For tests and benchmarks.
    pub fn taken_whole(&self) -> usize {
        self.taken_whole
    }

    /// The revision the last layout laid out, when its caller gave one: what
    /// [`LayoutState::lay_out_touched`] asks what changed since.
    pub fn laid_out_revision(&self) -> Option<u64> {
        self.prepared.as_ref().and_then(|p| p.revision)
    }

    /// One frame: laid out again while a box whose contents were skipped
    /// turns out to be on screen, which happens when it scrolls in faster
    /// than the margin around the screen can see it coming, and on the
    /// first frame, when nothing is known. Three passes at most; a box near
    /// the screen but not on it waits for the next frame.
    fn lay_out(
        &mut self,
        root: &Node,
        avail_w: f32,
        avail_h: f32,
        offsets: &[Offset],
        measure: &mut dyn TextMeasure,
    ) -> Layout {
        // Last frame's answers, put back untouched: the caller keeps them
        // until it has compared this layout with a whole one.
        let before = std::mem::take(&mut self.shown);
        let mut again: Option<HashMap<std::sync::Arc<[usize]>, bool>> = None;
        let mut pass = 0;
        loop {
            let out = self.lay_out_pass(root, avail_w, avail_h, offsets, measure, again.as_ref().unwrap_or(&before));
            pass += 1;
            if pass == 3 || !out.contained.iter().any(|c| c.skipped && c.on_screen) {
                self.shown = before;
                return out;
            }
            let next = again.get_or_insert_with(|| before.clone());
            for c in &out.contained {
                next.insert(c.path.clone(), c.ahead);
            }
        }
    }

    fn lay_out_pass(
        &mut self,
        root: &Node,
        avail_w: f32,
        avail_h: f32,
        offsets: &[Offset],
        measure: &mut dyn TextMeasure,
        shown: &HashMap<std::sync::Arc<[usize]>, bool>,
    ) -> Layout {
        let vp = (avail_w, avail_h);
        // A frame that only scrolled lays out nothing: every box is where it
        // was, and only the walk below, which applies the offsets, is redone.
        // The same tree is known by its revision when the caller numbers it,
        // and otherwise by comparing it with the last one.
        let same = self.prepared.as_ref().is_some_and(|p| {
            p.vp == vp
                && p.shown == *shown
                && p.sizes == self.sizes
                && match (self.revision, p.revision) {
                    (Some(now), Some(then)) => now == then,
                    _ => p.root.as_ref() == Some(root),
                }
        });
        match self.prepared.as_mut() {
            // Found the same by comparing, and numbered now: the number is
            // enough from here on.
            Some(p) if same && self.revision.is_some() && p.revision != self.revision => {
                (p.revision, p.root) = (self.revision, None);
            }
            Some(_) if same => {}
            _ => {
                let prev = self.prepared.take();
                let prepared = self.prepare(root, vp, measure, shown, prev);
                self.prepared = Some(prepared);
            }
        }
        let Prepared { root_id, built, geometry, .. } = self.prepared.as_ref().expect("prepared above");
        let (root_id, tree, tried_before) = (*root_id, &self.tree, &self.tried);
        let tried_before = std::rc::Rc::new(tried_before.clone());
        let lens = self.lens;
        let walk_once = |known: Option<HashMap<String, AnchorBox>>, dry: bool| {
            let mut out = Layout {
                paints: Vec::with_capacity(lens[0]),
                hits: Vec::with_capacity(lens[1]),
                metrics: Vec::with_capacity(lens[2]),
                focusables: Vec::with_capacity(lens[3]),
                states: Vec::with_capacity(lens[4]),
                access: Vec::with_capacity(lens[5]),
                ..Layout::default()
            };
            let mut walk = Walk {
                scrolls: vec![None; built.scroll_ids.len()],
                known,
                dry,
                tried_before: std::rc::Rc::clone(&tried_before),
                inline: std::rc::Rc::clone(geometry),
                nudges: std::rc::Rc::clone(&self.nudges),
                ..Walk::default()
            };
            // The root is the outermost stacking context. This one only holds
            // its place: the root makes its own, as every context does.
            let mut outer = Stacking::new(&out, 0);
            collect(
                tree, root_id, 0.0, 0.0, built, offsets, vp,
                // The root is held by the window.
                (0.0, 0.0, vp.0, vp.1),
                None, None, 1.0, true, &mut out, &mut walk, &mut outer,
            );
            debug_assert!(outer.pending.is_empty() && walk.clips.is_empty());
            (out, walk)
        };
        // Anything anchored is drawn by a second walk, against where the
        // first one drew its anchors. See `Anchoring`.
        let anchored = !built.anchoring.boxes.is_empty();
        let (mut out, mut walk) = walk_once(None, anchored);
        if anchored {
            (out, walk) = walk_once(Some(std::mem::take(&mut walk.seen)), false);
            walk.misses.sort();
            walk.misses.dedup();
            out.anchor_misses = std::mem::take(&mut walk.misses);
            walk.tried.sort();
            out.position_tries = std::mem::take(&mut walk.tried);
        }
        out.contained = std::mem::take(&mut walk.contained);
        out.scrolls = walk.scrolls.into_iter().flatten().collect();
        debug_assert!(out.scrolls.iter().enumerate().all(|(i, s)| s.id == i), "every numbered scroller is drawn");
        // Painting order is not reading order. Tab and assistive technology
        // follow the document, whatever is drawn over what.
        out.focusables = in_order(std::mem::take(&mut out.focusables), &walk.focus_seq);
        out.access = in_order(std::mem::take(&mut out.access), &walk.access_seq);
        self.lens = [out.paints.len(), out.hits.len(), out.metrics.len(), out.focusables.len(), out.states.len(), out.access.len()];
        out
    }

    /// Everything a frame's layout is but the walk that places it on the
    /// screen: the Taffy tree built and laid out, and what the walk reads.
    fn prepare(
        &mut self,
        root: &Node,
        vp: (f32, f32),
        measure: &mut dyn TextMeasure,
        shown: &HashMap<std::sync::Arc<[usize]>, bool>,
        prev: Option<Prepared>,
    ) -> Prepared {
        let (avail_w, avail_h) = vp;
        // Last frame's lists, for the subtrees nothing touched, when the
        // caller said what it touched since that frame and nothing kept
        // elsewhere could have moved with it.
        let touched = self.touched.take();
        let mut lists: Option<Lists> = None;
        let mut caps: IdMap<f32> = IdMap::default();
        if let (Some(prev), Some((since, _))) = (prev, touched.as_ref()) {
            let b = &prev.built;
            let alike = prev.revision == Some(*since)
                && prev.vp == vp
                && b.contained.is_empty()
                && b.anchoring.boxes.is_empty()
                && b.anchoring.names.is_empty()
                && b.rules.is_empty()
                && shown.is_empty()
                && self.sizes.is_empty()
                && self.kept.is_some();
            if alike {
                let b = prev.built;
                caps = b.caps;
                lists = Some(Lists {
                    taken: 0,
                    paint: Given::new(b.paint),
                    handlers: Given::new(b.handlers),
                    models: Given::new(b.models),
                    focus_labels: Given::new(b.focus_labels),
                    hidden: Given::new(b.hidden),
                    opacities: Given::new(b.opacities),
                    scrolls: Given::new(b.scroll_facts),
                    transforms: Given::new(b.transforms),
                    states: Given::new(b.states),
                    access: Given::new(b.access),
                    paths: Given::new(b.paths),
                    stickies: Given::new(b.stickies),
                    snaps: Given::new(b.snaps),
                    stacks: Given::new(b.stacks),
                });
            }
        }
        let touch = match (&lists, &touched) {
            (Some(_), Some((_, paths))) if paths.iter().all(|p| !p.is_empty()) => {
                if paths.is_empty() {
                    Touch::Nothing
                } else {
                    Touch::Inside(paths.iter().map(Vec::as_slice).collect())
                }
            }
            _ => Touch::All,
        };
        let mut skipping = Skipping { shown, sizes: &self.sizes, intrinsic: IdMap::default(), boxes: Vec::new() };
        let tree = &mut self.tree;
        let mut paint = Vec::new();
        let mut handlers = Vec::new();
        let mut models = Vec::new();
        let mut focus_labels = Vec::new();
        let mut hidden = Vec::new();
        let mut opacities = Vec::new();
        let mut scrolls = Vec::new();
        let mut transforms = Vec::new();
        let mut states = Vec::new();
        let mut access = Vec::new();
        let mut paths = Vec::new();
        let mut stickies: Vec<(NodeId, [Option<f32>; 4])> = Vec::new();
        let mut snaps: Vec<(NodeId, SnapArea)> = Vec::new();
        let mut multicols: Vec<(NodeId, Columns)> = Vec::new();
        let mut hoisted: Vec<(NodeId, Lift)> = Vec::new();
        let mut hoisted_clips: IdMap<Vec<NodeId>> = IdMap::default();
        let mut stacks: Vec<(NodeId, Stack)> = Vec::new();
        let mut anchoring = Anchoring::default();
        let (root_id, kept) = build(
            tree,
            root,
            &mut paint,
            &mut handlers,
            &mut models,
            &mut focus_labels,
            &mut hidden,
            &mut opacities,
            &mut scrolls,
            &mut transforms,
            &mut states,
            &mut access,
            &[], // the root's own path is empty
            &mut paths,
            vp,
            // The root is forced to the viewport, so that is the widest anything
            // can be.
            Some(avail_w),
            &mut caps,
            None, // the root is not inside any row
            &mut stickies,
            &mut snaps,
            &mut multicols,
            &mut hoisted,
            &mut hoisted_clips,
            &mut stacks,
            &mut anchoring,
            &mut skipping,
            self.kept.take(),
            Some(vp),
            Owners::default(),
            &mut self.garbage,
            &mut lists,
            touch,
            [0; 14],
            [0; 14],
        );
        self.taken_whole = lists.map_or(0, |l| l.taken);
        debug_assert!(hoisted.is_empty(), "the root takes every out-of-flow box");
        self.kept = Some(kept);
        // What nothing matched. `bury` lists a subtree from its top down, and
        // removing a node unhooks its children, so a node's parent here is always
        // still in the tree: one this frame kept, whose layout has to be redone
        // without it. Taffy's `remove` marks that parent dirty itself (0.14 on;
        // 0.7 did not, and this loop did it by hand).
        for id in self.garbage.drain(..) {
            tree.remove(id).expect("taffy remove");
        }

        // An absolutely positioned box with no insets sits at its **static**
        // position in CSS: where it would have been in normal flow. taffy has no
        // such concept and puts it at the parent's content-box origin instead, so
        // such a box jumped to the top-left of its parent. That is what made a
        // departing page fly up over the nav bar, and it is why a route transition
        // needed a wrapper box to look right at all.
        //
        // So it is laid out twice. The first pass leaves it in the flow, which is
        // what discovers where it would have been; the second pins it there and
        // takes it out. The cost is one extra layout, and only when such a box
        // exists at all, which is normally never and during a swap is brief.
        //
        // **Only one out-of-flow sibling goes back in the flow at a time**, which
        // is the whole reason for the `rounds` below. Putting them all back at once
        // measures each one against the others, and a box that holds no space
        // cannot push its sibling down: two of them landed a whole box apart
        // instead of on top of one another. Seen in `examples/chart.rux`, where a
        // filled band and the line over it are two absolutely positioned paths over
        // the same points, and the line was drawn a band's height below the band,
        // outside the frame entirely.
        //
        // Siblings are the only ones that interfere, so the number of passes is the
        // most no-inset absolute children any single parent has: one in almost
        // every document, two for a chart, and never the total.
        let mut statics: Vec<(NodeId, NodeId)> = Vec::new();
        collect_statics(&tree, root_id, &mut statics);
        // Each one's index among its own parent's statics, which is the pass it
        // gets to be in the flow for.
        let mut rounds: Vec<usize> = Vec::with_capacity(statics.len());
        {
            let mut seen: HashMap<NodeId, usize> = HashMap::new();
            for (parent, _) in &statics {
                let n = seen.entry(*parent).or_insert(0);
                rounds.push(*n);
                *n += 1;
            }
        }
        let passes = rounds.iter().copied().max().map_or(0, |m| m + 1);

        // Taffy 0.14 on hands a leaf its whole layout input; `compute_leaf_layout`
        // is the leaf sizing it did before, around the text's own size below.
        let mut measure_fn = |inputs: taffy::LayoutInput,
                              id: NodeId,
                              ctx: Option<&mut TextContent>,
                              style: &taffy::Style| {
            taffy::compute_leaf_layout(inputs, style, calc::resolve, |known: Size<Option<f32>>, available: Size<AvailableSpace>| {
                if let (Some(w), Some(h)) = (known.width, known.height) {
                    return Size { width: w, height: h };
                }
                // A box whose contents were skipped is the size given for them.
                if let Some(&(w, h)) = skipping.intrinsic.get(&id) {
                    return Size { width: known.width.unwrap_or(w), height: known.height.unwrap_or(h) };
                }
                match ctx {
                    Some(tc) => {
                        // Wrap to a definite width; otherwise (content sizing) let
                        // the text take its natural single-line width.
                        //
                        // From `available`, never `known`: when a width is known
                        // taffy hands it over as the *border* box, and the
                        // available width is that less the padding and border.
                        // Wrapping at the known width measured text as if its
                        // `padding-left` were room for it, so a flex row whose
                        // text was shrunk to its min-content took the height of
                        // one line and drew the second over the next row
                        // (Tracer's AW-035).
                        let max = match available.width {
                            AvailableSpace::Definite(w) => Some(w),
                            // Min-content is the narrowest the box can be without
                            // its content spilling, which for text is the longest
                            // unbreakable word. Wrapping at zero asks exactly that.
                            // Answering it with the single-line width (which is
                            // what "no constraint" means here) told taffy the box
                            // could never be narrower than one long line.
                            AvailableSpace::MinContent => Some(0.0),
                            AvailableSpace::MaxContent => None,
                        };
                        // Never measure at a width this box can never have. Taffy
                        // sizes a capped box from its *un*capped content, clamps
                        // the width afterwards, and does not revisit the height, so
                        // a `max-width` card was measured as one long line and
                        // drawn as three. Wrapping at the cap up front is what
                        // makes the measured height the height that gets drawn.
                        let cap = caps.get(&id).copied();
                        let max = match (max, cap) {
                            (Some(m), Some(c)) => Some(m.min(c)),
                            (None, Some(c)) => Some(c),
                            (m, None) => m,
                        };
                        let (w, h) = measure.measure(tc, max);
                        Size {
                            width: known.width.unwrap_or(w),
                            height: known.height.unwrap_or(h),
                        }
                    }
                    None => Size {
                        width: 0.0,
                        height: 0.0,
                    },
                }
            })
        };

        let space = Size {
            width: AvailableSpace::Definite(avail_w),
            height: AvailableSpace::Definite(avail_h),
        };
        tree.compute_layout_with_measure(root_id, space, &mut measure_fn)
            .expect("compute layout");

        if !statics.is_empty() {
            // One pass per round. In round `k` the k-th static child of every
            // parent is in the flow and all the others are out of it, which is
            // exactly the arrangement its static position is defined against.
            let mut found: Vec<(f32, f32)> = vec![(0.0, 0.0); statics.len()];
            for round in 0..passes {
                for (i, (_, id)) in statics.iter().enumerate() {
                    let mut st = tree.style(*id).expect("style").clone();
                    st.position = if rounds[i] == round {
                        taffy::Position::Relative
                    } else {
                        taffy::Position::Absolute
                    };
                    tree.set_style(*id, st).expect("one of them back in the flow");
                }
                tree.compute_layout_with_measure(root_id, space, &mut measure_fn)
                    .expect("discover the static positions");
                for (i, (_, id)) in statics.iter().enumerate() {
                    if rounds[i] == round {
                        let here = tree.layout(*id).expect("layout").location;
                        found[i] = (here.x, here.y);
                    }
                }
            }
            for (i, (_, id)) in statics.iter().enumerate() {
                let mut st = tree.style(*id).expect("style").clone();
                st.position = taffy::Position::Absolute;
                st.inset.left = length(found[i].0);
                st.inset.top = length(found[i].1);
                tree.set_style(*id, st).expect("pinned where it stood");
            }
            tree.compute_layout_with_measure(root_id, space, &mut measure_fn)
                .expect("compute layout again");
        }

        // Multi-column boxes, in two more passes: the first lays each one's
        // children out a column wide, the second pins each in its column,
        // as taffy has no columns of its own. See `Columns`.
        let mut rules: IdMap<(ColumnRule, Vec<f32>, f32, f32)> = IdMap::default();
        if !multicols.is_empty() {
            let in_flow = |tree: &TaffyTree<TextContent>, id: NodeId| -> Vec<NodeId> {
                tree.children(id)
                    .expect("children")
                    .into_iter()
                    .filter(|c| tree.style(*c).expect("style").position != taffy::Position::Absolute)
                    .collect()
            };
            let mut plans = Vec::with_capacity(multicols.len());
            for (id, cols) in &multicols {
                let l = *tree.layout(*id).expect("layout");
                let inner = l.size.width - l.padding.left - l.padding.right - l.border.left - l.border.right;
                let (n, width) = cols.fit(inner);
                let kids = in_flow(tree, *id);
                for kid in &kids {
                    let mut st = tree.style(*kid).expect("style").clone();
                    let m = tree.layout(*kid).expect("layout").margin;
                    st.size.width = match st.size.width.into_raw() {
                        r if r.tag() == taffy::CompactLength::PERCENT_TAG => length(r.value() * width),
                        r if r.is_auto() => length((width - m.left - m.right).max(0.0)),
                        _ => st.size.width,
                    };
                    tree.set_style(*kid, st).expect("a column wide");
                }
                plans.push((*id, *cols, n, width, kids));
            }
            tree.compute_layout_with_measure(root_id, space, &mut measure_fn)
                .expect("lay out the columns' children");
            for (id, cols, n, width, kids) in &plans {
                let l = *tree.layout(*id).expect("layout");
                let heights: Vec<f32> = kids
                    .iter()
                    .map(|k| {
                        let kl = tree.layout(*k).expect("layout");
                        kl.size.height + kl.margin.top + kl.margin.bottom
                    })
                    .collect();
                let own = tree.style(*id).expect("style").clone();
                let inner_h = l.size.height - l.padding.top - l.padding.bottom - l.border.top - l.border.bottom;
                let fill = (cols.fill_auto && !own.size.height.is_auto()).then_some(inner_h);
                let (at, tops) = column_spread(&heights, *n, fill);
                let mut y = vec![0.0f32; tops.len()];
                for (i, kid) in kids.iter().enumerate() {
                    let c = at[i] as usize;
                    let mut st = tree.style(*kid).expect("style").clone();
                    st.position = taffy::Position::Absolute;
                    st.inset.left = length(l.padding.left + c as f32 * (width + cols.gap));
                    st.inset.top = length(l.padding.top + y[c]);
                    st.inset.right = auto();
                    st.inset.bottom = auto();
                    tree.set_style(*kid, st).expect("pinned in its column");
                    y[c] += heights[i];
                }
                let tallest = tops.iter().copied().fold(0.0, f32::max);
                if own.size.height.is_auto() {
                    let mut st = own;
                    let frame = l.padding.top + l.padding.bottom + l.border.top + l.border.bottom;
                    st.size.height = length(if st.box_sizing == taffy::BoxSizing::BorderBox { tallest + frame } else { tallest });
                    tree.set_style(*id, st).expect("as tall as its tallest column");
                }
                if let Some(rule) = cols.rule.filter(|r| r.width > 0.0 && r.style != BorderStyle::None) {
                    // Down the middle of each gap between two columns in use.
                    let xs = (1..tops.len())
                        .map(|c| l.border.left + l.padding.left + c as f32 * (width + cols.gap) - cols.gap / 2.0)
                        .collect();
                    rules.insert(*id, (rule, xs, l.border.top + l.padding.top, tallest.max(if fill.is_some() { inner_h } else { 0.0 })));
                }
            }
            tree.compute_layout_with_measure(root_id, space, &mut measure_fn)
                .expect("lay out the columns");
        }

        // `anchor-size()`, and an axis with both insets on one anchor: sizes
        // only the anchor's own layout can answer, given once it has one.
        let mut sized = false;
        for (id, a) in &anchoring.boxes {
            for vertical in [false, true] {
                let Some(px) = anchored_size(a, vertical, &anchoring, tree, vp) else { continue };
                let mut st = tree.style(*id).expect("style").clone();
                if vertical {
                    st.size.height = length(px);
                } else {
                    st.size.width = length(px);
                }
                tree.set_style(*id, st).expect("sized from its anchor");
                sized = true;
            }
        }
        if sized {
            tree.compute_layout_with_measure(root_id, space, &mut measure_fn)
                .expect("compute layout with anchor sizes");
        }

        let at = index(
            &paint, &handlers, &models, &focus_labels, &hidden, &opacities, &scrolls, &transforms,
            &states, &access, &paths, &stickies, &snaps, &stacks, &anchoring,
        );
        let mut at = at;
        for (i, (id, _)) in skipping.boxes.iter().enumerate() {
            at.entry(*id).or_default().contained = Some(i as u32);
        }
        // Where the parts of each sentence landed, now that each has the width
        // it is drawn at. Its `Text` paint comes just before its `Inline` one.
        let mut geometry: IdMap<std::sync::Arc<InlineGeometry>> = IdMap::default();
        let mut last_text: Option<(NodeId, &TextContent)> = None;
        for (id, kind) in &paint {
            match kind {
                PaintKind::Text(tc) => last_text = Some((*id, tc)),
                PaintKind::Inline(_) => {
                    if let Some((tid, tc)) = last_text.filter(|(tid, _)| tid == id) {
                        let (_, _, width, _) = content_box(tree.layout(tid).expect("layout"));
                        geometry.insert(tid, measure.inline(tc, width));
                    }
                }
                _ => {}
            }
        }
        let scroll_ids = {
            let mut ids = IdMap::default();
            number_scrollers(tree, root_id, &at, &mut ids);
            ids
        };
        let mut built = Built {
            paint,
            handlers,
            models,
            focus_labels,
            transforms,
            opacities,
            states,
            access,
            paths,
            stickies,
            snaps,
            rules,
            contained: skipping.boxes,
            scroll_ids,
            anchoring,
            at,
            folds: IdMap::default(),
            folded: Default::default(),
            hoisted_clips: hoisted_clips.into_iter()
                .map(|(k, v)| (k, v.into_boxed_slice()))
                .collect(),
            hidden,
            scroll_facts: scrolls,
            stacks,
            caps,
        };
        let mut folds = IdMap::default();
        fold(tree, root_id, &built, (false, false), measure, &mut folds);
        built.folds = folds;
        Prepared {
            revision: self.revision,
            root: self.revision.is_none().then(|| root.clone()),
            vp,
            shown: shown.clone(),
            sizes: self.sizes.clone(),
            root_id,
            built,
            // Shared by the walks, of which there are two when anything is anchored.
            geometry: std::rc::Rc::new(geometry),
        }
    }
}

#[cfg(test)]
mod hit_transform_tests {
    use super::*;

    fn region(m: Option<Transform>) -> HitRegion {
        HitRegion {
            transform: m,
            x: 100.0,
            y: 100.0,
            width: 50.0,
            height: 20.0,
            frame: (100.0, 100.0, 50.0, 20.0),
            on_tap: None,
            gestures: Vec::new(),
            cursor: Cursor::default(),
            app_region: AppRegion::None,
            touch_action: TouchAction::default(),
            instance: None,
            seq: 0,
            owners: Owners::default(),
            outside: Vec::new(),
        }
    }

    /// A hit region follows the transform its box is drawn through.
    ///
    /// Silent when wrong: the tap simply lands on whatever else is there, or on
    /// nothing, and the element looks unresponsive rather than misplaced.
    #[test]
    fn a_transformed_region_is_hit_where_it_is_drawn() {
        let plain = region(None);
        assert!(plain.contains(110.0, 110.0), "inside");
        assert!(!plain.contains(210.0, 110.0), "100px to the right is outside");

        // The same box slid 100px right: kurbo order is [a, b, c, d, e, f].
        let slid = region(Some([1.0, 0.0, 0.0, 1.0, 100.0, 0.0]));
        assert!(
            !slid.contains(110.0, 110.0),
            "where it used to be is no longer where it is"
        );
        assert!(slid.contains(210.0, 110.0), "it is hit where it is drawn");
    }

    /// A box scaled to nothing has no area to hit.
    #[test]
    fn a_collapsed_region_cannot_be_hit() {
        let gone = region(Some([0.0, 0.0, 0.0, 0.0, 0.0, 0.0]));
        assert!(!gone.contains(110.0, 110.0));
        assert!(!gone.contains(0.0, 0.0));
    }
}

#[cfg(test)]
mod reveal_tests {
    use super::*;

    /// A 300px-tall scroller holding 900px of content, scrolled to the top.
    fn thread() -> Vec<ScrollRegion> {
        vec![ScrollRegion {
            path: Default::default(),
            transform: None,
            alpha: 1.0,
            id: 0,
            x: 20.0,
            y: 100.0,
            width: 400.0,
            height: 300.0,
            content_width: 400.0,
            content_height: 900.0,
            max: Offset { x: 0.0, y: 600.0 },
            within: None,
            rtl: false,
            contain: (false, false),
            bar: Scrollbar::default(),
            smooth: false,
            snap: None,
        }]
    }

    /// The case the whole function exists for: a row **below the fold** still
    /// belongs to the scroller that holds it.
    ///
    /// Matching on the scroller's visible rectangle instead answers "no
    /// scroller", so the reveal is dropped and a list asked to scroll to its
    /// newest row does nothing at all. That shipped, and only driving a message
    /// list in the window found it: every reveal that worked was of an element
    /// already a nudge away from being visible.
    #[test]
    fn an_element_past_the_bottom_still_has_a_scroller() {
        let scrolls = thread();
        let offsets = vec![Offset { x: 0.0, y: 0.0 }];
        // 880px down the content, which is 580px below the visible bottom edge.
        assert_eq!(containing_scroller(&scrolls, &offsets, 30.0, 980.0), Some(0));
    }

    /// And one above the top, which is the same failure in the other direction:
    /// scrolled down, the rows already read are outside the visible band.
    #[test]
    fn an_element_above_the_top_still_has_a_scroller() {
        // The scroller's own box does not move when its content does, so `y`
        // stays at 100 and the offset is what puts the content above it: the
        // content now runs from -500 to 400.
        let scrolls = thread();
        let offsets = vec![Offset { x: 0.0, y: 600.0 }];
        assert_eq!(containing_scroller(&scrolls, &offsets, 30.0, -450.0), Some(0));
    }

    /// Something genuinely outside is still outside, so the fix did not simply
    /// make every scroller claim everything.
    #[test]
    fn a_box_outside_the_content_belongs_to_no_scroller() {
        let scrolls = thread();
        let offsets = vec![Offset { x: 0.0, y: 0.0 }];
        assert_eq!(
            containing_scroller(&scrolls, &offsets, 30.0, 50.0),
            None,
            "above where the content starts"
        );
        assert_eq!(
            containing_scroller(&scrolls, &offsets, 500.0, 200.0),
            None,
            "off to the side of it"
        );
    }

    /// Nested scrollers: the innermost one is the one whose offset moves the box.
    #[test]
    fn the_innermost_scroller_wins() {
        let mut scrolls = thread();
        scrolls.push(ScrollRegion {
            path: Default::default(),
            transform: None,
            alpha: 1.0,
            id: 1,
            x: 30.0,
            y: 150.0,
            width: 200.0,
            height: 100.0,
            content_width: 200.0,
            content_height: 400.0,
            max: Offset { x: 0.0, y: 300.0 },
            within: Some(0),
            rtl: false,
            contain: (false, false),
            bar: Scrollbar::default(),
            smooth: false,
            snap: None,
        });
        let offsets = vec![Offset { x: 0.0, y: 0.0 }, Offset { x: 0.0, y: 0.0 }];
        assert_eq!(containing_scroller(&scrolls, &offsets, 40.0, 500.0), Some(1));
    }
}

#[cfg(test)]
mod mask_tests {
    use super::{mask, masked_offset, unmasked_offset};

    /// **The caret bug, in arithmetic.** A bullet is three bytes in UTF-8 and a
    /// caret is a byte offset into the *real* text, so reading one as the other
    /// puts the caret a third of the way along. Reported from the phone twice:
    /// six characters typed and the caret sat after two bullets, and "the
    /// longer the value, the further forward it moves, about one character for
    /// every three".
    #[test]
    fn a_caret_maps_from_real_bytes_to_bullets() {
        let value = "abcdef";
        assert_eq!(mask(value).len(), 18, "six bullets, three bytes each");
        // What the caret meant before the mapping existed: byte 6 of an
        // 18-byte string, which the painter reads as two bullets in.
        assert_eq!(6 / super::SECRET_BULLET.len_utf8(), 2, "the reported symptom");
        // And what it means now.
        assert_eq!(masked_offset(value, 6), 18, "the end is the end");
        assert_eq!(masked_offset(value, 3), 9, "and half way is half way");
    }

    /// A tap lands on a bullet and has to come back as an offset in the value.
    #[test]
    fn a_tap_maps_from_bullets_back_to_real_bytes() {
        let value = "abcdef";
        for byte in [0usize, 3, 6] {
            assert_eq!(unmasked_offset(value, masked_offset(value, byte)), byte);
        }
    }

    /// Multi-byte text is where clamping and mapping visibly disagree.
    ///
    /// `é` is two bytes and one bullet, so a caret after it is byte 2 in the
    /// value and byte 3 in the mask. Clamping would have left it at 2, which is
    /// not a boundary in a string of three-byte bullets at all.
    #[test]
    fn a_multibyte_character_is_one_bullet() {
        let value = "é";
        assert_eq!(value.len(), 2);
        assert_eq!(mask(value).chars().count(), 1);
        assert_eq!(masked_offset(value, 2), 3);
        assert_eq!(unmasked_offset(value, 3), 2);
    }
}

#[cfg(test)]
mod touch_action_tests {
    use super::TouchAction;

    /// The axis claim in one table. `scroller_may_take` is asked once, at the
    /// slop crossing, and its answer decides whether a `@drag` ever starts.
    ///
    /// The row that matters most is `Auto` with a vertical gesture: before this
    /// existed, a `@drag` took every finger in every direction, which made a
    /// draggable row inside a scrolling list impossible to scroll past.
    #[test]
    fn scroller_may_take_by_axis() {
        // vertical = true means the gesture's dominant axis is vertical.
        assert!(TouchAction::Auto.scroller_may_take(true));
        assert!(TouchAction::Auto.scroller_may_take(false));

        // The opt-out: the element owns the finger on both axes.
        assert!(!TouchAction::None.scroller_may_take(true));
        assert!(!TouchAction::None.scroller_may_take(false));

        // `pan-x` keeps horizontal scrolling and gives the element vertical.
        assert!(!TouchAction::PanX.scroller_may_take(true));
        assert!(TouchAction::PanX.scroller_may_take(false));

        // `pan-y` is the mirror, and is what a horizontal carousel inside a
        // vertical page would declare if it wanted the page to keep vertical.
        assert!(TouchAction::PanY.scroller_may_take(true));
        assert!(!TouchAction::PanY.scroller_may_take(false));
    }

    /// The default is CSS's `auto`, not "the element wins". A change here is a
    /// change to what every existing document does with a finger.
    #[test]
    fn default_is_auto() {
        assert_eq!(TouchAction::default(), TouchAction::Auto);
    }
}

#[cfg(test)]
mod date_tests {
    use super::*;

    #[test]
    fn a_time_and_a_datetime_are_read_whole_or_not_at_all() {
        assert_eq!(parse_time("09:30"), Some((9, 30)));
        assert_eq!(parse_time("9:30"), Some((9, 30)), "one digit for the hour is taken");
        assert_eq!(parse_time("23:59"), Some((23, 59)));
        for bad in ["24:00", "09:60", "09:3", "09:30:15", "0930", "", "ab:cd", "-1:30"] {
            assert_eq!(parse_time(bad), None, "{bad}");
        }
        assert_eq!(parse_datetime("2026-11-24T09:30"), Some((2026, 11, 24, 9, 30)));
        assert_eq!(parse_datetime("2026-11-24 09:30"), Some((2026, 11, 24, 9, 30)), "a space for the T");
        assert_eq!(parse_datetime("2028-02-29T00:00"), Some((2028, 2, 29, 0, 0)), "a leap day");
        for bad in ["2026-11-24", "2026-02-30T09:30", "2026-11-24T25:00", "2026-11-24T09:30:00", "T09:30"] {
            assert_eq!(parse_datetime(bad), None, "{bad}");
        }
        assert_eq!(format_moment(InputKind::DateTimeLocal, (2026, 11, 4, 9, 5)), "2026-11-04T09:05");
        assert_eq!(format_moment(InputKind::Time, (0, 0, 0, 9, 5)), "09:05");
        assert_eq!(format_moment(InputKind::Date, (2026, 11, 4, 0, 0)), "2026-11-04");
        assert_eq!(parse_moment(InputKind::Time, "7:15"), Some((0, 0, 0, 7, 15)));
        assert!(parse_moment(InputKind::DateTimeLocal, "2026-11-24T08:00") < parse_moment(InputKind::DateTimeLocal, "2026-11-24T09:30"));
        assert_eq!(InputKind::from_type(Some("datetime-local")), InputKind::DateTimeLocal);
        assert!(InputKind::Time.typed() && InputKind::Time.picker() && !InputKind::Number.picker());
    }

    /// A day that exists, written as HTML writes one or with the padding
    /// left off; a day that does not is not a date.
    #[test]
    fn a_date_is_a_day_that_exists() {
        assert_eq!(parse_date("2026-09-23"), Some((2026, 9, 23)));
        assert_eq!(parse_date("2026-9-3"), Some((2026, 9, 3)));
        assert_eq!(parse_date("2024-02-29"), Some((2024, 2, 29)), "a leap day");
        for not in ["", "2026", "2026-09", "2025-02-29", "1900-02-29", "2026-13-01", "2026-04-31",
                    "2026-00-10", "26-09-23", "2026-09-23-1", "2026/09/23", "2026-09-2x"] {
            assert_eq!(parse_date(not), None, "{not:?}");
        }
        assert_eq!(format_date((2026, 9, 3)), "2026-09-03");
    }
}

/// Watchlist #41: a debug build's 1 MB main thread holds a `Node` and its
/// `Style` at every level of the recursive build, and five times in two days
/// a new field tipped a fresh project's `rux check` over. Growing either
/// past these needs a reason, and almost always the fix is to box the new
/// field (or a group of rarely used ones), as `clip_path`, `mask`, `anchor`
/// and `field` are.
#[cfg(test)]
mod size_budget_tests {
    #[test]
    fn a_node_and_its_style_stay_inside_their_budget() {
        let style = std::mem::size_of::<crate::Style>();
        let node = std::mem::size_of::<crate::Node>();
        assert!(style <= 744, "Style is {style} bytes: box the new field (watchlist #41)");
        assert!(node <= 1536, "Node is {node} bytes: box the new field (watchlist #41)");
    }
}

#[cfg(test)]
mod transform_tests {
    use crate::TextTransform::*;


    #[test]
    fn a_transform_changes_letters_and_never_where_they_are() {
        assert_eq!(Uppercase.apply("abc déf"), "ABC DÉF");
        assert_eq!(Lowercase.apply("ABC DÉF"), "abc déf");
        assert_eq!(Capitalize.apply("the quick-brown fox's den"), "The Quick-Brown Fox's Den");
        // `ß` has no capital of one letter, so it stays; every byte is kept.
        let s = "straße";
        assert_eq!(Uppercase.apply(s), "STRAßE");
        assert_eq!(Uppercase.apply(s).len(), s.len());
        assert!(matches!(None.apply(s), std::borrow::Cow::Borrowed(_)));
    }
}

#[cfg(test)]
mod ms043_tests {
    use super::*;

    fn scroll_clip() -> Clip {
        // A 300px-tall scroll container at y=100.
        Clip { x: 0.0, y: 100.0, width: 400.0, height: 300.0, radius: Corners::default(), radius_y: None, space: None }
    }

    /// The core invariant the MS-043 fix relies on: when the scroll container's
    /// clip is in d.clips for the hoisted absolute child, `seen_through` +
    /// `cut` removes any hit region that lies below the fold.
    ///
    /// Before the fix, d.clips was empty for the hoisted child, so no cut
    /// happened and the child stole taps from the sibling dock below.
    #[test]
    fn an_absolute_child_scrolled_below_the_fold_is_not_hittable() {
        // The absolute child's layout box is 100px below the scroll container's
        // visible bottom edge (y=400).
        let abs_hit: Rect4 = (0.0, 400.0, 400.0, 100.0);
        let clips = [scroll_clip()];
        let view = seen_through(&clips).expect("clip present");
        assert!(
            cut(abs_hit, view).is_none(),
            "a hit region below the scroll container's clip must be cut to nothing"
        );
    }

    /// A hit region that is still inside the scroll container is kept.
    #[test]
    fn an_absolute_child_inside_the_fold_remains_hittable() {
        let abs_hit: Rect4 = (0.0, 150.0, 400.0, 50.0);
        let clips = [scroll_clip()];
        let view = seen_through(&clips).expect("clip present");
        assert!(
            cut(abs_hit, view).is_some(),
            "a hit region inside the scroll container must survive the cut"
        );
    }

    /// A sibling (dock) that has no scroll clip applied to it is unaffected.
    /// seen_through returns None when there are no clips, so no cutting runs.
    #[test]
    fn a_sibling_with_no_scroll_clip_is_hittable() {
        let clips: &[Clip] = &[];
        assert!(
            seen_through(clips).is_none(),
            "no clips on the sibling means seen_through returns None — no cut"
        );
    }
}

#[cfg(test)]
mod untransformed_tests {
    use super::*;

    /// A seek bar on a page scaled to half about `(100, 0)`: a tap on the
    /// middle of the drawn bar is the middle of the laid out one.
    #[test]
    fn a_point_on_a_scaled_box_is_in_its_own_pixels() {
        let half = Some([0.5, 0.0, 0.0, 0.5, 50.0, 0.0]);
        // Laid out from x 300 to 500, so drawn from 200 to 300.
        assert_eq!(untransformed(half, 250.0, 10.0), (400.0, 20.0));
        assert_eq!(untransformed(None, 250.0, 10.0), (250.0, 10.0));
        assert_eq!(untransformed(Some([0.0; 6]), 250.0, 10.0), (250.0, 10.0));
    }
}
