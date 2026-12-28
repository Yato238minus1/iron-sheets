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

pub const MATH_SOURCE_LIMIT: usize = 8 * 1024;

pub fn math_too_long(source: &str) -> Option<MathResult> {
    (source.len() > MATH_SOURCE_LIMIT).then(|| {
        let kb = |n: usize| n.div_ceil(1024).to_string();
        MathResult::Error(
            crate::i18n::fill(
                crate::i18n::tr("Formula too long to render ({size} KB, limit {limit} KB)"),
                &[
                    ("size", &kb(source.len())),
                    ("limit", &kb(MATH_SOURCE_LIMIT)),
                ],
            )
            .into(),
        )
    })
}

pub fn math_looks_like_latex(source: &str) -> bool {
    iron_sheets_md::looks_like_latex(&source[..source.floor_char_boundary(MATH_SOURCE_LIMIT)])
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

    #[allow(clippy::too_many_arguments)]
    fn math_in_slot(
        &self,
        slot: u64,
        source: &str,
        display: bool,
        font_size_pt: f32,
        color: [u8; 4],
        pixels_per_pt: f32,
        copies: &dyn Fn(&str) -> Vec<u64>,
    ) -> Held {
        if let Some(r) = math_too_long(source) {
            return Held::plain(r);
        }
        let r = self.math(source, display, font_size_pt, color, pixels_per_pt);
        match self.hold() {
            Some(h) => {
                let look = MathHold::look(display, font_size_pt, color, pixels_per_pt);
                h.resolve(slot, look, source, r, copies)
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
    bm: Option<Arc<MathBitmap>>,
    seq: u64,
    broken: Option<Arc<str>>,
}

impl HeldRender {
    fn bytes(&self) -> usize {
        size_of::<Self>()
            + self.source.len()
            + self.bm.as_ref().map_or(0, |b| b.rgba_premul.len())
            + self.broken.as_ref().map_or(0, |e| e.len())
    }

    fn held(&self, pending: bool) -> Option<Held> {
        let (result, error) = match (&self.bm, &self.broken) {
            (Some(bm), e) => (MathResult::Ready(bm.clone()), e.clone()),
            (None, Some(e)) => (MathResult::Error(e.clone()), None),
            (None, None) => return None,
        };
        Some(Held {
            result,
            error,
            pending,
        })
    }
}

#[derive(Default)]
struct HoldMap {
    map: rustc_hash::FxHashMap<u64, HeldRender>,
    bytes: usize,
    seq: u64,
}

impl HoldMap {
    fn put(
        &mut self,
        key: u64,
        source: &str,
        (bm, broken): (Option<Arc<MathBitmap>>, Option<Arc<str>>),
        budget: usize,
    ) {
        self.seq += 1;
        let new = HeldRender {
            source: source.into(),
            bm,
            seq: self.seq,
            broken,
        };
        self.bytes += new.bytes();
        if let Some(o) = self.map.insert(key, new) {
            self.bytes -= o.bytes();
        }
        while self.bytes > budget {
            let Some(oldest) = self.map.iter().min_by_key(|(_, e)| e.seq).map(|(k, _)| *k) else {
                break;
            };
            self.drop_entry(oldest);
        }
    }

    fn drop_entry(&mut self, key: u64) {
        if let Some(e) = self.map.remove(&key) {
            self.bytes -= e.bytes();
        }
    }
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

    pub fn resolve(
        &self,
        slot: u64,
        look: u64,
        source: &str,
        r: MathResult,
        copies: &dyn Fn(&str) -> Vec<u64>,
    ) -> Held {
        use std::hash::BuildHasher;
        let key_of = |slot: u64| rustc_hash::FxBuildHasher.hash_one((slot, look));
        let key = key_of(slot);
        let mut h = self.inner.lock();
        let moved = h.map.get(&key).is_some_and(|o| {
            related(&o.source, source)
                && copies(&o.source)
                    .into_iter()
                    .any(|s| h.map.get(&key_of(s)).is_none_or(|c| c.source != o.source))
        });
        if moved && !matches!(r, MathResult::Ready(_)) {
            h.drop_entry(key);
        }
        match r {
            MathResult::Ready(bm) => {
                h.put(key, source, (Some(bm.clone()), None), self.budget);
                Held::plain(MathResult::Ready(bm))
            }
            MathResult::Error(e) => match h.map.get_mut(&key) {
                Some(o) if o.bm.is_some() && related(&o.source, source) => {
                    o.broken = Some(e.clone());
                    o.held(false).unwrap_or(Held::plain(MathResult::Error(e)))
                }
                _ => {
                    h.put(key, source, (None, Some(e.clone())), self.budget);
                    Held::plain(MathResult::Error(e))
                }
            },
            MathResult::Pending => h
                .map
                .get(&key)
                .filter(|o| o.source.trim().is_empty() || related(&o.source, source))
                .and_then(|o| o.held(true))
                .unwrap_or(Held::plain(MathResult::Pending)),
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
    n > 0 && p + s >= n.min(3) && 2 * (p + s) >= n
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
    converted: parking_lot::Mutex<rustc_hash::FxHashMap<u64, std::sync::Weak<MathBitmap>>>,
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
                if let Some(bitmap) = map.get(&img.key).and_then(std::sync::Weak::upgrade) {
                    return MathResult::Ready(bitmap);
                }
                if map.len() > 4096 {
                    map.clear();
                }
                let bitmap = Arc::new(MathBitmap {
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
                });
                map.insert(img.key, Arc::downgrade(&bitmap));
                MathResult::Ready(bitmap)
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
        if let Some(r) = math_too_long(source) {
            return r;
        }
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
    use super::*;

    #[test]
    fn a_formula_over_the_size_limit_is_refused_without_a_render() {
        let engine = iron_sheets_typst::Engine::new(iron_sheets_typst::EngineConfig {
            system_fonts: false,
            notify: Arc::new(|| {}),
        });
        let math = TypstMath::new(Arc::new(engine));
        let long = "x + 1\n".repeat(MATH_SOURCE_LIMIT / 6 + 1);
        let held = math.math_in_slot(1, &long, true, 12.0, [0; 4], 1.0, &|_| vec![]);
        match held.result {
            MathResult::Error(e) => assert!(e.contains("too long"), "{e}"),
            r => panic!("expected the too-long state, got {r:?}"),
        }
        assert!(!held.pending);
        assert!(matches!(
            math.math("x + 1", true, 12.0, [0; 4], 1.0),
            MathResult::Pending
        ));
    }

    #[test]
    fn a_bitmap_nobody_shows_is_freed() {
        let engine = iron_sheets_typst::Engine::new(iron_sheets_typst::EngineConfig {
            system_fonts: false,
            notify: Arc::new(|| {}),
        });
        let math = TypstMath::new(Arc::new(engine));
        let start = std::time::Instant::now();
        let shown = loop {
            match math.math("x + 1", true, 12.0, [0; 4], 1.0) {
                MathResult::Ready(bm) => break bm,
                r => assert!(start.elapsed().as_secs() < 60, "{r:?}"),
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        let MathResult::Ready(again) = math.math("x + 1", true, 12.0, [0; 4], 1.0) else {
            panic!("rendered once");
        };
        assert!(Arc::ptr_eq(&shown, &again), "one copy for every place");
        let gone = Arc::downgrade(&shown);
        drop((shown, again));
        assert!(gone.upgrade().is_none());
    }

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
        let r = h.resolve(1, 0, "x + y", bm(7), &|_| vec![]);
        assert_eq!((key(&r), r.error.is_none()), (Some(7), true));
        let r = h.resolve(1, 0, "x + y + frac(", err(), &|_| vec![]);
        assert_eq!(key(&r), Some(7));
        assert_eq!(r.error.as_deref(), Some("unclosed delimiter"));
    }

    #[test]
    fn no_earlier_render_shows_the_error_alone() {
        let h = MathHold::default();
        let r = h.resolve(1, 0, "frac(", err(), &|_| vec![]);
        assert!(matches!(r.result, MathResult::Error(_)) && r.error.is_none());
    }

    #[test]
    fn another_slot_or_formula_never_borrows_a_render() {
        let h = MathHold::default();
        h.resolve(1, 0, "x + y", bm(7), &|_| vec![]);
        assert!(matches!(
            h.resolve(2, 0, "x + y +", err(), &|_| vec![]).result,
            MathResult::Error(_)
        ));
        assert!(
            matches!(
                h.resolve(1, 0, "sum_(i=0)^n a_i (", err(), &|_| vec![])
                    .result,
                MathResult::Error(_)
            ),
            "an unrelated formula in the same slot (a block inserted above) shows its own error"
        );
        assert!(
            matches!(
                h.resolve(1, 9, "x + y +", err(), &|_| vec![]).result,
                MathResult::Error(_)
            ),
            "a render at another size or colour is not reused"
        );
    }

    #[test]
    fn a_formula_moved_to_another_slot_is_never_borrowed() {
        let h = MathHold::default();
        h.resolve(1, 0, "n", bm(1), &|_| vec![]);
        assert!(
            matches!(
                h.resolve(1, 0, "n_1 + (", err(), &|s| if s == "n" {
                    vec![2]
                } else {
                    vec![]
                })
                .result,
                MathResult::Error(_)
            ),
            "n moved to slot 2: a formula inserted above it does not borrow its render"
        );
        h.resolve(2, 0, "n", bm(1), &|_| vec![]);
        assert!(
            matches!(
                h.resolve(1, 0, "n_1 + (", err(), &|_| vec![]).result,
                MathResult::Error(_)
            ),
            "the refused render is dropped, also once n renders in its new slot"
        );
        h.resolve(3, 0, "n", bm(3), &|_| vec![]);
        assert_eq!(
            key(&h.resolve(3, 0, "n_1 + (", err(), &|_| vec![])),
            Some(3),
            "n itself was edited: even a one-letter render is kept"
        );
    }

    #[test]
    fn an_edited_copy_of_a_repeated_formula_keeps_its_render() {
        let h = MathHold::default();
        h.resolve(1, 0, "a + b", bm(1), &|_| vec![]);
        h.resolve(2, 0, "a + b", bm(2), &|_| vec![]);
        let copies = |s: &str| if s == "a + b" { vec![2] } else { vec![] };
        assert_eq!(key(&h.resolve(1, 0, "a + b + (", err(), &copies)), Some(1));
        assert_eq!(
            key(&h.resolve(1, 0, "a + b + (", MathResult::Pending, &copies)),
            Some(1)
        );
    }

    #[test]
    fn two_sizes_of_one_slot_keep_their_own_render() {
        let h = MathHold::default();
        h.resolve(1, 10, "x + y", bm(1), &|_| vec![]);
        h.resolve(1, 20, "x + y", bm(2), &|_| vec![]);
        assert_eq!(
            key(&h.resolve(1, 10, "x + y + (", err(), &|_| vec![])),
            Some(1)
        );
        assert_eq!(
            key(&h.resolve(1, 20, "x + y + (", err(), &|_| vec![])),
            Some(2)
        );
    }

    #[test]
    fn the_hold_stays_under_its_byte_budget() {
        let budget = 2 * (size_of::<HeldRender>() + 9) + 1;
        let h = MathHold::with_budget(budget);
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
            h.resolve(k, 0, "x + y", big(k), &|_| vec![]);
        }
        assert!(h.bytes() <= budget, "{}", h.bytes());
        assert_eq!(
            key(&h.resolve(4, 0, "x + y (", err(), &|_| vec![])),
            Some(4),
            "the newest stays"
        );
        assert!(
            matches!(
                h.resolve(0, 0, "x + y (", err(), &|_| vec![]).result,
                MathResult::Error(_)
            ),
            "the oldest went"
        );
    }

    #[test]
    fn a_broken_formula_keeps_its_held_render_while_pending() {
        let h = MathHold::default();
        h.resolve(1, 0, "x + y", bm(7), &|_| vec![]);
        h.resolve(1, 0, "x + y + (", err(), &|_| vec![]);
        let r = h.resolve(1, 0, "x + y + (a", MathResult::Pending, &|_| vec![]);
        assert_eq!(key(&r), Some(7), "same geometry while it re-renders");
        assert!(r.pending && r.error.is_some());
    }

    #[test]
    fn a_working_formula_keeps_its_render_while_the_next_is_made() {
        let h = MathHold::default();
        h.resolve(1, 0, "x + y", bm(7), &|_| vec![]);
        let r = h.resolve(1, 0, "x + y + z", MathResult::Pending, &|_| vec![]);
        assert_eq!((key(&r), r.pending), (Some(7), true));
        assert!(r.error.is_none());
        let r = h.resolve(1, 0, "sum_k", MathResult::Pending, &|_| vec![]);
        assert!(matches!(r.result, MathResult::Pending), "another formula");
    }

    #[test]
    fn a_formula_that_never_rendered_keeps_its_error_while_pending() {
        let h = MathHold::default();
        h.resolve(1, 0, "", bm(7), &|_| vec![]);
        let r = h.resolve(1, 0, "\\", MathResult::Pending, &|_| vec![]);
        assert_eq!(
            key(&r),
            Some(7),
            "the empty formula waits for its first letter"
        );
        h.resolve(1, 0, "\\fr", err(), &|_| vec![]);
        let r = h.resolve(1, 0, "\\fra", MathResult::Pending, &|_| vec![]);
        assert!(matches!(r.result, MathResult::Error(_)) && r.pending);
    }

    #[test]
    fn a_new_render_replaces_the_held_one() {
        let h = MathHold::default();
        h.resolve(1, 0, "x", bm(1), &|_| vec![]);
        h.resolve(1, 0, "x + y", bm(2), &|_| vec![]);
        assert_eq!(
            key(&h.resolve(1, 0, "x + y +", err(), &|_| vec![])),
            Some(2)
        );
    }
}
