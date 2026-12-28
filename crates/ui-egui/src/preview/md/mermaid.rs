use super::play::Film;
use egui::ColorImage;
use iron_sheets_core::index::Index;
use parking_lot::RwLock;
use std::collections::BTreeMap;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Syntax {
    #[default]
    Mermaid,
    D2,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Kinds {
    pub mermaid: bool,
    pub d2: bool,
    #[cfg(feature = "d2")]
    pub defaults: iron_sheets_app_core::d2::own::Defaults,
}

impl Kinds {
    pub fn of(c: &iron_sheets_core::config::AppConfig) -> Kinds {
        Kinds {
            mermaid: cfg!(feature = "mermaid") && c.render_mermaid,
            d2: cfg!(feature = "d2") && c.render_d2,
            #[cfg(feature = "d2")]
            defaults: iron_sheets_app_core::d2::own::Defaults::of(c),
        }
    }

    pub fn any(self) -> bool {
        self.mermaid || self.d2
    }

    pub fn syntax(self, lang: &str) -> Option<Syntax> {
        if self.mermaid && lang.eq_ignore_ascii_case("mermaid") {
            Some(Syntax::Mermaid)
        } else if self.d2 && lang.eq_ignore_ascii_case("d2") {
            Some(Syntax::D2)
        } else {
            None
        }
    }
}

pub fn is_diagram_lang(lang: &str) -> bool {
    lang.eq_ignore_ascii_case("mermaid") || lang.eq_ignore_ascii_case("d2")
}

pub fn failed_msg(syntax: Syntax, error: &str) -> String {
    use iron_sheets_app_core::i18n::{fill, tr};
    let (msg, max) = match syntax {
        Syntax::Mermaid => (tr("Mermaid diagram could not be rendered: {error}"), SHORT),
        Syntax::D2 => (tr("D2 diagram could not be rendered: {error}"), 3 * SHORT),
    };
    fill(msg, &[("error", &first_line(error, max))])
}

pub fn incomplete_msg(text: &DiagramText) -> Option<String> {
    use iron_sheets_app_core::i18n::{fill, tr};
    if text.note.is_some() {
        return text.note.clone();
    }
    let notes = &text.notes;
    let mut what: Vec<String> = notes.iter().take(5).map(|n| short(n)).collect();
    if notes.len() > what.len() {
        what.push("...".into());
    }
    let msg = tr("Mermaid diagram is not drawn completely: {what}");
    (!what.is_empty()).then(|| fill(msg, &[("what", &what.join(", "))]))
}

#[derive(Clone, Default)]
pub struct Context {
    pub note: PathBuf,
    pub index: Option<Arc<RwLock<Index>>>,
    pub remote: BTreeMap<String, PathBuf>,
    pub rev: u64,
    pub motion: bool,
    pub play: bool,
    #[cfg(feature = "d2")]
    pub program: Option<iron_sheets_app_core::d2::own::Program>,
    #[cfg(feature = "d2")]
    pub defaults: iron_sheets_app_core::d2::own::Defaults,
}

#[derive(Clone)]
pub struct Job {
    pub syntax: Syntax,
    pub source: String,
    pub dark: bool,
    pub w_pts: f32,
    pub ppp: f32,
    pub px_w: Option<f32>,
    pub board: String,
    pub context: Context,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    Url(String),
    Note(String, Option<String>),
    Board(String),
}

#[derive(Clone, Debug)]
pub struct Label {
    pub rect: egui::Rect,
    pub text: String,
    pub size: f32,
    pub link: Option<Link>,
    pub shape: Option<egui::Rect>,
    pub node: Option<String>,
    pub edge: Option<usize>,
    pub line: Option<u32>,
}

#[derive(Debug, Default)]
pub struct DiagramText {
    pub size: [f32; 2],
    pub labels: Vec<Label>,
    pub edges: Vec<Edge>,
    pub spots: Vec<Spot>,
    pub boards: Arc<[String]>,
    pub notes: Vec<String>,
    pub note: Option<String>,
    pub center: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spot {
    pub rect: egui::Rect,
    pub route: Vec<egui::Pos2>,
    pub tip: String,
    pub link: Option<Link>,
    pub line: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub points: Vec<egui::Pos2>,
    pub at: Option<(u32, Range<usize>)>,
}

impl std::fmt::Debug for Extras {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Extras")
            .field("film", &self.film.is_some())
            .field("files", &self.files)
            .field("remote", &self.remote)
            .finish()
    }
}

#[derive(Clone, Default)]
pub struct Extras {
    pub film: Option<Arc<dyn Film>>,
    pub files: Vec<PathBuf>,
    pub remote: Vec<String>,
    pub zoom_ms: i64,
}

#[derive(Debug)]
pub struct Rendered {
    pub dims: [u32; 2],
    pub image: ColorImage,
    pub text: Arc<DiagramText>,
    pub extras: Extras,
}

#[derive(Debug)]
pub struct Fail {
    pub msg: String,
    pub transient: bool,
    pub files: Vec<PathBuf>,
}

pub(super) fn fail(msg: impl ToString) -> Fail {
    Fail {
        msg: msg.to_string(),
        transient: false,
        files: Vec::new(),
    }
}

#[cfg(feature = "mermaid")]
pub use super::mermaid_render::render;
#[cfg(not(feature = "mermaid"))]
pub fn render(_: &Job) -> Result<Rendered, Fail> {
    Err(fail(iron_sheets_app_core::i18n::tr(
        "Mermaid is not built in (cargo feature `mermaid`)",
    )))
}

const BASE_FONT: f32 = 15.0;

pub fn scale(font_size: f32) -> f32 {
    (font_size / BASE_FONT).clamp(0.4, 4.0)
}

pub fn job(
    syntax: Syntax,
    (src, board): (&str, &str),
    dark: bool,
    w: f32,
    ppp: f32,
    (scale, context): (f32, Context),
) -> (PathBuf, Job) {
    use std::hash::BuildHasher;
    let bucket = render_width(w);
    let key = rustc_hash::FxBuildHasher.hash_one((
        syntax,
        src,
        board,
        dark,
        bucket as u32,
        ppp.to_bits(),
        scale.to_bits(),
        (syntax == Syntax::D2).then_some((
            &context.note,
            &context.remote,
            context.rev,
            context.motion,
            context.play,
        )),
        #[cfg(feature = "d2")]
        (&context.program, context.defaults),
    ));
    let job = Job {
        syntax,
        source: src.to_string(),
        dark,
        w_pts: bucket / scale,
        ppp: ppp * scale,
        px_w: None,
        board: board.to_string(),
        context,
    };
    (PathBuf::from(format!("mermaid:{key:x}")), job)
}

pub fn render_width(w: f32) -> f32 {
    (w / 1024.0).ceil().max(1.0) * 1024.0
}

pub fn shown_size([iw, ih]: [u32; 2], w: f32, scale: f32) -> egui::Vec2 {
    let (iw, ih) = (iw.max(1) as f32, ih as f32);
    let k = (w / iw).min(scale);
    egui::vec2(iw * k, ih * k)
}

const SHORT: usize = 70;

pub fn short(e: &str) -> String {
    first_line(e, SHORT)
}

fn first_line(e: &str, max: usize) -> String {
    let l = e.lines().find(|l| !l.trim().is_empty()).unwrap_or(e).trim();
    if l.chars().count() > max {
        l.chars().take(max).collect::<String>() + "..."
    } else {
        l.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::{Kinds, Syntax};
    const M: Syntax = Syntax::Mermaid;

    #[test]
    fn fence_names_pick_the_renderer_the_settings_allow() {
        let k = |mermaid, d2| Kinds {
            mermaid,
            d2,
            #[cfg(feature = "d2")]
            defaults: Default::default(),
        };
        let all = k(true, true);
        assert_eq!(all.syntax("Mermaid"), Some(Syntax::Mermaid));
        assert_eq!(all.syntax("d2"), Some(Syntax::D2));
        assert_eq!(all.syntax("diagram"), None);
        assert_eq!(all.syntax("rust"), None);
        assert_eq!(k(true, false).syntax("d2"), None);
        assert_eq!(k(false, true).syntax("mermaid"), None);
        assert_eq!(k(false, false).syntax("mermaid"), None);
        let key = |s| {
            super::job(
                s,
                ("a -> b", ""),
                true,
                600.0,
                2.0,
                (1.0, Default::default()),
            )
            .0
        };
        assert_ne!(key(Syntax::Mermaid), key(Syntax::D2));
        let board = |b| {
            super::job(
                Syntax::D2,
                ("a -> b", b),
                true,
                600.0,
                2.0,
                (1.0, Default::default()),
            )
        };
        assert_ne!(board("").0, board("layers.x").0);
        assert_eq!(board("layers.x").1.board, "layers.x");
    }
    #[test]
    fn diagrams_grow_with_the_font_but_fit_the_column() {
        let s = super::scale(30.0);
        assert_eq!(
            super::shown_size([100, 50], 1000.0, s),
            egui::vec2(200.0, 100.0)
        );
        assert_eq!(
            super::shown_size([100, 50], 150.0, s),
            egui::vec2(150.0, 75.0)
        );
        assert_eq!(
            super::shown_size([100, 50], 1000.0, super::scale(15.0)),
            egui::vec2(100.0, 50.0)
        );
        let (a, ja) = super::job(
            M,
            ("graph TD", ""),
            true,
            600.0,
            2.0,
            (1.0, Default::default()),
        );
        let (b, jb) = super::job(
            M,
            ("graph TD", ""),
            true,
            600.0,
            2.0,
            (s, Default::default()),
        );
        assert_ne!(a, b);
        assert_eq!(
            (ja.w_pts * ja.ppp, jb.w_pts * jb.ppp),
            (1024.0 * 2.0, 1024.0 * 2.0)
        );
    }

    #[test]
    fn a_column_width_change_keeps_the_render() {
        let key = |w| super::job(M, ("graph TD", ""), true, w, 2.0, (1.0, Default::default())).0;
        assert_eq!(key(500.0), key(880.0), "sidebar toggled");
        assert_eq!(key(140.0), key(900.0));
    }
}
