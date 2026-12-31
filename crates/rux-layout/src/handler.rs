//! A handler an element carries: `@tap` and every other `@name`.

use std::any::Any;
use std::fmt;
use std::rc::Rc;

/// What a handler was written in the scope of, when that is more than its
/// component: the `r-for` rows around it, and the `<boundary>` it is in.
///
/// Layout carries it and never looks inside. What builds the tree makes it,
/// and what runs the handler reads the values out of it then, so one write to
/// a row's scope reaches every handler of the row, wherever it was copied to.
pub trait Scope: fmt::Debug {
    /// Whether both are the same row, as focus asks of a rebuilt tree.
    fn same_row(&self, other: &dyn Scope) -> bool;
    fn as_any(&self) -> &dyn Any;
}

/// The code of an `@name`, and the scope it reads when it runs.
///
/// Its debug output holds the scope's values, so two trees printed alike
/// have handlers that would do the same.
#[derive(Clone)]
pub struct Handler {
    src: Rc<str>,
    scope: Option<Rc<dyn Scope>>,
}

impl Handler {
    pub fn new(src: impl Into<Rc<str>>, scope: Option<Rc<dyn Scope>>) -> Self {
        Self { src: src.into(), scope }
    }

    /// The code, as it is written in the document or was made from it.
    pub fn src(&self) -> &str {
        &self.src
    }

    pub fn scope(&self) -> Option<&dyn Scope> {
        self.scope.as_deref()
    }

    /// Other code in the scope of this.
    pub fn with_src(&self, src: impl Into<Rc<str>>) -> Self {
        Self { src: src.into(), scope: self.scope.clone() }
    }

    /// Whether `other` is this handler in a tree built since: the same code
    /// in the same row. The rows of a list share their code, so that alone
    /// does not tell them apart.
    pub fn same_place(&self, other: &Self) -> bool {
        self.src == other.src
            && match (&self.scope, &other.scope) {
                (Some(a), Some(b)) => a.same_row(&**b),
                (None, None) => true,
                _ => false,
            }
    }
}

/// The same code in the very same scope. Two scopes holding equal values are
/// not equal: only one of them may be given the row's next values.
impl PartialEq for Handler {
    fn eq(&self, other: &Self) -> bool {
        self.src == other.src
            && match (&self.scope, &other.scope) {
                (Some(a), Some(b)) => std::ptr::addr_eq(Rc::as_ptr(a), Rc::as_ptr(b)),
                (None, None) => true,
                _ => false,
            }
    }
}

impl fmt::Debug for Handler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.scope {
            Some(scope) => write!(f, "{:?} in {scope:?}", self.src),
            None => write!(f, "{:?}", self.src),
        }
    }
}

impl From<&str> for Handler {
    fn from(src: &str) -> Self {
        Self::new(src, None)
    }
}

impl From<String> for Handler {
    fn from(src: String) -> Self {
        Self::new(src, None)
    }
}

impl From<&String> for Handler {
    fn from(src: &String) -> Self {
        Self::new(src.as_str(), None)
    }
}

impl From<&Handler> for Handler {
    fn from(handler: &Handler) -> Self {
        handler.clone()
    }
}
