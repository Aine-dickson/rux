//! Which fields of each of its props a component reads, so an instance whose
//! props moved only where it does not read them is left as it is.
//!
//! Read from the component's own text, its template's expressions and its
//! script, once when its components are made. A prop read anywhere other than
//! by a field (handed to a function, compared, spread, written in a way this
//! does not follow) is read whole, and any change to it expands the instance
//! as before. A prop handed on as it is to a tag's prop (`:view="view"`) is
//! read as far as that component reads it.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use rux_parser::{Element, Node as TplNode};

use super::{Components, Namespace};

/// What a component's own text does with one of its props.
#[derive(Clone, Debug, Default)]
pub(crate) struct PropUse {
    /// Read whole somewhere.
    whole: bool,
    /// The fields read by name: `view.items`, `view?.items`.
    fields: HashSet<String>,
    /// Handed on as it is to a tag's prop: the tag as written, and the prop.
    passes: Vec<(String, String)>,
}

/// What each of `props` is used for in `template` and `script`, in order.
pub(crate) fn prop_uses(template: &Element, script: &str, props: &[String]) -> Vec<PropUse> {
    let mut uses = vec![PropUse::default(); props.len()];
    if props.is_empty() {
        return uses;
    }
    walk(template, props, &mut uses);
    scan(script, props, &mut uses, true);
    uses
}

fn walk(el: &Element, props: &[String], uses: &mut [PropUse]) {
    for a in &el.attrs {
        let name = a.name.as_str();
        if let Some(bound) = name.strip_prefix(':') {
            let bound = bound.replace('-', "_");
            if !a.has_value {
                if let Some(k) = props.iter().position(|p| *p == bound) {
                    uses[k].whole = true;
                }
                continue;
            }
            if let Some(k) = props.iter().position(|p| p == a.value.trim()) {
                uses[k].passes.push((el.tag.clone(), bound));
                continue;
            }
            scan(&a.value, props, uses, false);
        } else if name.starts_with('@') {
            // A handler reads when it runs, from the instance and its row as
            // they are then: nothing built depends on it.
        } else if name.starts_with("r-") || name.starts_with("v-") || name.starts_with('#') {
            scan(&a.value, props, uses, false);
        } else if a.value.contains("{{") {
            braces(&a.value, props, uses);
        }
    }
    for child in &el.children {
        match child {
            TplNode::Element(e) => walk(e, props, uses),
            TplNode::Text(t, _) => braces(t, props, uses),
        }
    }
}

/// The `{{ }}` parts of text.
fn braces(text: &str, props: &[String], uses: &mut [PropUse]) {
    let mut rest = text;
    while let Some(open) = rest.find("{{") {
        let after = &rest[open + 2..];
        let Some(close) = after.find("}}") else {
            scan(after, props, uses, false);
            return;
        };
        scan(&after[..close], props, uses, false);
        rest = &after[close + 2..];
    }
}

fn ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_' || c == '$'
}

fn ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// Every place `code` names one of `props` as a value of its own, outside
/// strings and comments. In a script a name just after `prop` is the
/// declaration, not a read.
fn scan(code: &str, props: &[String], uses: &mut [PropUse], script: bool) {
    let b: Vec<char> = code.chars().collect();
    let mut i = 0;
    // The last character outside strings and comments that was not space,
    // and the word it ended, when it ended one.
    let mut prev: Option<char> = None;
    let mut word = String::new();
    // Brace depth, and the depths at which a template literal goes on.
    let mut depth = 0usize;
    let mut literals: Vec<usize> = Vec::new();
    while i < b.len() {
        let c = b[i];
        if c == '/' && b.get(i + 1) == Some(&'/') {
            while i < b.len() && b[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && b.get(i + 1) == Some(&'*') {
            i += 2;
            while i < b.len() && !(b[i] == '*' && b.get(i + 1) == Some(&'/')) {
                i += 1;
            }
            i += 2;
            continue;
        }
        if c == '"' || c == '\'' {
            i += 1;
            while i < b.len() && b[i] != c {
                if b[i] == '\\' {
                    i += 1;
                }
                i += 1;
            }
            i += 1;
            prev = Some(c);
            word.clear();
            continue;
        }
        if c == '`' {
            i = literal(&b, i + 1, &mut depth, &mut literals);
            prev = Some(c);
            word.clear();
            continue;
        }
        if c == '{' {
            depth += 1;
        }
        if c == '}' {
            depth = depth.saturating_sub(1);
            if literals.last() == Some(&depth) {
                literals.pop();
                i = literal(&b, i + 1, &mut depth, &mut literals);
                prev = Some('`');
                word.clear();
                continue;
            }
        }
        if ident_start(c) {
            let start = i;
            while i < b.len() && ident_char(b[i]) {
                i += 1;
            }
            let name: String = b[start..i].iter().collect();
            // After a lone `.` it is a field of something else; after `...`
            // it is spread, which reads it whole.
            let mut j = start;
            while j > 0 && b[j - 1].is_whitespace() {
                j -= 1;
            }
            let member = j > 0 && b[j - 1] == '.' && (j < 2 || b[j - 2] != '.');
            let declared = script && word == "prop" && prev.is_some_and(ident_char);
            if !member && !declared {
                if let Some(k) = props.iter().position(|p| *p == name) {
                    let field_at = match (b.get(i), b.get(i + 1)) {
                        (Some('.'), Some(n)) if ident_start(*n) => Some(i + 1),
                        (Some('?'), Some('.')) if b.get(i + 2).is_some_and(|n| ident_start(*n)) => Some(i + 2),
                        _ => None,
                    };
                    match field_at {
                        Some(mut j) => {
                            let from = j;
                            while j < b.len() && ident_char(b[j]) {
                                j += 1;
                            }
                            // A method (`view.keys()`) is not a field: what
                            // it answers may come from all of the value.
                            if b[j..].iter().find(|c| !c.is_whitespace()) == Some(&'(') {
                                uses[k].whole = true;
                            } else {
                                uses[k].fields.insert(b[from..j].iter().collect());
                            }
                        }
                        None => uses[k].whole = true,
                    }
                }
            }
            prev = b.get(i - 1).copied();
            word = name;
            continue;
        }
        if c.is_ascii_digit() {
            while i < b.len() && (ident_char(b[i]) || b[i] == '.') {
                i += 1;
            }
            prev = Some('0');
            word.clear();
            continue;
        }
        if !c.is_whitespace() {
            prev = Some(c);
            word.clear();
        }
        i += 1;
    }
}

/// Past the text of a template literal from `i`: to its closing backquote, or
/// into a `${` whose code is read as code, its depth noted.
fn literal(b: &[char], mut i: usize, depth: &mut usize, literals: &mut Vec<usize>) -> usize {
    while i < b.len() {
        match b[i] {
            '\\' => i += 2,
            '`' => return i + 1,
            '$' if b.get(i + 1) == Some(&'{') => {
                literals.push(*depth);
                *depth += 1;
                return i + 2;
            }
            _ => i += 1,
        }
    }
    i
}

/// The fields of `prop` that instances of `comp` read, through every tag it
/// hands the prop on to, and every name the prop is known by on the way.
/// `None` when it is read whole anywhere.
#[derive(Clone, Debug)]
pub(crate) struct Reads {
    pub fields: Option<HashSet<String>>,
    pub names: HashSet<String>,
}

/// What was found of each component's prop, by the two.
type Found = HashMap<(String, String), Rc<Reads>>;

thread_local! {
    /// What [`reads_of`] found, for the components it was last asked about.
    static FOUND: std::cell::RefCell<Option<(Rc<Components>, Found)>> = const { std::cell::RefCell::new(None) };
}

pub(crate) fn reads_of(comps: &Rc<Components>, namespaces: &HashMap<String, Namespace>, comp: &str, prop: &str) -> Rc<Reads> {
    FOUND.with(|f| {
        let mut f = f.borrow_mut();
        if !f.as_ref().is_some_and(|(c, _)| Rc::ptr_eq(c, comps)) {
            *f = Some((Rc::clone(comps), HashMap::new()));
        }
        let (_, memo) = f.as_mut().expect("just set");
        let mut visiting = HashSet::new();
        resolve(comps, namespaces, comp, prop, memo, &mut visiting)
    })
}

fn resolve(
    comps: &Components,
    namespaces: &HashMap<String, Namespace>,
    comp: &str,
    prop: &str,
    memo: &mut Found,
    visiting: &mut HashSet<(String, String)>,
) -> Rc<Reads> {
    let key = (comp.to_string(), prop.to_string());
    if let Some(r) = memo.get(&key) {
        return Rc::clone(r);
    }
    let whole = |names: HashSet<String>| Rc::new(Reads { fields: None, names });
    let mut names = HashSet::from([prop.to_string()]);
    // A component that hands a prop on to itself, somewhere down: read whole.
    if !visiting.insert(key.clone()) {
        return whole(names);
    }
    let found = (|| {
        let component = comps.get(comp)?;
        let at = component.props.iter().position(|p| p.name == prop)?;
        let used = component.prop_uses.get(at)?;
        if used.whole {
            return None;
        }
        let mut fields = used.fields.clone();
        let namespace = namespaces.get(comp)?;
        for (tag, child_prop) in &used.passes {
            let child = namespace.get(tag).or_else(|| namespace.get(&tag.replace('_', "-")))?;
            let theirs = resolve(comps, namespaces, child, child_prop, memo, visiting);
            names.extend(theirs.names.iter().cloned());
            fields.extend(theirs.fields.as_ref()?.iter().cloned());
        }
        Some(fields)
    })();
    visiting.remove(&key);
    let out = Rc::new(Reads { fields: found, names });
    memo.insert(key, Rc::clone(&out));
    out
}

/// The fields of the loop variable `var` that the row of `el` reads anywhere
/// but in handlers and the element's own `:style`. `None` when it is read whole, or handed
/// on whole to a tag.
pub(crate) fn rest_reads(el: &Element, var: &str) -> Option<HashSet<String>> {
    let mut row = el.clone();
    row.attrs.retain(|a| a.name != "r-for" && a.name != ":style");
    let used = prop_uses(&row, "", &[var.to_string()]).pop()?;
    (!used.whole && used.passes.is_empty()).then_some(used.fields)
}

/// Whether anything in `el` but its own `:class` and `:style` names `name`,
/// itself or through a `fn` of `script`.
pub(crate) fn named_beyond_own_style(el: &Element, script: &str, name: &str) -> bool {
    let mut row = el.clone();
    row.attrs.retain(|a| a.name != "r-for" && a.name != ":class" && a.name != ":style");
    let mut names = vec![name.to_string()];
    names.extend(fn_reads(script, name).into_iter().map(|(n, _)| n));
    let mut uses = vec![PropUse::default(); names.len()];
    walk(&row, &names, &mut uses);
    uses.iter().any(|u| u.whole || !u.fields.is_empty() || !u.passes.is_empty())
}

/// The names in a component's script that stand for one of its props: the
/// props themselves, each computed built on one, and each `fn` that reads one,
/// itself or through another `fn`. A name spelled the same as one counts, so
/// this may say too many and never too few.
pub fn names_of_props(script: &str, props: &[String], computeds: &[(String, String)]) -> HashSet<String> {
    let mut names: Vec<String> = props.to_vec();
    if names.is_empty() {
        return HashSet::new();
    }
    let mut parts: Vec<(String, String)> = functions(script);
    parts.extend(computeds.iter().cloned());
    loop {
        let before = names.len();
        parts.retain(|(name, body)| {
            let reads = names_any(body, &names);
            if reads {
                names.push(name.clone());
            }
            !reads
        });
        if names.len() == before {
            return names.into_iter().collect();
        }
    }
}

/// What one `fn` reads of a prop: its name, and the fields, or `None` for all
/// of it.
pub(crate) type FnRead = (String, Option<HashSet<String>>);

/// Each `fn` of `script` that reads `prop`, itself or through another `fn`,
/// with what it reads of it that way. A row that calls one reads those fields,
/// not the whole prop: Mava's field rows each call a `fn` that names one field
/// of the view, and every one was built again on every change to it.
pub(crate) fn fn_reads(script: &str, prop: &str) -> Vec<FnRead> {
    part_reads(script, prop, &[])
}

/// [`fn_reads`], and the same of each of `computeds`, by name.
fn part_reads(script: &str, prop: &str, computeds: &[(String, String)]) -> Vec<FnRead> {
    let readers = names_of_props(script, &[prop.to_string()], computeds);
    let mut bodies: Vec<(String, String)> = functions(script);
    bodies.extend(computeds.iter().cloned());
    bodies.retain(|(n, _)| n != prop && readers.contains(n));
    // The prop, then every `fn` that reads it, so one scan of a body finds
    // both what it reads itself and whom it calls.
    let mut names = vec![prop.to_string()];
    names.extend(bodies.iter().map(|(n, _)| n.clone()));
    let scans: Vec<Vec<PropUse>> = bodies
        .iter()
        .map(|(_, body)| {
            let mut uses = vec![PropUse::default(); names.len()];
            scan(body, &names, &mut uses, false);
            uses
        })
        .collect();
    let mut reads: Vec<Option<HashSet<String>>> =
        scans.iter().map(|u| (!u[0].whole).then(|| u[0].fields.clone())).collect();
    loop {
        let mut grew = false;
        for i in 0..bodies.len() {
            for j in 0..bodies.len() {
                let called = &scans[i][j + 1];
                if i == j || !(called.whole || !called.fields.is_empty()) {
                    continue;
                }
                let theirs = reads[j].clone();
                match (&mut reads[i], theirs) {
                    (Some(mine), Some(more)) => {
                        let before = mine.len();
                        mine.extend(more);
                        grew |= mine.len() != before;
                    }
                    (Some(_), None) => {
                        reads[i] = None;
                        grew = true;
                    }
                    (None, _) => {}
                }
            }
        }
        if !grew {
            break;
        }
    }
    bodies.into_iter().map(|(n, _)| n).zip(reads).collect()
}

/// Which of a component's `computeds` read `prop`, themselves, through a `fn`
/// or through another computed, with what they read of it.
pub(crate) fn computed_reads(
    comps: &Rc<Components>,
    tag: &str,
    component: &super::Component,
    prop: &str,
    computeds: &[(String, String)],
) -> Rc<[FnRead]> {
    COMPUTED_READS.with(|r| {
        let mut r = r.borrow_mut();
        if !r.as_ref().is_some_and(|(c, _)| Rc::ptr_eq(c, comps)) {
            *r = Some((Rc::clone(comps), HashMap::new()));
        }
        let (_, memo) = r.as_mut().expect("just set");
        let found = memo.entry((tag.to_string(), prop.to_string())).or_insert_with(|| {
            part_reads(&component.source, prop, computeds)
                .into_iter()
                .filter(|(n, _)| computeds.iter().any(|(c, _)| c == n))
                .collect()
        });
        Rc::clone(found)
    })
}

/// What [`computed_reads`] found, by the component and the prop.
type ComputedReads = HashMap<(String, String), Rc<[FnRead]>>;

thread_local! {
    /// What [`computed_reads`] found, for the components it was last asked
    /// about.
    static COMPUTED_READS: std::cell::RefCell<Option<(Rc<Components>, ComputedReads)>> =
        const { std::cell::RefCell::new(None) };
}

/// Whether `code` reads any of `names`, by [`scan`]'s account of what a read is.
pub fn names_any(code: &str, names: &[String]) -> bool {
    let mut uses = vec![PropUse::default(); names.len()];
    scan(code, names, &mut uses, false);
    uses.iter().any(|u| u.whole || !u.fields.is_empty())
}

/// Each `fn` written in `script`, by name, with its text from the name to the
/// end of its body.
fn functions(script: &str) -> Vec<(String, String)> {
    let b: Vec<char> = script.chars().collect();
    let code = code_only(&b);
    let mut out = Vec::new();
    let mut i = 0;
    while i < code.len() {
        if !ident_start(code[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < code.len() && ident_char(code[i]) {
            i += 1;
        }
        if code[start..i] != ['f', 'n'] {
            continue;
        }
        while i < code.len() && code[i].is_whitespace() {
            i += 1;
        }
        let named = i;
        while i < code.len() && ident_char(code[i]) {
            i += 1;
        }
        if named == i {
            continue;
        }
        let name: String = code[named..i].iter().collect();
        // The body ends where the braces close, unless another brace opens
        // right after: then what closed was a record type in the signature.
        let mut end = i;
        let mut depth = 0usize;
        while end < code.len() {
            match code[end] {
                '{' | '(' => depth += 1,
                '}' | ')' => {
                    depth = depth.saturating_sub(1);
                    let next = code[end + 1..].iter().find(|c| !c.is_whitespace());
                    if depth == 0 && code[end] == '}' && next != Some(&'{') {
                        end += 1;
                        break;
                    }
                }
                _ => {}
            }
            end += 1;
        }
        out.push((name, b[i..end].iter().collect()));
        i = end;
    }
    out
}

/// `b` with the text of its strings, template literals and comments blanked,
/// the same length.
fn code_only(b: &[char]) -> Vec<char> {
    let mut out = b.to_vec();
    let mut i = 0;
    // The brace depth each `${` was opened at.
    let mut depth = 0usize;
    let mut open: Vec<usize> = Vec::new();
    let mut in_literal = false;
    while i < b.len() {
        if in_literal {
            match b[i] {
                '`' => in_literal = false,
                '$' if b.get(i + 1) == Some(&'{') => {
                    out[i] = ' ';
                    i += 1;
                    out[i] = ' ';
                    open.push(depth);
                    in_literal = false;
                    i += 1;
                    continue;
                }
                '\\' => {
                    out[i] = ' ';
                    i += 1;
                }
                _ => {}
            }
            if i < b.len() {
                out[i] = ' ';
            }
            i += 1;
            continue;
        }
        match b[i] {
            '/' if b.get(i + 1) == Some(&'/') => {
                while i < b.len() && b[i] != '\n' {
                    out[i] = ' ';
                    i += 1;
                }
                continue;
            }
            '/' if b.get(i + 1) == Some(&'*') => {
                while i < b.len() && !(b[i] == '*' && b.get(i + 1) == Some(&'/')) {
                    out[i] = ' ';
                    i += 1;
                }
                for _ in 0..2 {
                    if i < b.len() {
                        out[i] = ' ';
                        i += 1;
                    }
                }
                continue;
            }
            q @ ('"' | '\'') => {
                i += 1;
                while i < b.len() && b[i] != q {
                    out[i] = ' ';
                    if b[i] == '\\' && i + 1 < b.len() {
                        i += 1;
                        out[i] = ' ';
                    }
                    i += 1;
                }
            }
            '`' => {
                out[i] = ' ';
                in_literal = true;
            }
            '{' => depth += 1,
            '}' if open.last() == Some(&depth) => {
                open.pop();
                out[i] = ' ';
                in_literal = true;
            }
            '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn standing(script: &str, computeds: &[(&str, &str)]) -> Vec<String> {
        let computeds: Vec<(String, String)> = computeds.iter().map(|(n, e)| (n.to_string(), e.to_string())).collect();
        let mut names: Vec<String> = names_of_props(script, &["value".to_string()], &computeds).into_iter().collect();
        names.sort();
        names
    }

    #[test]
    fn a_function_that_reads_a_prop_stands_for_it() {
        let script = "prop value: string;\nlet t = signal(\"\");\n\
            fn plain(e) { t = e.value + \"value }\"; }\n\
            effect { t = value; }\n\
            fn direct(): {a: int} { return value; }\n\
            fn through() { if t { direct(); } }\n\
            fn literal() { return `} ${ value } {`; }\n\
            fn after() { t = `value`; /* value } */ }\n";
        assert_eq!(standing(script, &[("twice", "value + value"), ("own", "t + t")]), ["direct", "literal", "through", "twice", "value"]);
    }

    #[test]
    fn a_handler_names_what_it_reads() {
        let names = vec!["value".to_string(), "save".to_string()];
        assert!(names_any("save()", &names));
        assert!(names_any("emit('a', value.x)", &names));
        assert!(!names_any("emit('value', event.value)", &names));
    }

    fn uses_in(script: &str, props: &[&str]) -> Vec<PropUse> {
        let props: Vec<String> = props.iter().map(|p| p.to_string()).collect();
        let mut uses = vec![PropUse::default(); props.len()];
        scan(script, &props, &mut uses, true);
        uses
    }

    fn fields(u: &PropUse) -> Vec<&str> {
        let mut f: Vec<&str> = u.fields.iter().map(String::as_str).collect();
        f.sort();
        f
    }

    #[test]
    fn fields_by_name_are_read_and_the_declaration_is_not() {
        let u = uses_in("prop view: View;\nfn a() { return view.items.length + view?.count; }", &["view"]);
        assert!(!u[0].whole);
        assert_eq!(fields(&u[0]), ["count", "items"]);
    }

    #[test]
    fn a_prop_read_any_other_way_is_read_whole() {
        for code in ["f(view)", "view == none", "let v = view;", "view[\"a\"]", "{ ...view }"] {
            assert!(uses_in(code, &["view"])[0].whole, "{code}");
        }
    }

    #[test]
    fn strings_comments_and_members_are_not_reads() {
        let u = uses_in("// view here\n/* view */ let a = \"view\"; let b = ui.view; let c = `x ${view.title} y view`;", &["view"]);
        assert!(!u[0].whole);
        assert_eq!(fields(&u[0]), ["title"]);
    }
}

/// What the rows of one `r-for` element read of each of `props`, the
/// instance's: what its subtree names, through the tags it hands a prop on to.
/// The element's own `r-for` is read by the list, not by a row. A prop a `fn`
/// named in the row reads is read whole.
pub(crate) fn row_reads(
    comps: &Rc<Components>,
    namespaces: &HashMap<String, Namespace>,
    tag: &str,
    component: &super::Component,
    el: &Element,
    props: &[String],
) -> Vec<Rc<Reads>> {
    ROW_READS.with(|r| {
        let mut r = r.borrow_mut();
        if !r.as_ref().is_some_and(|(c, _)| Rc::ptr_eq(c, comps)) {
            *r = Some((Rc::clone(comps), HashMap::new()));
        }
        let (_, memo) = r.as_mut().expect("just set");
        let key = el as *const Element as usize;
        if let Some(found) = memo.get(&key) {
            return found.clone();
        }
        let mut row = el.clone();
        row.attrs.retain(|a| a.name != "r-for");
        let found: Vec<Rc<Reads>> = props
            .iter()
            .map(|prop| {
                let one = std::slice::from_ref(prop);
                let used = &prop_uses(&row, "", one)[0];
                let calls = component
                    .props
                    .iter()
                    .position(|p| p.name == *prop)
                    .and_then(|k| component.prop_fns.get(k))
                    .map_or(&[][..], Vec::as_slice);
                let mut names = HashSet::from([prop.clone()]);
                let mut fields = (!used.whole).then(|| used.fields.clone());
                // What the row reads through the `fn`s it names.
                if !calls.is_empty() {
                    let called: Vec<String> = calls.iter().map(|(n, _)| n.clone()).collect();
                    let mut uses = vec![PropUse::default(); called.len()];
                    walk(&row, &called, &mut uses);
                    for (u, (_, theirs)) in uses.iter().zip(calls) {
                        if !(u.whole || !u.fields.is_empty() || !u.passes.is_empty()) {
                            continue;
                        }
                        match (&mut fields, theirs) {
                            (Some(mine), Some(more)) => mine.extend(more.iter().cloned()),
                            _ => fields = None,
                        }
                    }
                }
                for (child_tag, child_prop) in &used.passes {
                    let theirs = namespaces
                        .get(tag)
                        .and_then(|n| n.get(child_tag).or_else(|| n.get(&child_tag.replace('_', "-"))))
                        .map(|child| reads_of(comps, namespaces, child, child_prop));
                    match theirs {
                        Some(theirs) => {
                            names.extend(theirs.names.iter().cloned());
                            match (&mut fields, &theirs.fields) {
                                (Some(mine), Some(more)) => mine.extend(more.iter().cloned()),
                                _ => fields = None,
                            }
                        }
                        None => fields = None,
                    }
                }
                Rc::new(Reads { fields, names })
            })
            .collect();
        memo.insert(key, found.clone());
        found
    })
}

/// What was found of each row's element, by where it is.
type ByRow = HashMap<usize, Vec<Rc<Reads>>>;

thread_local! {
    /// What [`row_reads`] found, by the row's element, for the components it
    /// was last asked about.
    static ROW_READS: std::cell::RefCell<Option<(Rc<Components>, ByRow)>> =
        const { std::cell::RefCell::new(None) };
}

/// What the rows of `el` read of each of `state`, a component's own values: in
/// the element's subtree, or through a `fn` of the script that the subtree
/// names. The fields, none for a value the rows never name, or `None` for all
/// of it. A computed is a value of its own, compared where it is named itself.
///
/// By fields, as a prop is: each row of Mava's timeline calls a `fn` that
/// reads the name of a computed, and all of them were built again when one of
/// the rows it also holds was renamed.
pub(crate) fn row_state_reads(comps: &Rc<Components>, component: &super::Component, el: &Element, state: &[String]) -> StateReads {
    ROW_STATE_READS.with(|r| {
        let mut r = r.borrow_mut();
        if !r.as_ref().is_some_and(|(c, _)| Rc::ptr_eq(c, comps)) {
            *r = Some((Rc::clone(comps), HashMap::new()));
        }
        let (_, memo) = r.as_mut().expect("just set");
        let key = el as *const Element as usize;
        if let Some(found) = memo.get(&key).filter(|f| f.len() == state.len()) {
            return Rc::clone(found);
        }
        let mut row = el.clone();
        row.attrs.retain(|a| a.name != "r-for");
        let found: StateReads = state
            .iter()
            .map(|name| {
                // The value, then every `fn` that reads it.
                let calls = fn_reads(&component.source, name);
                let mut names = vec![name.clone()];
                names.extend(calls.iter().map(|(n, _)| n.clone()));
                let mut uses = vec![PropUse::default(); names.len()];
                walk(&row, &names, &mut uses);
                // Handed on to a tag, it is read whole.
                if uses[0].whole || !uses[0].passes.is_empty() {
                    return None;
                }
                let mut fields = std::mem::take(&mut uses[0].fields);
                for (u, (_, theirs)) in uses[1..].iter().zip(&calls) {
                    if u.whole || !u.fields.is_empty() || !u.passes.is_empty() {
                        fields.extend(theirs.as_ref()?.iter().cloned());
                    }
                }
                Some(fields)
            })
            .collect();
        memo.insert(key, Rc::clone(&found));
        found
    })
}

/// What [`row_state_reads`] answers, in the order it was asked.
pub(crate) type StateReads = Rc<[Option<HashSet<String>>]>;

/// What [`row_state_reads`] found of each row's element, by where it is.
type StateByRow = HashMap<usize, StateReads>;

thread_local! {
    /// What [`row_state_reads`] found, by the row's element, as [`ROW_READS`].
    static ROW_STATE_READS: std::cell::RefCell<Option<(Rc<Components>, StateByRow)>> =
        const { std::cell::RefCell::new(None) };
}
