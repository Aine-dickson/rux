//! What a handler reads besides its component: the `r-for` rows and the
//! `<boundary>` it was written in.
//!
//! A handler runs long after the build that could see its row. It used to
//! carry the row's values in its text, as `let it = {...};` in front of the
//! code, so a row whose values moved had to be built again for its handlers
//! alone. Now every handler of a row holds the row's one [`RowScope`], and a
//! kept row gives that its new values.

use std::cell::RefCell;
use std::rc::Rc;

use rux_layout::{Handler, Scope};
use rux_reactive::Value;

use super::Locals;

/// One `r-for` row, or the inside of one `<boundary>`, within the ones
/// around it in the same component.
pub(crate) struct RowScope {
    /// The names it adds, with their values now.
    names: RefCell<Locals>,
    /// Its loop variable and where that is in its list (`items[2]`), for a
    /// control that writes back to it. See [`super::ROW_PLACE`].
    place: RefCell<Option<(String, String)>>,
    /// The row's `r-key`. A row without one is known by its values.
    key: Option<String>,
    /// The `<boundary>` whose `<fallback>` this is, which `retry()` is for.
    fallback_of: Option<String>,
    /// The `<boundary>` whose children this is, which a failure here fails.
    caught_by: Option<String>,
    outer: Current,
}

/// The scope code is being built in, `None` where nothing is around it in
/// its component.
pub(crate) type Current = Option<Rc<RowScope>>;

thread_local! {
    static CURRENT: RefCell<Current> = const { RefCell::new(None) };
}

pub(crate) fn current() -> Current {
    CURRENT.with(|c| c.borrow().clone())
}

/// Build in `scope` until what this gives back is dropped.
#[must_use]
pub(crate) fn within(scope: Current) -> Within {
    Within(CURRENT.with(|c| c.replace(scope)))
}

pub(crate) struct Within(Current);

impl Drop for Within {
    fn drop(&mut self) {
        CURRENT.with(|c| *c.borrow_mut() = self.0.take());
    }
}

/// The handler written as `src` where the build is now.
pub(crate) fn handler(src: impl Into<Rc<str>>) -> Handler {
    Handler::new(src, current().map(|s| s as Rc<dyn Scope>))
}

impl RowScope {
    /// A row in the current scope.
    pub fn row(key: Option<String>, names: Locals, place: Option<(String, String)>) -> Rc<Self> {
        Rc::new(Self { names: names.into(), place: place.into(), key, fallback_of: None, caught_by: None, outer: current() })
    }

    /// The children of the `<boundary>` `key`, in the current scope.
    pub fn children_of(key: &str) -> Rc<Self> {
        Rc::new(Self { caught_by: Some(key.to_string()), ..Self::plain(Vec::new()) })
    }

    /// The `<fallback>` of the `<boundary>` `key`, in the current scope.
    pub fn fallback_of(key: &str, names: Locals) -> Rc<Self> {
        Rc::new(Self { fallback_of: Some(key.to_string()), ..Self::plain(names) })
    }

    fn plain(names: Locals) -> Self {
        Self {
            names: names.into(),
            place: RefCell::default(),
            key: None,
            fallback_of: None,
            caught_by: None,
            outer: current(),
        }
    }

    /// Whether this is in the current scope, and so may be the scope of a row
    /// being built there.
    pub fn is_here(&self) -> bool {
        CURRENT.with(|c| match (&*c.borrow(), &self.outer) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        })
    }

    /// Hold what the row holds now. Every handler of it sees that.
    pub fn give(&self, names: Locals, place: Option<(String, String)>) {
        *self.names.borrow_mut() = names;
        *self.place.borrow_mut() = place;
    }

    /// Hold what `other` holds, a scope made for the same row.
    pub fn give_from(&self, other: &Self) {
        self.give(other.names.borrow().clone(), other.place.borrow().clone());
    }

    /// Itself and what it is in, innermost first.
    fn chain(&self) -> impl Iterator<Item = &RowScope> {
        std::iter::successors(Some(self), |s| s.outer.as_deref())
    }
}

impl Scope for RowScope {
    fn same_row(&self, other: &dyn Scope) -> bool {
        let Some(other) = other.as_any().downcast_ref::<Self>() else { return false };
        let (mut a, mut b) = (self.chain(), other.chain());
        loop {
            match (a.next(), b.next()) {
                (None, None) => return true,
                (Some(a), Some(b)) => {
                    let same = a.fallback_of == b.fallback_of
                        && a.caught_by == b.caught_by
                        && a.key == b.key
                        && (a.key.is_some() || *a.names.borrow() == *b.names.borrow());
                    if !same {
                        return false;
                    }
                }
                _ => return false,
            }
        }
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// Outermost first, as the names are given to the code.
impl std::fmt::Debug for RowScope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(outer) = &self.outer {
            write!(f, "{outer:?} > ")?;
        }
        if let Some(key) = &self.caught_by {
            write!(f, "boundary {key:?} ")?;
        }
        if let Some(key) = &self.fallback_of {
            write!(f, "fallback {key:?} ")?;
        }
        write!(f, "{:?}", self.names.borrow())?;
        match &*self.place.borrow() {
            Some((_, place)) => write!(f, " at {place}"),
            None => Ok(()),
        }
    }
}

fn scope_of(handler: &Handler) -> Option<&RowScope> {
    handler.scope()?.as_any().downcast_ref()
}

/// The loop variables `handler` is in the scope of, with their values now,
/// the innermost row's last.
pub fn handler_names(handler: &Handler) -> Vec<(String, Value)> {
    let Some(scope) = scope_of(handler) else { return Vec::new() };
    let layers: Vec<&RowScope> = scope.chain().collect();
    layers.iter().rev().flat_map(|s| s.names.borrow().clone()).collect()
}

/// Whether `handler` is in the scope of any loop variable.
pub fn handler_in_row(handler: &Handler) -> bool {
    scope_of(handler).is_some_and(|s| s.chain().any(|s| !s.names.borrow().is_empty()))
}

/// The `<boundary>` a `<fallback>`'s handler sits in, which its `retry()` is
/// for: the innermost when fallbacks nest. `None` in no fallback.
pub fn boundary_of_handler(handler: &Handler) -> Option<String> {
    scope_of(handler)?.chain().find_map(|s| s.fallback_of.clone())
}

/// The `<boundary>` whose children a handler was written in, the innermost: a
/// failure of the handler fails it. `None` for a handler outside every one.
pub fn catcher_of_handler(handler: &Handler) -> Option<String> {
    scope_of(handler)?.chain().find_map(|s| s.caught_by.clone())
}

/// Around a loop variable in a handler Rux wrote, for the variable's place in
/// its list, which is put there when the handler runs. No script has one.
const PLACE: char = '\u{2}';

/// `model` as a handler Rux writes names it: through the place of the loop
/// variable it starts with, wherever that is by then. See
/// [`super::model_target`], which says it for now.
pub(crate) fn live_target(model: &str) -> String {
    let model = model.trim();
    let root_len = model.find(['.', '[']).unwrap_or(model.len());
    let root = &model[..root_len];
    let placed = current().is_some_and(|s| s.chain().any(|s| s.place.borrow().as_ref().is_some_and(|(v, _)| v == root)));
    if placed { format!("{PLACE}{root}{PLACE}{}", &model[root_len..]) } else { model.to_string() }
}

/// The code of `handler` as it is to run now.
pub fn handler_code(handler: &Handler) -> std::borrow::Cow<'_, str> {
    let src = handler.src();
    let Some(scope) = scope_of(handler).filter(|_| src.contains(PLACE)) else { return src.into() };
    let mut out = String::with_capacity(src.len());
    for (i, part) in src.split(PLACE).enumerate() {
        // Every second part is between two marks.
        let place = (i % 2 == 1)
            .then(|| scope.chain().find_map(|s| s.place.borrow().as_ref().filter(|(v, _)| v == part).map(|(_, p)| p.clone())))
            .flatten();
        out.push_str(place.as_deref().unwrap_or(part));
    }
    out.into()
}
