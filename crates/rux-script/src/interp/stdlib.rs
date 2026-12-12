//! The language's functions and methods.
//!
//! The names and answers are JavaScript's. The spellings the language took
//! from rhai (`len`, `contains`, `to_upper`, a free `sqrt`) are retired: they
//! are not in the lists below, and [`retired`] says what to write instead.

use std::rc::Rc;

use super::value::V;
use super::{dynamic, fail, Flow, Interp, R};
use crate::{ElementAction, ElementHandle, Nav};

/// Every function [`Interp::builtin`] answers, for a check that a call can
/// resolve at all. A test holds the two together.
pub const FUNCTIONS: &[&str] = &[
    "print", "debug", "signal", "emit", "retry", "navigate", "replace", "back", "forward", "close", "pathFor", "blur",
    crate::SUBMIT_FN, crate::ANSWER_FN, crate::MEDIA_FN, crate::MEDIA_ASK_FN, "query", "clearInterval", "setInterval", "cancel", crate::lower::SPREAD_FN, "__interval", "Ok", "Err", "Number", "parseInt",
    "parseFloat", "String", "isNaN", "intDiv", "toFloat", "keys", "values", "now",
    // JavaScript's namespaces, written as JavaScript writes them: see
    // `link::namespaces`, which turns `Math.max(a, b)` into a call of these.
    "Math.max", "Math.min", "Math.floor", "Math.ceil", "Math.round", "Math.trunc", "Math.abs", "Math.sign",
    "Math.sqrt", "Math.cbrt", "Math.pow", "Math.hypot", "Math.log", "Math.log10", "Math.log2", "Math.exp",
    "Math.sin", "Math.cos", "Math.tan", "Math.atan", "Math.atan2", "JSON.stringify", "JSON.parse", "Object.keys",
    "Object.values", "Object.entries", "Array.from", "Array.isArray",
    // The wall clock, and a time's parts in the local time zone (Tracer's
    // AW-033): milliseconds since 1970 in, as JavaScript's `Date.now()` gives.
    "Date.now", "Date.time", "Date.date", "Date.hours", "Date.minutes", "Date.seconds", "Date.day", "Date.month",
    "Date.year", "Date.weekday",
];

/// Every method [`Interp::method`] answers on some kind of value.
pub const METHODS: &[&str] = &[
    "push", "pop", "shift", "insert", "remove", "clear", "truncate", "reverse", "sort",
    "map", "filter", "find", "findIndex", "some", "every", "forEach", "reduce",
    "includes", "indexOf", "slice", "splice", "join", "get", "trim",
    "toUpperCase", "toLowerCase", "startsWith", "endsWith", "repeat", "charAt", "substring", "split", "replace",
    "trunc", "floor", "ceil", "round", "toFloat",
    "keys", "values", "unwrap", "focus", "scrollIntoView", "scrollBy", "scrollTo", "tap", "play", "pause",
    "setSelectionRange", "insertText", "clearHistory", "call", "set", "indexAt", "rectsOf", "caretAt",
    "concat", "flat", "flatMap", "findLast", "findLastIndex", "lastIndexOf", "at", "fill", "toReversed", "toSorted",
    "unshift", "replaceAll", "padStart", "padEnd", "trimStart", "trimEnd", "toFixed",
];

/// The spellings the language no longer has, and what to write instead. A
/// name here is in neither list above, so a call of it fails to resolve; the
/// checker and the interpreter look the name up to say what to write.
pub const RETIRED: &[(&str, &str)] = &[
    ("len", "write `.length` (on a map, `keys(m).length`)"),
    ("is_empty", "write `.length == 0` (on a map, `keys(m).length == 0`)"),
    ("append", "write `.push(x)`"),
    ("contains", "write `.includes(x)` (on a map, `keys(m).includes(k)`)"),
    ("index_of", "write `.indexOf(x)`"),
    ("extract", "write `.slice(start, start + count)`"),
    ("retain", "assign a `.filter(...)` of the array back to it"),
    ("drain", "assign a `.filter(...)` of the array back to it"),
    ("dedup", "filter the array against the items already seen"),
    ("to_upper", "write `.toUpperCase()`"),
    ("to_lower", "write `.toLowerCase()`"),
    ("make_upper", "assign `s.toUpperCase()` back to it"),
    ("make_lower", "assign `s.toLowerCase()` back to it"),
    ("starts_with", "write `.startsWith(x)`"),
    ("ends_with", "write `.endsWith(x)`"),
    ("sub_string", "write `.substring(start, start + length)`"),
    ("chars", "write `.split(\"\")`"),
    ("to_chars", "write `.split(\"\")`"),
    ("pad", "assign `s.padEnd(n, fill)` back to it"),
    ("to_string", "write `String(x)`"),
    ("to_int", "write `.trunc()`"),
    ("to_float", "write `.toFloat()`"),
    ("ceiling", "write `.ceil()`"),
    ("is_nan", "write `isNaN(x)`"),
    ("parse_int", "write `parseInt(s)`, which gives `none` for text that is not a number"),
    ("parse_float", "write `parseFloat(s)`, which gives `none` for text that is not a number"),
    ("type_of", "ask with `x is T`"),
    ("is_def_var", "a name that is not declared is an error at check time"),
    ("is_def_fn", "a name that is not declared is an error at check time"),
    ("range", "write `a..b`"),
    ("path_for", "write `pathFor`"),
    ("abs", "write `Math.abs(x)`"),
    ("sqrt", "write `Math.sqrt(x)`"),
    ("min", "write `Math.min(a, b)`"),
    ("max", "write `Math.max(a, b)`"),
    ("sin", "write `Math.sin(x)`"),
    ("cos", "write `Math.cos(x)`"),
    ("tan", "write `Math.tan(x)`"),
    ("atan", "write `Math.atan(x)`"),
    ("atan2", "write `Math.atan2(y, x)`"),
    ("exp", "write `Math.exp(x)`"),
    ("ln", "write `Math.log(x)`, which is the natural logarithm"),
    ("log", "write `Math.log10(x)` for the old base 10, or `Math.log(x)` for the natural one"),
    ("log10", "write `Math.log10(x)`"),
];

/// What to write instead of a retired name, or `None` for a name that was
/// never one.
pub fn retired(name: &str) -> Option<&'static str> {
    RETIRED.iter().find(|(n, _)| *n == name).map(|(_, hint)| *hint)
}

/// [`retired`], for a name called on its own, where `floor`, `ceil`, `round`
/// and `trunc` are retired too: they are methods and `Math`'s, not functions.
pub fn retired_free(name: &str) -> Option<&'static str> {
    match name {
        "floor" => Some("write `Math.floor(x)` or `x.floor()`"),
        "ceil" => Some("write `Math.ceil(x)` or `x.ceil()`"),
        "round" => Some("write `Math.round(x)` or `x.round()`"),
        "trunc" => Some("write `Math.trunc(x)` or `x.trunc()`"),
        _ => retired(name),
    }
}

/// Whether a method changes its receiver, so a call on a place writes the
/// place: `items.push(x)`, `list.sort()`.
/// The methods that change the value they are called on, so the receiver
/// is a place to write back to.
pub const MUTATING: &[&str] = &[
    "push", "pop", "shift", "insert", "remove", "clear", "truncate", "reverse", "sort", "set", "splice",
    "unshift", "fill",
];

pub(crate) fn mutates(name: &str) -> bool {
    MUTATING.contains(&name)
}

fn args_of<const N: usize>(name: &str, argv: &[V]) -> R<[V; N]> {
    match <[V; N]>::try_from(argv.to_vec()) {
        Ok(a) => Ok(a),
        Err(_) => {
            fail(not_found(name, argv))
        }
    }
}

/// What a call of a function or method that is not there says: a retired name
/// says what to write instead.
pub(super) fn not_found(name: &str, argv: &[V]) -> String {
    if let Some(hint) = retired(name) {
        return format!("`{name}` is retired: {hint}");
    }
    let types: Vec<&str> = argv.iter().map(V::type_name).collect();
    format!("Function not found: {name} ({})", types.join(", "))
}

fn text(v: &V) -> R<Rc<str>> {
    match v {
        V::Str(s) => Ok(Rc::clone(s)),
        other => fail(format!("expected text, not a {}", other.type_name())),
    }
}

fn number(v: &V) -> R<f64> {
    v.number().ok_or(()).or_else(|_| fail(format!("expected a number, not a {}", v.type_name())))
}

/// `items` with the lists inside it opened, `depth` levels down, as `flat`.
fn flatten(items: &[V], depth: usize, out: &mut Vec<V>) {
    for x in items {
        match x {
            V::Array(inner) if depth > 0 => flatten(inner, depth - 1, out),
            x => out.push(x.clone()),
        }
    }
}

/// `slice`'s bounds, JavaScript's: out of range clamps, inverted is empty.
fn bounds(len: usize, start: f64, end: Option<f64>) -> (usize, usize) {
    let resolve = |v: f64| -> usize {
        if v < 0.0 {
            (len as f64 + v).max(0.0) as usize
        } else {
            (v as usize).min(len)
        }
    };
    let from = resolve(start);
    let to = end.map_or(len, resolve);
    (from, to.max(from))
}

/// `el.scrollBy(dx, dy)`: queue the action, or fail when an argument is not a
/// number. A function of its own, and not inlined, for the reason above.
#[inline(never)]
fn scroll_by(path: Vec<usize>, argv: &[V]) -> R<Option<V>> {
    let by = |v: &V| match v {
        V::Int(i) => Some(*i as f32),
        V::Float(f) if f.is_finite() => Some(*f as f32),
        _ => None,
    };
    let (Some(dx), Some(dy)) = (by(&argv[0]), by(&argv[1])) else {
        return fail("scrollBy takes two numbers: `el.scrollBy(dx, dy)`");
    };
    crate::ELEMENT_ACTIONS.with(|a| a.borrow_mut().push(ElementAction::ScrollBy(path, dx, dy)));
    Ok(Some(V::None))
}

/// `el.scrollTo(x, y)` and `el.scrollTo(x, y, { smooth: true })`: queue the
/// action. A function of its own, not inlined, for the reason above.
#[inline(never)]
fn scroll_to(path: Vec<usize>, argv: &[V]) -> R<Option<V>> {
    let at = |v: &V| match v {
        V::Int(i) => Some(*i as f32),
        V::Float(f) if f.is_finite() => Some(*f as f32),
        _ => None,
    };
    let (Some(x), Some(y)) = (at(&argv[0]), at(&argv[1])) else {
        return fail("scrollTo takes two numbers and, if you like, options: `el.scrollTo(x, y, { smooth: true })`");
    };
    // An object literal is a record; a map built by code is a map.
    let options: Vec<(String, V)> = match argv.get(2) {
        None | Some(V::None) => Vec::new(),
        Some(V::Map(m)) => m.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        Some(V::Rec(r)) => r.entries().map(|(k, v)| (k.to_string(), v.clone())).collect(),
        Some(other) => return fail(format!("scrollTo takes its options as a map, not a {}", other.type_name())),
    };
    let mut smooth = false;
    for (key, value) in &options {
        match (key.as_str(), value) {
            ("smooth", V::Bool(b)) => smooth = *b,
            ("smooth", V::None) => {}
            ("smooth", other) => return fail(format!("`smooth` is true or false, not a {}", other.type_name())),
            (other, _) => return fail(format!("scrollTo has no option `{other}`. Its only option is `smooth`")),
        }
    }
    crate::ELEMENT_ACTIONS.with(|a| a.borrow_mut().push(ElementAction::ScrollTo(path, x, y, smooth)));
    Ok(Some(V::None))
}

/// `el.indexAt(x, y)`, `el.rectsOf(start, end)` and `el.caretAt(index)`: where
/// the characters of a laid-out text are. A function of its own, not inlined,
/// for the reason above.
#[inline(never)]
fn text_geometry(el: &ElementHandle, name: &str, argv: &[V]) -> R<Option<V>> {
    let Some(probe) = &el.facts.text else {
        // Nothing laid out (`rux check` has no frame) or hidden: zeros of the
        // right shape, so `caretAt(i).x` is a number there and not a failure.
        if el.facts.bounds.is_none() {
            let zero = |pairs: &[&str]| V::Map(Rc::new(pairs.iter().map(|k| ((*k).into(), V::Float(0.0))).collect()));
            return Ok(Some(match name {
                "indexAt" => V::Int(0),
                "rectsOf" => V::array(Vec::new()),
                _ => zero(&["x", "y", "height"]),
            }));
        }
        return fail(format!("{name} reads a text, and this {} has none of its own", el.facts.tag));
    };
    let px = |v: &V| match v {
        V::Int(i) => Some(*i as f32),
        V::Float(f) if f.is_finite() => Some(*f as f32),
        _ => None,
    };
    let at = |v: &V| v.whole().map(|n| n.max(0) as usize);
    let map = |pairs: &[(&str, f32)]| {
        V::Map(Rc::new(pairs.iter().map(|(k, n)| ((*k).into(), V::Float(f64::from(*n)))).collect()))
    };
    let g = &probe.0;
    Ok(Some(match name {
        "indexAt" => match (px(&argv[0]), px(&argv[1])) {
            (Some(x), Some(y)) => V::Int(g.index_at(x, y) as i64),
            _ => return fail("indexAt takes two numbers: `el.indexAt(x, y)`, from the element's top-left corner"),
        },
        "rectsOf" => match (at(&argv[0]), at(&argv[1])) {
            (Some(start), Some(end)) => V::array(
                g.rects_of(start.min(end), start.max(end))
                    .into_iter()
                    .map(|(x, y, width, height)| map(&[("x", x), ("y", y), ("width", width), ("height", height)]))
                    .collect(),
            ),
            _ => return fail("rectsOf takes two whole numbers: `el.rectsOf(start, end)`"),
        },
        _ => match at(&argv[0]) {
            Some(i) => {
                let (x, y, height) = g.caret_at(i);
                map(&[("x", x), ("y", y), ("height", height)])
            }
            None => return fail("caretAt takes a whole number: `el.caretAt(index)`"),
        },
    }))
}

/// A whole-number answer where the type says `int`: an `int` in stays one.
fn whole_of(v: &V, f: impl Fn(f64) -> f64) -> R<V> {
    match v {
        V::Int(i) => Ok(V::Int(*i)),
        V::Float(x) => {
            let y = f(*x);
            if y.is_finite() && y.abs() < 9.2e18 {
                Ok(V::Int(y as i64))
            } else {
                Ok(V::Float(y))
            }
        }
        other => fail(format!("expected a number, not a {}", other.type_name())),
    }
}

pub(super) fn element_field(el: &ElementHandle, name: &str) -> R<V> {
    let b = el.facts.bounds;
    let dim = |f: fn(&crate::ElementBox) -> f32| b.map_or(V::None, |b| V::Float(f(&b) as f64));
    Ok(match name {
        "tag" => V::str(el.facts.tag.as_str()),
        "id" => el.facts.id.as_deref().map_or(V::None, V::str),
        "classes" => V::array(el.facts.classes.iter().map(|c| V::str(c.as_str())).collect()),
        "x" => dim(|b| b.x),
        "y" => dim(|b| b.y),
        "width" => dim(|b| b.width),
        "height" => dim(|b| b.height),
        // A box that does not scroll reads as not scrolled, with its own size
        // as its content's, as in a browser. No box at all reads `none`.
        "scrollLeft" | "scrollTop" | "scrollWidth" | "scrollHeight" | "clientWidth" | "clientHeight" => {
            let Some(b) = b else { return Ok(V::None) };
            let f = el.facts.scroll.unwrap_or(crate::ScrollFacts {
                left: 0.0,
                top: 0.0,
                width: b.width,
                height: b.height,
                client_width: b.width,
                client_height: b.height,
            });
            V::Float(f64::from(match name {
                "scrollLeft" => f.left,
                "scrollTop" => f.top,
                "scrollWidth" => f.width,
                "scrollHeight" => f.height,
                "clientWidth" => f.client_width,
                _ => f.client_height,
            }))
        }
        "selection" => match el.facts.selection {
            Some((start, end, caret)) => V::Map(Rc::new(
                [("start", start), ("end", end), ("caret", caret)]
                    .into_iter()
                    .map(|(k, n)| (k.into(), V::Int(n as i64)))
                    .collect(),
            )),
            None => V::None,
        },
        _ => return fail(format!("Property not found: {name} on an Element")),
    })
}

/// A `Result` half, `{ ok, value }` or `{ ok, error }`, as a record in the
/// order its type declares.
fn result_of(ok: bool, v: V) -> V {
    thread_local! {
        static SHAPES: [Rc<super::value::Shape>; 2] = {
            let field = |name: &str| rux_ir::types::Field { name: name.into(), optional: false, ty: rux_ir::types::Type::Any };
            [super::value::Shape::closed(&[field("ok"), field("error")]), super::value::Shape::closed(&[field("ok"), field("value")])]
        };
    }
    let shape = SHAPES.with(|s| Rc::clone(&s[ok as usize]));
    V::Rec(Rc::new(super::value::Record { shape, vals: vec![V::Bool(ok), v].into_boxed_slice() }))
}

/// `unwrap()` on a `Result`, a map or a record.
fn unwrap_result(r: &V) -> R<V> {
    match r.field_of("ok") {
        Some(V::Bool(true)) => Ok(r.field_of("value").cloned().unwrap_or(V::None)),
        Some(V::Bool(false)) => {
            let error = r.field_of("error").map(V::display).unwrap_or_default();
            Err(Flow::from(super::Fault {
                message: format!("unwrap() on an error: {error}"),
                kind: "unwrap",
                thrown: None,
                at: None,
            }))
        }
        _ => fail("unwrap() is for a `Result`, made by `Ok(…)` or `Err(…)`"),
    }
}

impl Interp {
    /// A function of the language's, by name.
    pub(super) fn builtin(&mut self, name: &str, argv: Vec<V>) -> R<V> {
        let n = argv.len();
        Ok(match (name, n) {
            ("print", _) => {
                let line = argv.iter().map(V::display).collect::<Vec<_>>().join(" ");
                crate::log_line(line);
                V::None
            }
            ("debug", _) => {
                let line = argv.iter().map(V::display).collect::<Vec<_>>().join(" ");
                crate::log_line(line);
                V::None
            }
            ("signal", 1) => argv.into_iter().next().unwrap_or(V::None),
            ("emit", 1 | 2) => {
                let mut a = argv.into_iter();
                let name = text(&a.next().unwrap_or(V::None))?;
                let payload = a.next().map(|p| p.to_value());
                crate::EMISSIONS.with(|e| e.borrow_mut().push((name.to_string(), payload)));
                V::None
            }
            ("retry", 0) => {
                crate::RETRIES.with(|r| r.set(r.get() + 1));
                V::None
            }
            ("navigate", 1) => {
                let path = text(&argv[0])?;
                crate::NAVIGATIONS.with(|v| v.borrow_mut().push(Nav::To(path.to_string())));
                V::None
            }
            ("replace", 1) => {
                let path = text(&argv[0])?;
                crate::NAVIGATIONS.with(|v| v.borrow_mut().push(Nav::Replace(path.to_string())));
                V::None
            }
            ("back", 0) => {
                crate::NAVIGATIONS.with(|v| v.borrow_mut().push(Nav::Back));
                V::None
            }
            ("forward", 0) => {
                crate::NAVIGATIONS.with(|v| v.borrow_mut().push(Nav::Forward));
                V::None
            }
            ("close", 0) => {
                crate::CLOSES.with(|c| c.set(c.get() + 1));
                V::None
            }
            (crate::ANSWER_FN, 1) => {
                let refused = matches!(argv[0], V::Bool(false));
                crate::ANSWERED_FALSE.with(|a| a.set(refused));
                V::None
            }
            ("pathFor", 1 | 2) => {
                let name = text(&argv[0])?;
                let values: Vec<(String, rux_reactive::Value)> = match argv.get(1) {
                    Some(V::Map(m)) => m.iter().map(|(k, v)| (k.clone(), v.to_value())).collect(),
                    Some(V::Rec(r)) => r.entries().map(|(k, v)| (k.to_string(), v.to_value())).collect(),
                    Some(other) => return fail(format!("path_for takes a map of values, not a {}", other.type_name())),
                    None => Vec::new(),
                };
                V::str(crate::build_named_path(&name, &values))
            }
            ("blur", 0) => {
                crate::ELEMENT_ACTIONS.with(|a| a.borrow_mut().push(ElementAction::Blur));
                V::None
            }
            (crate::SUBMIT_FN, 1) => {
                let form = text(&argv[0])?;
                let path = form.split('.').filter_map(|i| i.parse().ok()).collect();
                crate::ELEMENT_ACTIONS.with(|a| a.borrow_mut().push(ElementAction::Submit(path)));
                V::None
            }
            // Read as a property is: the sound arriving, or anything it does,
            // is Rust saying something moved, so what read it reads again.
            (crate::MEDIA_FN, 1) => {
                self.read_properties = true;
                crate::note_read(crate::native::PROPERTIES_READ);
                crate::native::media(&text(&argv[0])?)
            }
            (crate::MEDIA_ASK_FN, 2) => {
                let ask = match text(&argv[1])?.as_ref() {
                    "play" => crate::MediaAsk::Play,
                    "pause" => crate::MediaAsk::Pause,
                    "fullscreen" => crate::MediaAsk::Fullscreen,
                    _ => crate::MediaAsk::Toggle,
                };
                let key = text(&argv[0])?.to_string();
                crate::ELEMENT_ACTIONS.with(|a| a.borrow_mut().push(ElementAction::Media(key, ask)));
                V::None
            }
            ("query", 1) => {
                let selector = text(&argv[0])?;
                let resolver = crate::ELEMENTS.with(|e| e.borrow().clone());
                let Some(resolver) = resolver else {
                    return fail(
                        "query() is only available inside a handler, because a binding that reads the tree \
                         would rebuild the tree it read",
                    );
                };
                let Some(found) = resolver(&selector) else {
                    return fail(format!("`{selector}` is not a selector this can match"));
                };
                V::array(found.into_iter().map(|facts| V::Element(Rc::new(ElementHandle { facts }))).collect())
            }
            // A task's handle, from starting an `async fn`: stop it, and drop
            // the Rust future it waits on. One already finished, or cancelled,
            // names nothing, and is ignored, as `clearInterval` ignores one.
            ("cancel", 1) => {
                if let Some(id) = argv[0].number().filter(|n| *n >= 1.0) {
                    self.drop_tasks(&[id as u64]);
                }
                V::None
            }
            // `[a, ...b]`, lowered: every array's items, a string's characters,
            // in order.
            (crate::lower::SPREAD_FN, _) => {
                let mut out = Vec::new();
                for part in argv {
                    match &part {
                        V::Array(items) => out.extend(items.iter().cloned()),
                        V::Str(s) => out.extend(s.chars().map(|c| V::Str(c.to_string().into()))),
                        other => {
                            let what = match other {
                                V::Int(_) => "an `int`",
                                V::Float(_) => "a `float`",
                                V::Bool(_) => "a `bool`",
                                V::None => "`none`",
                                V::Map(_) | V::Rec(_) => "a map or record",
                                _ => "a value of another kind",
                            };
                            return fail(format!("`...` spreads an array or a string, and this is {what}"));
                        }
                    }
                }
                V::array(out)
            }
            ("clearInterval", 1) => {
                let id = argv[0].number().unwrap_or(0.0);
                crate::TIMER_REQUESTS.with(|t| t.borrow_mut().push(crate::TimerRequest::Cancel(id)));
                V::None
            }
            ("Ok", 1) => result_of(true, argv.into_iter().next().unwrap_or(V::None)),
            ("Err", 1) => result_of(false, argv.into_iter().next().unwrap_or(V::None)),
            ("Number", 1) => match &argv[0] {
                V::Str(s) => V::Float(crate::js_number(s)),
                V::Bool(b) => V::Float(if *b { 1.0 } else { 0.0 }),
                V::Int(i) => V::Float(*i as f64),
                V::Float(f) => V::Float(*f),
                other => return fail(format!("Function not found: Number ({})", other.type_name())),
            },
            ("parseInt", 1 | 2) => match &argv[0] {
                V::Str(s) => {
                    let radix = argv.get(1).and_then(V::number).unwrap_or(10.0) as u32;
                    let n = crate::js_parse_int(s, radix);
                    if n.is_nan() {
                        V::None
                    } else {
                        V::Int(n as i64)
                    }
                }
                V::Int(i) => V::Int(*i),
                V::Float(f) => V::Int(f.trunc() as i64),
                other => return fail(format!("Function not found: parseInt ({})", other.type_name())),
            },
            ("parseFloat", 1) => match &argv[0] {
                V::Str(s) => {
                    let n = crate::js_parse_float(s);
                    if n.is_nan() {
                        V::None
                    } else {
                        V::Float(n)
                    }
                }
                V::Int(i) => V::Float(*i as f64),
                V::Float(f) => V::Float(*f),
                other => return fail(format!("Function not found: parseFloat ({})", other.type_name())),
            },
                                    ("String", 1) => V::str(argv[0].display()),
            ("isNaN", 1) => V::Bool(argv[0].number().is_some_and(f64::is_nan)),
            ("intDiv", 2) => {
                let (a, b) = (number(&argv[0])?.trunc(), number(&argv[1])?.trunc());
                if b == 0.0 {
                    return fail("intDiv(a, 0): an `int` cannot be divided by zero");
                }
                V::Int((a / b).trunc() as i64)
            }
            ("toFloat", 1) => V::Float(number(&argv[0])?),
            ("Math.trunc", 1) => whole_of(&argv[0], f64::trunc)?,
            ("Math.floor", 1) => whole_of(&argv[0], f64::floor)?,
            ("Math.ceil", 1) => whole_of(&argv[0], f64::ceil)?,
            ("Math.round", 1) => whole_of(&argv[0], f64::round)?,
            ("Math.abs", 1) => match &argv[0] {
                V::Int(i) => V::Int(i.checked_abs().ok_or_else(super::overflow)?),
                v => V::Float(number(v)?.abs()),
            },
            ("Math.min" | "Math.max", _) if n >= 1 => {
                let mut best = argv[0].clone();
                for v in &argv[1..] {
                    let better = dynamic(if name == "Math.min" { "<" } else { ">" }, v.clone(), best.clone())?;
                    if better.truthy() {
                        best = v.clone();
                    }
                }
                if argv.iter().all(|v| matches!(v, V::Int(_))) {
                    best
                } else {
                    V::Float(number(&best)?)
                }
            }
            ("now", 0) => V::Float(crate::now_ms()),
            ("Date.now", 0) => V::Int(crate::wall_clock_ms()),
            (
                "Date.time" | "Date.date" | "Date.hours" | "Date.minutes" | "Date.seconds" | "Date.day" | "Date.month"
                | "Date.year" | "Date.weekday",
                1,
            ) => {
                let ms = number(&argv[0])?;
                let Some(at) = Some(ms).filter(|ms| ms.is_finite()).and_then(|ms| crate::LocalTime::at(ms as i64)) else {
                    return fail(format!("`{name}` takes milliseconds since 1970, as `Date.now()` gives; {ms} is not a time"));
                };
                match name {
                    "Date.time" => V::Str(at.clock().into()),
                    "Date.date" => V::Str(at.date().into()),
                    "Date.hours" => V::Int(at.hour),
                    "Date.minutes" => V::Int(at.minute),
                    "Date.seconds" => V::Int(at.second),
                    "Date.day" => V::Int(at.day),
                    "Date.month" => V::Int(at.month),
                    "Date.year" => V::Int(at.year),
                    _ => V::Int(at.weekday),
                }
            }
            ("Math.sqrt", 1) => V::Float(number(&argv[0])?.sqrt()),
            ("Math.sin", 1) => V::Float(number(&argv[0])?.sin()),
            ("Math.cos", 1) => V::Float(number(&argv[0])?.cos()),
            ("Math.tan", 1) => V::Float(number(&argv[0])?.tan()),
            ("Math.atan2", 2) => V::Float(number(&argv[0])?.atan2(number(&argv[1])?)),
            ("Math.exp", 1) => V::Float(number(&argv[0])?.exp()),
            ("Math.log10", 1) => V::Float(number(&argv[0])?.log10()),
            ("keys", 1) => match &argv[0] {
                V::Map(m) => V::array(m.keys().map(|k| V::str(k.as_str())).collect()),
                V::Rec(r) => V::array(r.entries().map(|(k, _)| V::str(k)).collect()),
                other => return fail(format!("Function not found: keys ({})", other.type_name())),
            },
            ("values", 1) => match &argv[0] {
                V::Map(m) => V::array(m.values().cloned().collect()),
                V::Rec(r) => V::array(r.entries().map(|(_, v)| v.clone()).collect()),
                other => return fail(format!("Function not found: values ({})", other.type_name())),
            },
            ("__interval", 2) => {
                let ms = argv[0].number().unwrap_or(0.0);
                V::Float(crate::start_interval(ms, text(&argv[1])?.to_string()))
            }
            // `Math`'s, as the language's own where it has them. `Math.log`
            // is the natural one, as in JavaScript.
            ("Math.log", 1) => V::Float(number(&argv[0])?.ln()),
            ("Math.log2", 1) => V::Float(number(&argv[0])?.log2()),
            ("Math.cbrt", 1) => V::Float(number(&argv[0])?.cbrt()),
            ("Math.atan", 1) => V::Float(number(&argv[0])?.atan()),
            ("Math.pow", 2) => V::Float(number(&argv[0])?.powf(number(&argv[1])?)),
            ("Math.hypot", _) => {
                let mut sum = 0.0;
                for v in &argv {
                    sum += number(v)?.powi(2);
                }
                V::Float(sum.sqrt())
            }
            ("Math.sign", 1) => match &argv[0] {
                V::Int(i) => V::Int(i.signum()),
                v => {
                    let f = number(v)?;
                    V::Float(if f == 0.0 || f.is_nan() { f } else { f.signum() })
                }
            },
            ("Object.keys", 1) => self.builtin("keys", argv)?,
            ("Object.values", 1) => self.builtin("values", argv)?,
            ("Object.entries", 1) => {
                let pair = |k: &str, v: &V| V::array(vec![V::str(k), v.clone()]);
                match &argv[0] {
                    V::Map(m) => V::array(m.iter().map(|(k, v)| pair(k, v)).collect()),
                    V::Rec(r) => V::array(r.entries().map(|(k, v)| pair(k, v)).collect()),
                    other => return fail(format!("Object.entries takes a map, not a {}", other.type_name())),
                }
            }
            ("Array.isArray", 1) => V::Bool(matches!(argv[0], V::Array(_))),
            ("Array.from", 1) => match &argv[0] {
                V::Array(a) => V::array(a.as_ref().clone()),
                V::Str(s) => V::array(s.chars().map(|c| V::str(c.to_string())).collect()),
                V::Range(a, b) => V::array((*a..*b).map(V::Int).collect()),
                other => return fail(format!("Array.from takes a list, a text or a range, not a {}", other.type_name())),
            },
            ("JSON.stringify", 1..=3) => {
                let indent = match argv.get(2) {
                    Some(V::Int(n)) => " ".repeat((*n).clamp(0, 10) as usize),
                    Some(V::Str(t)) => t.chars().take(10).collect(),
                    _ => String::new(),
                };
                let mut out = String::new();
                super::json::write(&argv[0], &indent, 0, &mut out);
                V::str(out)
            }
            ("JSON.parse", 1) => match super::json::read(&text(&argv[0])?, self.json_limits()) {
                Ok(v) => v,
                Err(e) => return fail(format!("JSON.parse: {e}")),
            },
            _ => return fail(not_found(name, &argv)),
        })
    }

    /// What the sandbox's limits need to know before a method builds: how long
    /// the text or list will be, and how much of that is new. Only asked under a
    /// sandbox.
    fn guard_method(&mut self, recv: &V, name: &str, argv: &[V]) -> R<()> {
        match recv {
            V::Array(items) => {
                let len = items.len();
                match name {
                    "push" | "insert" => self.grow_items(len + 1, 1),
                    "unshift" => self.grow_items(len + argv.len(), argv.len()),
                    "concat" => {
                        let more: usize = argv.iter().map(|a| if let V::Array(m) = a { m.len() } else { 1 }).sum();
                        self.grow_items(len + more, more)
                    }
                    _ => Ok(()),
                }
            }
            V::Str(s) => match (name, argv.first()) {
                ("repeat", Some(n)) => {
                    let times = number(n)?.max(0.0) as usize;
                    let total = s.len().saturating_mul(times);
                    self.grow_text(total, total)
                }
                ("padStart" | "padEnd", Some(n)) => {
                    let to = number(n)?.max(0.0) as usize;
                    let widest = match argv.get(1) {
                        Some(V::Str(w)) => w.chars().map(char::len_utf8).max().unwrap_or(1),
                        _ => 1,
                    };
                    let total = s.len().max(to.saturating_mul(widest));
                    self.grow_text(total, total.saturating_sub(s.len()))
                }
                ("replace" | "replaceAll", Some(V::Str(from))) => {
                    let Some(V::Str(to)) = argv.get(1) else { return Ok(()) };
                    // The most it can come to: every match replaced (and, for
                    // an empty pattern, a replacement between every character).
                    let matches = if from.is_empty() { s.chars().count() + 1 } else { s.len() / from.len() };
                    let matches = if name == "replace" { matches.min(1) } else { matches };
                    let total = (s.len() + matches.saturating_mul(to.len().saturating_sub(from.len()))).max(s.len());
                    self.grow_text(total, total - s.len())
                }
                _ => Ok(()),
            },
            V::Map(m) if name == "set" => match argv.first() {
                Some(V::Str(k)) if !m.contains_key(&**k) => self.grow_items(m.len() + 1, 1),
                _ => Ok(()),
            },
            _ => Ok(()),
        }
    }

    /// What `JSON.parse` may read: how deep, and how many entries in one list
    /// or object. A trusted document has a fixed depth and any number of
    /// entries.
    fn json_limits(&self) -> (usize, usize) {
        match &self.sandbox {
            Some(s) => (s.limits.max_nesting, s.limits.max_items),
            None => (super::json::TRUSTED_MAX_DEPTH, usize::MAX),
        }
    }

    /// A method of the language's on `recv`, which it may change. `None` when
    /// there is no such method for that kind of value.
    pub(super) fn method(&mut self, recv: &mut V, name: &str, argv: &[V]) -> R<Option<V>> {
        if self.sandbox.is_some() {
            self.guard_method(recv, name, argv)?;
        }
        let n = argv.len();
        let out = match recv {
            V::Array(items) => match (name, n) {
                ("push", 1) => {
                    let [x] = args_of::<1>(name, argv)?;
                    Rc::make_mut(items).push(x);
                    V::None
                }
                ("pop", 0) => Rc::make_mut(items).pop().unwrap_or(V::None),
                ("shift", 0) => {
                    let list = Rc::make_mut(items);
                    if list.is_empty() {
                        V::None
                    } else {
                        list.remove(0)
                    }
                }
                ("insert", 2) => {
                    let list = Rc::make_mut(items);
                    let at = argv[0].whole().ok_or(()).or_else(|_| fail("insert at a whole number"))?;
                    let len = list.len() as i64;
                    let at = if at < 0 { (len + at).max(0) } else { at.min(len) } as usize;
                    list.insert(at, argv[1].clone());
                    V::None
                }
                ("remove", 1) => {
                    let list = Rc::make_mut(items);
                    let len = list.len() as i64;
                    match argv[0].whole() {
                        Some(i) if (-len..len).contains(&i) => {
                            let at = if i < 0 { len + i } else { i } as usize;
                            list.remove(at)
                        }
                        Some(_) => V::None,
                        None => return fail("remove takes a whole number"),
                    }
                }
                ("clear", 0) => {
                    Rc::make_mut(items).clear();
                    V::None
                }
                ("truncate", 1) => {
                    let to = argv[0].whole().unwrap_or(0).max(0) as usize;
                    Rc::make_mut(items).truncate(to);
                    V::None
                }
                // In place, and the list back, as JavaScript does. It gave
                // `none` back, so `let r = a.reverse()` was `none` (AW-020).
                ("reverse", 0) => {
                    Rc::make_mut(items).reverse();
                    V::Array(Rc::clone(items))
                }
                ("toReversed", 0) => V::array(items.iter().rev().cloned().collect()),
                ("toSorted", 0 | 1) => {
                    let mut copy = V::array(items.as_ref().clone());
                    self.method(&mut copy, "sort", argv)?;
                    copy
                }
                ("concat", _) => {
                    let mut out = items.as_ref().clone();
                    for a in argv {
                        match a {
                            V::Array(more) => out.extend(more.iter().cloned()),
                            x => out.push(x.clone()),
                        }
                    }
                    V::array(out)
                }
                ("flat", 0 | 1) => {
                    let depth = match argv.first() {
                        Some(d) => number(d)?.max(0.0) as usize,
                        None => 1,
                    };
                    let mut out = Vec::new();
                    flatten(items, depth, &mut out);
                    V::array(out)
                }
                ("flatMap", 1) => {
                    let f = argv[0].clone();
                    let list = Rc::clone(items);
                    let mut out = Vec::new();
                    for (i, x) in list.iter().enumerate() {
                        match self.call_value(f.clone(), vec![x.clone(), V::Int(i as i64)])? {
                            V::Array(more) => out.extend(more.iter().cloned()),
                            y => out.push(y),
                        }
                    }
                    V::array(out)
                }
                ("findLast" | "findLastIndex", 1) => {
                    let f = argv[0].clone();
                    let list = Rc::clone(items);
                    let mut found = None;
                    for (i, x) in list.iter().enumerate().rev() {
                        if self.call_value(f.clone(), vec![x.clone(), V::Int(i as i64)])?.truthy() {
                            found = Some(i);
                            break;
                        }
                    }
                    match (name, found) {
                        ("findLast", Some(i)) => list[i].clone(),
                        ("findLast", None) => V::None,
                        (_, at) => V::Int(at.map_or(-1, |i| i as i64)),
                    }
                }
                ("lastIndexOf", 1) => V::Int(items.iter().rposition(|x| *x == argv[0]).map_or(-1, |i| i as i64)),
                ("at", 1) => {
                    let len = items.len() as i64;
                    match argv[0].whole() {
                        Some(i) if (-len..len).contains(&i) => items[if i < 0 { len + i } else { i } as usize].clone(),
                        _ => V::None,
                    }
                }
                ("fill", 1..=3) => {
                    let start = match argv.get(1) {
                        Some(s) => number(s)?,
                        None => 0.0,
                    };
                    let end = match argv.get(2) {
                        Some(e) => Some(number(e)?),
                        None => None,
                    };
                    let list = Rc::make_mut(items);
                    let (from, to) = bounds(list.len(), start, end);
                    for x in &mut list[from..to] {
                        *x = argv[0].clone();
                    }
                    V::Array(Rc::clone(items))
                }
                ("unshift", _) => {
                    let list = Rc::make_mut(items);
                    list.splice(0..0, argv.iter().cloned());
                    V::Int(list.len() as i64)
                }
                ("sort", 0) => {
                    let list = Rc::make_mut(items);
                    let mut failed = false;
                    list.sort_by(|a, b| match (a, b) {
                        (V::Str(x), V::Str(y)) => x.cmp(y),
                        _ => match (a.number(), b.number()) {
                            (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal),
                            _ => {
                                failed = true;
                                std::cmp::Ordering::Equal
                            }
                        },
                    });
                    if failed {
                        return fail("sort() without a comparison sorts numbers or texts, not a mix");
                    }
                    V::None
                }
                ("sort", 1) => {
                    let f = argv[0].clone();
                    let mut list = items.as_ref().clone();
                    // A merge sort that can stop on the comparison's error.
                    let mut err = None;
                    let mut keyed: Vec<V> = std::mem::take(&mut list);
                    merge_sort(&mut keyed, &mut |a, b| {
                        if err.is_some() {
                            return false;
                        }
                        match self.call_value(f.clone(), vec![a.clone(), b.clone()]) {
                            Ok(d) => d.number().unwrap_or(0.0) > 0.0,
                            Err(e) => {
                                err = Some(e);
                                false
                            }
                        }
                    });
                    if let Some(e) = err {
                        return Err(e);
                    }
                    *items = Rc::new(keyed);
                    V::Array(Rc::clone(items))
                }
                ("map", 1) => {
                    let f = argv[0].clone();
                    let list = Rc::clone(items);
                    let mut out = Vec::with_capacity(list.len());
                    for (i, x) in list.iter().enumerate() {
                        out.push(self.call_value(f.clone(), vec![x.clone(), V::Int(i as i64)])?);
                    }
                    V::array(out)
                }
                ("filter", 1) => {
                    let f = argv[0].clone();
                    let list = Rc::clone(items);
                    let mut out = Vec::new();
                    for (i, x) in list.iter().enumerate() {
                        if self.call_value(f.clone(), vec![x.clone(), V::Int(i as i64)])?.truthy() {
                            out.push(x.clone());
                        }
                    }
                    V::array(out)
                }
                ("find", 1) => {
                    let f = argv[0].clone();
                    let list = Rc::clone(items);
                    let mut found = V::None;
                    for (i, x) in list.iter().enumerate() {
                        if self.call_value(f.clone(), vec![x.clone(), V::Int(i as i64)])?.truthy() {
                            found = x.clone();
                            break;
                        }
                    }
                    found
                }
                ("findIndex", 1) => {
                    let f = argv[0].clone();
                    let list = Rc::clone(items);
                    let mut at = -1;
                    for (i, x) in list.iter().enumerate() {
                        if self.call_value(f.clone(), vec![x.clone(), V::Int(i as i64)])?.truthy() {
                            at = i as i64;
                            break;
                        }
                    }
                    V::Int(at)
                }
                ("some" | "every", 1) => {
                    let f = argv[0].clone();
                    let list = Rc::clone(items);
                    let every = name == "every";
                    let mut answer = every;
                    for (i, x) in list.iter().enumerate() {
                        let t = self.call_value(f.clone(), vec![x.clone(), V::Int(i as i64)])?.truthy();
                        if t != every {
                            answer = !every;
                            break;
                        }
                    }
                    V::Bool(answer)
                }
                ("forEach", 1) => {
                    let f = argv[0].clone();
                    let list = Rc::clone(items);
                    for (i, x) in list.iter().enumerate() {
                        self.call_value(f.clone(), vec![x.clone(), V::Int(i as i64)])?;
                    }
                    V::None
                }
                ("reduce", 1 | 2) => {
                    let f = argv[0].clone();
                    let list = Rc::clone(items);
                    let mut acc = argv.get(1).cloned().unwrap_or(V::None);
                    for (i, x) in list.iter().enumerate() {
                        acc = self.call_value(f.clone(), vec![acc, x.clone(), V::Int(i as i64)])?;
                    }
                    acc
                }
                ("includes", 1) => V::Bool(items.iter().any(|x| *x == argv[0])),
                ("indexOf", 1) => {
                    V::Int(items.iter().position(|x| *x == argv[0]).map_or(-1, |i| i as i64))
                }
                ("slice", 1 | 2) => {
                    let end = match argv.get(1) {
                        Some(e) => Some(number(e)?),
                        None => None,
                    };
                    let (from, to) = bounds(items.len(), number(&argv[0])?, end);
                    V::array(items[from..to].to_vec())
                }
                ("splice", 2 | 3) => {
                    let list = Rc::make_mut(items);
                    let len = list.len() as i64;
                    let start = argv[0].whole().unwrap_or(0);
                    let start = if start < 0 { (len + start).max(0) } else { start.min(len) } as usize;
                    let count = (argv[1].whole().unwrap_or(0).max(0) as usize).min(list.len() - start);
                    let with: Vec<V> = match argv.get(2) {
                        Some(V::Array(w)) => w.as_ref().clone(),
                        Some(x) => vec![x.clone()],
                        None => Vec::new(),
                    };
                    let removed: Vec<V> = list.splice(start..start + count, with).collect();
                    V::array(removed)
                }
                ("join", 0 | 1) => {
                    let sep = match argv.first() {
                        Some(s) => text(s)?.to_string(),
                        None => ",".to_string(),
                    };
                    V::str(items.iter().map(V::display).collect::<Vec<_>>().join(&sep))
                }
                ("set", 2) => {
                    let list = Rc::make_mut(items);
                    let len = list.len() as i64;
                    if let Some(i) = argv[0].whole() {
                        let at = if i < 0 { len + i } else { i };
                        if (0..len).contains(&at) {
                            list[at as usize] = argv[1].clone();
                        }
                    }
                    V::None
                }
                ("get", 1) => match argv[0].whole() {
                    Some(i) => {
                        let len = items.len() as i64;
                        let at = if i < 0 { len + i } else { i };
                        if (0..len).contains(&at) {
                            items[at as usize].clone()
                        } else {
                            V::None
                        }
                    }
                    None => V::None,
                },
                _ => return Ok(None),
            },
            V::Str(s) => match (name, n) {
                ("trim", 0) => V::str(s.trim()),
                ("toUpperCase", 0) => V::str(s.to_uppercase()),
                ("toLowerCase", 0) => V::str(s.to_lowercase()),
                ("startsWith", 1) => V::Bool(s.starts_with(text(&argv[0])?.as_ref())),
                ("endsWith", 1) => V::Bool(s.ends_with(text(&argv[0])?.as_ref())),
                ("includes", 1) => V::Bool(match &argv[0] {
                    V::Str(p) => s.contains(p.as_ref()),
                    other => return fail(format!("Function not found: includes (string, {})", other.type_name())),
                }),
                ("indexOf", 1) => {
                    let p = text(&argv[0])?;
                    V::Int(s.find(p.as_ref()).map_or(-1, |i| s[..i].chars().count() as i64))
                }
                ("repeat", 1) => V::str(s.repeat(number(&argv[0])?.max(0.0) as usize)),
                ("charAt", 1) => {
                    let i = number(&argv[0])?.max(0.0) as usize;
                    V::str(s.chars().nth(i).map(String::from).unwrap_or_default())
                }
                ("slice" | "substring", 1 | 2) => {
                    let chars: Vec<char> = s.chars().collect();
                    let end = match argv.get(1) {
                        Some(e) => Some(number(e)?),
                        None => None,
                    };
                    let (from, to) = bounds(chars.len(), number(&argv[0])?, end);
                    V::str(chars[from..to].iter().collect::<String>())
                }
                ("split", 0) => V::array(s.split_whitespace().map(V::str).collect()),
                // JavaScript's: an empty separator splits into characters.
                ("split", 1) => {
                    let sep = text(&argv[0])?;
                    if sep.is_empty() {
                        V::array(s.chars().map(|c| V::str(c.to_string())).collect())
                    } else {
                        V::array(s.split(sep.as_ref()).map(V::str).collect())
                    }
                }
                // JavaScript's: the first match, in a new text, the receiver
                // left alone. It changed the receiver, every match, and gave
                // `none` back (AW-020).
                ("replace", 2) => {
                    let (a, b) = (text(&argv[0])?, text(&argv[1])?);
                    V::str(s.replacen(a.as_ref(), b.as_ref(), 1))
                }
                ("replaceAll", 2) => {
                    let (a, b) = (text(&argv[0])?, text(&argv[1])?);
                    V::str(s.replace(a.as_ref(), b.as_ref()))
                }
                ("padStart" | "padEnd", 1 | 2) => {
                    let to = number(&argv[0])?.max(0.0) as usize;
                    let with = match argv.get(1) {
                        Some(w) => text(w)?,
                        None => " ".into(),
                    };
                    let short = if with.is_empty() { 0 } else { to.saturating_sub(s.chars().count()) };
                    let fill: String = with.chars().cycle().take(short).collect();
                    V::str(if name == "padStart" { format!("{fill}{s}") } else { format!("{s}{fill}") })
                }
                ("trimStart", 0) => V::str(s.trim_start()),
                ("trimEnd", 0) => V::str(s.trim_end()),
                ("at", 1) => {
                    let chars: Vec<char> = s.chars().collect();
                    let len = chars.len() as i64;
                    match argv[0].whole() {
                        Some(i) if (-len..len).contains(&i) => {
                            V::str(chars[if i < 0 { len + i } else { i } as usize].to_string())
                        }
                        _ => V::None,
                    }
                }
                ("lastIndexOf", 1) => {
                    let p = text(&argv[0])?;
                    V::Int(s.rfind(p.as_ref()).map_or(-1, |i| s[..i].chars().count() as i64))
                }
                ("clear", 0) => {
                    *s = "".into();
                    V::None
                }
                ("truncate", 1) => {
                    let to = argv[0].whole().unwrap_or(0).max(0) as usize;
                    *s = s.chars().take(to).collect::<String>().into();
                    V::None
                }
                ("get", 1) => match argv[0].whole() {
                    Some(i) => s.chars().nth(i.max(0) as usize).map_or(V::None, |c| V::str(c.to_string())),
                    None => V::None,
                },
                _ => return Ok(None),
            },
            V::Int(_) | V::Float(_) => {
                let v = recv.clone();
                match (name, n) {
                    ("trunc", 0) => whole_of(&v, f64::trunc)?,
                    ("floor", 0) => whole_of(&v, f64::floor)?,
                    ("ceil", 0) => whole_of(&v, f64::ceil)?,
                    ("round", 0) => whole_of(&v, f64::round)?,
                    ("toFloat", 0) => V::Float(number(&v)?),
                    ("toFixed", 0 | 1) => {
                        let digits = match argv.first() {
                            Some(d) => number(d)?.clamp(0.0, 100.0) as usize,
                            None => 0,
                        };
                        V::str(format!("{:.*}", digits, number(&v)?))
                    }
                    _ => return Ok(None),
                }
            }
            V::Map(m) => match (name, n) {
                ("keys", 0) => V::array(m.keys().map(|k| V::str(k.as_str())).collect()),
                ("values", 0) => V::array(m.values().cloned().collect()),
                ("get", 1) => m.get(text(&argv[0])?.as_ref()).cloned().unwrap_or(V::None),
                ("remove", 1) => Rc::make_mut(m).remove(text(&argv[0])?.as_ref()).unwrap_or(V::None),
                ("set", 2) => {
                    let key = text(&argv[0])?.to_string();
                    Rc::make_mut(m).insert(key, argv[1].clone());
                    V::None
                }
                ("clear", 0) => {
                    Rc::make_mut(m).clear();
                    V::None
                }
                ("unwrap", 0) => unwrap_result(recv)?,
                _ => return Ok(None),
            },
            V::Rec(r) => match (name, n) {
                ("keys", 0) => V::array(r.entries().map(|(k, _)| V::str(k)).collect()),
                ("values", 0) => V::array(r.entries().map(|(_, v)| v.clone()).collect()),
                ("get", 1) => r.get(text(&argv[0])?.as_ref()).cloned().unwrap_or(V::None),
                ("unwrap", 0) => unwrap_result(recv)?,
                ("set", 2) => {
                    let key = text(&argv[0])?;
                    match r.shape.slot(&key) {
                        Some(i) => Rc::make_mut(r).vals[i] = argv[1].clone(),
                        None if r.shape.is_closed() => return super::undeclared(&key),
                        None => {
                            *recv = V::Map(Rc::new(super::record_map(r)));
                            return self.method(recv, name, argv);
                        }
                    }
                    V::None
                }
                // A declared type's record keeps its fields; one nothing
                // declared becomes the map it was.
                ("remove", 1) | ("clear", 0) if r.shape.is_closed() => {
                    return Err(Flow::from(super::Fault {
                        message: format!("cannot {name} a field of a record: its type fixes its fields"),
                        kind: "type",
                        thrown: None,
                        at: None,
                    }))
                }
                ("remove", 1) | ("clear", 0) => {
                    *recv = V::Map(Rc::new(super::record_map(r)));
                    return self.method(recv, name, argv);
                }
                _ => return Ok(None),
            },
            V::Range(..) => return Ok(None),
            V::Element(el) => {
                let path = el.facts.path.clone();
                let action = match (name, n) {
                    ("focus", 0) => ElementAction::Focus(path, el.facts.field.clone()),
                    ("scrollIntoView", 0) => ElementAction::ScrollIntoView(path),
                    // Nothing else here: a debug build gives every arm its own
                    // locals, and this function's frame is the one `rux check`
                    // overflowed on (watchlist #41).
                    ("scrollBy", 2) => return scroll_by(path, argv),
                    ("scrollTo", 2) | ("scrollTo", 3) => return scroll_to(path, argv),
                    ("indexAt", 2) | ("rectsOf", 2) | ("caretAt", 1) => return text_geometry(el, name, argv),
                    ("tap", 0) => ElementAction::Tap(path),
                    ("play", 0) => ElementAction::Play(path),
                    ("pause", 0) => ElementAction::Pause(path),
                    ("setSelectionRange", 2) => {
                        let at = |v: &V| v.whole().map(|n| n.max(0) as usize);
                        match (at(&argv[0]), at(&argv[1])) {
                            (Some(start), Some(end)) => ElementAction::Select(path, start, end),
                            _ => return fail("setSelectionRange takes two whole numbers: `el.setSelectionRange(start, end)`"),
                        }
                    }
                    ("insertText", 1) => ElementAction::Insert(path, argv[0].display()),
                    ("clearHistory", 0) => ElementAction::ClearHistory(path),
                    _ => return Ok(None),
                };
                crate::ELEMENT_ACTIONS.with(|a| a.borrow_mut().push(action));
                V::None
            }
            V::Fn(_) => match name {
                "call" => {
                    let f = recv.clone();
                    self.call_value(f, argv.to_vec())?
                }
                _ => return Ok(None),
            },
            V::Bool(_) | V::None => return Ok(None),
            // A resource's methods are its Rust's, called as native calls.
            V::Native(_) => return Ok(None),
        };
        Ok(Some(out))
    }
}

/// A stable merge sort ordered by `greater(a, b)`, which a script's
/// comparison answers and may fail inside.
fn merge_sort(v: &mut Vec<V>, greater: &mut dyn FnMut(&V, &V) -> bool) {
    if v.len() <= 1 {
        return;
    }
    let right = v.split_off(v.len() / 2);
    let mut left = std::mem::take(v);
    let mut right = right;
    merge_sort(&mut left, greater);
    merge_sort(&mut right, greater);
    let (mut l, mut r) = (left.into_iter().peekable(), right.into_iter().peekable());
    while let (Some(a), Some(b)) = (l.peek(), r.peek()) {
        if greater(a, b) {
            v.push(r.next().expect("peeked"));
        } else {
            v.push(l.next().expect("peeked"));
        }
    }
    v.extend(l);
    v.extend(r);
}
