use super::images::ImageCache;
use super::layout::{LinkAction, LinkSpan, TextBox, layout_job};
use super::mermaid::{DiagramText, Flow, Label, Link, Motion};
use super::select::{Pos, Sel, seg_range, sel_rects, slice_text, word_range};
use crate::aux_window::AuxSpec;
use crate::command::Command;
use crate::tiles::Tiled;
use crate::viewer::{self, Shared, View};
use egui::text::{LayoutJob, TextFormat};
use egui::{
    Color32, Context, FontId, Id, PointerButton, Pos2, Rect, Response, TextureHandle, Ui, Vec2,
    vec2,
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
    let links = l.link.iter().map(|k| {
        let (action, tip) = match k {
            Link::Url(u) => (LinkAction::Target(LinkTarget::Url(u.clone())), u.clone()),
            Link::Note(n) => (
                LinkAction::Target(LinkTarget::Wiki {
                    note: n.clone(),
                    heading: None,
                    block: None,
                }),
                n.clone(),
            ),
        };
        LinkSpan {
            chars: 0..l.text.chars().count(),
            action,
            tip,
        }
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
    texts: Option<Arc<DiagramText>>,
    shown: Vec2,
    want_px: f32,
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
            texts: None,
            shown: Vec2::ZERO,
            want_px: 0.0,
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
        match &self.tex {
            Some(t) => {
                t.paint(ui.painter(), r);
                if let Some(d) = &self.texts {
                    paint_flows(ui.painter(), r, d);
                }
            }
            None => {
                ui.painter().text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    tr("Loading..."),
                    FontId::proportional(16.0),
                    Color32::WHITE,
                );
            }
        }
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
            if let Some(k) = link_at(hp).or_else(|| over(hp)) {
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
            let base = images.tiles(&self.path);
            self.tex = images.zoom_texture(&self.path, px, 0).or(base);
            self.texts = images.texts(&self.path);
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
            id: "mermaid-diagram",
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
            let base = images.tiles(&d.path);
            d.tex = images.zoom_texture(&d.path, d.want_px, 1).or(base);
            d.texts = images.texts(&d.path);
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
        px != std::mem::replace(&mut d.want_px, px)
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

pub fn near_path(points: &[Pos2], p: Pos2) -> f32 {
    points
        .windows(2)
        .map(|w| {
            let (a, b) = (w[0], w[1]);
            let ab = b - a;
            let t = ((p - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
            p.distance(a + ab * t)
        })
        .fold(f32::INFINITY, f32::min)
}

pub fn path_middle(points: &[Pos2]) -> Option<Pos2> {
    path_at(points, 0.5)
}

fn path_at(points: &[Pos2], frac: f32) -> Option<Pos2> {
    let total: f32 = points.windows(2).map(|w| w[0].distance(w[1])).sum();
    let mut left = total * frac;
    for w in points.windows(2) {
        let d = w[0].distance(w[1]);
        if d >= left && d > 0.0 {
            return Some(w[0] + (w[1] - w[0]) * (left / d));
        }
        left -= d;
    }
    points.first().copied()
}

pub fn dashes(points: &[Pos2], dash: f32, gap: f32, phase: f32) -> Vec<Vec<Pos2>> {
    let period = dash + gap;
    let mut cum = vec![0.0f32];
    for w in points.windows(2) {
        cum.push(cum[cum.len() - 1] + w[0].distance(w[1]));
    }
    let total = cum[cum.len() - 1];
    if points.len() < 2 || dash <= 0.0 || gap <= 0.0 || total / period > 5000.0 {
        return vec![points.to_vec()];
    }
    let at = |s: f32| {
        let i = cum.partition_point(|&c| c < s).clamp(1, points.len() - 1);
        let seg = cum[i] - cum[i - 1];
        let t = if seg > 0.0 {
            (s - cum[i - 1]) / seg
        } else {
            0.0
        };
        points[i - 1].lerp(points[i], t.clamp(0.0, 1.0))
    };
    let mut out = Vec::new();
    let mut a = -phase.rem_euclid(period);
    while a < total {
        let (s0, s1) = (a.max(0.0), (a + dash).min(total));
        if s1 > s0 {
            let mut d = vec![at(s0)];
            d.extend(
                cum.iter()
                    .zip(points)
                    .filter(|(c, _)| **c > s0 && **c < s1)
                    .map(|(_, p)| *p),
            );
            d.push(at(s1));
            out.push(d);
        }
        a += period;
    }
    out
}

pub fn flow_dashes(f: &Flow, (min, s): (Pos2, f32), t: f64, holes: &[Rect]) -> Vec<Vec<Pos2>> {
    let pts: Vec<Pos2> = f.points.iter().map(|p| min + p.to_vec2() * s).collect();
    let (dash, gap) = (f.dash[0] * s, f.dash[1] * s);
    let phase = (f64::from(f.speed * s) * t).rem_euclid(f64::from(dash + gap).max(1e-3));
    let mut v = dashes(&pts, dash, gap, phase as f32);
    v.retain(|d| path_middle(d).is_none_or(|m| !holes.iter().any(|h| h.contains(m))));
    v
}

pub fn motion_spots(m: &Motion, t: f64) -> Vec<Pos2> {
    let (travel, period) = (f64::from(m.travel), f64::from(m.period));
    if travel <= 0.0 || period <= 0.0 {
        return vec![];
    }
    let first = t.rem_euclid(period);
    (0..64)
        .map(|k| first + f64::from(k) * period)
        .take_while(|age| *age < travel)
        .filter_map(|age| path_at(&m.route, (age / travel) as f32))
        .collect()
}

fn icon_spots(m: &Motion, now: Option<f64>, (min, s): (Pos2, f32), holes: &[Rect]) -> Vec<Pos2> {
    let mut spots = match now {
        Some(t) => motion_spots(m, t),
        None => [0.5, 0.25, 0.75, 0.0]
            .into_iter()
            .filter_map(|k| path_at(&m.route, k))
            .collect(),
    };
    spots.iter_mut().for_each(|p| *p = min + p.to_vec2() * s);
    spots.retain(|p| !holes.iter().any(|h| h.contains(*p)));
    if now.is_none() {
        spots.truncate(1);
    }
    spots
}

pub fn paint_flows(painter: &egui::Painter, r: Rect, t: &DiagramText) {
    if t.flows.is_empty() && t.motions.is_empty() {
        return;
    }
    let ctx = painter.ctx();
    let live = ctx.global_style().animation_time > 0.0;
    let now = if live { ctx.input(|i| i.time) } else { 0.0 };
    let s = r.width() / t.size[0].max(1.0);
    let holes: Vec<Rect> = t
        .labels
        .iter()
        .map(|l| {
            Rect::from_min_max(
                r.min + l.rect.min.to_vec2() * s,
                r.min + l.rect.max.to_vec2() * s,
            )
            .expand(2.0 * s)
        })
        .collect();
    for f in &t.flows {
        let stroke = egui::Stroke::new(f.width * s, f.color);
        for d in flow_dashes(f, (r.min, s), now, &holes) {
            painter.line(d, stroke);
        }
    }
    for m in &t.motions {
        for c in icon_spots(m, live.then_some(now), (r.min, s), &holes) {
            let pts = m.shape.iter().map(|q| c + q.to_vec2() * s).collect();
            painter.add(egui::Shape::convex_polygon(
                pts,
                m.color,
                egui::Stroke::NONE,
            ));
        }
    }
    if live && painter.clip_rect().intersects(r) {
        ctx.request_repaint_after(std::time::Duration::from_millis(33));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn a_forward_flow_moves_its_dashes_toward_the_last_point_and_skips_holes() {
        let f = Flow {
            points: vec![pos2(0.0, 0.0), pos2(100.0, 0.0)],
            color: Color32::WHITE,
            width: 1.0,
            dash: [4.0, 6.0],
            speed: -50.0,
        };
        let starts = |t: f64| {
            flow_dashes(&f, (Pos2::ZERO, 1.0), t, &[])
                .iter()
                .map(|d| d[0].x)
                .collect::<Vec<_>>()
        };
        assert_eq!(starts(0.0)[..2], [0.0, 10.0]);
        assert_eq!(starts(0.04)[..2], [2.0, 12.0]);
        let scaled = flow_dashes(&f, (pos2(5.0, 5.0), 2.0), 0.0, &[]);
        assert_eq!((scaled[1][0], scaled.len()), (pos2(25.0, 5.0), 10));
        let hole = Rect::from_min_max(pos2(30.0, -5.0), pos2(60.0, 5.0));
        let holed = flow_dashes(&f, (Pos2::ZERO, 1.0), 0.0, &[hole]);
        assert_eq!(holed.len(), 7);
        assert!(
            holed
                .iter()
                .all(|d| !hole.contains(path_middle(d).unwrap()))
        );
    }

    #[test]
    fn moving_icons_launch_every_period_and_vanish_at_the_end() {
        let m = Motion {
            route: vec![pos2(0.0, 0.0), pos2(40.0, 0.0), pos2(100.0, 0.0)],
            shape: vec![],
            color: Color32::WHITE,
            travel: 1.0,
            period: 0.5,
        };
        let xs = |t| motion_spots(&m, t).iter().map(|p| p.x).collect::<Vec<_>>();
        assert_eq!(xs(0.0), [0.0, 50.0]);
        assert_eq!(xs(0.25), [25.0, 75.0]);
        assert_eq!(xs(1.75), [25.0, 75.0]);
        let one = Motion {
            travel: 0.2,
            period: 0.2,
            ..m
        };
        assert_eq!(motion_spots(&one, 0.1), [pos2(50.0, 0.0)]);
        let label = |a: f32, b: f32| [Rect::from_min_max(pos2(a, -5.0), pos2(b, 5.0))];
        let at = |now, holes: &[Rect]| icon_spots(&one, now, (pos2(10.0, 0.0), 2.0), holes);
        assert_eq!(at(Some(0.1), &[]), [pos2(110.0, 0.0)]);
        assert!(
            at(Some(0.1), &label(100.0, 120.0)).is_empty(),
            "under the label"
        );
        assert_eq!(at(None, &[]), [pos2(110.0, 0.0)], "still: at the middle");
        assert_eq!(at(None, &label(100.0, 120.0)), [pos2(60.0, 0.0)]);
        let sparse = Motion {
            travel: 0.5,
            period: 2.0,
            ..one
        };
        assert!(
            motion_spots(&sparse, 1.0).is_empty(),
            "between launches nothing moves"
        );
    }

    #[test]
    fn dashes_follow_the_path_from_their_phase() {
        let line = [pos2(0.0, 0.0), pos2(20.0, 0.0)];
        let xs = |phase| {
            dashes(&line, 4.0, 6.0, phase)
                .iter()
                .map(|d| (d[0].x, d[d.len() - 1].x))
                .collect::<Vec<_>>()
        };
        assert_eq!(xs(0.0), [(0.0, 4.0), (10.0, 14.0)]);
        assert_eq!(xs(2.0), [(0.0, 2.0), (8.0, 12.0), (18.0, 20.0)]);
        assert_eq!(xs(12.0), xs(2.0));
        assert_eq!(xs(-8.0), xs(2.0));
        let corner = [pos2(0.0, 0.0), pos2(3.0, 0.0), pos2(3.0, 10.0)];
        assert_eq!(
            dashes(&corner, 5.0, 5.0, 0.0),
            [
                vec![pos2(0.0, 0.0), pos2(3.0, 0.0), pos2(3.0, 2.0)],
                vec![pos2(3.0, 7.0), pos2(3.0, 10.0)]
            ]
        );
        assert_eq!(dashes(&line, 4.0, 0.0, 1.0), [line.to_vec()]);
        assert_eq!(dashes(&line[..1], 4.0, 6.0, 0.0), [line[..1].to_vec()]);
    }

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
    }
}
