use iron_sheets_core::config::MathSyntax;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub enum MathResult {
    Unavailable,
    Pending,
    Ready(Arc<MathBitmap>),
    Error(Arc<str>),
}

#[derive(Debug, Clone)]
pub struct MathBitmap {
    pub key: u64,
    pub width: u32,
    pub height: u32,
    pub rgba_premul: Vec<u8>,
    pub size_pt: [f32; 2],
    pub baseline_pt: f32,
    pub latex: bool,
    pub glyphs: Vec<MathGlyph>,
    pub glyph_text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MathGlyph {
    pub rect: [f32; 4],
    pub range: std::ops::Range<usize>,
}

pub trait MathRenderer: Send + Sync {
    fn math(
        &self,
        source: &str,
        display: bool,
        font_size_pt: f32,
        color: [u8; 4],
        pixels_per_pt: f32,
    ) -> MathResult;

    fn set_syntax(&self, _syntax: MathSyntax) {}

    fn hold(&self) -> Option<&MathHold> {
        None
    }

    fn math_in_slot(
        &self,
        slot: u64,
        source: &str,
        display: bool,
        font_size_pt: f32,
        color: [u8; 4],
        pixels_per_pt: f32,
    ) -> Held {
        let r = self.math(source, display, font_size_pt, color, pixels_per_pt);
        match self.hold() {
            Some(h) => {
                let look = MathHold::look(display, font_size_pt, color, pixels_per_pt);
                h.resolve(slot, look, source, r)
            }
            None => Held::plain(r),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Held {
    pub result: MathResult,
    pub error: Option<Arc<str>>,
    pub pending: bool,
}

impl Held {
    fn plain(result: MathResult) -> Held {
        Held {
            result,
            error: None,
            pending: false,
        }
    }
}

struct HeldRender {
    source: Box<str>,
    bm: Arc<MathBitmap>,
    seq: u64,
    broken: Option<Arc<str>>,
}

#[derive(Default)]
struct HoldMap {
    map: rustc_hash::FxHashMap<u64, HeldRender>,
    bytes: usize,
    seq: u64,
}

pub struct MathHold {
    inner: parking_lot::Mutex<HoldMap>,
    budget: usize,
}

impl Default for MathHold {
    fn default() -> Self {
        MathHold::with_budget(64 << 20)
    }
}

impl MathHold {
    pub fn with_budget(budget: usize) -> MathHold {
        MathHold {
            inner: Default::default(),
            budget,
        }
    }

    pub fn look(display: bool, font_size_pt: f32, color: [u8; 4], pixels_per_pt: f32) -> u64 {
        use std::hash::BuildHasher;
        rustc_hash::FxBuildHasher.hash_one((
            display,
            font_size_pt.to_bits(),
            color,
            pixels_per_pt.to_bits(),
        ))
    }

    pub fn clear(&self) {
        *self.inner.lock() = HoldMap::default();
    }

    pub fn bytes(&self) -> usize {
        self.inner.lock().bytes
    }

    pub fn resolve(&self, slot: u64, look: u64, source: &str, r: MathResult) -> Held {
        use std::hash::BuildHasher;
        let key = rustc_hash::FxBuildHasher.hash_one((slot, look));
        let mut h = self.inner.lock();
        match r {
            MathResult::Ready(bm) => {
                h.seq += 1;
                let seq = h.seq;
                h.bytes += bm.rgba_premul.len();
                let old = h.map.insert(
                    key,
                    HeldRender {
                        source: source.into(),
                        bm: bm.clone(),
                        seq,
                        broken: None,
                    },
                );
                if let Some(o) = old {
                    h.bytes -= o.bm.rgba_premul.len();
                }
                while h.bytes > self.budget {
                    let Some(oldest) = h.map.iter().min_by_key(|(_, e)| e.seq).map(|(k, _)| *k)
                    else {
                        break;
                    };
                    if let Some(e) = h.map.remove(&oldest) {
                        h.bytes -= e.bm.rgba_premul.len();
                    }
                }
                Held::plain(MathResult::Ready(bm))
            }
            MathResult::Error(e) => match h.map.get_mut(&key).filter(|o| related(&o.source, source)) {
                Some(o) => {
                    o.broken = Some(e.clone());
                    Held {
                        result: MathResult::Ready(o.bm.clone()),
                        error: Some(e),
                        pending: false,
                    }
                }
                None => Held::plain(MathResult::Error(e)),
            },
            MathResult::Pending => match h
                .map
                .get(&key)
                .filter(|o| o.broken.is_some() && related(&o.source, source))
            {
                Some(o) => Held {
                    result: MathResult::Ready(o.bm.clone()),
                    error: o.broken.clone(),
                    pending: true,
                },
                None => Held::plain(MathResult::Pending),
            },
            r => Held::plain(r),
        }
    }
}

fn related(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let n = a.len().min(b.len());
    let p = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let s = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take_while(|(x, y)| x == y)
        .count()
        .min(n - p);
    p + s >= 3 && 2 * (p + s) >= n
}

#[derive(Debug, Default, Clone, Copy)]
pub struct NoMath;

impl MathRenderer for NoMath {
    fn math(
        &self,
        _source: &str,
        _display: bool,
        _font_size_pt: f32,
        _color: [u8; 4],
        _pixels_per_pt: f32,
    ) -> MathResult {
        MathResult::Unavailable
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeClass {
    Comment,
    Str,
    Num,
    Kw,
    Func,
    Type,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodeRun {
    pub start: u32,
    pub end: u32,
    pub class: CodeClass,
}

#[derive(Debug, Clone)]
pub enum CodeHl {
    Plain,
    Pending(Option<Arc<[CodeRun]>>),
    Runs(Arc<[CodeRun]>),
}

pub trait CodeHighlighter: Send + Sync {
    fn get(&self, lang: &str, text: &str) -> CodeHl;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct NoHighlight;

impl CodeHighlighter for NoHighlight {
    fn get(&self, _lang: &str, _text: &str) -> CodeHl {
        CodeHl::Plain
    }
}

#[cfg(feature = "typst")]
pub struct TypstMath {
    engine: Arc<iron_sheets_typst::Engine>,
    hold: MathHold,
    converted: parking_lot::Mutex<rustc_hash::FxHashMap<u64, Arc<MathBitmap>>>,
    syntax: parking_lot::Mutex<MathSyntax>,
}

#[cfg(feature = "typst")]
impl TypstMath {
    pub fn new(engine: Arc<iron_sheets_typst::Engine>) -> Self {
        TypstMath {
            engine,
            hold: MathHold::default(),
            converted: Default::default(),
            syntax: Default::default(),
        }
    }
}

#[cfg(feature = "typst")]
impl TypstMath {
    fn render(
        &self,
        source: &str,
        latex: bool,
        display: bool,
        font_size_pt: f32,
        color: [u8; 4],
        pixels_per_pt: f32,
    ) -> MathResult {
        use iron_sheets_typst::{MathRequest, MathState};
        match self.engine.math(&MathRequest {
            source,
            display,
            font_size_pt,
            color,
            pixels_per_pt,
            latex,
        }) {
            MathState::Pending => MathResult::Pending,
            MathState::Error(e) => MathResult::Error(e),
            MathState::Ready(img) => {
                let mut map = self.converted.lock();
                if map.len() > 4096 {
                    map.clear();
                }
                let bitmap = map.entry(img.key).or_insert_with(|| {
                    Arc::new(MathBitmap {
                        key: img.key,
                        width: img.width,
                        height: img.height,
                        rgba_premul: img.rgba.clone(),
                        size_pt: img.size_pt,
                        baseline_pt: img.baseline_pt,
                        latex,
                        glyphs: img
                            .glyphs
                            .iter()
                            .map(|g| MathGlyph {
                                rect: g.rect,
                                range: g.range.clone(),
                            })
                            .collect(),
                        glyph_text: img.glyph_text.clone(),
                    })
                });
                MathResult::Ready(bitmap.clone())
            }
        }
    }
}

#[cfg(feature = "typst")]
fn may_fall_back(source: &str, latex: bool) -> bool {
    !latex
        || !source
            .as_bytes()
            .windows(2)
            .any(|w| w[0] == b'\\' && w[1].is_ascii_alphabetic())
}

#[cfg(feature = "typst")]
impl MathRenderer for TypstMath {
    fn set_syntax(&self, syntax: MathSyntax) {
        let mut cur = self.syntax.lock();
        if *cur != syntax {
            self.hold.clear();
        }
        *cur = syntax;
    }

    fn hold(&self) -> Option<&MathHold> {
        Some(&self.hold)
    }

    fn math(
        &self,
        source: &str,
        display: bool,
        font_size_pt: f32,
        color: [u8; 4],
        pixels_per_pt: f32,
    ) -> MathResult {
        let syntax = *self.syntax.lock();
        let latex = match syntax {
            MathSyntax::Auto => iron_sheets_md::looks_like_latex(source),
            s => s == MathSyntax::Latex,
        };
        let r = self.render(source, latex, display, font_size_pt, color, pixels_per_pt);
        if syntax == MathSyntax::Auto
            && may_fall_back(source, latex)
            && matches!(r, MathResult::Error(_))
        {
            let alt = self.render(source, !latex, display, font_size_pt, color, pixels_per_pt);
            if !matches!(alt, MathResult::Error(_)) {
                return alt;
            }
        }
        r
    }
}

#[cfg(all(test, feature = "typst"))]
mod fallback_tests {
    #[test]
    fn a_latex_command_is_never_retried_as_typst() {
        assert!(!super::may_fall_back(r"\foo + 1", true));
        assert!(
            super::may_fall_back("x_{i}", true),
            "LaTeX only by ^{{ / _{{: may still be Typst"
        );
        assert!(
            super::may_fall_back("x + 1", false),
            "Typst may fall back to LaTeX"
        );
    }
}

#[cfg(test)]
mod hold_tests {
    use super::*;

    fn bm(key: u64) -> MathResult {
        MathResult::Ready(Arc::new(MathBitmap {
            key,
            width: 1,
            height: 1,
            rgba_premul: vec![0; 4],
            size_pt: [1.0, 1.0],
            baseline_pt: 1.0,
            latex: false,
            glyphs: vec![],
            glyph_text: String::new(),
        }))
    }

    fn err() -> MathResult {
        MathResult::Error(Arc::from("unclosed delimiter"))
    }

    fn key(h: &Held) -> Option<u64> {
        match &h.result {
            MathResult::Ready(b) => Some(b.key),
            _ => None,
        }
    }

    #[test]
    fn an_error_keeps_the_last_render_of_the_same_slot() {
        let h = MathHold::default();
        let r = h.resolve(1, 0, "x + y", bm(7));
        assert_eq!((key(&r), r.error.is_none()), (Some(7), true));
        let r = h.resolve(1, 0, "x + y + frac(", err());
        assert_eq!(key(&r), Some(7));
        assert_eq!(r.error.as_deref(), Some("unclosed delimiter"));
    }

    #[test]
    fn no_earlier_render_shows_the_error_alone() {
        let h = MathHold::default();
        let r = h.resolve(1, 0, "frac(", err());
        assert!(matches!(r.result, MathResult::Error(_)) && r.error.is_none());
    }

    #[test]
    fn another_slot_or_formula_never_borrows_a_render() {
        let h = MathHold::default();
        h.resolve(1, 0, "x + y", bm(7));
        assert!(matches!(h.resolve(2, 0, "x + y +", err()).result, MathResult::Error(_)));
        assert!(
            matches!(h.resolve(1, 0, "sum_(i=0)^n a_i (", err()).result, MathResult::Error(_)),
            "an unrelated formula in the same slot (a block inserted above) shows its own error"
        );
        assert!(
            matches!(h.resolve(1, 9, "x + y +", err()).result, MathResult::Error(_)),
            "a render at another size or colour is not reused"
        );
    }

    #[test]
    fn a_tiny_held_formula_does_not_match_another_broken_one() {
        let h = MathHold::default();
        h.resolve(1, 0, "n", bm(1));
        assert!(matches!(h.resolve(1, 0, "n_1 + (", err()).result, MathResult::Error(_)));
        h.resolve(2, 0, "n_1", bm(2));
        assert_eq!(key(&h.resolve(2, 0, "n_1 + (", err())), Some(2));
    }

    #[test]
    fn two_sizes_of_one_slot_keep_their_own_render() {
        let h = MathHold::default();
        h.resolve(1, 10, "x + y", bm(1));
        h.resolve(1, 20, "x + y", bm(2));
        assert_eq!(key(&h.resolve(1, 10, "x + y + (", err())), Some(1));
        assert_eq!(key(&h.resolve(1, 20, "x + y + (", err())), Some(2));
    }

    #[test]
    fn the_hold_stays_under_its_byte_budget() {
        let h = MathHold::with_budget(10);
        let big = |k| {
            MathResult::Ready(Arc::new(MathBitmap {
                key: k,
                width: 1,
                height: 1,
                rgba_premul: vec![0; 4],
                size_pt: [1.0, 1.0],
                baseline_pt: 1.0,
                latex: false,
                glyphs: vec![],
                glyph_text: String::new(),
            }))
        };
        for k in 0..5 {
            h.resolve(k, 0, "x + y", big(k));
        }
        assert!(h.bytes() <= 10, "{}", h.bytes());
        assert_eq!(key(&h.resolve(4, 0, "x + y (", err())), Some(4), "the newest stays");
        assert!(matches!(h.resolve(0, 0, "x + y (", err()).result, MathResult::Error(_)), "the oldest went");
    }

    #[test]
    fn a_broken_formula_keeps_its_held_render_while_pending() {
        let h = MathHold::default();
        h.resolve(1, 0, "x + y", bm(7));
        h.resolve(1, 0, "x + y + (", err());
        let r = h.resolve(1, 0, "x + y + (a", MathResult::Pending);
        assert_eq!(key(&r), Some(7), "same geometry while it re-renders");
        assert!(r.pending && r.error.is_some());
        let h = MathHold::default();
        h.resolve(1, 0, "x + y", bm(7));
        let r = h.resolve(1, 0, "x + y + z", MathResult::Pending);
        assert!(matches!(r.result, MathResult::Pending), "a working formula waits as before");
    }

    #[test]
    fn a_new_render_replaces_the_held_one() {
        let h = MathHold::default();
        h.resolve(1, 0, "x", bm(1));
        h.resolve(1, 0, "x + y", bm(2));
        assert_eq!(key(&h.resolve(1, 0, "x + y +", err())), Some(2));
    }
}
