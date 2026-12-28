use d2_rs_core::ast::{self, Child, Node, Shared, SharedSlice};
use std::ops::Range;

pub type Span = Range<usize>;

#[derive(Debug, Default)]
pub struct Map {
    pub span: Span,
    pub items: Vec<Item>,
}

#[derive(Debug)]
pub enum Item {
    Key(Box<Key>),
    Import(Span),
    Spread(Span),
    Comment(Span),
}

#[derive(Debug)]
pub struct Seg {
    pub span: Span,
    pub text: String,
    pub quoted: bool,
}

#[derive(Debug, Default)]
pub struct Path {
    pub span: Span,
    pub segs: Vec<Seg>,
}

#[derive(Debug)]
pub struct Edge {
    pub span: Span,
    pub src: Path,
    pub dst: Path,
}

#[derive(Debug)]
pub struct Key {
    pub span: Span,
    pub filter: bool,
    pub path: Path,
    pub edges: Vec<Edge>,
    pub index: Option<(Span, Option<i64>)>,
    pub edge_path: Path,
    pub primary: Option<Val>,
    pub value: Option<Val>,
}

#[derive(Debug)]
pub enum Val {
    Map(Map),
    Array(Span, Vec<Val>),
    Scalar(Seg),
    Null(Span),
    Other(Span),
}

impl Val {
    pub fn span(&self) -> Span {
        match self {
            Val::Map(m) => m.span.clone(),
            Val::Scalar(s) => s.span.clone(),
            Val::Array(s, _) | Val::Null(s) | Val::Other(s) => s.clone(),
        }
    }

    pub fn text(&self) -> Option<&str> {
        match self {
            Val::Scalar(s) => Some(&s.text),
            _ => None,
        }
    }

    pub fn map(&self) -> Option<&Map> {
        match self {
            Val::Map(m) => Some(m),
            _ => None,
        }
    }
}

impl Key {
    pub fn is(&self, name: &str) -> bool {
        self.edges.is_empty() && !self.filter && self.path.is(&[name])
    }

    pub fn map(&self) -> Option<&Map> {
        self.value.as_ref().and_then(Val::map)
    }

    pub fn text(&self) -> Option<&str> {
        self.value
            .as_ref()
            .and_then(Val::text)
            .or_else(|| self.primary.as_ref().and_then(Val::text))
    }
}

impl Path {
    pub fn is(&self, names: &[&str]) -> bool {
        self.segs.len() == names.len()
            && self
                .segs
                .iter()
                .zip(names)
                .all(|(s, n)| !s.quoted && s.text.eq_ignore_ascii_case(n))
    }

    pub fn last(&self) -> Option<&str> {
        self.segs
            .last()
            .filter(|s| !s.quoted)
            .map(|s| s.text.as_str())
    }
}

impl Map {
    pub fn keys(&self) -> impl Iterator<Item = &Key> {
        self.items.iter().filter_map(|i| match i {
            Item::Key(k) => Some(&**k),
            _ => None,
        })
    }

    pub fn get(&self, name: &str) -> Option<&Key> {
        self.keys().filter(|k| k.is(name)).last()
    }
}

fn span(r: &ast::Range) -> Span {
    let at = |p: ast::Position| usize::try_from(p.byte).unwrap_or(0);
    at(r.start)..at(r.end).max(at(r.start))
}

fn each<T>(s: &Option<SharedSlice<T>>) -> impl Iterator<Item = Shared<T>> + '_ {
    s.iter().flat_map(SharedSlice::iter)
}

fn path(p: &Option<Shared<ast::KeyPath>>) -> Path {
    let Some(p) = p else {
        return Path::default();
    };
    let p = p.read();
    Path {
        span: span(&p.range),
        segs: each(&p.path)
            .filter_map(|s| {
                let node = s.read().as_ref()?.read().unbox()?;
                seg(&node)
            })
            .collect(),
    }
}

fn seg(c: &Child) -> Option<Seg> {
    let quoted = !matches!(c, Child::Unquoted(_) | Child::Number(_) | Child::Boolean(_));
    Some(Seg {
        span: span(&c.range()),
        text: ast::ScalarBox::from_child(Some(c.clone())).scalar_string(),
        quoted,
    })
}

fn val(c: Child) -> Val {
    match &c {
        Child::Map(m) => Val::Map(map(&m.read())),
        Child::Array(a) => {
            let a = a.read();
            let v = each(&a.nodes).filter_map(|n| n.read().unbox());
            Val::Array(
                span(&a.range),
                v.filter(|c| !matches!(c, Child::Comment(_) | Child::BlockComment(_)))
                    .map(val)
                    .collect(),
            )
        }
        Child::Null(_) => Val::Null(span(&c.range())),
        Child::Suspension(_) | Child::Import(_) | Child::Substitution(_) => {
            Val::Other(span(&c.range()))
        }
        _ => seg(&c).map_or_else(|| Val::Other(span(&c.range())), Val::Scalar),
    }
}

fn key(k: &ast::Key) -> Key {
    Key {
        span: span(&k.range),
        filter: k.ampersand || k.not_ampersand,
        path: path(&k.key),
        edges: each(&k.edges)
            .filter_map(|e| {
                let e = e.read().clone()?;
                let e = e.read();
                Some(Edge {
                    span: span(&e.range),
                    src: path(&e.src),
                    dst: path(&e.dst),
                })
            })
            .collect(),
        index: k.edge_index.as_ref().map(|i| {
            let i = i.read();
            (span(&i.range), i.int.as_ref().map(|n| *n.read()))
        }),
        edge_path: path(&k.edge_key),
        primary: k.primary.unbox().map(val),
        value: k.value.unbox().map(val),
    }
}

pub fn map(m: &ast::Map) -> Map {
    Map {
        span: span(&m.range),
        items: each(&m.nodes)
            .filter_map(|n| n.read().unbox())
            .filter_map(|c| {
                Some(match &c {
                    Child::Key(k) => Item::Key(Box::new(key(&k.read()))),
                    Child::Import(_) => Item::Import(span(&c.range())),
                    Child::Substitution(_) => Item::Spread(span(&c.range())),
                    Child::Comment(_) | Child::BlockComment(_) => Item::Comment(span(&c.range())),
                    _ => return None,
                })
            })
            .collect(),
    }
}

pub fn parse(text: &str) -> Map {
    map(&d2_rs_language::parse("", text.as_bytes(), None).map)
}
