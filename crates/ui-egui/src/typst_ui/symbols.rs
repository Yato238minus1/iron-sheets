use crate::command::Command;
use crate::state::AppState;
use crossbeam_channel::{Receiver, Sender, unbounded};
use egui::{Event, FontId, RichText, Sense, Stroke as PaintStroke, pos2, vec2};
use iron_sheets_app_core::i18n::tr;
use iron_sheets_app_core::tr_noop;
use iron_sheets_core::FileKind;
use iron_sheets_core::config::{MathFallback, MathSyntax};
use iron_sheets_symrec::{Recognizer, Stroke, find_math_font, handwriting_aliases};
use iron_sheets_typst::{SymbolInfo, symbols};

const CELL: f32 = 34.0;
const CANDIDATES: usize = 24;
const SPACING: f32 = 3.0;

fn search_id() -> egui::Id {
    egui::Id::NULL.with("symbol_search_input")
}

fn grid_id() -> egui::Id {
    egui::Id::NULL.with("symbol_grid_keys")
}

pub use iron_sheets_app_core::settings_model::InsertMode;

const INSERT_MODES: [(InsertMode, &str, &str); 4] = [
    (
        InsertMode::Auto,
        tr_noop!("Auto"),
        tr_noop!("alpha in math, #sym.alpha elsewhere"),
    ),
    (
        InsertMode::Name,
        tr_noop!("Name"),
        tr_noop!("Inserts alpha"),
    ),
    (
        InsertMode::SymName,
        "#sym.name",
        tr_noop!("Inserts #sym.alpha"),
    ),
    (
        InsertMode::Character,
        tr_noop!("Char"),
        tr_noop!("Inserts α"),
    ),
];

pub use crate::editor::highlight::typst_in_math;

pub fn insertion_text(
    sym: &SymbolInfo,
    mode: InsertMode,
    kind: FileKind,
    text: &str,
    cursor: usize,
    syntax: MathSyntax,
) -> String {
    let latex = match syntax {
        MathSyntax::Auto => {
            iron_sheets_md::math_at(text, cursor).is_some_and(iron_sheets_md::looks_like_latex)
        }
        s => s == MathSyntax::Latex,
    };
    let chr = || sym.ch.map_or_else(|| sym.value.clone(), |c| c.to_string());
    let (name, sym_name) = if latex && kind != FileKind::Typst {
        let cmd = || {
            if let Some(l) = sym.ch.and_then(iron_sheets_typst::latex_for) {
                return l;
            }
            let cmd = format!("\\{}", sym.name);
            let known = sym.name.bytes().all(|b| b.is_ascii_alphabetic())
                && iron_sheets_typst::latex_to_typst(&cmd).is_ok_and(|t| t == sym.name);
            if known { cmd } else { chr() }
        };
        let c = cmd();
        (c.clone(), c)
    } else {
        (sym.name.clone(), format!("#sym.{}", sym.name))
    };
    let (name, sym_name) = (|| name.clone(), || sym_name.clone());
    match mode {
        InsertMode::Name => name(),
        InsertMode::SymName => sym_name(),
        InsertMode::Character => chr(),
        InsertMode::Auto => match kind {
            FileKind::Typst => {
                if typst_in_math(text, cursor) {
                    name()
                } else {
                    sym_name()
                }
            }
            _ => {
                if iron_sheets_md::edit::in_math(text, cursor) || empty_inline(text, cursor) {
                    name()
                } else {
                    chr()
                }
            }
        },
    }
}

fn empty_inline(text: &str, cursor: usize) -> bool {
    let b = text.as_bytes();
    let c = cursor.min(b.len());
    let open = b[..c].iter().rposition(|&x| x != b' ' && x != b'\t');
    let close = b[c..]
        .iter()
        .position(|&x| x != b' ' && x != b'\t')
        .map(|i| c + i);
    let (Some(o), Some(e)) = (open, close) else {
        return false;
    };
    let escaped = |q: usize| b[..q].iter().rev().take_while(|&&x| x == b'\\').count() % 2 == 1;
    let line = b[..o]
        .iter()
        .rposition(|&x| x == b'\n')
        .map_or(0, |i| i + 1);
    let before = (line..o).filter(|&q| b[q] == b'$' && !escaped(q)).count();
    before % 2 == 0
        && b[o] == b'$'
        && b[e] == b'$'
        && !escaped(o)
        && (o == 0 || b[o - 1] != b'$')
        && b.get(e + 1) != Some(&b'$')
}

pub fn for_insert(
    syntax: MathSyntax,
    empty: MathFallback,
    text: &str,
    cursor: usize,
) -> MathSyntax {
    let empty_here = empty_inline(text, cursor)
        || iron_sheets_md::math_at(text, cursor).is_some_and(|src| src.trim().is_empty());
    if !(empty_here && syntax == MathSyntax::Auto) {
        return syntax;
    }
    match empty {
        MathFallback::Latex => MathSyntax::Latex,
        MathFallback::Typst => MathSyntax::Typst,
    }
}

enum Out {
    Ready,
    Failed(String),
    Result(u64, Vec<u32>),
}

#[derive(Default, PartialEq)]
enum Rec {
    #[default]
    Idle,
    Building,
    Ready,
    Failed(String),
}

#[derive(Default)]
pub struct SymbolsPanel {
    rec: Rec,
    req_tx: Option<Sender<(u64, Vec<Stroke>)>>,
    out_rx: Option<Receiver<Out>>,
    seq: u64,
    strokes: Vec<Stroke>,
    undone: Vec<Stroke>,
    current: Option<Stroke>,
    candidates: Vec<u32>,
    cand_sel: usize,
    answered: bool,
    pub query: String,
    pub canvas_rect: Option<egui::Rect>,
    canvas_id: Option<egui::Id>,
    filtered_query: Option<String>,
    filtered: Vec<u32>,
    all: Vec<u32>,
    grid_sel: usize,
    grid_scroll_y: f32,
    grid_view_h: f32,
    grid_scroll_to: Option<f32>,
}

fn glyph_text(s: &SymbolInfo) -> String {
    s.ch.map_or_else(|| s.value.clone(), |c| c.to_string())
}

impl SymbolsPanel {
    pub fn recognizer_ready(&self) -> bool {
        self.rec == Rec::Ready
    }

    pub fn answered(&self) -> bool {
        self.answered
    }

    #[doc(hidden)]
    pub fn force_empty_answer(&mut self) {
        self.strokes = vec![vec![[10.0, 10.0], [60.0, 60.0]]];
        self.candidates.clear();
        self.answered = true;
    }

    pub fn candidate_names(&self) -> Vec<String> {
        self.candidates
            .iter()
            .filter_map(|&i| symbols().get(i as usize))
            .map(|s| s.name.clone())
            .collect()
    }

    pub fn filtered_names(&self) -> Vec<String> {
        self.filtered
            .iter()
            .map(|&i| symbols()[i as usize].name.clone())
            .collect()
    }

    fn start(&mut self, ctx: &egui::Context) {
        self.rec = Rec::Building;
        let (req_tx, req_rx) = unbounded::<(u64, Vec<Stroke>)>();
        let (out_tx, out_rx) = unbounded::<Out>();
        self.req_tx = Some(req_tx);
        self.out_rx = Some(out_rx);
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("iron-sheets-symrec".into())
            .spawn(move || {
                let Some(math) = find_math_font(&iron_sheets_typst::EMBEDDED_FONTS) else {
                    let _ = out_tx.send(Out::Failed("no math font available".into()));
                    crate::platform_egui::wake_root(&ctx);
                    return;
                };
                let mut pairs: Vec<(u32, char)> = Vec::new();
                for (i, s) in symbols().iter().enumerate() {
                    if s.deprecated {
                        continue;
                    }
                    if let Some(c) = s.ch {
                        pairs.push((i as u32, c));
                        pairs.extend(handwriting_aliases(c).map(|a| (i as u32, a)));
                    }
                }
                let rec = Recognizer::build(&[math], pairs);
                let _ = out_tx.send(Out::Ready);
                crate::platform_egui::wake_root(&ctx);
                while let Ok(mut req) = req_rx.recv() {
                    while let Ok(newer) = req_rx.try_recv() {
                        req = newer;
                    }
                    let ids = rec
                        .recognize(&req.1, CANDIDATES)
                        .into_iter()
                        .map(|m| m.id)
                        .collect();
                    if out_tx.send(Out::Result(req.0, ids)).is_err() {
                        return;
                    }
                    crate::platform_egui::wake_root(&ctx);
                }
            });
        if spawned.is_err() {
            self.rec = Rec::Failed("cannot start the recognizer thread".into());
        }
    }

    fn request(&mut self) {
        if self.strokes.is_empty() {
            self.seq += 1;
            self.candidates.clear();
            self.cand_sel = 0;
            self.answered = false;
            return;
        }
        if self.rec == Rec::Ready {
            self.seq += 1;
            self.answered = false;
            if let Some(tx) = &self.req_tx {
                let _ = tx.send((self.seq, self.strokes.clone()));
            }
        }
    }

    fn poll(&mut self) {
        let mut ready = false;
        if let Some(rx) = &self.out_rx {
            while let Ok(o) = rx.try_recv() {
                match o {
                    Out::Ready => {
                        self.rec = Rec::Ready;
                        ready = true;
                    }
                    Out::Failed(e) => self.rec = Rec::Failed(e),
                    Out::Result(seq, ids) => {
                        if seq == self.seq && !self.strokes.is_empty() {
                            self.candidates = ids;
                            self.cand_sel = 0;
                            self.answered = true;
                        }
                    }
                }
            }
        }
        if ready {
            self.request();
        }
    }

    fn refilter(&mut self) {
        if self.filtered_query.as_deref() == Some(self.query.as_str()) {
            return;
        }
        self.filtered_query = Some(self.query.clone());
        self.grid_sel = 0;
        self.grid_scroll_to = Some(0.0);
        let table = symbols();
        let q = self.query.trim().to_lowercase();
        self.filtered.clear();
        if q.is_empty() {
            self.filtered.extend_from_slice(&self.all);
            return;
        }
        let mut rest: Vec<(u32, &str)> = Vec::new();
        for &i in &self.all {
            let name = table[i as usize].name.as_str();
            if name.to_lowercase().contains(&q) {
                self.filtered.push(i);
            } else {
                rest.push((i, name));
            }
        }
        let ranked = iron_sheets_core::fuzzy::fuzzy_rank(&q, rest, 200);
        self.filtered.extend(ranked.into_iter().map(|(i, _)| i));
    }

    pub fn show(&mut self, ui: &mut egui::Ui, state: &mut AppState) {
        if self.all.is_empty() {
            self.all = symbols()
                .iter()
                .enumerate()
                .filter(|(_, s)| !s.deprecated)
                .map(|(i, _)| i as u32)
                .collect();
        }
        let take_focus = std::mem::take(&mut state.focus_sidebar);
        if self.rec == Rec::Idle {
            self.start(ui.ctx());
        }
        self.poll();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = SPACING;
            ui.label(RichText::new(tr("Insert as:")).small());
            for (m, label, tip) in INSERT_MODES {
                if ui
                    .selectable_label(state.symbol_mode == m, RichText::new(tr(label)).small())
                    .on_hover_text(tr(tip))
                    .clicked()
                {
                    state.symbol_mode = m;
                }
            }
        });
        let focused = self.canvas(ui);
        let mut picked = if focused && !(self.strokes.is_empty() && self.undone.is_empty()) {
            self.canvas_keys(ui)
        } else {
            None
        };
        self.toolbar(ui, state.config.animations_on(state.system_animations));
        ui.separator();
        let cols = (((ui.available_width() + SPACING) / (CELL + SPACING)).floor() as usize).max(1);
        let showing_grid = !(self.query.trim().is_empty() && !self.strokes.is_empty());
        let search_focused_before = ui.memory(|m| m.has_focus(search_id()));
        if showing_grid && search_focused_before {
            picked = self.search_keys(ui, state, cols).or(picked);
        }
        let resp = ui.add(
            egui::TextEdit::singleline(&mut self.query)
                .id(search_id())
                .hint_text(tr("Search symbols by name"))
                .desired_width(f32::INFINITY),
        );
        crate::theme::name_field(&resp, tr("Search symbols by name"));
        if take_focus {
            resp.request_focus();
        }
        self.refilter();
        let clicked = if showing_grid {
            self.grid(ui, state, cols, &resp)
        } else {
            self.candidates(ui, focused)
        };
        if let Some(i) = clicked.or(picked) {
            self.insert(state, &symbols()[i as usize]);
        }
    }

    fn clear(&mut self) {
        self.strokes.clear();
        self.undone.clear();
        self.request();
    }

    fn undo(&mut self) {
        self.undone.extend(self.strokes.pop());
        self.request();
    }

    fn redo(&mut self) {
        self.strokes.extend(self.undone.pop());
        self.request();
    }

    fn canvas_keys(&mut self, ui: &mut egui::Ui) -> Option<u32> {
        if let Some(id) = self.canvas_id {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                        ..Default::default()
                    },
                );
            });
        }
        let n = self.candidates.len();
        let (step, enter, esc, undo, redo) = ui.input_mut(|i| {
            let mut k = |key| i.consume_key(egui::Modifiers::NONE, key);
            let step = isize::from(k(egui::Key::ArrowRight) | k(egui::Key::ArrowDown))
                - isize::from(k(egui::Key::ArrowLeft) | k(egui::Key::ArrowUp));
            let (enter, esc) = (k(egui::Key::Enter), k(egui::Key::Escape));
            let redo = i.consume_key(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                egui::Key::Z,
            ) | i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y);
            let undo = i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z);
            (step, enter, esc, undo, redo)
        });
        let mut picked = None;
        if n > 0 && self.query.trim().is_empty() {
            self.cand_sel = self.cand_sel.saturating_add_signed(step).min(n - 1);
            if enter {
                picked = Some(self.candidates[self.cand_sel]);
            }
        }
        if esc {
            self.clear();
        } else if undo {
            self.undo();
        } else if redo {
            self.redo();
        }
        picked
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, animations: bool) {
        ui.horizontal_wrapped(|ui| {
            let has_strokes = !self.strokes.is_empty();
            if ui
                .add_enabled_ui(has_strokes, |ui| {
                    crate::icons::icon_button(ui, crate::icons::Icon::Trash, tr("Clear"))
                        .on_hover_text(tr("Clear the drawing"))
                })
                .inner
                .clicked()
            {
                self.clear();
            }
            if ui
                .add_enabled_ui(has_strokes, |ui| {
                    crate::icons::icon_button(ui, crate::icons::Icon::Undo, tr("Undo stroke"))
                        .on_hover_text(tr("Undo the last stroke (Ctrl+Z)"))
                })
                .inner
                .clicked()
            {
                self.undo();
            }
            if ui
                .add_enabled_ui(!self.undone.is_empty(), |ui| {
                    crate::icons::icon_button(ui, crate::icons::Icon::Redo, tr("Redo stroke"))
                        .on_hover_text(tr("Redo the stroke taken back (Ctrl+Shift+Z)"))
                })
                .inner
                .clicked()
            {
                self.redo();
            }
            match &self.rec {
                Rec::Building | Rec::Idle => {
                    let pulse = ui.style().animation_time > 0.0 && animations;
                    let fill = crate::skeleton::fill(ui, pulse);
                    let (bar, _) = ui.allocate_exact_size(vec2(36.0, 10.0), Sense::hover());
                    ui.painter().rect_filled(bar, 3.0, fill);
                    ui.weak(tr("Preparing..."));
                }
                Rec::Failed(e) => {
                    ui.colored_label(ui.visuals().error_fg_color, format!("recognizer: {e}"));
                }
                Rec::Ready => {}
            }
        });
    }

    fn search_keys(&mut self, ui: &mut egui::Ui, state: &mut AppState, cols: usize) -> Option<u32> {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                search_id(),
                egui::EventFilter {
                    vertical_arrows: true,
                    escape: true,
                    ..Default::default()
                },
            );
        });
        let list_len = self.filtered.len();
        let (down, enter, esc) = ui.input_mut(|i| {
            let mut k = |key| i.consume_key(egui::Modifiers::NONE, key);
            (
                k(egui::Key::ArrowDown),
                k(egui::Key::Enter),
                k(egui::Key::Escape),
            )
        });
        let mut picked = None;
        if enter && list_len > 0 {
            let idx = self.grid_sel.min(list_len - 1);
            picked = Some(self.filtered[idx]);
        } else if down && list_len > 0 {
            self.grid_sel = if cols < list_len {
                (self.grid_sel + cols).min(list_len - 1)
            } else {
                0
            };
            ui.memory_mut(|m| m.request_focus(grid_id()));
            self.grid_scroll_to = crate::sidebar::outline::reveal(
                self.grid_sel / cols,
                CELL,
                SPACING,
                self.grid_scroll_y,
                self.grid_view_h,
            );
        }
        if esc {
            if !self.query.is_empty() {
                self.query.clear();
            } else {
                state.focus_editor = true;
            }
        }
        picked
    }

    fn candidates(&self, ui: &mut egui::Ui, focused: bool) -> Option<u32> {
        let (table, math) = (symbols(), crate::theme::families().math);
        ui.add_space(4.0);
        if self.candidates.is_empty() {
            ui.weak(match (self.rec == Rec::Ready, self.answered) {
                (false, _) => tr("Candidates appear when the recognizer is ready."),
                (true, false) => tr("Thinking..."),
                (true, true) => tr("No match. Try drawing larger or adding strokes."),
            });
        }
        let mut picked = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(SPACING, SPACING);
            for (k, &i) in self.candidates.iter().enumerate() {
                if symbol_button(
                    ui,
                    &table[i as usize],
                    &math,
                    focused && k == self.cand_sel,
                    false,
                ) {
                    picked = Some(i);
                }
            }
        });
        picked
    }

    fn grid(
        &mut self,
        ui: &mut egui::Ui,
        state: &mut AppState,
        cols: usize,
        search: &egui::Response,
    ) -> Option<u32> {
        let (table, math) = (symbols(), crate::theme::families().math);
        let list_len = self.filtered.len();
        if list_len > 0 && self.grid_sel >= list_len {
            self.grid_sel = list_len - 1;
        }
        let grid_resp = ui.interact(
            ui.available_rect_before_wrap(),
            grid_id(),
            Sense::focusable_noninteractive(),
        );
        let grid_focused = grid_resp.has_focus();
        let mut picked = if grid_focused {
            self.grid_keys(ui, state, cols)
        } else {
            None
        };
        let list = &self.filtered;
        if list.is_empty() {
            ui.weak(tr("No symbols match."));
        }
        ui.spacing_mut().item_spacing = vec2(SPACING, SPACING);
        let rows = list.len().div_ceil(cols);
        let sel_idx = (search.has_focus() || grid_focused).then_some(self.grid_sel);
        let mut area = egui::ScrollArea::vertical()
            .id_salt("symbol_grid")
            .auto_shrink(false);
        if let Some(y) = self.grid_scroll_to.take() {
            area = area.vertical_scroll_offset(y);
        }
        let out = area.show_rows(ui, CELL, rows, |ui, range| {
            for r in range {
                ui.horizontal(|ui| {
                    for (c, &i) in list.iter().skip(r * cols).take(cols).enumerate() {
                        let idx = r * cols + c;
                        let is_sel = sel_idx == Some(idx);
                        if symbol_button(
                            ui,
                            &table[i as usize],
                            &math,
                            is_sel,
                            grid_focused && is_sel,
                        ) {
                            self.grid_sel = idx;
                            picked = Some(i);
                        }
                    }
                });
            }
        });
        self.grid_scroll_y = out.state.clamped_offset().y;
        self.grid_view_h = out.inner_rect.height();
        picked
    }

    fn grid_keys(&mut self, ui: &mut egui::Ui, state: &mut AppState, cols: usize) -> Option<u32> {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                grid_id(),
                egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                    ..Default::default()
                },
            );
        });
        let (left, right, up, down, home, end, enter, esc) = ui.input_mut(|i| {
            let mut k = |key| i.consume_key(egui::Modifiers::NONE, key);
            (
                k(egui::Key::ArrowLeft),
                k(egui::Key::ArrowRight),
                k(egui::Key::ArrowUp),
                k(egui::Key::ArrowDown),
                k(egui::Key::Home),
                k(egui::Key::End),
                k(egui::Key::Enter),
                k(egui::Key::Escape),
            )
        });
        let list_len = self.filtered.len();
        let mut picked = None;
        if list_len > 0 {
            let mut moved = false;
            if left {
                self.grid_sel = self.grid_sel.saturating_sub(1);
                moved = true;
            }
            if right {
                self.grid_sel = (self.grid_sel + 1).min(list_len - 1);
                moved = true;
            }
            if up {
                if self.grid_sel < cols {
                    ui.memory_mut(|m| m.request_focus(search_id()));
                } else {
                    self.grid_sel -= cols;
                    moved = true;
                }
            }
            if down {
                self.grid_sel = (self.grid_sel + cols).min(list_len - 1);
                moved = true;
            }
            if home {
                self.grid_sel = 0;
                moved = true;
            }
            if end {
                self.grid_sel = list_len - 1;
                moved = true;
            }
            if moved {
                self.grid_scroll_to = crate::sidebar::outline::reveal(
                    self.grid_sel / cols,
                    CELL,
                    SPACING,
                    self.grid_scroll_y,
                    self.grid_view_h,
                );
            }
            if enter {
                picked = Some(self.filtered[self.grid_sel]);
            }
        }
        if esc {
            if !self.query.is_empty() {
                self.query.clear();
                self.refilter();
                ui.memory_mut(|m| m.request_focus(search_id()));
            } else {
                state.focus_editor = true;
            }
        }
        picked
    }

    fn insert(&mut self, state: &mut AppState, sym: &SymbolInfo) {
        let Some(tab) = state.tabs.active_tab() else {
            state.status.info(tr("Open a note to insert a symbol"));
            return;
        };
        let Some(doc) = state.docs.get(&tab.path) else {
            return;
        };
        let cursor = tab
            .cursor
            .as_ref()
            .map_or(doc.text.len(), |c| c.start)
            .min(doc.text.len());
        let text = insertion_text(
            sym,
            state.symbol_mode,
            doc.kind,
            &doc.text,
            cursor,
            for_insert(
                state.config.math_syntax,
                state.config.math_empty_syntax,
                &doc.text,
                cursor,
            ),
        );
        state.commands.push(Command::InsertText(text));
    }

    fn canvas(&mut self, ui: &mut egui::Ui) -> bool {
        let side = ui.available_width().clamp(120.0, 300.0);
        let (rect, resp) = ui.allocate_exact_size(vec2(side, side), Sense::click_and_drag());
        self.canvas_rect = Some(rect);
        self.canvas_id = Some(resp.id);
        let rel = |p: egui::Pos2| [p.x - rect.min.x, p.y - rect.min.y];
        if resp.drag_started() || resp.clicked() {
            resp.request_focus();
        }
        if resp.drag_started() {
            let mut s = Stroke::new();
            if let Some(p) = ui.input(|i| i.pointer.press_origin()) {
                s.push(rel(p));
            }
            self.current = Some(s);
        }
        if resp.dragged() {
            let moves: Vec<egui::Pos2> = ui.input(|i| {
                i.events
                    .iter()
                    .filter_map(|e| {
                        if let Event::PointerMoved(p) = e {
                            Some(*p)
                        } else {
                            None
                        }
                    })
                    .collect()
            });
            if let Some(cur) = &mut self.current {
                for p in moves {
                    let q = rel(p);
                    if cur
                        .last()
                        .is_none_or(|l| (l[0] - q[0]).abs() + (l[1] - q[1]).abs() > 0.5)
                    {
                        cur.push(q);
                    }
                }
            }
        }
        if resp.drag_stopped() {
            if let Some(s) = self.current.take() {
                if s.len() >= 2 {
                    self.strokes.push(s);
                    self.undone.clear();
                    self.request();
                }
            }
        }
        let v = ui.visuals();
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 4.0, v.extreme_bg_color);
        painter.rect_stroke(
            rect,
            4.0,
            v.widgets.noninteractive.bg_stroke,
            egui::StrokeKind::Inside,
        );
        let guide = PaintStroke::new(
            1.0,
            v.widgets.noninteractive.bg_stroke.color.gamma_multiply(0.5),
        );
        painter.line_segment([rect.center_top(), rect.center_bottom()], guide);
        painter.line_segment([rect.left_center(), rect.right_center()], guide);
        if self.strokes.is_empty() && self.current.is_none() {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                tr("Draw a symbol here"),
                FontId::proportional(13.0),
                v.weak_text_color(),
            );
        }
        let ink = PaintStroke::new(2.5, v.text_color());
        for s in self.strokes.iter().chain(self.current.iter()) {
            let pts: Vec<egui::Pos2> = s
                .iter()
                .map(|p| pos2(rect.min.x + p[0], rect.min.y + p[1]))
                .collect();
            if pts.len() >= 2 {
                painter.add(egui::Shape::line(pts, ink));
            }
        }
        if self.current.is_some() {
            ui.ctx().request_repaint();
        }
        resp.has_focus()
    }
}

fn symbol_button(
    ui: &mut egui::Ui,
    s: &SymbolInfo,
    math: &egui::FontFamily,
    selected: bool,
    ring: bool,
) -> bool {
    let text = RichText::new(glyph_text(s)).family(math.clone()).size(20.0);
    let resp = ui.add_sized([CELL, CELL], egui::Button::new(text).selected(selected));
    if ring {
        let sel = ui.visuals().selection.stroke;
        ui.painter().rect_stroke(
            resp.rect.shrink(1.0),
            crate::theme::tokens::RADIUS,
            egui::Stroke::new((sel.width + 1.0).max(2.0), sel.color),
            egui::StrokeKind::Inside,
        );
    }
    let clicked = resp.clicked();
    resp.on_hover_ui(|ui| {
        ui.label(RichText::new(glyph_text(s)).family(math.clone()).size(44.0));
        ui.label(RichText::new(&s.name).strong());
        let cps: Vec<String> = s
            .value
            .chars()
            .map(|c| format!("U+{:04X}", c as u32))
            .collect();
        ui.weak(cps.join(" "));
    });
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sym(name: &str, ch: char) -> SymbolInfo {
        SymbolInfo {
            name: name.into(),
            value: ch.to_string(),
            ch: Some(ch),
            deprecated: false,
        }
    }

    #[test]
    fn auto_modes() {
        let s = sym("arrow.r", '\u{2192}');
        let t = "x $ $ y";
        assert_eq!(
            insertion_text(
                &s,
                InsertMode::Auto,
                FileKind::Typst,
                t,
                3,
                MathSyntax::Typst
            ),
            "arrow.r"
        );
        assert_eq!(
            insertion_text(
                &s,
                InsertMode::Auto,
                FileKind::Typst,
                t,
                0,
                MathSyntax::Typst
            ),
            "#sym.arrow.r"
        );
        assert_eq!(
            insertion_text(
                &s,
                InsertMode::Auto,
                FileKind::Markdown,
                "a $x$ b",
                3,
                MathSyntax::Typst
            ),
            "arrow.r"
        );
        assert_eq!(
            insertion_text(
                &s,
                InsertMode::Auto,
                FileKind::Markdown,
                "a $x$ b",
                7,
                MathSyntax::Typst
            ),
            "\u{2192}"
        );
        assert_eq!(
            insertion_text(
                &s,
                InsertMode::Character,
                FileKind::Typst,
                t,
                0,
                MathSyntax::Typst
            ),
            "\u{2192}"
        );
        assert_eq!(
            insertion_text(
                &s,
                InsertMode::Name,
                FileKind::Markdown,
                t,
                0,
                MathSyntax::Typst
            ),
            "arrow.r"
        );
    }

    #[test]
    fn latex_mode_never_inserts_typst_syntax_in_markdown() {
        let ins = |s: &SymbolInfo, m, k, t, c| insertion_text(s, m, k, t, c, MathSyntax::Latex);
        let (alpha, arrow) = (sym("alpha", '\u{3b1}'), sym("arrow.r", '\u{2192}'));
        let (leq, cat) = (sym("lt.eq", '\u{2264}'), sym("cat", '\u{1f408}'));
        let reals = sym("RR", 'ℝ');
        for mode in [InsertMode::Auto, InsertMode::Name, InsertMode::SymName] {
            assert_eq!(
                ins(&alpha, mode, FileKind::Markdown, "a $x$ b", 3),
                "\\alpha"
            );
            assert_eq!(ins(&arrow, mode, FileKind::Markdown, "a $x$ b", 3), "\\to");
            assert_eq!(ins(&leq, mode, FileKind::Markdown, "a $x$ b", 3), "\\leq");
            assert_eq!(
                ins(&reals, mode, FileKind::Markdown, "a $x$ b", 3),
                "\\mathbb{R}"
            );
            assert_eq!(
                ins(&cat, mode, FileKind::Markdown, "a $x$ b", 3),
                "\u{1f408}"
            );
        }
        assert_eq!(
            ins(&alpha, InsertMode::Auto, FileKind::Markdown, "a $x$ b", 7),
            "\u{3b1}"
        );
        assert_eq!(
            ins(&arrow, InsertMode::Auto, FileKind::Typst, "x $ $ y", 3),
            "arrow.r"
        );
    }

    #[test]
    fn auto_mode_follows_the_formula_under_the_cursor() {
        let ins = |s: &SymbolInfo, t, c| {
            insertion_text(
                s,
                InsertMode::Auto,
                FileKind::Markdown,
                t,
                c,
                MathSyntax::Auto,
            )
        };
        let alpha = sym("alpha", '\u{3b1}');
        let t = "a $\\frac{1}{2}$ b $x$ $$ $$ c";
        assert_eq!(ins(&alpha, t, 6), "\\alpha");
        assert_eq!(ins(&alpha, t, t.find("$x$").unwrap() + 1), "alpha");
        assert_eq!(ins(&alpha, t, 0), "\u{3b1}");
    }

    #[test]
    fn an_empty_block_in_auto_mode_uses_the_fallback_syntax() {
        let alpha = sym("alpha", '\u{3b1}');
        let ins = |t: &str, c, fb| {
            let syntax = for_insert(MathSyntax::Auto, fb, t, c);
            insertion_text(&alpha, InsertMode::Auto, FileKind::Markdown, t, c, syntax)
        };
        for (t, c) in [
            ("a $$ $$ b", 4),
            ("a $$\n\n$$ b", 5),
            ("$$\n$$", 3),
            ("a $$ b", 3),
            ("$$", 1),
            ("a $ $ b", 4),
        ] {
            assert_eq!(ins(t, c, MathFallback::Latex), "\\alpha", "{t:?}");
            assert_eq!(ins(t, c, MathFallback::Typst), "alpha", "{t:?}");
        }
        assert_eq!(
            ins("a $x$ b", 3, MathFallback::Latex),
            "alpha",
            "not empty: detected"
        );
        assert_eq!(ins("a $\\frac{1}{2}$ b", 3, MathFallback::Typst), "\\alpha");
        assert_eq!(
            ins("a \\$$ b", 4, MathFallback::Latex),
            "\u{3b1}",
            "escaped dollar"
        );
        assert_eq!(
            ins("a $x$ $y$ b", 5, MathFallback::Latex),
            "\u{3b1}",
            "between formulas"
        );
        assert_eq!(
            for_insert(MathSyntax::Typst, MathFallback::Latex, "$$ $$", 2),
            MathSyntax::Typst,
            "an explicit syntax wins"
        );
    }
}
