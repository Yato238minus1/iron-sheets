use super::{Lang, current};
use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentError, FluentResource, FluentValue};
use fluent_syntax::ast;
use rustc_hash::FxHashMap;
use std::borrow::Borrow;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

pub(super) const EN_FTL: &str = include_str!("../../lang/en.ftl");
pub(super) const DE_FTL: &str = include_str!("../../lang/de.ftl");

pub(super) struct Table {
    plain: FxHashMap<Box<str>, Box<str>>,
    plural: FxHashMap<Box<str>, Box<str>>,
    bundle: FluentBundle<FluentResource>,
}

static DE: OnceLock<Result<Table, String>> = OnceLock::new();
static AUTO: AtomicBool = AtomicBool::new(false);
static SYSTEM: OnceLock<Lang> = OnceLock::new();

pub(super) fn load() -> Result<&'static Table, String> {
    DE.get_or_init(|| Table::build(EN_FTL, DE_FTL))
        .as_ref()
        .map_err(Clone::clone)
}

pub(super) fn active() -> Option<&'static Table> {
    match current() {
        Lang::En => None,
        Lang::De => DE.get().and_then(|r| r.as_ref().ok()),
    }
}

pub(super) fn use_system_locale() {
    AUTO.store(true, Relaxed);
}

pub(super) fn system_language() -> Lang {
    if !AUTO.load(Relaxed) {
        return Lang::En;
    }
    *SYSTEM.get_or_init(|| sys_locale::get_locale().map_or(Lang::En, |l| Lang::from_locale(&l)))
}

pub(super) struct Message<'a> {
    pub id: &'a str,
    pub key: String,
    pub plural: bool,
}

pub(super) fn parse(name: &str, src: &str) -> Result<FluentResource, String> {
    FluentResource::try_new(src.to_owned()).map_err(|(_, errs)| {
        let (line, e) = errs.first().map_or((0, String::new()), |e| {
            let at = src.get(..e.pos.start).unwrap_or(src);
            (at.matches('\n').count() + 1, e.to_string())
        });
        format!("Translation file lang/{name}.ftl, line {line}: {e}; showing English")
    })
}

fn bundle<R: Borrow<FluentResource>>(lang: &str, res: R) -> Result<FluentBundle<R>, String> {
    let id = lang
        .parse()
        .map_err(|e| format!("language id {lang}: {e:?}"))?;
    let mut b = FluentBundle::new_concurrent(vec![id]);
    b.set_use_isolating(false);
    b.add_resource(res).map_err(|e| {
        let first = e.first().map(ToString::to_string).unwrap_or_default();
        format!("Translation file lang/{lang}.ftl: {first}; showing English")
    })?;
    Ok(b)
}

pub(super) fn english(en: &FluentResource) -> Result<Vec<Message<'_>>, String> {
    let b = bundle("en", en)?;
    let mut out = Vec::new();
    for entry in en.entries() {
        let ast::Entry::Message(m) = entry else {
            continue;
        };
        let Some(p) = &m.value else { continue };
        let mut errs = Vec::new();
        let key = format(&b, p, None, &mut errs);
        if let Some(e) = errs.first() {
            return Err(format!("Translation file lang/en.ftl, {}: {e}", m.id.name));
        }
        out.push(Message {
            id: m.id.name,
            key,
            plural: is_plural(p),
        });
    }
    Ok(out)
}

impl Table {
    pub(super) fn build(en_src: &str, de_src: &str) -> Result<Table, String> {
        let en = parse("en", en_src)?;
        let bundle = bundle("de", parse("de", de_src)?)?;
        let mut plain = FxHashMap::default();
        let mut plural = FxHashMap::default();
        for m in english(&en)? {
            let Some(p) = bundle.get_message(m.id).and_then(|d| d.value()) else {
                continue;
            };
            if m.plural || is_plural(p) {
                plural.insert(m.key.into(), m.id.into());
                continue;
            }
            let mut errs = Vec::new();
            let text = format(&bundle, p, None, &mut errs);
            if let Some(e) = errs.first() {
                return Err(format!(
                    "Translation file lang/de.ftl, {}: {e}; showing English",
                    m.id
                ));
            }
            plain.insert(m.key.into(), text.into());
        }
        Ok(Table {
            plain,
            plural,
            bundle,
        })
    }

    pub(super) fn get(&'static self, key: &str) -> Option<&'static str> {
        self.plain.get(key).map(|v| &**v)
    }

    pub(super) fn plural(&self, other: &str, n: usize) -> Option<String> {
        let id = self.plural.get(other)?;
        let p = self.bundle.get_message(id)?.value()?;
        Some(format(&self.bundle, p, Some(n), &mut Vec::new()))
    }
}

fn format<R: Borrow<FluentResource>>(
    b: &FluentBundle<R>,
    p: &ast::Pattern<&str>,
    n: Option<usize>,
    errs: &mut Vec<FluentError>,
) -> String {
    let mut args = FluentArgs::new();
    for v in vars(p) {
        match n {
            Some(n) if v == "n" => args.set(v, FluentValue::from(n)),
            _ => args.set(v, format!("{{{v}}}")),
        }
    }
    b.format_pattern(p, Some(&args), errs).into_owned()
}

fn is_plural(p: &ast::Pattern<&str>) -> bool {
    p.elements.iter().any(|e| {
        matches!(
            e,
            ast::PatternElement::Placeable {
                expression: ast::Expression::Select { .. }
            }
        )
    })
}

pub(super) fn vars<'a>(p: &ast::Pattern<&'a str>) -> Vec<&'a str> {
    fn pattern<'a>(p: &ast::Pattern<&'a str>, out: &mut Vec<&'a str>) {
        for e in &p.elements {
            if let ast::PatternElement::Placeable { expression } = e {
                expr(expression, out);
            }
        }
    }
    fn expr<'a>(e: &ast::Expression<&'a str>, out: &mut Vec<&'a str>) {
        match e {
            ast::Expression::Inline(i) => inline(i, out),
            ast::Expression::Select { selector, variants } => {
                inline(selector, out);
                for v in variants {
                    pattern(&v.value, out);
                }
            }
        }
    }
    fn inline<'a>(i: &ast::InlineExpression<&'a str>, out: &mut Vec<&'a str>) {
        match i {
            ast::InlineExpression::VariableReference { id } if !out.contains(&id.name) => {
                out.push(id.name)
            }
            ast::InlineExpression::Placeable { expression } => expr(expression, out),
            _ => {}
        }
    }
    let mut out = Vec::new();
    pattern(p, &mut out);
    out
}
