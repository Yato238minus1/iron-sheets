use super::d2_files::NoteFiles;
use super::d2_play::{Player, progress_colors};
use super::d2_render::{self, Board, Boards, Drawing, Files, View};
use super::d2_scene::too_large;
use super::d2_tree;
use super::mermaid::{DiagramText, Edge, Extras, Fail, Job, Label, Link, Rendered, Spot, fail};
use super::play::{Film, Open, Stop, Way};
use d2_rs_core::CancellationToken;
use d2_rs_layout::EngineKind;
use d2_rs_raster::SceneDocument;
use d2_rs_scene::{Matrix, Node, Primitive};
use d2_rs_target::Connection;
use egui::{Color32, ColorImage, Pos2, Rect, pos2, vec2};
use iron_sheets_app_core::i18n::{fill, tr};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_LABELS: usize = 2000;
const MAX_JSON: usize = 12 << 20;
const GLIDE_TIME: Duration = Duration::from_secs(if cfg!(test) { 600 } else { 4 });

struct Clip {
    player: Player,
    texts: Vec<Arc<DiagramText>>,
    line: Option<[Color32; 2]>,
}

impl Film for Clip {
    fn period(&self) -> u64 {
        self.player.period
    }

    fn stops(&self) -> &[Stop] {
        &self.player.stops
    }

    fn stop_at(&self, at: u64) -> usize {
        self.player.stop_at(at)
    }

    fn next_change(&self, at: u64) -> u64 {
        self.player.next_change(at)
    }

    fn open(&self, to: usize, how: Open) -> Way {
        self.player.open(to, how)
    }

    fn text(&self, stop: usize) -> Arc<DiagramText> {
        self.texts[stop.min(self.texts.len() - 1)].clone()
    }

    fn line(&self) -> Option<[Color32; 2]> {
        self.line
    }

    fn weight(&self) -> usize {
        self.player.weight()
    }

    fn paint(&self, at: u64, width: u32) -> Result<ColorImage, String> {
        picture(&self.player, at, width)
    }
}

fn picture(player: &Player, at: u64, width: u32) -> Result<ColorImage, String> {
    let f = player.paint(at, width)?;
    Ok(ColorImage::from_rgba_unmultiplied(f.size, &f.rgba))
}

struct Run {
    owner: String,
    rect: Rect,
    text: String,
    size: f32,
}

fn times(a: Matrix, b: Matrix) -> Matrix {
    Matrix {
        a: a.a * b.a + a.c * b.b,
        b: a.b * b.a + a.d * b.b,
        c: a.a * b.c + a.c * b.d,
        d: a.b * b.c + a.d * b.d,
        e: a.a * b.e + a.c * b.f + a.e,
        f: a.b * b.e + a.d * b.f + a.f,
    }
}

fn runs(node: &Node, (m, owner): (Matrix, &str), out: &mut Vec<Run>) {
    if node.opacity <= 0.0 || out.len() >= MAX_LABELS {
        return;
    }
    let m = times(m, node.transform);
    let owner = if node.id.is_empty() { owner } else { &node.id };
    if let Some(Primitive::TextRun(t)) = &node.primitive
        && t.ink.valid
        && !t.text.trim().is_empty()
    {
        let at = |x: f64, y: f64| {
            pos2(
                (m.a * x + m.c * y + m.e) as f32,
                (m.b * x + m.d * y + m.f) as f32,
            )
        };
        let (a, b) = (t.ink.min, t.ink.max);
        let corners = [at(a.x, a.y), at(b.x, a.y), at(b.x, b.y), at(a.x, b.y)];
        let rect = Rect::from_points(&corners);
        out.push(Run {
            owner: owner.to_owned(),
            rect,
            text: t.text.trim_start_matches('\u{a0}').to_owned(),
            size: (t.font.size() * (m.a * m.d - m.b * m.c).abs().sqrt()) as f32,
        });
    }
    for c in node.children.iter().flatten() {
        runs(c, (m, owner), out);
    }
}

fn joined(runs: Vec<Run>) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    for r in runs {
        if let Some(l) = out.last_mut()
            && l.owner == r.owner
            && (l.size - r.size).abs() < 0.5
            && l.rect.min.y < r.rect.max.y
            && r.rect.min.y < l.rect.max.y
        {
            let gap = r.rect.min.x - l.rect.max.x;
            if gap > -0.2 * l.size && gap < 1.5 * l.size {
                let space = l.text.ends_with(char::is_whitespace)
                    || r.text.starts_with(char::is_whitespace)
                    || gap < 0.12 * l.size;
                if !space {
                    l.text.push(' ');
                }
                l.text.push_str(&r.text);
                l.rect = l.rect.union(r.rect);
                continue;
            }
        }
        out.push(r);
    }
    out
}

pub fn board_link(l: &str) -> Option<&str> {
    match l.strip_prefix("root")? {
        "" => Some(""),
        b => b.strip_prefix('.'),
    }
}

type Names<'a> = (&'a Arc<[String]>, &'a HashSet<&'a str>);

fn link(l: &str, boards: &HashSet<&str>) -> Option<Link> {
    let l = l.trim();
    if l.is_empty() {
        return None;
    }
    if let Some(b) = board_link(l).filter(|b| boards.contains(b)) {
        return Some(Link::Board(b.to_owned()));
    }
    let plain = iron_sheets_md::embed::percent_decode(l);
    if let Some(n) = plain.strip_prefix("[[").and_then(|n| n.strip_suffix("]]")) {
        let t = iron_sheets_core::links::parse_wikilink(n);
        return Some(Link::Note(t.note.into(), t.heading.map(Into::into)));
    }
    super::mermaid_render::safe_url(l).then(|| Link::Url(l.to_owned()))
}

pub(super) fn text(
    board: &Board,
    (names, known): Names<'_>,
    (doc, origin): (&SceneDocument, [f64; 2]),
    (size, k): ([f32; 2], f32),
    center: bool,
) -> DiagramText {
    let shift = vec2(
        (origin[0] - doc.view_box.x) as f32,
        (origin[1] - doc.view_box.y) as f32,
    );
    let place = |p: Pos2| ((p + shift).to_vec2() * k).to_pos2();
    let place_rect = |r: Rect| Rect::from_min_max(place(r.min), place(r.max));
    let mut found = Vec::new();
    if let Some(root) = &doc.root {
        runs(root, (Matrix::identity(), ""), &mut found);
    }
    let line = |id: &str| {
        let tagged = || board.origins.get(id.rsplit_once(':')?.0);
        board.origins.get(id).or_else(tagged).map(|o| o.line)
    };
    let mut spots: Vec<(Spot, &str)> = Vec::new();
    let mut edges = Vec::new();
    for s in board.diagram.shapes() {
        let min = pos2(s.pos.x as f32, s.pos.y as f32);
        spots.push((
            Spot {
                rect: place_rect(Rect::from_min_size(
                    min,
                    vec2(s.width as f32, s.height as f32),
                )),
                route: Vec::new(),
                tip: s.tooltip.clone(),
                link: link(&s.link, known),
                line: line(&s.id),
            },
            &s.id,
        ));
    }
    for c in board.diagram.connections() {
        let route: Vec<Pos2> = route(c).into_iter().map(place).collect();
        spots.push((
            Spot {
                rect: Rect::from_points(&route),
                route: route.clone(),
                tip: c.tooltip.clone(),
                link: link(&c.link, known),
                line: line(&c.id),
            },
            &c.id,
        ));
        edges.push(Edge {
            from: c.src.clone(),
            to: c.dst.clone(),
            points: route,
            at: board.origins.get(&c.id).map(|o| (o.line, o.span.clone())),
        });
    }
    let mut labels: Vec<Label> = joined(found)
        .into_iter()
        .map(|r| {
            let rect = place_rect(r.rect);
            let spot = spots.iter().find(|(_, id)| *id == r.owner).or_else(|| {
                spots
                    .iter()
                    .filter(|(s, _)| s.route.is_empty() && s.rect.contains(rect.center()))
                    .min_by(|a, b| a.0.rect.area().total_cmp(&b.0.rect.area()))
            });
            Label {
                rect,
                text: r.text,
                size: r.size * k,
                link: None,
                shape: None,
                node: None,
                edge: None,
                line: spot.and_then(|(s, _)| s.line),
            }
        })
        .collect();
    super::mermaid_render::in_reading_order(&mut labels);
    DiagramText {
        size: size.map(|v| v * k),
        labels,
        edges,
        spots: spots.into_iter().map(|(s, _)| s).collect(),
        boards: names.clone(),
        notes: Vec::new(),
        note: None,
        center,
    }
}

pub fn route(c: &Connection) -> Vec<Pos2> {
    let points = c.route.iter().flatten().flatten();
    let points = points.map(|p| pos2(p.x as f32, p.y as f32)).collect();
    flattened(points, c.is_curve)
}

pub fn flattened(p: Vec<Pos2>, curve: bool) -> Vec<Pos2> {
    if !curve || p.len() < 4 {
        return p;
    }
    let mut out = vec![p[0]];
    for c in p[1..].as_chunks::<3>().0 {
        let from = out[out.len() - 1];
        let b = egui::epaint::CubicBezierShape::from_points_stroke(
            [from, c[0], c[1], c[2]],
            false,
            Color32::TRANSPARENT,
            egui::Stroke::NONE,
        );
        out.extend((1..=8).map(|i| b.sample(i as f32 / 8.0)));
    }
    out
}

type Shot = (Drawing, Player);

fn shoot(
    source: &str,
    view: View<'_>,
    files: &Arc<dyn Files>,
    cancel: &CancellationToken,
) -> Result<Shot, String> {
    let d = d2_render::compile(source, view, files, cancel)?;
    let mut player = Player::new(&d, cancel)?;
    player.run_on();
    Ok((d, player))
}

pub fn film(
    source: &str,
    view: View<'_>,
    files: &Arc<dyn Files>,
    (cancel, tour): (&CancellationToken, &CancellationToken),
) -> Result<(Shot, Option<String>), String> {
    let slow = || tr("drawing it takes too long").to_owned();
    let why = |e: String| tour.error().map_or(e, |_| slow());
    let began = Instant::now();
    let holds = View {
        poses: Some(0),
        ..view
    };
    let shot = match shoot(source, holds, files, tour) {
        Ok(shot) => shot,
        Err(e) if view.boards == Boards::One => return Err(e),
        Err(e) => {
            let still = View {
                boards: Boards::One,
                ..view
            };
            let shot = shoot(source, still, files, cancel)?;
            let note = tr("Only one board is shown, without the animation: {error}");
            return Ok((shot, Some(fill(note, &[("error", &why(e))]))));
        }
    };
    let (d, player) = &shot;
    let glide = d.tour.as_ref().filter(|t| d.playing && t.transition_ms > 0);
    let Some(all) = glide.map(|t| d2_tree::all_poses(t.transition_ms) as usize) else {
        return Ok((shot, None));
    };
    let in_time = match d.engine {
        EngineKind::Tala => (GLIDE_TIME.as_nanos() / began.elapsed().as_nanos().max(1)) as usize,
        _ => all,
    };
    let room = player.room().min(MAX_JSON / d.bytes.max(1));
    let glides = |poses| View {
        poses: Some(poses),
        known: Some(&d.pictures),
        ..view
    };
    let better = match all.min(in_time).min(room) {
        0 if in_time == 0 => Err(slow()),
        0 => Err(too_large()),
        n => shoot(source, glides(n as u32), files, tour),
    };
    Ok(match better {
        Ok(shot) => (shot, None),
        Err(e) => {
            let note = tr("The boards change without a transition: {error}");
            (shot, Some(fill(note, &[("error", &why(e))])))
        }
    })
}

pub fn render(
    job: &Job,
    cancel: (&CancellationToken, &CancellationToken),
    scale: impl Fn([f32; 2]) -> f32,
) -> Result<Rendered, Fail> {
    let files = Arc::new(NoteFiles::new(&job.context));
    let program = job.context.program.as_ref();
    if let Some(p) = program.filter(|p| p.always) {
        return super::d2_own::render(p, job, cancel.0, scale).map_err(fail);
    }
    let broken = || {
        let new = iron_sheets_app_core::d2::prepare(&job.source);
        new.is_ok_and(|r| {
            let parsed = d2_rs_language::parse("", r.text.as_bytes(), None);
            parsed.error.is_some()
        })
    };
    let program = |_: &String| program.filter(|_| cancel.0.error().is_none() && !broken());
    draw(job, &files, cancel, &scale).or_else(|msg| match program(&msg) {
        Some(p) => super::d2_own::render(p, job, cancel.0, scale).map_err(|e| {
            fail(if super::d2_own::refused(&job.source) {
                e
            } else {
                msg
            })
        }),
        None => Err(Fail {
            files: files.used(),
            ..fail(super::d2_own::offered(&job.source, msg))
        }),
    })
}

fn draw(
    job: &Job,
    files: &Arc<NoteFiles>,
    cancel: (&CancellationToken, &CancellationToken),
    scale: impl Fn([f32; 2]) -> f32,
) -> Result<Rendered, String> {
    let shared: Arc<dyn Files> = files.clone();
    let cx = &job.context;
    let view = View {
        board: &job.board,
        dark: job.dark,
        moving: cx.motion,
        boards: match (cx.motion, cx.play) {
            (false, _) => Boards::One,
            (true, false) => Boards::Auto,
            (true, true) => Boards::All,
        },
        defaults: cx.defaults,
        ..View::default()
    };
    let ((d, player), slower) = film(&job.source, view, &shared, cancel)?;
    let notes: Vec<String> = d.missing.iter().cloned().chain(slower).collect();
    let note = (!notes.is_empty()).then(|| notes.join(" "));
    let zoom_ms = d.tour.as_ref().map_or(0, |t| t.transition_ms);
    let extras = |film| Extras {
        film,
        files: files.used(),
        remote: files.remote(),
        zoom_ms,
    };
    let k = d.scale.filter(|s| *s > 0.0 && s.is_finite()).unwrap_or(1.0) as f32;
    let size = player.size().map(|v| v as f32);
    let shown = size.map(|v| v * k);
    let main = d.names.first().map(|_| String::new());
    let names: Arc<[String]> = main.into_iter().chain(d.names.iter().cloned()).collect();
    let known = names.iter().map(String::as_str).collect();
    let drawn = d.boards.iter().filter(|b| b.drawn);
    let mut texts = Vec::with_capacity(player.stops.len());
    for (i, b) in drawn.enumerate() {
        let t = player.with_board(i, |doc, at| {
            text(b, (&names, &known), (doc, at), (size, k), d.center)
        });
        texts.push(Arc::new(DiagramText {
            note: note.clone(),
            ..t.unwrap_or_default()
        }));
    }
    if texts.is_empty() {
        return Err(tr("there is nothing to draw").into());
    }
    let start = player
        .stops
        .iter()
        .position(|s| s.path == job.board)
        .unwrap_or(0);
    let width = (shown[0] * scale(shown)).ceil().max(1.0) as u32;
    let image = picture(&player, player.stops[start].arrive, width)?;
    let first = texts[start.min(texts.len() - 1)].clone();
    let line = d.tour.as_ref().filter(|t| t.progress).map(|t| {
        progress_colors(player.footer(), t.progress_color.as_deref())
            .map(|c| Color32::from_rgb(c[0], c[1], c[2]))
    });
    let film = (cx.motion && player.moves()).then(|| {
        Arc::new(Clip {
            player,
            texts,
            line,
        }) as Arc<dyn Film>
    });
    Ok(Rendered {
        dims: shown.map(|v| v.ceil() as u32),
        image,
        text: first,
        extras: extras(film),
    })
}

#[cfg(test)]
#[path = "d2_picture_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "d2_hostile_tests.rs"]
mod hostile;

#[cfg(test)]
#[path = "d2_motion_tests.rs"]
mod motion;

#[cfg(test)]
#[path = "d2_moving_tests.rs"]
mod moving;

#[cfg(test)]
#[path = "d2_spots_tests.rs"]
mod spots;

#[cfg(test)]
#[path = "d2_large_tests.rs"]
mod large;

#[cfg(test)]
#[path = "d2_way_tests.rs"]
mod way;
