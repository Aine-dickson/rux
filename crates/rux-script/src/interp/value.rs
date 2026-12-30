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
            V::Map(m) => converted::out_map(m),
            V::Rec(r) => converted::out_record(r),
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
            Value::Map(entries) => converted::map(entries),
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

/// Long lists and maps converted between [`Value`] and [`V`], remembered by
/// what they came from, so the same one handed in again is the same answer.
///
/// A component's state goes to every binding of every row of its `r-for`, and
/// converting its list each time made a list of N rows cost N squared
/// (Tracer's AW-012). A screen's state held in one record (Mava's view) is
/// handed on the same way, and a copy converted afresh for each was also a
/// value nothing could tell was unchanged without reading it (Mava's MS-049).
/// Neither side is changed where it is shared: a `Value` never is, and a
/// `V` is copied on write, which `Rc::make_mut` does whenever a `Weak` is
/// held. So a pointer that still upgrades still holds what was converted.
mod converted {
    use std::cell::RefCell;
    use std::collections::{BTreeMap, HashMap};
    use std::rc::{Rc, Weak};
    use std::thread::LocalKey;

    use rux_reactive::Value;

    use super::{Record, V};

    /// Shorter lists convert faster than they are looked up.
    const LONG: usize = 16;
    /// The same for a map, which has its names to copy too.
    const WIDE: usize = 4;
    /// Past this many that are still alive, a table is forgotten and begun
    /// again.
    const CAP: usize = 1 << 16;
    /// How many entries a table may hold before the dead ones are swept.
    const SWEEP_MIN: usize = 32;

    /// What was converted from each source, and the size at which the table
    /// is next swept; see [`remember`].
    struct Table<T: ?Sized, U> {
        entries: HashMap<usize, (Weak<T>, U)>,
        sweep_at: usize,
    }

    impl<T: ?Sized, U> Default for Table<T, U> {
        fn default() -> Self {
            Table { entries: HashMap::new(), sweep_at: SWEEP_MIN }
        }
    }

    type Tables<T, U> = LocalKey<RefCell<Table<T, U>>>;

    thread_local! {
        static INTO: RefCell<Table<[Value], V>> = RefCell::default();
        static INTO_MAPS: RefCell<Table<[(String, Value)], V>> = RefCell::default();
        static OUT: RefCell<Table<Vec<V>, Value>> = RefCell::default();
        static OUT_RECORDS: RefCell<Table<Record, Value>> = RefCell::default();
        static OUT_MAPS: RefCell<Table<BTreeMap<String, V>, Value>> = RefCell::default();
        // Which `Value` a map or record was made from, so that it goes back
        // out as that one. Held weakly: `INTO_MAPS` holds the `V` for as long
        // as the `Value` lives, and each holding the other would keep both.
        static BACK_RECORDS: RefCell<Table<Record, Weak<[(String, Value)]>>> = RefCell::default();
        static BACK_MAPS: RefCell<Table<BTreeMap<String, V>, Weak<[(String, Value)]>>> = RefCell::default();
    }

    /// Remember `converted` for what is at `key`, dropping the entries whose
    /// source is gone.
    ///
    /// An entry holds the converted copy *strongly* and its source only weakly, so one whose source has died keeps
    /// a full copy of it for nothing. A list that is new every frame (a chart's curves, rows a native module
    /// pushes at frame rate) left one such copy per frame until [`CAP`] entries had gathered: 4,096 copies, a
    /// gigabyte at 100 curves of 200 points, growing 10 MB a second. The dead are swept whenever the table doubles
    /// past `SWEEP_MIN`, so the sweep costs an amount proportional to what it frees, and what stays is the
    /// copies of sources that are still alive.
    fn remember<T: ?Sized, U>(table: &mut Table<T, U>, key: usize, entry: (Weak<T>, U)) {
        if table.entries.len() >= table.sweep_at {
            table.entries.retain(|_, (w, _)| w.strong_count() > 0);
            table.sweep_at = (table.entries.len() * 2).max(SWEEP_MIN);
        }
        if table.entries.len() >= CAP {
            table.entries.clear();
        }
        table.entries.insert(key, entry);
    }

    /// What `source` was converted to before, or what `convert` makes of it
    /// now, remembered.
    fn through<T: ?Sized, U: Clone>(table: &'static Tables<T, U>, source: &Rc<T>, convert: impl FnOnce() -> U) -> U {
        let key = Rc::as_ptr(source) as *const u8 as usize;
        let hit = table.with(|t| {
            let t = t.borrow();
            let (w, made) = t.entries.get(&key)?;
            w.upgrade().is_some_and(|r| Rc::ptr_eq(&r, source)).then(|| made.clone())
        });
        if let Some(made) = hit {
            return made;
        }
        // Converted with the table let go: what is inside comes through here.
        let made = convert();
        table.with(|t| remember(&mut t.borrow_mut(), key, (Rc::downgrade(source), made.clone())));
        made
    }

    /// How many lists each table remembers: the metric the tests read.
    #[cfg(test)]
    pub(super) fn remembered() -> (usize, usize) {
        (INTO.with(|t| t.borrow().entries.len()), OUT.with(|t| t.borrow().entries.len()))
    }

    pub(super) fn into(items: &Rc<[Value]>) -> V {
        let convert = || V::array(items.iter().map(V::from_value).collect());
        if items.len() < LONG {
            return convert();
        }
        through(&INTO, items, convert)
    }

    pub(super) fn map(entries: &Rc<[(String, Value)]>) -> V {
        if entries.len() < WIDE {
            return V::from_map(entries);
        }
        through(&INTO_MAPS, entries, || {
            let made = V::from_map(entries);
            match &made {
                V::Rec(r) => came_from(&BACK_RECORDS, r, entries),
                V::Map(m) => came_from(&BACK_MAPS, m, entries),
                _ => {}
            }
            made
        })
    }

    fn came_from<T>(table: &'static Tables<T, Weak<[(String, Value)]>>, made: &Rc<T>, from: &Rc<[(String, Value)]>) {
        let entry = (Rc::downgrade(made), Rc::downgrade(from));
        table.with(|t| remember(&mut t.borrow_mut(), Rc::as_ptr(made) as usize, entry));
    }

    /// The `Value` `source` was made from, when that is still held. It is
    /// equal to what converting `source` would give, and is the allocation
    /// whoever handed it in already knows.
    fn back<T>(table: &'static Tables<T, Weak<[(String, Value)]>>, source: &Rc<T>) -> Option<Value> {
        table.with(|t| {
            let t = t.borrow();
            let (w, from) = t.entries.get(&(Rc::as_ptr(source) as usize))?;
            w.upgrade().is_some_and(|r| Rc::ptr_eq(&r, source)).then(|| from.upgrade().map(Value::Map)).flatten()
        })
    }

    /// How many maps and records are remembered as having come from a `Value`.
    #[cfg(test)]
    pub(super) fn remembered_back() -> usize {
        BACK_RECORDS.with(|t| t.borrow().entries.len()) + BACK_MAPS.with(|t| t.borrow().entries.len())
    }

    pub(super) fn out(items: &Rc<Vec<V>>) -> Value {
        let convert = || Value::List(items.iter().map(V::to_value).collect());
        if items.len() < LONG {
            return convert();
        }
        through(&OUT, items, convert)
    }

    pub(super) fn out_record(record: &Rc<Record>) -> Value {
        if let Some(from) = back(&BACK_RECORDS, record) {
            return from;
        }
        let convert = || Value::map(record.entries().map(|(k, v)| (k.to_string(), v.to_value())).collect());
        if record.vals.len() < WIDE {
            return convert();
        }
        through(&OUT_RECORDS, record, convert)
    }

    pub(super) fn out_map(map: &Rc<BTreeMap<String, V>>) -> Value {
        if let Some(from) = back(&BACK_MAPS, map) {
            return from;
        }
        let convert = || Value::map(map.iter().map(|(k, v)| (k.clone(), v.to_value())).collect());
        if map.len() < WIDE {
            return convert();
        }
        through(&OUT_MAPS, map, convert)
    }
}

/// `new`, a value just read from Rust, with every part of it that is exactly
/// a part of `old`, the last one read, taken from `old`. What did not change
/// is then the same allocation as before, which everything that compares or
/// converts it knows without reading it (Mava's MS-049): the value is walked
/// once, here, and not once by each row that reads it.
///
/// Items of a list are matched by place, so an item put in at the front
/// keeps none of those after it.
pub(crate) fn adopt(old: &V, new: V) -> V {
    reuse(old, new).0
}

/// [`adopt`], and whether the answer is `old`, whole.
fn reuse(old: &V, new: V) -> (V, bool) {
    // Each part of `new` against the part of `old` in its place.
    fn all<'a>(old: impl Fn(usize) -> Option<&'a V>, new: impl IntoIterator<Item = V>) -> (Vec<V>, bool) {
        let mut unchanged = true;
        let parts = new
            .into_iter()
            .enumerate()
            .map(|(i, v)| match old(i) {
                Some(was) => {
                    let (v, same) = reuse(was, v);
                    unchanged &= same;
                    v
                }
                None => {
                    unchanged = false;
                    v
                }
            })
            .collect();
        (parts, unchanged)
    }
    match (old, new) {
        (V::None, V::None) => (V::None, true),
        (V::Bool(a), V::Bool(b)) => (V::Bool(b), *a == b),
        (V::Int(a), V::Int(b)) => (V::Int(b), *a == b),
        (V::Float(a), V::Float(b)) => (V::Float(b), a.to_bits() == b.to_bits()),
        (V::Range(a, b), V::Range(c, d)) => (V::Range(c, d), (*a, *b) == (c, d)),
        (V::Str(a), V::Str(b)) if *a == b => (V::Str(Rc::clone(a)), true),
        (V::Native(a), V::Native(b)) if a.same(&b) => (V::Native(Rc::clone(a)), true),
        (V::Array(a), V::Array(b)) => {
            if Rc::ptr_eq(a, &b) {
                return (V::Array(b), true);
            }
            let (items, unchanged) = all(|i| a.get(i), Rc::unwrap_or_clone(b));
            if unchanged && items.len() == a.len() {
                return (old.clone(), true);
            }
            (V::array(items), false)
        }
        // A record of one shape has its fields in the same places.
        (V::Rec(a), V::Rec(b)) if Rc::ptr_eq(&a.shape, &b.shape) => {
            if Rc::ptr_eq(a, &b) {
                return (V::Rec(b), true);
            }
            let Record { shape, vals } = Rc::unwrap_or_clone(b);
            let (vals, unchanged) = all(|i| a.vals.get(i), vals.into_vec());
            if unchanged {
                return (old.clone(), true);
            }
            (V::Rec(Rc::new(Record { shape, vals: vals.into_boxed_slice() })), false)
        }
        (V::Map(a), V::Map(b)) => {
            if Rc::ptr_eq(a, &b) {
                return (V::Map(b), true);
            }
            let mut unchanged = a.len() == b.len();
            let entries: BTreeMap<String, V> = Rc::unwrap_or_clone(b)
                .into_iter()
                .map(|(k, v)| match a.get(&k) {
                    Some(was) => {
                        let (v, same) = reuse(was, v);
                        unchanged &= same;
                        (k, v)
                    }
                    None => {
                        unchanged = false;
                        (k, v)
                    }
                })
                .collect();
            if unchanged {
                return (old.clone(), true);
            }
            (V::Map(Rc::new(entries)), false)
        }
        (_, new) => (new, false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A long map handed in twice is converted once, and one changed where
    /// it stands is converted again.
    #[test]
    fn a_long_map_is_converted_once_and_again_when_it_changes() {
        let mut map = Value::map((0..40).map(|i| (format!("f{i}"), Value::Number(i as f64))).collect());
        let (V::Rec(a), V::Rec(b)) = (V::from_value(&map), V::from_value(&map)) else { panic!() };
        assert!(Rc::ptr_eq(&a, &b), "converted once");
        assert!(map.edit_map(|entries| entries[3].1 = Value::Number(99.0)));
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

    fn record(of: &[(&str, V)]) -> V {
        let shape = Shape::open(of.iter().map(|(k, _)| *k));
        V::Rec(Rc::new(Record { shape, vals: of.iter().map(|(_, v)| v.clone()).collect() }))
    }

    fn rows(labels: &[&str]) -> V {
        V::array(labels.iter().map(|l| record(&[("label", V::str(*l)), ("depth", V::Int(1))])).collect())
    }

    fn view(labels: &[&str], theme: &str) -> V {
        record(&[("rows", rows(labels)), ("theme", record(&[("name", V::str(theme))])), ("open", V::Bool(true)), ("n", V::Float(1.0))])
    }

    fn field<'a>(v: &'a V, name: &str) -> &'a V {
        v.field_of(name).unwrap()
    }

    fn shared(a: &V, b: &V) -> bool {
        match (a, b) {
            (V::Rec(a), V::Rec(b)) => Rc::ptr_eq(a, b),
            (V::Array(a), V::Array(b)) => Rc::ptr_eq(a, b),
            _ => panic!("no container"),
        }
    }

    #[test]
    fn a_value_read_again_unchanged_is_the_one_held() {
        let old = view(&["a", "b"], "light");
        assert!(shared(&old, &adopt(&old, view(&["a", "b"], "light"))));
    }

    #[test]
    fn a_value_read_again_keeps_every_part_that_did_not_change() {
        let old = view(&["a", "b"], "light");
        let new = adopt(&old, view(&["a", "c"], "light"));
        assert!(new == view(&["a", "c"], "light"), "it is the new value");
        assert!(!shared(&old, &new));
        assert!(shared(field(&old, "theme"), field(&new, "theme")));
        let (V::Array(was), V::Array(now)) = (field(&old, "rows"), field(&new, "rows")) else { panic!() };
        assert!(shared(&was[0], &now[0]));
        assert!(!shared(&was[1], &now[1]));
    }

    #[test]
    fn a_list_that_lost_or_gained_an_item_is_not_the_one_held() {
        let old = rows(&["a", "b"]);
        for labels in [&["a"][..], &["a", "b", "c"][..]] {
            let new = adopt(&old, rows(labels));
            assert!(new == rows(labels));
            assert!(!shared(&old, &new));
        }
    }

    #[test]
    fn a_record_handed_out_twice_is_one_map() {
        let v = view(&["a"], "light");
        let (Value::Map(a), Value::Map(b)) = (v.to_value(), v.to_value()) else { panic!() };
        assert!(Rc::ptr_eq(&a, &b));
        // Written to, it is converted again.
        let mut w = v.clone();
        let V::Rec(r) = &mut w else { panic!() };
        Rc::make_mut(r).vals[2] = V::Bool(false);
        assert!(w.to_value() != Value::Map(a));
        assert!(v.to_value() == Value::Map(b));
    }

    fn wide(n: f64) -> Value {
        let inner = Value::map(["a", "b", "c", "d"].iter().map(|k| (k.to_string(), Value::Number(n))).collect());
        Value::map(["w", "x", "y", "z"].iter().map(|k| (k.to_string(), inner.clone())).collect())
    }

    #[test]
    fn a_map_converted_in_comes_back_out_as_itself() {
        let given = wide(1.0);
        let held = V::from_value(&given);
        let (Value::Map(a), Value::Map(b)) = (&given, held.to_value()) else { panic!() };
        assert!(Rc::ptr_eq(a, &b));
    }

    #[test]
    fn a_converted_map_that_was_written_to_is_not_the_one_it_came_from() {
        let given = wide(1.0);
        let mut held = V::from_value(&given);
        let V::Rec(r) = &mut held else { panic!() };
        Rc::make_mut(r).vals[0] = V::Bool(false);
        let out = held.to_value();
        assert!(out != given);
        let Value::Map(entries) = out else { panic!() };
        assert!(entries[0].1 == Value::Bool(false));
        assert!(V::from_value(&given).to_value() == given, "the one handed in is as it was");
    }

    #[test]
    fn maps_converted_and_dropped_are_not_remembered_for_ever() {
        for i in 0..2_000 {
            let held = V::from_value(&wide(f64::from(i)));
            drop(held.to_value());
        }
        let kept = converted::remembered_back();
        assert!(kept < 200, "{kept}");
    }
}
