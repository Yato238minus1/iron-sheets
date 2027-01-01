use crate::state::AppState;
use crossbeam_channel::{Receiver, TryRecvError, unbounded};
use egui::{Pos2, Rect, Sense, Stroke as PaintStroke, Vec2, pos2};
use iron_sheets_app_core::command::Command;
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_core::FileKind;
use iron_sheets_core::config::{AppConfig, MathFallback, MathSyntax};
use iron_sheets_md::excalidraw::insert::{NewText, add_text};
use iron_sheets_symrec::Stroke;
use iron_sheets_symrec::expr::{BBox, Engine, Formula, Input, bbox_of, place};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq)]
pub struct Elem {
    pub strokes: Vec<Stroke>,
    pub text: Option<String>,
    pub bbox: BBox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    All,
    Rect,
    Lasso,
    Click,
}

pub fn elements(source: &str) -> Result<Vec<Elem>, String> {
    let scene = iron_sheets_md::excalidraw::parse_drawing(source)
        .map_err(|e| e.to_string())?
        .scene;
    let mut out = Vec::new();
    for el in &scene.elements {
        if is_inserted(&el.id) {
            continue;
        }
        match el.kind.as_str() {
            "freedraw" | "line" if !el.points.is_empty() => {
                let s = place(el.x, el.y, el.width, el.height, el.angle, &el.points);
                if !s.is_empty() {
                    out.push(Elem {
                        bbox: bbox_of([&s]),
                        strokes: vec![s],
                        text: None,
                    });
                }
            }
            "text" if !el.text.trim().is_empty() => out.push(Elem {
                strokes: Vec::new(),
                text: Some(el.text.trim().to_string()),
                bbox: [
                    el.x as f32,
                    el.y as f32,
                    (el.x + el.width) as f32,
                    (el.y + el.height) as f32,
                ],
            }),
            _ => {}
        }
    }
    Ok(out)
}

pub fn is_inserted(id: &str) -> bool {
    id.len() == 8 && id.starts_with("math")
}

pub fn strokes_only(elems: &[Elem]) -> Vec<usize> {
    (0..elems.len())
        .filter(|&i| elems[i].text.is_none())
        .collect()
}

fn inside(poly: &[[f32; 2]], p: [f32; 2]) -> bool {
    let mut odd = false;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + n - 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            odd = !odd;
        }
    }
    odd
}

fn centre(b: BBox) -> [f32; 2] {
    [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]
}

pub fn select_in(elems: &[Elem], contains: impl Fn([f32; 2]) -> bool) -> Vec<usize> {
    elems
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            let pts: Vec<[f32; 2]> = e.strokes.iter().flatten().copied().collect();
            if e.text.is_some() || pts.len() < 3 {
                contains(centre(e.bbox))
            } else {
                pts.iter().filter(|p| contains(**p)).count() * 10 >= pts.len() * 6
            }
        })
        .map(|(i, _)| i)
        .collect()
}

pub fn select_rect(elems: &[Elem], r: BBox) -> Vec<usize> {
    let r = [
        r[0].min(r[2]),
        r[1].min(r[3]),
        r[0].max(r[2]),
        r[1].max(r[3]),
    ];
    select_in(elems, |p| {
        p[0] >= r[0] && p[0] <= r[2] && p[1] >= r[1] && p[1] <= r[3]
    })
}

pub fn select_lasso(elems: &[Elem], poly: &[[f32; 2]]) -> Vec<usize> {
    if poly.len() < 3 {
        return Vec::new();
    }
    select_in(elems, |p| inside(poly, p))
}

fn seg_dist(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}

pub fn hit(elems: &[Elem], p: [f32; 2], tol: f32) -> Option<usize> {
    elems
        .iter()
        .enumerate()
        .filter_map(|(i, e)| {
            let d = if e.text.is_some() {
                let b = e.bbox;
                let inb = p[0] >= b[0] && p[0] <= b[2] && p[1] >= b[1] && p[1] <= b[3];
                if inb { 0.0 } else { f32::MAX }
            } else {
                e.strokes
                    .iter()
                    .flat_map(|s| {
                        s.windows(2)
                            .map(|w| seg_dist(p, w[0], w[1]))
                            .chain(s.first().map(|a| seg_dist(p, *a, *a)))
                    })
                    .fold(f32::MAX, f32::min)
            };
            (d <= tol).then_some((i, d))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

pub fn input(elems: &[Elem], sel: &[usize]) -> Input {
    let mut inp = Input::default();
    let mut sel = sel.to_vec();
    sel.sort_unstable();
    sel.dedup();
    for &i in &sel {
        let Some(e) = elems.get(i) else { continue };
        match &e.text {
            Some(t) => inp.texts.push((t.clone(), e.bbox)),
            None => inp.strokes.extend(e.strokes.iter().cloned()),
        }
    }
    inp
}

pub fn fixture(typst: &str, inp: &Input) -> String {
    let mut out = format!("# expect: {typst}\n");
    for s in &inp.strokes {
        let pts: Vec<String> = s
            .iter()
            .map(|p| format!("{:.1},{:.1}", p[0], p[1]))
            .collect();
        out.push_str(&pts.join(" "));
        out.push('\n');
    }
    out
}

pub fn display_block(math: &str, typst_file: bool) -> String {
    if typst_file {
        format!("$ {math} $\n")
    } else {
        format!("$$\n{math}\n$$\n")
    }
}

fn typst_section(text: &str, name: &str) -> Option<usize> {
    let want = name.trim().to_lowercase();
    let mut pos = 0usize;
    let mut level = None;
    let (mut raw, mut math) = (false, false);
    for line in text.split_inclusive('\n') {
        let t = line.trim_start();
        let fence = t.starts_with("```");
        let n = t.bytes().take_while(|&b| b == b'=').count();
        let is_head = !raw && !math && n > 0 && t.as_bytes().get(n).is_some_and(|b| *b == b' ');
        if is_head {
            match level {
                Some(l) if n <= l => return Some(pos.saturating_sub(1)),
                None if t[n..].trim().to_lowercase() == want => level = Some(n),
                _ => {}
            }
        }
        if fence {
            raw = !raw;
        } else if !raw {
            let b = line.as_bytes();
            let dollars = (0..b.len())
                .filter(|&i| b[i] == b'$' && (i == 0 || b[i - 1] != b'\\'))
                .count();
            if dollars % 2 == 1 {
                math = !math;
            }
        }
        pos += line.len();
    }
    level.map(|_| text.len())
}

pub fn insert_at_heading(
    text: &str,
    heading: Option<&str>,
    typst_file: bool,
    block: &str,
) -> (usize, String, bool) {
    let found = match heading {
        None => Some(text.len()),
        Some(h) if typst_file => typst_section(text, h),
        Some(h) => iron_sheets_md::live::heading_section(text, h, None).map(|r| r.end),
    };
    let end = found.unwrap_or(text.len()).min(text.len());
    let before = &text[..end];
    let sep = if before.is_empty() || before.ends_with("\n\n") {
        ""
    } else if before.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    (end, format!("{sep}{block}"), found.is_some())
}

pub fn default_latex(cfg: &AppConfig) -> bool {
    match cfg.math_syntax {
        MathSyntax::Latex => true,
        MathSyntax::Typst => false,
        MathSyntax::Auto => cfg.math_empty_syntax == MathFallback::Latex,
    }
}

fn engine() -> Result<&'static Engine, String> {
    static ENGINE: OnceLock<Result<Engine, String>> = OnceLock::new();
    ENGINE
        .get_or_init(|| {
            let font = iron_sheets_symrec::find_math_font(&iron_sheets_typst::EMBEDDED_FONTS)
                .ok_or_else(|| "no math font available".to_string())?;
            Ok(Engine::build(&[font]))
        })
        .as_ref()
        .map_err(Clone::clone)
}

pub fn recognize(inp: &Input) -> Result<Formula, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        engine().map(|e| e.recognize(inp))
    }))
    .unwrap_or_else(|_| Err("the recognizer crashed".into()))
}

fn minimal_edit(old: &str, new: &str) -> (std::ops::Range<usize>, String) {
    let pre = old
        .char_indices()
        .zip(new.chars())
        .find(|((_, a), b)| a != b)
        .map_or(old.len().min(new.len()), |((i, _), _)| i);
    let mut suf = 0;
    let (ob, nb) = (old.as_bytes(), new.as_bytes());
    while suf < ob.len() - pre
        && suf < nb.len() - pre
        && ob[ob.len() - 1 - suf] == nb[nb.len() - 1 - suf]
    {
        suf += 1;
    }
    while !old.is_char_boundary(old.len() - suf) || !new.is_char_boundary(new.len() - suf) {
        suf -= 1;
    }
    (pre..old.len() - suf, new[pre..new.len() - suf].to_string())
}

#[derive(Default)]
enum Status {
    #[default]
    Idle,
    Working,
    Ready(Formula),
    Nothing,
    Failed(String),
}

type ParseRx = Receiver<(u64, Result<Vec<Elem>, String>)>;
type InsertRx = Receiver<Result<(PathBuf, u64, String), String>>;

#[derive(Default)]
pub struct ToMath {
    pub mode: Option<Mode>,
    pub path: Option<PathBuf>,
    elems: Option<(u64, Arc<Vec<Elem>>)>,
    parse_rx: Option<ParseRx>,
    parse_error: Option<String>,
    parsed: Option<u64>,
    pub parses: usize,
    layer: Option<egui::LayerId>,
    pub selected: Vec<usize>,
    drag: Vec<[f32; 2]>,
    run_when_ready: bool,
    drawn: bool,
    pub open: bool,
    status: Status,
    rec_rx: Option<Receiver<Result<Formula, String>>>,
    input: Option<Input>,
    sel_box: BBox,
    pub latex: Option<bool>,
    pick: Option<usize>,
    hover: Option<BBox>,
    note_query: String,
    note: Option<PathBuf>,
    heading: Option<String>,
    note_open: bool,
    insert_rx: Option<InsertRx>,
    pending_note: Option<(PathBuf, Option<String>, String, Instant)>,
    tex: Option<(u64, egui::TextureHandle)>,
    pub frame: Option<Frame>,
    note_field: Option<egui::Id>,
    key_enter: bool,
    key_esc: bool,
}

impl ToMath {
    pub fn in_flight(&self) -> usize {
        [
            self.parse_rx.is_some(),
            self.rec_rx.is_some(),
            self.insert_rx.is_some(),
            self.pending_note.is_some(),
        ]
        .into_iter()
        .filter(|b| *b)
        .count()
    }

    pub fn typst(&self) -> Option<String> {
        match &self.status {
            Status::Ready(f) => Some(f.typst()),
            _ => None,
        }
    }

    pub fn latex_source(&self) -> Option<String> {
        match &self.status {
            Status::Ready(f) => Some(f.latex()),
            _ => None,
        }
    }

    pub fn formula_mut(&mut self) -> Option<&mut Formula> {
        match &mut self.status {
            Status::Ready(f) => Some(f),
            _ => None,
        }
    }

    pub fn is_working(&self) -> bool {
        matches!(self.status, Status::Working)
    }

    pub fn begin(&mut self, path: &Path, mode: Mode) {
        if self.path.as_deref() != Some(path) {
            self.elems = None;
            self.parse_rx = None;
            self.parsed = None;
            self.parse_error = None;
        }
        if self.parse_error.take().is_some() {
            self.parsed = None;
        }
        self.path = Some(path.to_path_buf());
        self.mode = Some(mode);
        self.drawn = false;
        self.drag.clear();
        self.selected.clear();
        self.run_when_ready = mode == Mode::All;
    }

    pub fn cancel(&mut self) {
        self.mode = None;
        self.drag.clear();
        self.selected.clear();
        self.run_when_ready = false;
    }

    fn picking(&self, path: &Path) -> Option<Mode> {
        self.mode.filter(|_| self.path.as_deref() == Some(path))
    }

    fn ensure_elems(&mut self, ctx: &egui::Context, state: &AppState, path: &Path) {
        let Some(doc) = state.docs.get(path) else {
            return;
        };
        if self.parsed == Some(doc.version) || self.parse_rx.is_some() {
            return;
        }
        self.parses += 1;
        let (text, version) = (doc.text.clone(), doc.version);
        let (tx, rx) = unbounded();
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("iron-sheets-to-math-parse".into())
            .spawn(move || {
                let _ = tx.send((version, elements(&text)));
                crate::platform_egui::wake_root(&ctx);
            });
        match spawned {
            Ok(_) => self.parse_rx = Some(rx),
            Err(e) => self.parse_error = Some(e.to_string()),
        }
    }

    fn run(&mut self, ctx: &egui::Context) {
        let Some((_, elems)) = &self.elems else {
            self.run_when_ready = true;
            return;
        };
        let sel: Vec<usize> = if self.mode == Some(Mode::All) {
            strokes_only(elems)
        } else {
            self.selected.clone()
        };
        let inp = input(elems, &sel);
        self.sel_box = sel
            .iter()
            .filter_map(|&i| elems.get(i))
            .map(|e| e.bbox)
            .reduce(|a, b| {
                [
                    a[0].min(b[0]),
                    a[1].min(b[1]),
                    a[2].max(b[2]),
                    a[3].max(b[3]),
                ]
            })
            .unwrap_or([0.0; 4]);
        self.open = true;
        ctx.memory_mut(egui::Memory::stop_text_input);
        self.pick = None;
        self.hover = None;
        self.run_when_ready = false;
        self.mode = None;
        self.drag.clear();
        if inp.strokes.is_empty() && inp.texts.is_empty() {
            self.status = Status::Nothing;
            self.input = Some(inp);
            return;
        }
        self.status = Status::Working;
        let (tx, rx) = unbounded();
        self.rec_rx = Some(rx);
        self.input = Some(inp.clone());
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("iron-sheets-to-math".into())
            .spawn(move || {
                let _ = tx.send(recognize(&inp));
                crate::platform_egui::wake_root(&ctx);
            });
        if let Err(e) = spawned {
            self.rec_rx = None;
            self.status = Status::Failed(e.to_string());
        }
    }

    fn poll(&mut self, ctx: &egui::Context, state: &mut AppState) {
        if let Some(rx) = &self.parse_rx {
            match rx.try_recv() {
                Ok((v, Ok(e))) => {
                    self.parsed = Some(v);
                    self.elems = Some((v, Arc::new(e)));
                    self.parse_rx = None;
                    self.parse_error = None;
                    if self.run_when_ready {
                        self.run(ctx);
                    }
                }
                Ok((v, Err(e))) => {
                    self.parsed = Some(v);
                    self.parse_rx = None;
                    self.parse_error = Some(e);
                    if self.run_when_ready || self.drawn {
                        (self.run_when_ready, self.drawn) = (false, false);
                        self.mode = None;
                        self.input = None;
                        self.open = true;
                        ctx.memory_mut(egui::Memory::stop_text_input);
                        self.status = Status::Failed(self.parse_error.clone().unwrap_or_default());
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    self.parse_rx = None;
                    self.parse_error = Some(tr("the drawing reader stopped").into());
                    self.parsed = state
                        .docs
                        .get(self.path.as_deref().unwrap_or(Path::new("")))
                        .map(|d| d.version);
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = &self.rec_rx {
            match rx.try_recv() {
                Ok(Ok(f)) => {
                    self.status = if f.is_empty() {
                        Status::Nothing
                    } else {
                        Status::Ready(f)
                    };
                    self.rec_rx = None;
                }
                Ok(Err(e)) => {
                    self.status = Status::Failed(e);
                    self.rec_rx = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.status = Status::Failed(tr("the recognizer stopped").into());
                    self.rec_rx = None;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = &self.insert_rx {
            match rx.try_recv() {
                Ok(Ok((path, version, new))) => {
                    self.insert_rx = None;
                    match state.docs.get(&path) {
                        Some(d) if d.version == version => {
                            let (range, insert) = minimal_edit(&d.text, &new);
                            state.commands.push(Command::ApplyEdit {
                                path,
                                range,
                                insert,
                                select: None,
                            });
                            state
                                .status
                                .info(tr("Inserted the formula into the drawing"));
                        }
                        _ => state
                            .status
                            .error(tr("The drawing changed meanwhile; insert again")),
                    }
                }
                Ok(Err(e)) => {
                    self.insert_rx = None;
                    state.status.error(fill(
                        tr("Cannot insert into the drawing: {error}"),
                        &[("error", &e)],
                    ));
                }
                Err(TryRecvError::Disconnected) => self.insert_rx = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some((path, heading, math, since)) = &self.pending_note {
            if let Some(doc) = state.docs.get(path) {
                let typst_file = FileKind::from_path(path) == FileKind::Typst;
                let (at, ins, found) = insert_at_heading(
                    &doc.text,
                    heading.as_deref(),
                    typst_file,
                    &display_block(math, typst_file),
                );
                let end = at + ins.len();
                state.commands.push(Command::ApplyEdit {
                    path: path.clone(),
                    range: at..at,
                    insert: ins,
                    select: Some(end..end),
                });
                if found {
                    state.status.info(tr("Inserted the formula into the note"));
                } else {
                    state.status.info(tr(
                        "Heading not found; inserted the formula at the end of the note",
                    ));
                }
                self.pending_note = None;
            } else if since.elapsed() > Duration::from_secs(10) || state.tabs.find(path).is_none() {
                state.status.error(fill(
                    tr("Cannot open {path} to insert the formula"),
                    &[("path", &path.display().to_string())],
                ));
                self.pending_note = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(30));
            }
        }
    }

    fn source(&self) -> Option<String> {
        let latex = self.latex.unwrap_or(false);
        match &self.status {
            Status::Ready(f) => Some(if latex { f.latex() } else { f.typst() }),
            _ => None,
        }
    }

    pub fn copy(&mut self, ctx: &egui::Context, state: &mut AppState) {
        if let Some(s) = self.source() {
            ctx.copy_text(s);
            state.status.info(tr("Copied the formula"));
            self.open = false;
        }
    }

    pub fn insert_into_drawing(&mut self, ctx: &egui::Context, state: &mut AppState) {
        let (Some(src), Some(path)) = (self.source(), self.path.clone()) else {
            return;
        };
        let Some(doc) = state.docs.get(&path) else {
            state.status.error(tr(
                "The drawing is closed; open it again to insert the formula",
            ));
            return;
        };
        let (text, version) = (doc.text.clone(), doc.version);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        let b = self.sel_box;
        let (tx, rx) = unbounded();
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("iron-sheets-to-math-insert".into())
            .spawn(move || {
                let id = iron_sheets_md::excalidraw::insert::new_id(
                    (now.as_nanos() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 20,
                );
                let nt = NewText {
                    id: &id,
                    text: &src,
                    x: f64::from(b[0]),
                    y: f64::from(b[3]) + 16.0,
                    font_size: 20.0,
                    seed: (now.as_nanos() as u64) ^ 0x9e37_79b9,
                    updated_ms: now.as_millis() as u64,
                };
                let r = add_text(&text, &nt)
                    .map(|out| (path, version, out))
                    .map_err(|e| e.to_string());
                let _ = tx.send(r);
                crate::platform_egui::wake_root(&ctx);
            });
        if spawned.is_ok() {
            self.insert_rx = Some(rx);
            self.open = false;
        }
    }

    pub fn insert_into_note(
        &mut self,
        state: &mut AppState,
        note: PathBuf,
        heading: Option<String>,
    ) {
        let Status::Ready(f) = &self.status else {
            return;
        };
        let typst_file = FileKind::from_path(&note) == FileKind::Typst;
        let math = if typst_file || !default_latex(&state.config) {
            f.typst()
        } else {
            f.latex()
        };
        state.commands.push(Command::OpenPath {
            path: note.clone(),
            new_tab: true,
            line: None,
        });
        self.pending_note = Some((note, heading, math, Instant::now()));
        self.open = false;
    }
}

pub fn keys(ctx: &egui::Context, state: &mut AppState) {
    let tm = &mut state.ui.to_math;
    if !tm.open {
        return;
    }
    let focus = ctx.memory(egui::Memory::focused);
    let focus_ok = focus.is_none_or(|id| {
        let layer = ctx.viewport(|v| v.prev_pass.widgets.get(id).map(|w| w.layer_id));
        Some(id) != tm.note_field && layer.is_some() && layer == tm.layer
    });
    if !focus_ok {
        return;
    }
    tm.key_esc = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    tm.key_enter = focus.is_none()
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
}

pub fn show(ctx: &egui::Context, state: &mut AppState) {
    let mut tm = std::mem::take(&mut state.ui.to_math);
    tm.poll(ctx, state);
    if tm.open {
        dialog(ctx, state, &mut tm);
    }
    state.ui.to_math = tm;
}

fn dialog(ctx: &egui::Context, state: &mut AppState, tm: &mut ToMath) {
    let latex = *tm.latex.get_or_insert_with(|| default_latex(&state.config));
    let mut shown = true;
    let mut close = false;
    let mut retry = false;
    let mut reselect = false;
    let mut copy = false;
    let mut to_drawing = false;
    let mut to_note: Option<(PathBuf, Option<String>)> = None;
    let mut hover = None;
    egui::Window::new(tr("Convert to math"))
        .id(egui::Id::unique("to_math_dialog"))
        .open(&mut shown)
        .collapsible(false)
        .resizable(false)
        .default_width(480.0)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .show(ctx, |ui| {
            tm.layer = Some(ui.layer_id());
            match &mut tm.status {
                Status::Idle | Status::Working => {
                    ui.label(tr("Recognising..."));
                    let (r, _) = ui.allocate_exact_size(Vec2::new(440.0, 60.0), Sense::hover());
                    let fill = crate::skeleton::fill(ui, false);
                    ui.painter().rect_filled(r, 4.0, fill);
                }
                Status::Nothing => {
                    ui.strong(tr("Nothing recognised"));
                    ui.label(tr(
                        "Select handwritten strokes or text in the drawing, then convert again.",
                    ));
                    ui.horizontal(|ui| {
                        reselect = ui.button(tr("Select again")).clicked();
                        close = ui.button(tr("Close")).clicked();
                    });
                }
                Status::Failed(e) => {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        fill(tr("Recognition failed: {error}"), &[("error", e.as_str())]),
                    );
                    ui.horizontal(|ui| {
                        retry = ui.button(tr("Recognise again")).clicked();
                        close = ui.button(tr("Close")).clicked();
                    });
                }
                Status::Ready(f) => {
                    let (typ, tex) = (f.typst(), f.latex());
                    rendered(ui, state, &mut tm.tex, &typ, &tex);
                    ui.horizontal(|ui| {
                        if ui.selectable_label(!latex, "Typst").clicked() {
                            tm.latex = Some(false);
                        }
                        if ui.selectable_label(latex, "LaTeX").clicked() {
                            tm.latex = Some(true);
                        }
                    });
                    egui::Grid::new("to_math_sources")
                        .num_columns(2)
                        .show(ui, |ui| {
                            ui.label("Typst:");
                            ui.add(
                                egui::Label::new(egui::RichText::new(&typ).monospace())
                                    .selectable(true),
                            );
                            ui.end_row();
                            ui.label("LaTeX:");
                            ui.add(
                                egui::Label::new(egui::RichText::new(&tex).monospace())
                                    .selectable(true),
                            );
                            ui.end_row();
                        });
                    ui.separator();
                    ui.label(egui::RichText::new(tr("Click a symbol to correct it:")).weak());
                    ui.horizontal_wrapped(|ui| {
                        for i in f.order() {
                            let s = &f.symbols[i];
                            let label = s
                                .text
                                .clone()
                                .or_else(|| s.label().map(String::from))
                                .unwrap_or_default();
                            let r = ui.selectable_label(tm.pick == Some(i), label);
                            if r.hovered() {
                                hover = Some(s.bbox);
                            }
                            if r.clicked() {
                                tm.pick = if tm.pick == Some(i) { None } else { Some(i) };
                            }
                        }
                    });
                    if let Some(i) = tm.pick
                        && let Some(s) = f.symbols.get(i)
                    {
                        hover = hover.or(Some(s.bbox));
                        let mut choose = None;
                        ui.horizontal_wrapped(|ui| {
                            ui.label(tr("Alternatives:"));
                            for (k, (c, sc)) in s.alts.iter().enumerate() {
                                let t = format!("{c}  {:.0}%", sc * 100.0);
                                if ui.selectable_label(k == s.pick, t).clicked() {
                                    choose = Some(k);
                                }
                            }
                        });
                        if let Some(k) = choose {
                            f.choose(i, k);
                        }
                    }
                    ui.separator();
                    ui.horizontal(|ui| {
                        copy = ui
                            .button(tr("Copy"))
                            .on_hover_text(tr("Copy only the math, without $ (Enter)"))
                            .clicked();
                        to_drawing = ui.button(tr("Insert into drawing")).clicked();
                        let rr = ui.button(tr("Insert into note..."));
                        if rr.clicked() {
                            tm.note_open = !tm.note_open;
                        }
                    });
                    if tm.note_open {
                        to_note = note_picker(ui, state, tm);
                    }
                    ui.collapsing(tr("Recognition data"), |ui| {
                        if ui.button(tr("Copy strokes as a test fixture")).clicked()
                            && let Some(inp) = &tm.input
                        {
                            ui.ctx().copy_text(fixture(&typ, inp));
                        }
                    });
                }
            }
        });
    tm.hover = hover;
    if std::mem::take(&mut tm.key_esc) {
        close = true;
    }
    if std::mem::take(&mut tm.key_enter) && matches!(tm.status, Status::Ready(_)) {
        copy = true;
    }
    if copy {
        tm.copy(ctx, state);
    }
    if to_drawing {
        tm.insert_into_drawing(ctx, state);
    }
    if let Some((note, heading)) = to_note {
        tm.insert_into_note(state, note, heading);
    }
    if retry {
        if tm.input.is_none()
            && let Some(p) = tm.path.clone()
        {
            tm.status = Status::Working;
            tm.begin(&p, Mode::All);
        } else if let Some(inp) = tm.input.clone() {
            tm.status = Status::Working;
            let (tx, rx) = unbounded();
            tm.rec_rx = Some(rx);
            let c = ctx.clone();
            let _ = std::thread::Builder::new()
                .name("iron-sheets-to-math".into())
                .spawn(move || {
                    let _ = tx.send(recognize(&inp));
                    crate::platform_egui::wake_root(&c);
                });
        }
    }
    if reselect {
        tm.open = false;
        if let Some(p) = tm.path.clone() {
            tm.begin(&p, Mode::Rect);
        }
    }
    if close || !shown {
        tm.open = false;
        tm.hover = None;
    }
}

fn rendered(
    ui: &mut egui::Ui,
    state: &AppState,
    tex: &mut Option<(u64, egui::TextureHandle)>,
    typ: &str,
    latex: &str,
) {
    use iron_sheets_app_core::services::MathResult;
    let src = if state.config.math_syntax == MathSyntax::Latex {
        latex
    } else {
        typ
    };
    let ppp = ui.ctx().pixels_per_point();
    let c = ui.visuals().text_color();
    let r = state
        .math
        .math(src, true, 20.0, [c.r(), c.g(), c.b(), c.a()], ppp);
    match r {
        MathResult::Ready(bm) => {
            if tex.as_ref().is_none_or(|t| t.0 != bm.key) {
                let img = crate::preview::markdown::math_image(ui.ctx(), &bm, &bm.rgba_premul);
                *tex = Some((
                    bm.key,
                    ui.ctx()
                        .load_texture("to-math", img, egui::TextureOptions::LINEAR),
                ));
            }
            if let Some((_, t)) = tex {
                let size = Vec2::new(bm.size_pt[0], bm.size_pt[1]);
                let max = 440.0;
                let size = if size.x > max {
                    size * (max / size.x)
                } else {
                    size
                };
                ui.add(egui::Image::new((t.id(), size)));
            }
        }
        MathResult::Pending => {
            let (r, _) = ui.allocate_exact_size(Vec2::new(440.0, 40.0), Sense::hover());
            let fill = crate::skeleton::fill(ui, false);
            ui.painter().rect_filled(r, 4.0, fill);
            ui.ctx().request_repaint_after(Duration::from_millis(50));
        }
        MathResult::Error(e) => {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                fill(tr("Preview: {error}"), &[("error", &e)]),
            );
        }
        MathResult::Unavailable => {
            ui.label(egui::RichText::new(tr("No math preview in this build")).weak());
        }
    }
}

fn note_picker(
    ui: &mut egui::Ui,
    state: &AppState,
    tm: &mut ToMath,
) -> Option<(PathBuf, Option<String>)> {
    let mut out = None;
    ui.horizontal(|ui| {
        let l = ui.label(tr("Note:"));
        let r = ui
            .add(
                egui::TextEdit::singleline(&mut tm.note_query)
                    .hint_text(tr("Type a note name"))
                    .desired_width(260.0),
            )
            .labelled_by(l.id);
        tm.note_field = Some(r.id);
        if r.changed() {
            tm.note = None;
            tm.heading = None;
        }
    });
    let index = state.indexer.index();
    let ix = index.read();
    if tm.note.is_none() && !tm.note_query.trim().is_empty() {
        let notes: Vec<(PathBuf, String)> = ix
            .notes()
            .filter(|n| matches!(n.kind, FileKind::Markdown | FileKind::Typst))
            .map(|n| (n.path.clone(), n.rel.clone()))
            .collect();
        let ranked = iron_sheets_core::fuzzy::fuzzy_rank(
            tm.note_query.trim(),
            notes.iter().map(|(p, r)| (p, r.as_str())),
            6,
        );
        for (p, _) in ranked {
            let rel = notes
                .iter()
                .find(|n| &n.0 == p)
                .map_or_else(String::new, |n| n.1.clone());
            if ui.selectable_label(false, &rel).clicked() {
                tm.note = Some(p.clone());
                tm.note_query = rel;
            }
        }
    }
    if let Some(note) = tm.note.clone() {
        let heads: Vec<String> = ix
            .by_path(&note)
            .and_then(|id| ix.get(id))
            .map(|m| m.headings.iter().map(|h| h.text.clone()).collect())
            .unwrap_or_default();
        ui.horizontal(|ui| {
            let label = ui.label(tr("Under heading:"));
            let end = tr("(end of the note)").to_string();
            egui::ComboBox::from_id_salt("to_math_heading")
                .selected_text(tm.heading.clone().unwrap_or_else(|| end.clone()))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut tm.heading, None, end);
                    for h in heads {
                        ui.selectable_value(&mut tm.heading, Some(h.clone()), h);
                    }
                })
                .response
                .labelled_by(label.id);
            if ui.button(tr("Insert")).clicked() {
                out = Some((note.clone(), tm.heading.clone()));
            }
        });
    }
    out
}

pub fn toolbar_button(ui: &mut egui::Ui, tm: &mut ToMath, path: &Path) {
    if ui
        .button(tr("To math"))
        .on_hover_text(tr("Convert handwritten math to Typst or LaTeX"))
        .clicked()
    {
        if tm.picking(path).is_some() {
            tm.cancel();
        } else {
            tm.begin(path, Mode::Rect);
        }
    }
}

pub fn mode_bar(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    state: &AppState,
    tm: &mut ToMath,
    path: &Path,
) {
    let Some(mode) = tm.picking(path) else {
        return;
    };
    tm.ensure_elems(ctx, state, path);
    let mut run = tm.run_when_ready && tm.parse_rx.is_none() && tm.elems.is_some();
    ui.horizontal(|ui| {
        ui.add_space(6.0);
        ui.label(tr("Convert to math:"));
        if ui.selectable_label(mode == Mode::All, tr("All")).clicked() {
            tm.begin(path, Mode::All);
            run = true;
        }
        for (m, name) in [
            (Mode::Rect, tr("Rectangle")),
            (Mode::Lasso, tr("Lasso")),
            (Mode::Click, tr("Click elements")),
        ] {
            if ui.selectable_label(mode == m, name).clicked() {
                tm.mode = Some(m);
                tm.drag.clear();
            }
        }
        ui.separator();
        let hint = match mode {
            Mode::All => tr("Recognising..."),
            Mode::Rect => tr("Drag a rectangle around the formula"),
            Mode::Lasso => tr("Draw a loop around the formula"),
            Mode::Click => tr("Click strokes to select them"),
        };
        ui.label(egui::RichText::new(hint).weak());
        if mode == Mode::Click
            && ui
                .add_enabled(!tm.selected.is_empty(), egui::Button::new(tr("Convert")))
                .clicked()
        {
            run = true;
        }
        if ui.button(tr("Cancel")).clicked() {
            tm.cancel();
        }
        if tm.parse_rx.is_some() {
            ui.label(egui::RichText::new(tr("Reading the drawing...")).weak());
        }
        if let Some(e) = &tm.parse_error {
            ui.colored_label(ui.visuals().error_fg_color, e.as_str());
        }
    });
    if !ctx.text_edit_focused()
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        tm.cancel();
    }
    if run {
        tm.run(ctx);
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Frame {
    pub image: Rect,
    pub origin: [f32; 2],
    pub size: Vec2,
}

impl Frame {
    fn to_scene(self, p: Pos2) -> [f32; 2] {
        let k = self.size.x / self.image.width().max(1e-3);
        [
            self.origin[0] + (p.x - self.image.min.x) * k,
            self.origin[1] + (p.y - self.image.min.y) * k,
        ]
    }

    pub fn to_screen(self, p: [f32; 2]) -> Pos2 {
        let k = self.image.width() / self.size.x.max(1e-3);
        pos2(
            self.image.min.x + (p[0] - self.origin[0]) * k,
            self.image.min.y + (p[1] - self.origin[1]) * k,
        )
    }

    fn rect(self, b: BBox) -> Rect {
        Rect::from_two_pos(self.to_screen([b[0], b[1]]), self.to_screen([b[2], b[3]]))
    }
}

pub fn pans(tm: &ToMath, path: &Path) -> bool {
    !matches!(tm.picking(path), Some(Mode::Rect | Mode::Lasso))
}

pub fn overlay(
    ui: &mut egui::Ui,
    state: &AppState,
    tm: &mut ToMath,
    path: &Path,
    bg: &egui::Response,
    fr: &Frame,
) {
    bg.context_menu(|ui| {
        for (m, name) in [
            (Mode::All, tr("Convert all to math")),
            (Mode::Rect, tr("Convert to math: rectangle")),
            (Mode::Lasso, tr("Convert to math: lasso")),
            (Mode::Click, tr("Convert to math: click elements")),
        ] {
            if ui.button(name).clicked() {
                tm.begin(path, m);
                ui.close();
            }
        }
    });
    tm.frame = Some(*fr);
    let painter = ui.painter().with_clip_rect(bg.rect);
    let accent = ui.visuals().selection.bg_fill;
    if let Some(b) = tm
        .hover
        .filter(|_| tm.open && tm.path.as_deref() == Some(path))
    {
        painter.rect_stroke(
            fr.rect(b).expand(3.0),
            2.0,
            PaintStroke::new(2.0, accent),
            egui::StrokeKind::Outside,
        );
    }
    let Some(mode) = tm.picking(path) else {
        return;
    };
    tm.ensure_elems(ui.ctx(), state, path);
    let elems = tm.elems.as_ref().map(|e| e.1.clone());
    match mode {
        Mode::Rect | Mode::Lasso => {
            if bg.drag_started()
                && let Some(p) = ui
                    .input(|i| i.pointer.press_origin())
                    .or(bg.interact_pointer_pos())
            {
                tm.drag = vec![fr.to_scene(p)];
                tm.drawn = false;
                tm.selected.clear();
            }
            if bg.dragged()
                && let Some(p) = bg.interact_pointer_pos()
            {
                let q = fr.to_scene(p);
                if mode == Mode::Rect {
                    tm.drag.truncate(1);
                }
                tm.drag.push(q);
            }
            tm.drawn |= bg.drag_stopped() && tm.drag.len() >= 2;
            if tm.drawn
                && let Some(el) = &elems
            {
                tm.drawn = false;
                tm.selected = if mode == Mode::Rect {
                    let (a, b) = (tm.drag[0], tm.drag[tm.drag.len() - 1]);
                    select_rect(el, [a[0], a[1], b[0], b[1]])
                } else {
                    select_lasso(el, &tm.drag)
                };
                tm.drag.clear();
                tm.run(ui.ctx());
                return;
            }
            let pts: Vec<Pos2> = tm.drag.iter().map(|p| fr.to_screen(*p)).collect();
            if pts.len() >= 2 {
                let line = PaintStroke::new(1.5, accent);
                if mode == Mode::Rect {
                    painter.rect_stroke(
                        Rect::from_two_pos(pts[0], pts[pts.len() - 1]),
                        0.0,
                        line,
                        egui::StrokeKind::Middle,
                    );
                } else {
                    let mut closed = pts.clone();
                    closed.push(pts[0]);
                    painter.add(egui::Shape::line(closed, line));
                }
            }
        }
        Mode::Click => {
            if bg.clicked()
                && let (Some(p), Some(el)) = (bg.interact_pointer_pos(), &elems)
            {
                let tol = 8.0 * fr.size.x / fr.image.width().max(1e-3);
                if let Some(i) = hit(el, fr.to_scene(p), tol) {
                    match tm.selected.iter().position(|&s| s == i) {
                        Some(k) => {
                            tm.selected.remove(k);
                        }
                        None => tm.selected.push(i),
                    }
                }
            }
        }
        Mode::All => {}
    }
    if let Some(el) = &elems {
        for &i in &tm.selected {
            if let Some(e) = el.get(i) {
                painter.rect_stroke(
                    fr.rect(e.bbox).expand(2.0),
                    2.0,
                    PaintStroke::new(1.5, accent),
                    egui::StrokeKind::Outside,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests;
