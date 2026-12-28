use super::d2_images::{self, Pictures};
use super::d2_limits::{self, Texts};
use super::d2_steady::steady;
use super::d2_tree;
use d2_rs_core::ir::NodeId as Ir;
use d2_rs_core::{
    CancellationToken, Graph, LayoutError, LayoutOptions, LayoutResult, NodeId, Size,
};
use d2_rs_language::compiler::{self, Compiler, GraphMeasurer, SourceNodeStyle};
use d2_rs_layout::{EngineKind, LayoutDispatcher, layout_reuse};
use d2_rs_render::RenderOptions;
use d2_rs_render::markdown_measure::MarkdownMeasurer;
use d2_rs_render::target::TargetDiagram;
use d2_rs_tala::board_continuity;
use d2_rs_target::Diagram;
use d2_rs_text::measure::TrueTypeFont;
use iron_sheets_app_core::i18n::{fill, tr};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

const DARK_THEME: i64 = 200;
const PAD: f64 = 16.0;
pub const MAX_PICTURE_BYTES: usize = 32 << 20;
const MAX_IMPORTS: usize = 64;
pub const MAX_IMPORT_BYTES: usize = 1 << 20;
pub const PRESSED_INTERVAL_MS: i64 = 1000;

pub trait Files: Send + Sync {
    fn import(&self, path: &str) -> Result<Vec<u8>, String>;
    fn picture(&self, source: &str) -> Option<Vec<u8>>;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Boards {
    #[default]
    One,
    Auto,
    All,
}

#[derive(Clone, Copy, Default)]
pub struct View<'a> {
    pub board: &'a str,
    pub dark: bool,
    pub moving: bool,
    pub boards: Boards,
    pub poses: Option<u32>,
    pub known: Option<&'a Pictures>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    pub line: u32,
    pub span: Range<usize>,
}

pub struct Board {
    pub path: String,
    pub diagram: Diagram,
    pub drawn: bool,
    pub origins: HashMap<String, Origin>,
    pub beside: Option<String>,
}

pub struct Drawing {
    pub tree: TargetDiagram,
    pub boards: Vec<Board>,
    pub names: Vec<String>,
    pub options: RenderOptions,
    pub pictures: Pictures,
    pub engine: EngineKind,
    pub bytes: usize,
    pub sketch: bool,
    pub center: bool,
    pub scale: Option<f64>,
    pub tour: Option<Tour>,
    pub playing: bool,
    #[cfg(test)]
    pub reference: Option<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tour {
    pub interval_ms: i64,
    pub transition_ms: i64,
    pub progress: bool,
    pub progress_color: Option<String>,
}

struct Fonts {
    regular: TrueTypeFont,
    bold: TrueTypeFont,
    italic: TrueTypeFont,
    semibold: TrueTypeFont,
}

struct Faces {
    sans: Fonts,
    hand: Fonts,
    mono: Fonts,
}

fn faces() -> Result<&'static Faces, String> {
    use d2_rs_text::measure as m;
    static FACES: OnceLock<Result<Faces, String>> = OnceLock::new();
    FACES
        .get_or_init(|| {
            let f = |r: Result<TrueTypeFont, m::FontError>| r.map_err(|e| e.to_string());
            Ok(Faces {
                sans: Fonts {
                    regular: f(m::bundled_source_sans_pro_regular())?,
                    bold: f(m::bundled_source_sans_pro_bold())?,
                    italic: f(m::bundled_source_sans_pro_italic())?,
                    semibold: f(m::bundled_source_sans_pro_semibold())?,
                },
                hand: Fonts {
                    regular: f(m::bundled_fuzzy_bubbles_regular())?,
                    bold: f(m::bundled_fuzzy_bubbles_bold())?,
                    italic: f(m::bundled_fuzzy_bubbles_regular())?,
                    semibold: f(m::bundled_fuzzy_bubbles_bold())?,
                },
                mono: Fonts {
                    regular: f(m::bundled_source_code_pro_regular())?,
                    bold: f(m::bundled_source_code_pro_bold())?,
                    italic: f(m::bundled_source_code_pro_italic())?,
                    semibold: f(m::bundled_source_code_pro_semibold())?,
                },
            })
        })
        .as_ref()
        .map_err(Clone::clone)
}

struct Measurer<'a> {
    text: &'static Fonts,
    mono: &'static Fonts,
    texts: &'a Texts,
    refused: RefCell<Option<String>>,
}

impl<'a> Measurer<'a> {
    fn new(sketch: bool, texts: &'a Texts) -> Result<Self, String> {
        let f = faces()?;
        Ok(Self {
            text: if sketch { &f.hand } else { &f.sans },
            mono: &f.mono,
            texts,
            refused: RefCell::default(),
        })
    }

    fn raw(&self, mono: bool, label: &str, size: u32, bold: bool, italic: bool) -> Size {
        let pick = |f: &'static Fonts| match (bold, italic) {
            (true, _) => &f.bold,
            (_, true) => &f.italic,
            _ => &f.regular,
        };
        let m = pick(if mono { self.mono } else { self.text }).measure_with_fallback(
            label,
            f64::from(size),
            pick(self.mono),
        );
        Size {
            width: m.width.ceil(),
            height: m.height.ceil(),
        }
    }

    fn markdown(&self, mono: bool, label: &str, size: u32, bold: bool, italic: bool) -> Size {
        if let Err(e) = self.texts.markdown(label.as_bytes()) {
            self.refused.replace(Some(e));
            return Size::default();
        }
        let (t, m) = (self.text, self.mono);
        MarkdownMeasurer {
            font: &t.regular,
            bold_font: &t.bold,
            italic_font: &t.italic,
            semibold_font: &t.semibold,
            mono_font: &m.regular,
            mono_bold_font: &m.bold,
            mono_semibold_font: &m.semibold,
            mono_italic_font: &m.italic,
            code_font: &m.regular,
            code_bold_font: &m.bold,
            code_semibold_font: &m.semibold,
            code_italic_font: &m.italic,
        }
        .markdown_dimensions(label, size, bold, italic, mono)
    }

    fn padded(s: Size) -> Size {
        Size {
            width: (s.width + 45.0).max(40.0),
            height: (s.height + 45.0).max(24.0),
        }
    }
}

impl GraphMeasurer for Measurer<'_> {
    fn validate_markdown_label(&self, label: &str) -> Result<(), String> {
        self.texts.markdown(label.as_bytes())?;
        d2_rs_text::markdown_measure::validate_markdown_label(label)
    }

    fn supports_shape_fitting(&self) -> bool {
        true
    }

    fn measure(&self, label: &str) -> Size {
        self.measure_at_size(label, 16)
    }

    fn measure_label(&self, label: &str) -> Size {
        self.raw(false, label, 16, false, false)
    }

    fn measure_at_size(&self, label: &str, size: u32) -> Size {
        Self::padded(self.raw(false, label, size, false, false))
    }

    fn measure_label_at_size(&self, label: &str, size: u32) -> Size {
        self.raw(false, label, size, false, false)
    }

    fn measure_styled_at_size(&self, label: &str, size: u32, b: bool, i: bool) -> Size {
        Self::padded(self.raw(false, label, size, b, i))
    }

    fn measure_mono_styled_at_size(&self, label: &str, size: u32, b: bool, i: bool) -> Size {
        Self::padded(self.raw(true, label, size, b, i))
    }

    fn measure_styled_label_at_size(&self, label: &str, size: u32, b: bool, i: bool) -> Size {
        self.raw(false, label, size, b, i)
    }

    fn measure_code_label_at_size(&self, label: &str, size: u32) -> Size {
        let f = &self.mono.regular;
        let m = f.measure_d2_code_label(label, f64::from(size), f);
        Size {
            width: m.width.ceil(),
            height: m.height,
        }
    }

    fn measure_mono_family_code_label_at_size(&self, label: &str, size: u32) -> Size {
        self.measure_code_label_at_size(label, size)
    }

    fn measure_mono_label_at_size(&self, label: &str, size: u32) -> Size {
        self.raw(true, label, size, false, false)
    }

    fn measure_mono_styled_label_at_size(&self, label: &str, size: u32, b: bool, i: bool) -> Size {
        self.raw(true, label, size, b, i)
    }

    fn measure_markdown_at_size(&self, label: &str, size: u32) -> Size {
        Self::padded(self.markdown(false, label, size, false, false))
    }

    fn measure_markdown_label_at_size(&self, label: &str, size: u32) -> Size {
        self.markdown(false, label, size, false, false)
    }

    fn measure_styled_markdown_at_size(&self, label: &str, size: u32, b: bool, i: bool) -> Size {
        Self::padded(self.markdown(false, label, size, b, i))
    }

    fn measure_styled_markdown_label_at_size(
        &self,
        label: &str,
        size: u32,
        b: bool,
        i: bool,
    ) -> Size {
        self.markdown(false, label, size, b, i)
    }

    fn measure_mono_styled_markdown_at_size(
        &self,
        label: &str,
        size: u32,
        b: bool,
        i: bool,
    ) -> Size {
        Self::padded(self.markdown(true, label, size, b, i))
    }

    fn measure_mono_styled_markdown_label_at_size(
        &self,
        label: &str,
        size: u32,
        b: bool,
        i: bool,
    ) -> Size {
        self.markdown(true, label, size, b, i)
    }

    fn measure_latex_at_size(&self, label: &str, size: u32) -> Size {
        d2_rs_math::measure(label).map_or_else(
            |_| self.measure_at_size(label, size),
            |m| Size {
                width: (m.width + 45.0).ceil().max(40.0),
                height: (m.height + 45.0).ceil().max(24.0),
            },
        )
    }

    fn measure_latex_label_at_size(&self, label: &str, size: u32) -> Size {
        d2_rs_math::measure(label).map_or_else(
            |_| self.measure_label_at_size(label, size),
            |m| Size {
                width: m.width.ceil().max(1.0),
                height: m.height.ceil().max(1.0),
            },
        )
    }
}

pub struct Laid {
    pub graph: Graph,
    pub result: LayoutResult,
    labels: BTreeMap<NodeId, String>,
    styles: BTreeMap<NodeId, SourceNodeStyle>,
}

impl Laid {
    fn has_fixed_places(&self) -> bool {
        let written = |v: &Option<Vec<u8>>| -> Option<i64> {
            std::str::from_utf8(v.as_deref()?).ok()?.parse().ok()
        };
        self.graph.nodes().any(|(id, n)| {
            let source = n.d2_authored_geometry.as_ref();
            let drawn = self.result.boxes.get(&id);
            n.parent.is_none()
                && source.zip(drawn).is_some_and(|(s, d)| {
                    written(&s.left).is_some_and(|x| x as f64 == d.origin.x)
                        && written(&s.top).is_some_and(|y| y as f64 == d.origin.y)
                })
        })
    }

    fn continuity(&self) -> board_continuity::ContinuityBoard {
        board_continuity::source::continuity_board(
            &self.graph,
            &self.result,
            &self.labels,
            &self.styles,
        )
    }

    fn json(&self, options: &RenderOptions, sketch: bool) -> Result<Vec<u8>, String> {
        d2_rs_render::target_diagram_json_with_source_config(
            &self.graph,
            &self.result,
            &self.labels,
            &self.styles,
            options,
            sketch,
            d2_rs_render::SourceRenderConfig::default(),
        )
    }
}

struct Layouter<'a> {
    compiler: &'a Compiler,
    engine: EngineKind,
    measurer: Measurer<'a>,
    caps_lock: bool,
    mono: bool,
    theme: Option<i64>,
    seeds: Option<Result<Vec<i64>, String>>,
    cancel: &'a CancellationToken,
    root: Ir,
    targets: Vec<(String, Ir)>,
    all: bool,
    done: HashMap<Ir, Rc<Laid>>,
}

impl Layouter<'_> {
    fn lay(&self, node: Ir, previous: Option<&Laid>) -> Result<Laid, String> {
        self.measurer.texts.next_picture();
        let (mut graph, labels, styles) = compiler::lower_render_graph_with_measurer(
            self.compiler,
            node,
            &self.measurer,
            self.caps_lock,
            self.mono,
        )
        .map_err(|e| e.to_string())?;
        self.measurer.refused.take().map_or(Ok(()), Err)?;
        graph.target_theme_id = self.theme;
        graph.tala_seed_data.clone_from(&self.seeds);
        let engine = self.engine.as_str();
        let reused = previous
            .filter(|_| self.engine != EngineKind::Tala)
            .and_then(|p| {
                let now = layout_reuse::LayoutSignature::of(&graph, engine)?;
                let before = layout_reuse::LayoutSignature::of(&p.graph, engine)?;
                (now == before)
                    .then(|| layout_reuse::replay(&p.graph, &p.result, &graph))
                    .flatten()
            });
        #[cfg(test)]
        LAYOUTS.set(LAYOUTS.get() + 1);
        let result = match reused {
            Some(r) => r,
            None => LayoutDispatcher
                .layout_compiled_with_cancellation(
                    &graph,
                    self.engine.clone(),
                    &LayoutOptions::default(),
                    Some(self.cancel),
                )
                .map_err(|e| e.to_string())?,
        };
        if self.engine == EngineKind::Dagre {
            let edges: Vec<_> = graph
                .edges()
                .map(|(id, e)| (id, in_sequence(&graph, e.source, e.target)))
                .collect();
            for (id, sequence) in edges {
                if let Some(route) = result.routes.get(&id)
                    && !sequence
                {
                    graph.set_edge_is_curve(id, route.len() >= 4);
                }
            }
        }
        Ok(Laid {
            graph,
            result,
            labels,
            styles,
        })
    }

    fn predecessor(&self, node: Ir) -> Option<Ir> {
        let path = board_continuity::source::predecessor_target(&self.targets, node)?;
        if path.is_empty() {
            return Some(self.root);
        }
        self.targets
            .iter()
            .find(|(p, _)| *p == path)
            .map(|(_, id)| *id)
    }

    fn beside(&self, node: Ir) -> Option<String> {
        let before = self.predecessor(node)?;
        let fixed = |n| self.done.get(&n).is_some_and(|l| l.has_fixed_places());
        let path = |(_, n): &&(String, Ir)| *n == before;
        (fixed(before) && fixed(node)).then(|| {
            let known = self.targets.iter().find(path);
            known.map(|(p, _)| p.clone()).unwrap_or_default()
        })
    }

    fn board(&mut self, node: Ir) -> Result<(Rc<Laid>, Vec<Laid>), String> {
        let mut chain = vec![node];
        while let Some(&last) = chain.last()
            && (self.all || self.engine == EngineKind::Tala)
            && let Some(p) = self.predecessor(last)
            && !chain.contains(&p)
        {
            chain.push(p);
            if self.done.contains_key(&p) {
                break;
            }
        }
        let mut before: Option<Rc<Laid>> = None;
        let mut samples = Vec::new();
        for n in chain.into_iter().rev() {
            let laid = match self.done.get(&n) {
                Some(l) if n != node => l.clone(),
                _ => {
                    let (board, own) = self.board_after(n, before.as_deref())?;
                    samples = own;
                    let board = Rc::new(board);
                    self.done.insert(n, board.clone());
                    board
                }
            };
            before = Some(laid);
        }
        Ok((before.ok_or("no board")?, samples))
    }

    fn board_after(&self, node: Ir, before: Option<&Laid>) -> Result<(Laid, Vec<Laid>), String> {
        let tween = self.compiler.step_tween(node);
        let mut samples: Vec<Laid> = Vec::new();
        for &frame in tween.iter().flat_map(|t| &t.frames) {
            let sample = self.lay(frame, samples.last().or(before))?;
            samples.push(sample);
        }
        let mut board = self.lay(node, samples.last().or(before))?;
        if let Some(before) = before
            && self.engine == EngineKind::Tala
        {
            let steps = self.compiler.arena.board_kind(node) == "step";
            for i in 0..samples.len() {
                let (head, tail) = samples.split_at_mut(i);
                follow(
                    head.last().filter(|_| steps).unwrap_or(before),
                    &mut tail[0],
                );
            }
            follow(before, &mut board);
        }
        steady(&mut samples, &board);
        Ok((board, samples))
    }
}

fn follow(before: &Laid, now: &mut Laid) {
    now.graph.target_layout_continuity = board_continuity::continue_board(
        &before.continuity(),
        &before.result,
        &now.continuity(),
        &now.graph,
        &mut now.result,
    );
}

fn in_sequence(graph: &Graph, a: NodeId, b: NodeId) -> bool {
    let owner = |mut id: Option<NodeId>| {
        while let Some(n) = id.filter(|n| !graph.is_sequence_diagram(*n)) {
            id = graph.node(n).and_then(|n| n.parent);
        }
        id
    };
    let a = owner(Some(a));
    graph.root_sequence_diagram || (a.is_some() && a == owner(Some(b)))
}

fn board_name(compiler: &Compiler, root: Ir, board: Ir) -> Option<String> {
    let label = compiler::board_label(compiler, board);
    if board == root || label.is_some() {
        return label;
    }
    let field = match compiler.arena.node(board) {
        d2_rs_core::ir::Node::Field(_) => Some(board),
        _ => compiler.arena.parent_field(board),
    }?;
    match compiler.arena.node(field) {
        d2_rs_core::ir::Node::Field(f) => Some(f.name.scalar_string()),
        _ => None,
    }
}

#[cfg(test)]
thread_local! {
    pub static REFERENCE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub static LAYOUTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn read(
    source: &str,
    files: &Arc<dyn Files>,
    cancel: &CancellationToken,
    animation: compiler::SourceAnimation,
    texts: &Texts,
) -> Result<(Compiler, Ir, u64), String> {
    let parsed = d2_rs_language::parse("", source.as_bytes(), None);
    if let Some(e) = parsed.error {
        return Err(e.to_string());
    }
    let mut reread = d2_limits::source(&parsed.map)?;
    let opener = {
        let files = files.clone();
        let mut all = reread.for_imports();
        let mut left = (MAX_IMPORTS, MAX_IMPORT_BYTES);
        Box::new(
            move |path: &str| -> Result<Box<dyn d2_rs_language::stream::ByteReader>, String> {
                if left.0 == 0 {
                    return Err(tr("a diagram can import 64 files at most").into());
                }
                let bytes = files.import(path)?;
                if bytes.len() > left.1 {
                    return Err(tr("the imported files are larger than 1 MB in all").into());
                }
                left = (left.0 - 1, left.1 - bytes.len());
                let part = d2_rs_language::parse(path, &bytes, None);
                if part.error.is_none() {
                    all.import(&d2_limits::source(&part.map)?)?;
                }
                Ok(Box::new(std::io::Cursor::new(bytes)))
            },
        )
    };
    let stop = cancel.clone();
    let context = move || {
        let text = || reread.check().err().map(LayoutError::D2GraphValidation);
        stop.error().or_else(text)
    };
    let (compiler, root) = compiler::compile_ir_with_animation_sampling(
        d2_rs_core::ast::Shared::new(parsed.map),
        compiler::CompileOptions {
            import_opener: Some(opener),
            ..Default::default()
        },
        compiler::CompileLimits::default(),
        Some(Box::new(context)),
        Some(Box::new(compiler::imports::native_import_path)),
        Some(animation),
        compiler::TweenSampling::Display,
    )
    .map_err(|e| e.to_string())?;
    if let Some(e) = compiler.errors.first() {
        return Err(e.to_string());
    }
    texts.check(&compiler, root)?;
    let used = compiler.variable_expansion_usage().1;
    compiler
        .validate_graph_materialization(root)
        .map_err(|e| e.to_string())?;
    compiler.restore_variable_expansion_used(used);
    Ok((compiler, root, used))
}

pub fn compile(
    source: &str,
    view: View<'_>,
    files: &Arc<dyn Files>,
    cancel: &CancellationToken,
) -> Result<Drawing, String> {
    let animation = compiler::SourceAnimation {
        enabled: match (view.boards, view.poses) {
            (Boards::One, _) | (_, Some(0)) => Some(false),
            (Boards::Auto, _) => None,
            (Boards::All, _) => Some(true),
        },
        duration_ms: view.poses.map(|n| i64::from(n) * 1000 / 60),
    };
    let texts = Texts::new(cancel);
    let (compiler, root, used) = read(source, files, cancel, animation, &texts)?;
    let config = compiler::extract_config_checked(&compiler, root)
        .map_err(|e| e.first().map(ToString::to_string).unwrap_or_default())?
        .unwrap_or_default();
    let theme = if view.dark {
        config
            .dark_theme_id
            .or(config.theme_id)
            .or(Some(DARK_THEME))
    } else {
        config.theme_id
    };
    if let Some(id) = theme
        && d2_rs_core::theme::palette(id).is_none()
    {
        return Err(fill(
            tr("there is no theme {id}"),
            &[("id", &id.to_string())],
        ));
    }
    let overrides = if view.dark && (config.dark_theme_id.is_some() || config.theme_id.is_none()) {
        &config.dark_theme_overrides
    } else {
        &config.theme_overrides
    };
    let sketch = config.sketch.unwrap_or(false);
    let rules = theme
        .and_then(d2_rs_core::theme::palette)
        .map(|p| p.special_rules);
    let engine = match config.layout_engine.as_deref() {
        Some(n) => n.parse().map_err(|e| format!("{e}"))?,
        None => EngineKind::Elk,
    };
    let targets = compiler::board_targets(&compiler, root);
    let names: Vec<String> = targets.iter().map(|(n, _)| n.clone()).collect();
    let interval = config.animate_interval.filter(|ms| *ms > 0);
    let playing = !targets.is_empty()
        && match view.boards {
            Boards::One => false,
            Boards::Auto => interval.is_some(),
            Boards::All => true,
        };
    let transition_ms = config.animate_duration.unwrap_or(0).max(0);
    let selected = targets
        .iter()
        .find(|(n, _)| n == view.board)
        .map_or(root, |(_, id)| *id);
    let mut wanted = vec![(String::new(), root)];
    if playing {
        wanted.extend(targets.iter().filter(|(_, id)| *id != root).cloned());
    } else if selected != root {
        wanted = vec![(view.board.to_owned(), selected)];
    }
    let mut lay = Layouter {
        compiler: &compiler,
        seeds: (engine == EngineKind::Tala)
            .then(|| config.tala_seeds().transpose())
            .flatten(),
        engine,
        measurer: Measurer::new(sketch, &texts)?,
        caps_lock: rules.is_some_and(|r| r.caps_lock),
        mono: rules.is_some_and(|r| r.mono),
        theme,
        cancel,
        root,
        targets,
        all: playing,
        done: HashMap::new(),
    };
    let mut options = RenderOptions {
        pad: config.pad.map_or(PAD, |p| p as f64),
        theme_id: theme,
        theme_overrides: overrides.clone(),
        force_appendix: config.force_appendix.unwrap_or(false),
        ..Default::default()
    };
    let mut boards = Vec::with_capacity(wanted.len());
    let mut parts = Vec::with_capacity(wanted.len());
    let thinner = (view.poses).filter(|n| *n < d2_tree::all_poses(transition_ms));
    let (mut bytes, mut marks) = (0, false);
    let mut pictures = BTreeMap::new();
    for (path, node) in wanted {
        compiler.restore_variable_expansion_used(used);
        let renderable = !playing
            || compiler::board_render_plan(&compiler, node, false)
                .map_err(|e| e.to_string())?
                .0;
        let (laid, samples) = lay.board(node)?;
        options.target_root_label = board_name(&compiler, root, node);
        options.include_config_in_hash = node == root;
        let mut json = laid.json(&options, sketch)?;
        if !view.moving {
            json = without_travel(json)?;
        }
        let diagram: Diagram = serde_json::from_slice(&json).map_err(|e| e.to_string())?;
        d2_images::collect(&diagram, &mut pictures);
        let mut poses = Vec::with_capacity(samples.len());
        for s in samples {
            poses.push(d2_rs_render::target_tween_sample_json(
                &s.graph, &s.result, &s.labels, &s.styles, &options, sketch,
            )?);
        }
        let marked = std::mem::replace(&mut marks, d2_tree::has_marks(&json));
        if let Some(n) = thinner
            && poses.is_empty()
            && (marked || marks)
        {
            poses.resize(n as usize, json.clone());
        }
        if !poses.is_empty() {
            d2_tree::add_samples(&mut json, &poses, transition_ms);
        }
        bytes += json.len();
        d2_tree::admit(bytes)?;
        parts.push(d2_tree::Part {
            path: path.clone(),
            json,
            drawn: renderable,
            graph: d2_rs_render::transition_graph(&laid.graph),
        });
        boards.push(Board {
            beside: lay.beside(node),
            path,
            origins: origins(&compiler, node, &laid.graph),
            diagram,
            drawn: renderable,
        });
        if let Some(e) = cancel.error() {
            return Err(e.to_string());
        }
    }
    let gliding = playing && transition_ms > 0 && view.poses != Some(0);
    let transitions = gliding.then(|| d2_rs_render::BoardTransitions {
        duration_ms: transition_ms,
        sketch,
        structural: lay.engine == EngineKind::Tala,
        custom_fonts: Default::default(),
    });
    let tree = d2_tree::tree(parts, transitions.as_ref(), thinner)?;
    tree.validate_render_target()?;
    for b in boards.iter_mut().filter(|_| playing) {
        let board = tree.get_board(&d2_tree::keys(&b.path)?);
        b.drawn = board.is_some_and(|t| !t.is_folder_only());
    }
    let pictures = d2_images::load(&pictures, files.as_ref(), view.known)?;
    #[cfg(test)]
    options.asset_data.extend(
        pictures
            .iter()
            .map(|(k, p)| (k.clone(), p.resource.data.to_vec())),
    );
    #[cfg(test)]
    let reference = REFERENCE
        .get()
        .then(|| lay.board(selected).ok())
        .flatten()
        .and_then(|(b, _)| {
            d2_rs_export::render_png_at_scale(
                &b.graph,
                &b.result,
                &b.labels,
                &b.styles,
                options.clone(),
                sketch,
                1,
            )
            .ok()
        });
    Ok(Drawing {
        playing,
        #[cfg(test)]
        reference,
        tree,
        boards,
        tour: (!names.is_empty()).then(|| Tour {
            interval_ms: interval.unwrap_or(0),
            transition_ms,
            progress: interval.is_some() && config.animate_progress.unwrap_or(true),
            progress_color: config.animate_progress_color,
        }),
        names,
        options,
        pictures,
        bytes,
        engine: lay.engine,
        sketch,
        center: config.center.unwrap_or(false),
        scale: config.scale,
    })
}

fn without_travel(json: Vec<u8>) -> Result<Vec<u8>, String> {
    let mut v: serde_json::Value = serde_json::from_slice(&json).map_err(|e| e.to_string())?;
    let mut changed = false;
    for c in v["connections"].as_array_mut().into_iter().flatten() {
        changed |= c
            .as_object_mut()
            .is_some_and(|c| c.remove("iconAnimation").is_some());
    }
    if changed {
        serde_json::to_vec(&v).map_err(|e| e.to_string())
    } else {
        Ok(json)
    }
}

fn origin(r: &d2_rs_core::ast::Range) -> Option<Origin> {
    (r.path.is_empty() && r.end.line >= r.start.line).then(|| Origin {
        line: r.start.line as u32,
        span: r.start.column as usize..if r.one_line() {
            r.end.column as usize
        } else {
            r.start.column as usize + 1
        },
    })
}

fn origins(compiler: &Compiler, board: Ir, graph: &Graph) -> HashMap<String, Origin> {
    use d2_rs_core::ir::Node;
    let mut out = HashMap::new();
    let mut todo: Vec<(Ir, String)> = compiler
        .arena
        .map(board)
        .map(|m| (m, String::new()))
        .into_iter()
        .collect();
    while let Some((map, prefix)) = todo.pop() {
        let Node::Map(m) = compiler.arena.node(map) else {
            continue;
        };
        for &id in m.fields.iter().flatten() {
            let Node::Field(f) = compiler.arena.node(id) else {
                continue;
            };
            let name = d2_rs_language::format::format_key_path(std::slice::from_ref(&f.name));
            let name = String::from_utf8_lossy(&name);
            if f.name.unquoted_string.is_some()
                && d2_rs_core::ast::keywords::is_reserved_keyword(&name)
            {
                continue;
            }
            let path = if prefix.is_empty() {
                name.into_owned()
            } else {
                format!("{prefix}.{name}")
            };
            let mut own = f.references.iter().flatten().filter_map(|r| {
                let r = r.read();
                if r.due_to_glob || r.due_to_lazy_glob {
                    return None;
                }
                let c = r.context.as_ref()?;
                let c = c.read();
                let key = c.key.as_ref()?;
                Some((c.edge.is_some(), origin(&key.read().range)?))
            });
            let first = own.next();
            let declared = match first {
                Some((true, ref o)) => own
                    .find(|(edge, _)| !edge)
                    .map_or_else(|| o.clone(), |(_, o)| o),
                Some((false, ref o)) => o.clone(),
                None => continue,
            };
            out.insert(path.clone(), declared);
            if let Some(m) = compiler.arena.map(id) {
                todo.push((m, path));
            }
        }
    }
    let edges = compiler::graph_edge_origins(compiler, board);
    for ((id, _), (ir, _)) in graph.edges().zip(edges) {
        let Node::Edge(e) = compiler.arena.node(ir) else {
            continue;
        };
        let at = e.references.iter().flatten().find_map(|r| {
            let r = r.read();
            let c = r.context.as_ref()?.read();
            origin(&c.edge.as_ref()?.read().range)
        });
        if let (Some(name), Some(at)) = (d2_rs_core::edge_abs_id(graph, id), at) {
            out.insert(name, at);
        }
    }
    out
}
