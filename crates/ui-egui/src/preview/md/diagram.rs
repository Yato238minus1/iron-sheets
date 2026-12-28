use super::images::ImageCache;
use super::layout::{LinkAction, LinkSpan, TextBox, layout_job};
use super::mermaid::{DiagramText, Label, Link, Spot};
use super::play::{self, Act, BarState};
use super::remote::{self, RemoteLook};
use super::select::{Pos, Sel, seg_range, sel_rects, slice_text, word_range};
use crate::aux_window::{self, AuxSpec};
use crate::command::Command;
use crate::tiles::Tiled;
use crate::viewer::{self, Shared, View};
use egui::text::{LayoutJob, TextFormat};
use egui::{
    Color32, Context, FontId, Id, PointerButton, Pos2, Rect, Response, Sense, TextureHandle, Ui,
    Vec2, vec2,
};
use iron_sheets_app_core::i18n::tr;
use iron_sheets_md::model::LinkTarget;
use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::Arc;

pub fn label_box(ctx: &Context, l: &Label, scale: f32) -> (Pos2, TextBox) {
    let family = crate::theme::families().preview;
    let layout = |size: f32| {
        let mut job = LayoutJob::single_section(
            l.text.clone(),
            TextFormat {
                font_id: FontId::new(size.max(1.0), family.clone()),
                color: Color32::TRANSPARENT,
                ..Default::default()
            },
        );
        job.wrap.max_width = f32::INFINITY;
        layout_job(ctx, job)
    };
    let target = l.rect.width() * scale;
    let mut g = layout(l.size * scale);
    let w = g.size().x;
    if w > 1.0 && target > 1.0 && ((target / w) - 1.0).abs() > 0.03 {
        g = layout(l.size * scale * (target / w).clamp(0.5, 2.0));
    }
    let pos = l.rect.center() * scale - g.size() / 2.0;
    let links = l.link.iter().filter_map(|k| {
        Some(LinkSpan {
            chars: 0..l.text.chars().count(),
            ..link_span(k)?
        })
    });
    (
        pos,
        TextBox {
            galley: g,
            links: links.collect(),
            slots: vec![],
            kbds: vec![],
            objs: vec![],
        },
    )
}

pub fn link_span(l: &Link) -> Option<LinkSpan> {
    let (target, tip) = match l {
        Link::Url(u) => (LinkTarget::Url(u.clone()), u.clone()),
        Link::Note(note, heading) => (
            LinkTarget::Wiki {
                note: note.clone(),
                heading: heading.clone(),
                block: None,
            },
            match heading {
                Some(h) => format!("{note}#{h}"),
                None => note.clone(),
            },
        ),
        Link::Board(_) => return None,
    };
    Some(LinkSpan {
        chars: 0..0,
        action: LinkAction::Target(target),
        tip,
    })
}

pub fn scaled_spots(t: &DiagramText, scale: f32) -> Vec<Spot> {
    let at = |p: Pos2| (p.to_vec2() * scale).to_pos2();
    t.spots
        .iter()
        .map(|s| Spot {
            rect: Rect::from_min_max(at(s.rect.min), at(s.rect.max)),
            route: s.route.iter().map(|p| at(*p)).collect(),
            ..s.clone()
        })
        .collect()
}

pub fn spot_at(spots: &[Spot], p: Pos2, near: f32, on_text: bool) -> Option<usize> {
    let line = spots
        .iter()
        .enumerate()
        .filter(|(_, s)| !on_text && s.route.len() > 1)
        .map(|(k, s)| (near_path(&s.route, p), k))
        .filter(|(d, _)| *d <= near)
        .min_by(|a, b| a.0.total_cmp(&b.0));
    line.map(|(_, k)| k).or_else(|| {
        spots
            .iter()
            .enumerate()
            .filter(|(_, s)| s.route.is_empty() && s.rect.contains(p))
            .min_by(|a, b| a.1.rect.area().total_cmp(&b.1.rect.area()))
            .map(|(k, _)| k)
    })
}

pub fn spot_tip(s: &Spot) -> Option<String> {
    let link = match &s.link {
        Some(Link::Board(b)) if b.is_empty() => Some(tr("Main board").to_string()),
        Some(Link::Board(b)) => Some(b.clone()),
        l => l.as_ref().and_then(link_span).map(|l| l.tip),
    };
    let tip = Some(s.tip.clone()).filter(|t| !t.is_empty());
    match (tip, link) {
        (Some(t), Some(l)) => Some(format!("{t}\n{l}")),
        (t, l) => t.or(l),
    }
}

pub fn portal(rect: Rect, size: Vec2) -> Rect {
    let k = |p: Pos2| Pos2::new(p.x / size.x.max(1.0), p.y / size.y.max(1.0));
    Rect::from_min_max(k(rect.min), k(rect.max))
}

pub fn label_boxes(ctx: &Context, t: &DiagramText, scale: f32) -> Vec<(Pos2, TextBox)> {
    t.labels.iter().map(|l| label_box(ctx, l, scale)).collect()
}

pub fn label_shapes(t: &DiagramText, scale: f32) -> Vec<(Rect, usize)> {
    let r = |r: Rect| Rect::from_min_max(r.min * scale, r.max * scale);
    t.labels
        .iter()
        .enumerate()
        .filter_map(|(k, l)| Some((r(l.shape?), k)))
        .collect()
}

const WINDOW: &str = "mermaid-diagram";

pub fn window(ctx: &Context) -> egui::ViewportId {
    if aux_window::is_native(ctx) {
        aux_window::viewport_id(WINDOW)
    } else {
        ctx.viewport_id()
    }
}

pub struct DiagramView {
    slot: u64,
    path: PathBuf,
    pub note: PathBuf,
    pub view: View,
    sel: Option<Sel>,
    boxes: Vec<(Pos2, TextBox)>,
    shapes: Vec<(Rect, usize)>,
    hot: Vec<Rect>,
    press_on_text: Option<bool>,
    tex: Option<Tiled<TextureHandle>>,
    zoom: Option<play::Poses>,
    texts: Option<Arc<DiagramText>>,
    shown: Vec2,
    want_px: f32,
    hidden: bool,
    bar: Option<BarState>,
    missing: Vec<(String, RemoteLook)>,
    asks: Vec<Ask>,
}

enum Ask {
    Act(Act),
    Follow(String, Rect),
}

impl DiagramView {
    pub fn new(slot: u64, note: PathBuf) -> Self {
        DiagramView {
            slot,
            path: PathBuf::new(),
            note,
            view: View::default(),
            sel: None,
            boxes: Vec::new(),
            shapes: Vec::new(),
            hot: Vec::new(),
            press_on_text: None,
            tex: None,
            zoom: None,
            texts: None,
            shown: Vec2::ZERO,
            want_px: 0.0,
            hidden: false,
            bar: None,
            missing: Vec::new(),
            asks: Vec::new(),
        }
    }

    pub fn tex_width(&self) -> usize {
        self.tex.as_ref().map_or(0, |t| t.size[0])
    }

    pub fn text_rects(&self) -> &[Rect] {
        &self.hot
    }

    fn sync(&mut self, images: &ImageCache) -> bool {
        let Some(p) = images.slot_path(self.slot) else {
            return false;
        };
        if p != self.path {
            (self.path, self.sel) = (p, None);
            self.boxes.clear();
            self.shapes.clear();
            self.hot.clear();
        }
        true
    }

    pub fn selected(&self) -> String {
        let Some((lo, hi)) = self.sel.map(|s| s.ordered()) else {
            return String::new();
        };
        let parts: Vec<String> = self
            .boxes
            .iter()
            .enumerate()
            .filter_map(|(k, (_, tb))| {
                Some(slice_text(tb.galley.text(), &[], &seg_range(lo, hi, 0, k)?))
            })
            .collect();
        parts.join("\n")
    }

    fn hit(&self, p: Pos2) -> Option<Pos> {
        let dist = |(pos, tb): &(Pos2, TextBox)| {
            let r = Rect::from_min_size(*pos, tb.galley.size());
            let (dx, dy) = (
                (r.min.x - p.x).max(p.x - r.max.x).max(0.0),
                (r.min.y - p.y).max(p.y - r.max.y).max(0.0),
            );
            dx * dx + dy * dy
        };
        let (k, (pos, tb)) = self
            .boxes
            .iter()
            .enumerate()
            .min_by(|a, b| dist(a.1).total_cmp(&dist(b.1)))?;
        Some(Pos {
            blk: 0,
            seg: k,
            ch: tb.galley.cursor_from_pos(p - *pos).index.0,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn paint(&mut self, ui: &mut Ui, r: Rect, bg: &Response, size: Vec2, cmds: &mut Vec<Command>) {
        match (&self.zoom, &self.tex) {
            (Some((from, inward, poses)), tex) => {
                let poses = poses.map(|(p, alpha)| (play::within(r, p), alpha));
                let zoom = (from.clone(), *inward, poses);
                play::paint_zoom(ui.painter(), r, &zoom, tex.as_ref());
            }
            (None, Some(t)) => {
                t.paint(ui.painter(), r);
            }
            (None, None) => {
                ui.painter().text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    tr("Loading..."),
                    FontId::proportional(16.0),
                    Color32::WHITE,
                );
            }
        }
        self.paint_bar(ui, bg.rect, cmds);
        if self.boxes.is_empty() {
            if let Some(t) = self.texts.clone() {
                self.boxes = label_boxes(ui.ctx(), &t, 1.0);
                self.shapes = label_shapes(&t, 1.0);
            }
        }
        let s = r.width() / size.x.max(1.0);
        let to_screen = |p: Pos2| r.min + p.to_vec2() * s;
        let to_svg = |p: Pos2| ((p - r.min) / s).to_pos2();
        let over = |p: Pos2| self.hot.iter().position(|h| h.contains(p));
        let link_at = |p: Pos2| {
            over(p)
                .filter(|&k| !self.boxes[k].1.links.is_empty())
                .or_else(|| {
                    self.shapes
                        .iter()
                        .find(|(s, _)| s.contains(to_svg(p)))
                        .map(|(_, k)| *k)
                })
        };
        let spots = self.texts.clone();
        let spots = spots.as_ref().map_or(&[][..], |t| &t.spots);
        let spot = |p: Pos2| spot_at(spots, to_svg(p), 6.0 / s, over(p).is_some());
        let (shift, origin) = ui.input(|i| (i.modifiers.shift, i.pointer.press_origin()));
        if bg.drag_started() {
            self.press_on_text = Some(origin.is_some_and(|o| over(o).is_some()));
        } else if !bg.dragged() {
            self.press_on_text = None;
        }
        let on_text = self.press_on_text == Some(true);
        let panning = self.press_on_text == Some(false);
        if bg.drag_started_by(PointerButton::Primary) {
            if let Some(h) = origin.filter(|_| on_text).and_then(|o| self.hit(to_svg(o))) {
                match &mut self.sel {
                    Some(sl) if shift => sl.cursor = h,
                    _ => {
                        self.sel = Some(Sel {
                            anchor: h,
                            cursor: h,
                        });
                    }
                }
            }
        } else if bg.dragged_by(PointerButton::Primary) && self.sel.is_some() && on_text {
            if let Some(h) = bg.interact_pointer_pos().and_then(|p| self.hit(to_svg(p))) {
                if let Some(sl) = &mut self.sel {
                    sl.cursor = h;
                }
            }
        } else if bg.triple_clicked() || bg.double_clicked() {
            if let Some(h) = bg
                .interact_pointer_pos()
                .filter(|p| over(*p).is_some())
                .and_then(|p| self.hit(to_svg(p)))
            {
                let text = self.boxes[h.seg].1.galley.text();
                let rg = if bg.triple_clicked() {
                    0..text.chars().count()
                } else {
                    word_range(text, h.ch)
                };
                self.sel = Some(Sel {
                    anchor: Pos { ch: rg.start, ..h },
                    cursor: Pos { ch: rg.end, ..h },
                });
            }
        } else if bg.clicked() {
            let link = bg
                .interact_pointer_pos()
                .and_then(link_at)
                .and_then(|k| self.boxes[k].1.links.first());
            match link.map(|l| &l.action) {
                Some(LinkAction::Target(t)) => {
                    let new_tab = ui.input(|i| i.modifiers.command);
                    cmds.extend(link_command(t, &self.note, new_tab));
                }
                _ => self.sel = None,
            }
            let link = bg
                .interact_pointer_pos()
                .and_then(spot)
                .and_then(|k| Some((spots[k].rect, spots[k].link.as_ref()?)));
            match link {
                Some((r, Link::Board(b))) => {
                    self.asks.push(Ask::Follow(b.clone(), portal(r, size)));
                }
                Some((_, l)) => {
                    if let Some(LinkAction::Target(t)) = link_span(l).map(|l| l.action) {
                        let new_tab = ui.input(|i| i.modifiers.command);
                        cmds.extend(link_command(&t, &self.note, new_tab));
                    }
                }
                None => {}
            }
        }
        if let Some((lo, hi)) = self.sel.map(|s| s.ordered()) {
            let col = ui.visuals().selection.bg_fill.gamma_multiply(0.4);
            for (k, (pos, tb)) in self.boxes.iter().enumerate() {
                if let Some(rg) = seg_range(lo, hi, 0, k) {
                    for (_, rc) in sel_rects(&tb.galley, &rg) {
                        let rc = rc.translate(pos.to_vec2());
                        ui.painter().rect_filled(
                            Rect::from_min_max(to_screen(rc.min), to_screen(rc.max)),
                            0.0,
                            col,
                        );
                    }
                }
            }
        }
        if ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)))
            && self.sel.is_some_and(|s| s.anchor != s.cursor)
        {
            ui.ctx().copy_text(self.selected());
        }
        let hot = self
            .boxes
            .iter()
            .map(|(p, tb)| {
                Rect::from_min_max(to_screen(*p), to_screen(*p + tb.galley.size())).expand(2.0)
            })
            .collect();
        if let Some(hp) = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|p| r.contains(*p) && bg.hovered() && !panning)
        {
            if let Some(tip) = spot(hp).and_then(|k| spot_tip(&spots[k])) {
                egui::Tooltip::for_widget(bg).at_pointer().show(|ui| {
                    crate::theme::tip_label(ui, tip);
                });
            }
            if spot(hp).is_some_and(|k| spots[k].link.is_some()) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            } else if let Some(k) = link_at(hp).or_else(|| over(hp)) {
                let linked = !self.boxes[k].1.links.is_empty();
                ui.ctx().set_cursor_icon(if linked {
                    egui::CursorIcon::PointingHand
                } else {
                    egui::CursorIcon::Text
                });
                if let Some(l) = self.boxes[k].1.links.first().filter(|_| linked) {
                    let tip = l.tip.clone();
                    egui::Tooltip::for_widget(bg).at_pointer().show(|ui| {
                        crate::theme::tip_label(ui, tip);
                    });
                }
            }
        }
        self.hot = hot;
    }

    fn paint_bar(&mut self, ui: &Ui, area: Rect, cmds: &mut Vec<Command>) {
        const LINE: f32 = 22.0;
        let bar = if self.bar.is_some() { 34.0 } else { 0.0 };
        let h = bar + LINE * self.missing.len() as f32;
        if h == 0.0 {
            return;
        }
        let w = (area.width() - 32.0).clamp(80.0, 420.0);
        let r = Rect::from_min_size(
            Pos2::new(area.center().x - w / 2.0, area.max.y - h - 12.0),
            vec2(w, h),
        );
        let v = ui.visuals();
        let id = ui.scope_id().with(("diagram-viewer-bar", self.slot));
        ui.interact(r.expand(6.0), id, Sense::CLICK | Sense::DRAG);
        ui.painter()
            .rect_filled(r.expand(6.0), 6.0, v.window_fill.gamma_multiply(0.92));
        for (k, (url, look)) in self.missing.iter().enumerate() {
            let at = r.min + vec2(0.0, LINE * k as f32);
            let row = Rect::from_min_size(at, vec2(w, LINE));
            cmds.extend(remote::line(ui, row, id.with(k), (look, url), &self.note));
        }
        let Some(state) = &self.bar else { return };
        let look = play::Look {
            text: v.text_color(),
            fill: v.weak_text_color(),
        };
        let row = r.with_min_y(r.max.y - bar);
        let act = play::bar(ui, row, state, id, &look, &mut Vec::new());
        self.asks.extend(act.map(Ask::Act));
    }

    fn feed(&mut self, images: &mut ImageCache, surface: usize, px: f32, ctx: &Context) {
        let (slot, path) = (self.slot, self.path.clone());
        for a in std::mem::take(&mut self.asks) {
            match a {
                Ask::Act(a) => {
                    if let Some(b) = &self.bar {
                        images.act(slot, b, a);
                    }
                }
                Ask::Follow(b, portal) => {
                    images.follow((slot, surface), &path, &b, portal, ctx);
                }
            }
            ctx.request_repaint();
        }
        let base = images.tiles(&path);
        self.tex = images.play((slot, surface), &path, base, px, ctx);
        if !images.plays.known(slot) && px > 0.0 {
            let sharp = images.zoom_texture(&path, px, surface - 1);
            self.tex = sharp.or(self.tex.take());
        }
        let unit = Rect::from_min_size(Pos2::ZERO, Vec2::splat(1.0));
        self.zoom = images.zoom_poses((slot, surface), &path, unit, ctx);
        self.bar = images.bar(slot, &path);
        self.missing = images.missing(slot, &self.note);
        let texts = images.slot_texts(slot, &path);
        let same = match (&texts, &self.texts) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        if !same {
            self.sel = None;
            self.boxes.clear();
            self.shapes.clear();
        }
        self.texts = texts;
    }

    fn pan_pred(&self) -> impl Fn(Pos2) -> bool + use<> {
        let (hot, latched) = (self.hot.clone(), self.press_on_text);
        move |p| latched.map_or_else(|| !hot.iter().any(|h| h.contains(p)), |t| !t)
    }

    fn size(&self, images: &ImageCache) -> Vec2 {
        images
            .dims(&self.path)
            .map_or(vec2(120.0, 40.0), |[w, h]| vec2(w as f32, h as f32))
    }

    pub fn show_fullscreen(
        &mut self,
        ctx: &Context,
        images: &mut ImageCache,
        cmds: &mut Vec<Command>,
    ) -> bool {
        if !self.sync(images) {
            return true;
        }
        let size = self.size(images);
        let pan = self.pan_pred();
        let mut view = self.view;
        let id = Id::NULL.with("md-diagram-viewer");
        let close = viewer::show_with(ctx, id, &mut view, size, 3.0, &pan, |ui, r, bg, _| {
            let px = r.width() * ui.ctx().pixels_per_point();
            self.feed(images, 1, px, ui.ctx());
            self.paint(ui, r, bg, size, cmds);
        });
        self.view = view;
        close
    }

    pub fn show_window(
        w: &Shared<DiagramView>,
        ctx: &Context,
        config_gen: u64,
        images: &mut ImageCache,
        cmds: &mut Vec<Command>,
    ) -> bool {
        let spec = AuxSpec {
            id: WINDOW,
            title: tr("Diagram"),
            default_size: vec2(900.0, 650.0),
            min_size: vec2(320.0, 240.0),
        };
        let sig = {
            let mut g = w.lock();
            let d = &mut g.item;
            if !d.sync(images) {
                return true;
            }
            d.shown = d.size(images);
            d.feed(images, 2, d.want_px, ctx);
            d.hidden = play::hidden(window(ctx), ctx);
            let ids: Vec<_> = d
                .tex
                .iter()
                .flat_map(|t| &t.parts)
                .map(|(_, h)| h.id())
                .collect();
            let texts = d.texts.as_ref().map(|t| Arc::as_ptr(t) as usize);
            std::hash::BuildHasher::hash_one(
                &rustc_hash::FxBuildHasher,
                (
                    config_gen,
                    &d.path,
                    ids,
                    texts,
                    d.shown.x.to_bits(),
                    d.shown.y.to_bits(),
                    images.plays.frames(d.slot, 2),
                    d.zoom
                        .as_ref()
                        .map(|z| z.2.map(|(r, a)| (r.min.x.to_bits(), a.to_bits()))),
                    d.bar.as_ref().map(play::BarState::stamp),
                    &d.missing,
                ),
            )
        };
        viewer::show_deferred(ctx, &spec, w, sig, cmds, DiagramView::draw)
    }

    fn draw(ui: &mut Ui, d: &mut DiagramView, cmds: &mut Vec<Command>) -> bool {
        let (size, pan) = (d.shown, d.pan_pred());
        let mut view = d.view;
        let mut px = d.want_px;
        viewer::body(ui, &mut view, size, 3.0, &pan, |ui, r, bg| {
            px = r.width() * ui.ctx().pixels_per_point();
            d.paint(ui, r, bg, size, cmds);
        });
        d.view = view;
        let back = std::mem::take(&mut d.hidden);
        px != std::mem::replace(&mut d.want_px, px) || !d.asks.is_empty() || back
    }
}

fn link_command(t: &LinkTarget, note: &std::path::Path, new_tab: bool) -> Option<Command> {
    match t {
        LinkTarget::Wiki {
            note: n, heading, ..
        } => Some(Command::OpenLink {
            note: n.clone(),
            heading: heading.clone(),
            from: Some(note.to_path_buf()),
            new_tab,
        }),
        LinkTarget::Url(u) => match u.strip_prefix('#') {
            Some(h) => {
                let stem = note
                    .file_stem()
                    .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
                Some(Command::OpenLink {
                    note: stem,
                    heading: Some(super::percent_decode(h)),
                    from: Some(note.to_path_buf()),
                    new_tab,
                })
            }
            None => super::url_command(note, u, new_tab),
        },
        _ => None,
    }
}

fn token_at(line: &str, name: &str, from: usize) -> Option<usize> {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    line.get(from..)?
        .match_indices(name)
        .map(|(o, _)| from + o)
        .find(|&o| {
            !line[..o].chars().next_back().is_some_and(word)
                && !line[o + name.len()..].chars().next().is_some_and(word)
        })
}

fn before_label(line: &str) -> &str {
    let b = line.as_bytes();
    let single =
        |i: &usize| b[*i] == b':' && b.get(i + 1) != Some(&b':') && (*i == 0 || b[i - 1] != b':');
    (0..b.len()).find(single).map_or(line, |i| &line[..i])
}

fn is_message(arrow: &str) -> bool {
    let a = arrow.trim();
    a.contains('-')
        && a.starts_with(['-', '<', '(', '/', '\\', '|'])
        && a.chars().all(|c| "-<>()|/\\x+ ".contains(c))
        && a.match_indices('x').all(|(i, _)| a[..i].ends_with('-'))
}

fn without_labels(line: &str) -> Cow<'_, str> {
    let mut out = String::with_capacity(line.len());
    let (mut depth, mut pipe) = (0usize, false);
    for c in line.chars() {
        match c {
            '|' if depth == 0 => pipe = !pipe,
            '[' | '(' | '{' if !pipe => depth += 1,
            ']' | ')' | '}' if !pipe => depth = depth.saturating_sub(1),
            _ if pipe || depth > 0 => {
                out.extend(std::iter::repeat_n(' ', c.len_utf8()));
                continue;
            }
            _ => {}
        }
        out.push(c);
    }
    if pipe || depth > 0 {
        return line.into();
    }
    without_arrow_text(&out).into()
}

fn without_arrow_text(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    loop {
        let open = ["--", "==", "-."].map(|o| rest.find(o).map(|i| (i, o)));
        let Some((i, open)) = open.into_iter().flatten().min() else {
            break;
        };
        let (head, tail) = rest.split_at(i + 2);
        let (close, link): (_, &[char]) = match open {
            "-." => (".-", &['-', '.']),
            _ => (open, &['-', '=', '>', 'x', 'o']),
        };
        let text = match tail.find(close) {
            _ if tail.starts_with(link) => 0,
            Some(n) => n,
            None => break,
        };
        let arrow = tail[text..].trim_start_matches(['-', '=', '.', '>']);
        out.push_str(head);
        out.extend(std::iter::repeat_n(' ', text));
        out.push_str(&tail[text..tail.len() - arrow.len()]);
        rest = arrow;
    }
    out + rest
}

pub fn edge_lines<'a>(
    src: &str,
    edges: impl Iterator<Item = (&'a str, &'a str)>,
) -> Vec<Option<(u32, std::ops::Range<usize>)>> {
    let lines: Vec<&str> = src
        .lines()
        .map(|l| l.split("%%").next().unwrap_or(""))
        .collect();
    let kind = |k: &[&str]| {
        lines
            .iter()
            .any(|l| k.iter().any(|k| l.trim_start().starts_with(k)))
    };
    let (flow, sequence) = (
        kind(&["flowchart", "graph", "swimlane", "architecture"]),
        kind(&["sequenceDiagram"]),
    );
    let masked: Vec<Cow<str>> = match flow {
        true => lines.iter().map(|l| without_labels(l)).collect(),
        false => Vec::new(),
    };
    let mut used: Vec<(usize, &str, &str)> = Vec::new();
    edges
        .map(|(from, to)| {
            let hit = (0..lines.len()).find_map(|n| {
                let l = lines[n];
                if used.contains(&(n, from, to)) {
                    return None;
                }
                let l = if flow { &masked[n] } else { before_label(l) };
                if sequence {
                    let (start, l) = (l.len() - l.trim_start().len(), l.trim());
                    return is_message(l.strip_prefix(from)?.strip_suffix(to)?)
                        .then_some((n, start..start + l.len()));
                }
                let a = token_at(l, from, 0)?;
                let b = token_at(l, to, a + from.len())?;
                let mid = &l[a + from.len()..b];
                let arrow = ["--", "==", "-.", "~~", "->"]
                    .iter()
                    .any(|t| mid.contains(t));
                (arrow || !flow && mid.contains("..")).then_some((n, a..b + to.len()))
            });
            if let Some((n, _)) = &hit {
                used.push((*n, from, to));
            }
            hit.map(|(n, r)| (n as u32, r))
        })
        .collect()
}

pub fn on_path(points: &[Pos2], p: Pos2) -> Option<(f32, Pos2)> {
    let mut gone = 0.0;
    let near = points.windows(2).map(|w| {
        let (a, ab) = (w[0], w[1] - w[0]);
        let t = ((p - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
        gone += ab.length();
        (gone - ab.length() * (1.0 - t), a + ab * t)
    });
    near.min_by(|a, b| p.distance(a.1).total_cmp(&p.distance(b.1)))
}

pub fn near_path(points: &[Pos2], p: Pos2) -> f32 {
    on_path(points, p).map_or(f32::INFINITY, |n| p.distance(n.1))
}

pub fn path_at(points: &[Pos2], mut left: f32) -> Option<Pos2> {
    for w in points.windows(2) {
        let d = w[0].distance(w[1]);
        if d >= left && d > 0.0 {
            return Some(w[0] + (w[1] - w[0]) * (left / d));
        }
        left -= d;
    }
    points.last().copied()
}

pub fn path_length(points: &[Pos2]) -> f32 {
    points.windows(2).map(|w| w[0].distance(w[1])).sum()
}

pub fn path_middle(points: &[Pos2]) -> Option<Pos2> {
    path_at(points, path_length(points) * 0.5)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn each_edge_maps_to_the_line_that_declares_it() {
        let src = "flowchart TD\n  A[Start] --> B\n  %% A --> C\n  B -->|yes| C & D\n  A2 --> AB\n  A --> B\n  C -.-> D\n";
        let edges = [
            ("A", "B"),
            ("B", "C"),
            ("B", "D"),
            ("A2", "AB"),
            ("A", "B"),
            ("C", "D"),
            ("X", "Y"),
        ];
        let got: Vec<_> = edge_lines(src, edges.iter().copied())
            .into_iter()
            .map(|e| e.map(|(n, _)| n))
            .collect();
        assert_eq!(
            got,
            [Some(1), Some(3), Some(3), Some(4), Some(5), Some(6), None]
        );
        let spans = edge_lines(src, edges[..3].iter().copied());
        assert_eq!(spans[0], Some((1, 2..16)));
        assert_eq!(spans[2], Some((3, 2..18)));
        let seq = "sequenceDiagram\n  A->>B: hi\n  B-)A: late\n  A->>+B: again\n";
        let edges = [("A", "B"), ("B", "A"), ("A", "B")];
        let got: Vec<_> = edge_lines(seq, edges.into_iter())
            .into_iter()
            .map(|e| e.map(|(n, _)| n))
            .collect();
        assert_eq!(got, [Some(1), Some(2), Some(3)]);
        let at = |src: &str, e: &[(&'static str, &'static str)]| -> Vec<_> {
            let v = edge_lines(src, e.iter().copied());
            v.into_iter().map(|e| e.map(|(n, _)| n)).collect()
        };
        assert_eq!(
            at(
                "sequenceDiagram\n  Alice->>Bob: ask Carol\n  Alice->>Carol: hello\n  Ax-->>B: no\n  A-xB: lost\n  A->>-B: end\n  A -->> B: x",
                &[
                    ("Alice", "Carol"),
                    ("Alice", "Bob"),
                    ("A", "B"),
                    ("A", "B"),
                    ("A", "B")
                ],
            ),
            [Some(2), Some(1), Some(4), Some(5), Some(6)]
        );
        assert_eq!(
            at(
                "flowchart TD\n  A -->|frag C ü| B\n  A --> B2[see C]\n  A --> C\n  C --> D[a :( b]\n",
                &[("A", "C"), ("A", "B"), ("A", "B2"), ("C", "D")]
            ),
            [Some(3), Some(1), Some(2), Some(4)],
            "a label that names another node"
        );
        assert_eq!(
            at(
                "graph LR\n  A -- ask C ü --> B\n  A == see C ==> D\n  A -. to C .-> E\n  A --- F -- C? --> G\n  A --> C\n  A --o H --x C\n",
                &[
                    ("A", "C"),
                    ("A", "B"),
                    ("A", "D"),
                    ("A", "E"),
                    ("A", "F"),
                    ("F", "G"),
                    ("H", "C")
                ]
            ),
            [
                Some(5),
                Some(1),
                Some(2),
                Some(3),
                Some(4),
                Some(4),
                Some(6)
            ],
            "labels written inside the arrow"
        );
        assert_eq!(
            at(
                "stateDiagram-v2\n  A:::hot --> B: then C\n  A --> C\n",
                &[("A", "C"), ("A", "B")]
            ),
            [Some(2), Some(1)]
        );
        assert_eq!(
            [
                at(
                    "architecture-beta\n  service db(database)[Database]\n  db:L -- R:server\n",
                    &[("db", "server")]
                ),
                at("swimlane-beta\n  A[x: y] --> C\n", &[("A", "C")]),
                at(
                    "classDiagram\n  A ..> B : uses\n  B .. C\n  C ..|> D\n",
                    &[("A", "B"), ("B", "C"), ("C", "D")]
                ),
                at("erDiagram\n  A }|..|{ B : x\n", &[("A", "B")]),
            ],
            [
                vec![Some(2)],
                vec![Some(1)],
                vec![Some(1), Some(2), Some(3)],
                vec![Some(1)]
            ]
        );
    }

    #[test]
    fn paths_give_their_distance_and_middle() {
        let p = [pos2(0.0, 0.0), pos2(10.0, 0.0), pos2(10.0, 30.0)];
        assert_eq!(near_path(&p, pos2(5.0, 3.0)), 3.0);
        assert_eq!(near_path(&p, pos2(14.0, 20.0)), 4.0);
        assert_eq!(path_middle(&p), Some(pos2(10.0, 10.0)));
        assert_eq!(
            on_path(&p, pos2(14.0, 20.0)),
            Some((30.0, pos2(10.0, 20.0)))
        );
        assert_eq!(path_at(&p, 5.0), Some(pos2(5.0, 0.0)));
        assert_eq!(path_at(&p, 99.0), Some(pos2(10.0, 30.0)));
        assert_eq!((on_path(&[], p[0]), path_middle(&[])), (None, None));
    }
}
