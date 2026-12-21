//! The interpreter's values.
//!
//! Arrays, maps and records are values, as the language says ("Values move by
//! copy"): each is shared behind an [`Rc`] and copied the first time it is
//! written while shared, so `let b = a` costs nothing until `b` changes.
//!
//! A map keeps its keys sorted, which is the order the fork gave them and the
//! order `keys(m)`, a `:style` map and a displayed map have always had.
//!
//! A record keeps its fields in slots, in the order its type declares them,
//! with a [`Shape`] saying which name is in which slot (step 10, track (c)).
//! That is the order it is shown and walked in. An optional field never
//! given holds `none`, and is left out where the record is shown or walked,
//! as JavaScript's `JSON.stringify` leaves out `undefined`.

use std::collections::BTreeMap;
use std::rc::Rc;

use rux_ir::ir;
pub use rux_ir::shape::Shape;
use rux_reactive::Value;

use crate::validate::Checkable;
use crate::ElementHandle;

#[derive(Clone, Debug)]
pub enum V {
    None,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(Rc<str>),
    Array(Rc<Vec<V>>),
    Map(Rc<BTreeMap<String, V>>),
    /// A record: its shape and its fields' values, in slots.
    Rec(Rc<Record>),
    /// `a..b` or `a..=b` kept as a value, end exclusive.
    Range(i64, i64),
    Fn(Rc<Closure>),
    Element(Rc<ElementHandle>),
    /// A native resource, held for Rust: step 8 of `docs/archive/language-build-log.md`.
    Native(Rc<rux_native::Handle>),
}

/// A record's shape and the values in its slots, behind one `Rc`, so the
/// shape's pointer sits beside the slots' own.
#[derive(Clone, Debug)]
pub struct Record {
    pub shape: Rc<Shape>,
    pub vals: Box<[V]>,
}

impl Record {
    /// The value of field `name`: `None` when the shape has no such field.
    #[inline]
    pub fn get(&self, name: &str) -> Option<&V> {
        self.shape.slot(name).map(|i| &self.vals[i])
    }

    /// Whether slot `i` is shown and walked: every field but an optional
    /// one holding `none`.
    #[inline]
    pub fn shows(&self, i: usize) -> bool {
        !(matches!(self.vals[i], V::None) && self.shape.optional(i))
    }

    /// The fields shown and walked, in slot order.
    pub fn entries(&self) -> impl Iterator<Item = (&str, &V)> {
        self.shape
            .names()
            .iter()
            .zip(self.vals.iter())
            .enumerate()
            .filter(|(i, _)| self.shows(*i))
            .map(|(_, (k, v))| (&**k, v))
    }

    /// Whether `name` is one of the fields shown: what `in` asks.
    pub fn has(&self, name: &str) -> bool {
        self.shape.slot(name).is_some_and(|i| self.shows(i))
    }
}

/// A closure value: its code and what it captured, by value.
#[derive(Debug)]
pub struct Closure {
    pub code: Rc<ir::Closure>,
    pub captured: Vec<V>,
    /// Its body compiled, when a build compiled it (step 9 of
    /// `docs/archive/language-build-log.md`): found once, when the closure is made, so a call
    /// looks nothing up.
    pub compiled: Option<Compiled>,
}

/// A compiled closure body: how many locals its frame has, whether it runs
/// in one, and the body.
pub type Compiled = (u32, bool, crate::aot::ClosureBody);

impl V {
    /// About how many bytes this value holds, counting what several places
    /// share once, and giving up as soon as it is past `stop_at` (the answer
    /// is then only known to be more). Walked with a stack of its own, since a
    /// value can nest as deep as a loop made it.
    pub(crate) fn estimate_bytes(&self, stop_at: usize) -> usize {
        const ENTRY: usize = 32;
        let mut seen = std::collections::HashSet::new();
        let mut stack: Vec<&V> = vec![self];
        let mut total = 0usize;
        while let Some(v) = stack.pop() {
            if total > stop_at {
                break;
            }
            match v {
                V::Str(s) => {
                    if seen.insert(Rc::as_ptr(s) as *const u8 as usize) {
                        total += s.len() + 16;
                    }
                }
                V::Array(a) => {
                    if seen.insert(Rc::as_ptr(a) as *const u8 as usize) {
                        total += 24 + a.len() * ENTRY;
                        stack.extend(a.iter());
                    }
                }
                V::Map(m) => {
                    if seen.insert(Rc::as_ptr(m) as *const u8 as usize) {
                        total += 48;
                        for (k, x) in m.iter() {
                            total += k.len() + ENTRY;
                            stack.push(x);
                        }
                    }
                }
                V::Rec(r) => {
                    if seen.insert(Rc::as_ptr(r) as *const u8 as usize) {
                        total += 24 + r.vals.len() * ENTRY;
                        stack.extend(r.vals.iter());
                    }
                }
                V::Fn(c) => {
                    if seen.insert(Rc::as_ptr(c) as *const u8 as usize) {
                        total += 64;
                        stack.extend(c.captured.iter());
                    }
                }
                V::Element(_) | V::Native(_) => total += 64,
                V::None | V::Bool(_) | V::Int(_) | V::Float(_) | V::Range(..) => total += 16,
            }
        }
        total
    }
}

impl V {
    pub fn str(s: impl Into<Rc<str>>) -> V {
        V::Str(s.into())
    }

    pub fn array(items: Vec<V>) -> V {
        V::Array(Rc::new(items))
    }

    /// JavaScript's truthiness, the fork's divergence 5: `false`, zero, `NaN`,
    /// `""` and `none` are false; everything else, an empty array and an empty
    /// map included, is true.
    pub fn truthy(&self) -> bool {
        match self {
            V::None => false,
            V::Bool(b) => *b,
            V::Int(i) => *i != 0,
            V::Float(f) => *f != 0.0 && !f.is_nan(),
            V::Str(s) => !s.is_empty(),
            _ => true,
        }
    }

    /// Either number as an `f64`.
    pub fn number(&self) -> Option<f64> {
        match self {
            V::Int(i) => Some(*i as f64),
            V::Float(f) => Some(*f),
            _ => None,
        }
    }

    /// A whole number, from an `int` or a `float` with nothing after the
    /// point (the fork's divergence 6): what an index, a count and a range
    /// take.
    pub fn whole(&self) -> Option<i64> {
        match self {
            V::Int(i) => Some(*i),
            V::Float(f) if f.is_finite() && f.fract() == 0.0 && f.abs() < 9.007_199_254_740_992e15 => Some(*f as i64),
            _ => None,
        }
    }

    /// How the value is shown as text: in `{{ }}`, in `+` with a string, in
    /// a backtick string and by `print`. One rule, [`Value::to_display`]'s.
    pub fn display(&self) -> String {
        match self {
            V::Str(s) => s.to_string(),
            V::Int(i) => i.to_string(),
            V::Float(f) => Value::Number(*f).to_display(),
            V::Bool(b) => b.to_string(),
            V::None => String::new(),
            _ => self.to_value().to_display(),
        }
    }

    /// [`V::display`] written onto the end of `out`, for a backtick string,
    /// which then makes no text of its own for each part.
    pub fn display_into(&self, out: &mut String) {
        use std::fmt::Write as _;
        match self {
            V::Str(s) => out.push_str(s),
            V::Int(i) => {
                let _ = write!(out, "{i}");
            }
            V::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            V::None => {}
            other => out.push_str(&other.display()),
        }
    }

    /// The name `type_of` gives, the fork's spelling.
    pub fn type_name(&self) -> &'static str {
        match self {
            V::None => "()",
            V::Bool(_) => "bool",
            V::Int(_) => "i64",
            V::Float(_) => "f64",
            V::Str(_) => "string",
            V::Array(_) => "array",
            // A record is named as a map was, so a failure's words stay.
            V::Map(_) | V::Rec(_) => "map",
            V::Range(..) => "range",
            V::Fn(_) => "Fn",
            V::Element(_) => "Element",
            V::Native(h) => h.type_name(),
        }
    }

    /// The value as the runtime holds it. Both numbers become its one number.
    pub fn to_value(&self) -> Value {
        match self {
            V::None => Value::Null,
            V::Bool(b) => Value::Bool(*b),
            V::Int(i) => Value::Number(*i as f64),
            V::Float(f) => Value::Number(*f),
            V::Str(s) => Value::Text(s.to_string()),
            V::Array(items) => converted::out(items),
            V::Map(m) => Value::Map(m.iter().map(|(k, v)| (k.clone(), v.to_value())).collect()),
            V::Rec(r) => Value::Map(r.entries().map(|(k, v)| (k.to_string(), v.to_value())).collect()),
            V::Range(a, b) => Value::List((*a..*b).map(|i| Value::Number(i as f64)).collect()),
            V::Fn(_) => Value::Text("Fn(<closure>)".to_string()),
            V::Element(e) => Value::Text(format!("Element({})", e.facts.tag)),
            // The runtime's values are text and data: a resource kept in
            // one (a component instance's state) rides along unread and
            // comes back whole (Mava's MS-015). It shows as its type.
            V::Native(h) => Value::Opaque(rux_reactive::Opaque { label: h.type_name().to_string(), held: h.clone() }),
        }
    }

    /// A value from the runtime. Its numbers are all `f64`, and come in as
    /// `float`s, which is what the fork made of them too. Its maps come in as
    /// open records, keeping their order: a record the runtime was handed
    /// comes back in its type's order, and a map in the sorted order it went
    /// out in (a new key makes one a map again).
    pub fn from_value(v: &Value) -> V {
        match v {
            Value::Null => V::None,
            Value::Bool(b) => V::Bool(*b),
            Value::Number(n) => V::Float(*n),
            Value::Text(s) => V::str(s.as_str()),
            Value::Opaque(o) => match Rc::clone(&o.held).downcast::<rux_native::Handle>() {
                Ok(h) => V::Native(h),
                Err(_) => V::str(format!("{o:?}")),
            },
            Value::List(items) => converted::into(items),
            Value::Map(entries) if entries.len() >= converted::MAP_LONG => converted::map(v, entries),
            Value::Map(entries) => V::from_map(entries),
        }
    }

    /// A map's entries from the runtime, converted as [`V::from_value`] does.
    fn from_map(entries: &[(String, Value)]) -> V {
        let shape = Shape::open(entries.iter().map(|(k, _)| k.as_str()));
        // A name twice: a map, the later entry replacing the earlier.
        if entries.iter().enumerate().any(|(i, (k, _))| shape.slot(k) != Some(i)) {
            return V::Map(Rc::new(entries.iter().map(|(k, v)| (k.clone(), V::from_value(v))).collect()));
        }
        let vals = entries.iter().map(|(_, v)| V::from_value(v)).collect();
        V::Rec(Rc::new(Record { shape, vals }))
    }

    /// Field `name` of a map or a record, as a read finds it: `None` where
    /// there is none. An optional field never given is there, holding `none`.
    #[inline]
    pub fn field_of(&self, name: &str) -> Option<&V> {
        match self {
            V::Rec(r) => r.get(name),
            V::Map(m) => m.get(name),
            _ => None,
        }
    }
}

/// `==`: the same value, compared through. The two numbers compare as
/// numbers, as they did in the fork; values of different kinds are unequal.
impl PartialEq for V {
    fn eq(&self, other: &V) -> bool {
        match (self, other) {
            (V::None, V::None) => true,
            (V::Bool(a), V::Bool(b)) => a == b,
            (V::Int(a), V::Int(b)) => a == b,
            (V::Int(_) | V::Float(_), V::Int(_) | V::Float(_)) => self.number() == other.number(),
            (V::Str(a), V::Str(b)) => a == b,
            (V::Array(a), V::Array(b)) => Rc::ptr_eq(a, b) || a == b,
            (V::Map(a), V::Map(b)) => Rc::ptr_eq(a, b) || a == b,
            // By field name, whatever the order: two records with the same
            // fields written in different orders are equal, and a record is
            // equal to a map of the same entries.
            (V::Rec(a), V::Rec(b)) if Rc::ptr_eq(&a.shape, &b.shape) => Rc::ptr_eq(a, b) || a.vals == b.vals,
            (V::Rec(a), V::Rec(b)) => {
                a.entries().count() == b.entries().count() && a.entries().all(|(k, v)| b.has(k) && b.get(k) == Some(v))
            }
            (V::Rec(r), V::Map(m)) | (V::Map(m), V::Rec(r)) => {
                r.entries().count() == m.len() && r.entries().all(|(k, v)| m.get(k) == Some(v))
            }
            (V::Range(a, b), V::Range(c, d)) => a == c && b == d,
            (V::Fn(a), V::Fn(b)) => Rc::ptr_eq(a, b),
            (V::Element(a), V::Element(b)) => a.facts.path == b.facts.path,
            (V::Native(a), V::Native(b)) => a.same(b),
            _ => false,
        }
    }
}

impl Checkable for V {
    fn is_null(&self) -> bool {
        matches!(self, V::None)
    }
    fn as_number(&self) -> Option<f64> {
        self.number()
    }
    fn as_bool(&self) -> Option<bool> {
        match self {
            V::Bool(b) => Some(*b),
            _ => None,
        }
    }
    fn is_function(&self) -> bool {
        matches!(self, V::Fn(_))
    }
    fn with_text(&self, f: &mut dyn FnMut(&str) -> bool) -> Option<bool> {
        match self {
            V::Str(s) => Some(f(s)),
            _ => None,
        }
    }
    fn all_items(&self, f: &mut dyn FnMut(&Self) -> bool) -> Option<bool> {
        match self {
            V::Array(items) => Some(items.iter().all(f)),
            _ => None,
        }
    }
    fn all_entries(&self, f: &mut dyn FnMut(&str, &Self) -> bool) -> Option<bool> {
        match self {
            V::Map(m) => Some(m.iter().all(|(k, v)| f(k, v))),
            V::Rec(r) => Some(r.entries().all(|(k, v)| f(k, v))),
            _ => None,
        }
    }
    fn resource_name(&self) -> Option<&str> {
        match self {
            V::Native(h) => Some(h.type_name()),
            _ => None,
        }
    }
    fn with_field(&self, name: &str, f: &mut dyn FnMut(Option<&Self>) -> bool) -> Option<bool> {
        match self {
            V::Map(m) => Some(f(m.get(name))),
            // An optional field holding `none` is as good as absent.
            V::Rec(r) => Some(f(r.shape.slot(name).filter(|i| r.shows(*i)).map(|i| &r.vals[i]))),
            _ => None,
        }
    }
}

/// Long lists converted between [`Value`] and [`V`], remembered by the list
/// they came from, so the same list handed in again is the same `V`.
///
/// A component's state goes to every binding of every row of its `r-for`, and
/// converting its list each time made a list of N rows cost N squared
/// (Tracer's AW-012). Neither side is changed where it is shared: a `Value`'s
/// list never is, and a `V`'s is copied on write, which `Rc::make_mut` does
/// whenever a `Weak` is held. So a pointer that still upgrades still holds
/// what was converted.
mod converted {
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    use std::rc::{Rc, Weak};

    use rux_reactive::Value;

    use super::V;

    /// Shorter lists convert faster than they are looked up.
    const LONG: usize = 16;
    /// Past this many, the remembered lists are forgotten and begun again.
    const CAP: usize = 4096;
    /// How many entries a table may hold before the dead ones are swept.
    const SWEEP_MIN: usize = 32;

    thread_local! {
        static INTO: RefCell<HashMap<usize, (Weak<[Value]>, V)>> = RefCell::new(HashMap::new());
        static OUT: RefCell<HashMap<usize, (Weak<Vec<V>>, Value)>> = RefCell::new(HashMap::new());
        /// The size at which each table is next swept; see [`remember`].
        static INTO_SWEEP: Cell<usize> = const { Cell::new(SWEEP_MIN) };
        static OUT_SWEEP: Cell<usize> = const { Cell::new(SWEEP_MIN) };
    }

    /// Remember `converted` for the list at `key`, dropping the entries whose list is gone.
    ///
    /// An entry holds the converted copy *strongly* and its source list only weakly, so one whose list has died keeps
    /// a full copy of it for nothing. A list that is new every frame (a chart's curves, rows a native module
    /// pushes at frame rate) left one such copy per frame until [`CAP`] entries had gathered: 4,096 copies, a
    /// gigabyte at 100 curves of 200 points, growing 10 MB a second. The dead are swept whenever the table doubles
    /// past `SWEEP_MIN`, so the sweep costs an amount proportional to what it frees, and what stays is the
    /// copies of lists that are still alive.
    fn remember<T, U>(
        table: &mut HashMap<usize, (Weak<T>, U)>,
        sweep_at: &Cell<usize>,
        key: usize,
        entry: (Weak<T>, U),
    ) where
        T: ?Sized,
    {
        if table.len() >= sweep_at.get() {
            table.retain(|_, (w, _)| w.strong_count() > 0);
            sweep_at.set((table.len() * 2).max(SWEEP_MIN));
        }
        if table.len() >= CAP {
            table.clear();
        }
        table.insert(key, entry);
    }

    /// How many lists each table remembers: the metric the tests read.
    #[cfg(test)]
    pub(super) fn remembered() -> (usize, usize) {
        (INTO.with(|m| m.borrow().len()), OUT.with(|m| m.borrow().len()))
    }

    pub(super) fn into(items: &Rc<[Value]>) -> V {
        if items.len() < LONG {
            return V::array(items.iter().map(V::from_value).collect());
        }
        let key = Rc::as_ptr(items) as *const Value as usize;
        let hit = INTO.with(|m| {
            m.borrow().get(&key).filter(|(w, _)| w.upgrade().is_some_and(|r| Rc::ptr_eq(&r, items))).map(|(_, v)| v.clone())
        });
        if let Some(v) = hit {
            return v;
        }
        let v = V::array(items.iter().map(V::from_value).collect());
        INTO_SWEEP.with(|sweep| INTO.with(|m| remember(&mut m.borrow_mut(), sweep, key, (Rc::downgrade(items), v.clone()))));
        v
    }

    /// A map this many entries long is remembered once converted, by where
    /// its entries are, for the next run handed the same map: a record of a
    /// whole screen's state (Mava's view) is handed to every binding of a
    /// component that reads it.
    pub(super) const MAP_LONG: usize = 32;
    /// Past this many, the remembered maps are forgotten and begun again.
    /// A map's copy holds its own text, so few are kept.
    const MAP_CAP: usize = 32;

    thread_local! {
        /// Each map converted, by the address and length of its entries: a
        /// copy of the map as it was, and what it became.
        static MAPS: RefCell<HashMap<(usize, usize), (Value, V)>> = RefCell::new(HashMap::new());
    }

    /// `whole`, a map of `entries`, converted, or taken from the last
    /// conversion of a map at the same place with the same contents. A map
    /// has no identity of its own, so the place is only where to look: the
    /// copy kept beside the answer is compared with `whole` before the answer
    /// is used, and the comparison shares every list both hold, so it is
    /// cheap where nothing changed and right where something did.
    pub(super) fn map(whole: &Value, entries: &[(String, Value)]) -> V {
        let key = (entries.as_ptr() as usize, entries.len());
        let hit = MAPS.with(|m| m.borrow().get(&key).filter(|(was, _)| same(was, whole)).map(|(_, v)| v.clone()));
        if let Some(v) = hit {
            return v;
        }
        let v = super::V::from_map(entries);
        MAPS.with(|m| {
            let mut m = m.borrow_mut();
            if m.len() >= MAP_CAP {
                m.clear();
            }
            m.insert(key, (whole.clone(), v.clone()));
        });
        v
    }

    /// `a == b`, with a list both share taken as equal without reading it.
    fn same(a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::List(x), Value::List(y)) => Rc::ptr_eq(x, y) || (x.len() == y.len() && x.iter().zip(y.iter()).all(|(p, q)| same(p, q))),
            (Value::Map(x), Value::Map(y)) => {
                x.len() == y.len() && x.iter().zip(y.iter()).all(|((k, p), (l, q))| k == l && same(p, q))
            }
            _ => a == b,
        }
    }

    pub(super) fn out(items: &Rc<Vec<V>>) -> Value {
        if items.len() < LONG {
            return Value::List(items.iter().map(V::to_value).collect());
        }
        let key = Rc::as_ptr(items) as usize;
        let hit = OUT.with(|m| {
            m.borrow().get(&key).filter(|(w, _)| w.upgrade().is_some_and(|r| Rc::ptr_eq(&r, items))).map(|(_, v)| v.clone())
        });
        if let Some(v) = hit {
            return v;
        }
        let v = Value::List(items.iter().map(V::to_value).collect());
        OUT_SWEEP.with(|sweep| OUT.with(|m| remember(&mut m.borrow_mut(), sweep, key, (Rc::downgrade(items), v.clone()))));
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A long map handed in twice is converted once, and one changed where
    /// it stands is converted again.
    #[test]
    fn a_long_map_is_converted_once_and_again_when_it_changes() {
        let mut map = Value::Map((0..40).map(|i| (format!("f{i}"), Value::Number(i as f64))).collect());
        let (V::Rec(a), V::Rec(b)) = (V::from_value(&map), V::from_value(&map)) else { panic!() };
        assert!(Rc::ptr_eq(&a, &b), "converted once");
        let Value::Map(entries) = &mut map else { unreachable!() };
        entries[3].1 = Value::Number(99.0);
        let changed = V::from_value(&map);
        assert_eq!(changed.field_of("f3"), Some(&V::Float(99.0)), "the change is seen");
    }

    /// A long list handed in twice is converted once, both ways, and a copy
    /// of a `Value` holding it copies no rows (Tracer's AW-012).
    #[test]
    fn a_long_list_is_converted_once() {
        let list = Value::list((0..100).map(|i| Value::Number(i as f64)).collect());
        let copy = list.clone();
        let (Value::List(a), Value::List(b)) = (&list, &copy) else { unreachable!() };
        assert!(Rc::ptr_eq(a, b), "a copy shares its rows");
        let (V::Array(x), V::Array(y)) = (V::from_value(&list), V::from_value(&copy)) else { panic!() };
        assert!(Rc::ptr_eq(&x, &y), "converted once");
        let v = V::Array(x);
        let (Value::List(p), Value::List(q)) = (v.to_value(), v.to_value()) else { panic!() };
        assert!(Rc::ptr_eq(&p, &q), "and back once");
        // Changed, it is a new list, converted again.
        let mut changed = v.clone();
        if let V::Array(items) = &mut changed {
            Rc::make_mut(items).push(V::Int(1));
        }
        assert_eq!(changed.to_value().as_list().map(<[Value]>::len), Some(101));
    }

    /// A long list that is new every frame must not leave a copy of itself behind when it dies (a chart's curves, rows a
    /// native module pushes at frame rate): 4,096 dead copies of a 280 KB frame were a gigabyte.
    #[test]
    fn long_lists_that_die_are_not_remembered() {
        let mut live = Vec::new();
        for frame in 0..5000 {
            let list = Value::list((0..20).map(|i| Value::Text(format!("{frame} {i} {}", "x".repeat(200)))).collect());
            let v = V::from_value(&list);
            let _ = v.to_value();
            if frame % 1000 == 0 {
                live.push(list);
            }
        }
        let (into, out) = converted::remembered();
        assert!(into <= 128 && out <= 128, "remembered {into} and {out} lists after 5000 that died");
        // The lists still alive are still found again, converted once.
        let (V::Array(x), V::Array(y)) = (V::from_value(&live[0]), V::from_value(&live[0])) else { panic!() };
        assert!(Rc::ptr_eq(&x, &y), "a live list is still converted once");
    }
}
