#![doc = "SPDX-License-Identifier: MPL-2.0"]
#![doc = "Timeline, viewports and camera ported from d2-rs 0.1.14, src/video_display.rs."]

use super::d2_layers::{self, Bitmaps};
use super::d2_render::{Board, Drawing, PRESSED_INTERVAL_MS};
use super::d2_scene::{Assets, Builder, Scene, too_large};
use super::d2_slide::{end_labels, slides};
use super::d2_ways::ways;
use super::play::{Open, Stop, Way};
use d2_rs_core::CancellationToken;
use d2_rs_export::raster_camera::{
    Geometry, Placement as CameraPlacement, paint_layer, project_portal,
};
use d2_rs_export::{AnimationViewports, VideoSceneBuilder};
use d2_rs_raster::{FrameOptions, NrgbaImage, SceneDocument};
use d2_rs_render::playback_icons;
use d2_rs_render::target::TargetDiagram;
use d2_rs_render::target::playback::PlaybackFrame;
use d2_rs_render::{VideoCameraPose, VideoLayerRoute};
use egui::vec2;
use iron_sheets_app_core::i18n::tr;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::ops::Range;

const NS_PER_MS: u64 = 1_000_000;
const FOREVER: u64 = i64::MAX as u64;
const AGES: u64 = 1 << 50;
const MAX_SCENES: usize = 6000;
const ROOMY: usize = 128 << 20;
const KEPT_PIXELS: usize = 2 << 20;
const REST: VideoCameraPose = VideoCameraPose {
    scale: 1.0,
    dx: 0.0,
    dy: 0.0,
    opacity: 1.0,
    blur: 0.0,
};

type Tracks = HashMap<String, d2_rs_render::ShapeTranslation>;

struct Segment {
    source: usize,
    scene: usize,
    start: u64,
    end: u64,
    elapsed: u64,
    moving_until: u64,
    group: Option<usize>,
    owner: usize,
    route: Option<(VideoLayerRoute, u64)>,
    tracks: Option<Tracks>,
}

impl Segment {
    fn like(&self, owner: usize) -> Self {
        Self {
            route: None,
            tracks: None,
            owner,
            ..*self
        }
    }
}

#[derive(Clone, Copy)]
struct Place {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    group: [f64; 2],
}

type Base = ((usize, [u32; 2]), Vec<u8>);

struct Film {
    scenes: Vec<Scene>,
    assets: Assets,
    bitmaps: Bitmaps,
    base: Option<Base>,
}

pub struct Player {
    film: Mutex<Film>,
    asset_bytes: usize,
    node_bytes: usize,
    base_bytes: usize,
    segments: Vec<Segment>,
    places: Vec<Place>,
    content: [f64; 2],
    movement_ms: i64,
    tour: usize,
    sequence: Vec<usize>,
    links: HashMap<(usize, usize), Option<Range<u64>>>,
    holds: HashMap<usize, Range<u64>>,
    stays: Vec<Range<u64>>,
    pub period: u64,
    pub stops: Vec<Stop>,
}

pub struct Frame {
    pub size: [usize; 2],
    pub rgba: Vec<u8>,
}

#[derive(Clone, Copy)]
struct Leg {
    from: usize,
    to: usize,
    inward: bool,
    portal: (i64, i64, i64, i64),
    progress: f64,
    route_progress: f64,
    index: usize,
}

fn ns(ms: i64) -> u64 {
    u64::try_from(ms).unwrap_or(0).saturating_mul(NS_PER_MS)
}

fn walk<'a>(board: &'a TargetDiagram, interval_ms: i64, out: &mut Vec<(PlaybackFrame<'a>, u64)>) {
    if !board.is_folder_only() {
        out.extend(
            board
                .indexed_playback_frames(interval_ms)
                .map(|(i, f)| (f, board.tween_start_fraction_ns(i))),
        );
    }
    for child in board.layers().chain(board.scenarios()).chain(board.steps()) {
        walk(child, interval_ms, out);
    }
}

fn plan(
    root: &TargetDiagram,
    poses: &[(PlaybackFrame<'_>, u64)],
    movement_ms: i64,
) -> Vec<Segment> {
    let frames: Vec<PlaybackFrame<'_>> = poses.iter().map(|p| p.0).collect();
    let mut departures = if movement_ms > 0 {
        d2_rs_render::video_layer_departures(root, &frames, &[])
    } else {
        Vec::new()
    };
    departures.resize_with(frames.len(), || None);
    if movement_ms > 0
        && let Some(last) = departures.last_mut()
        && last.is_none()
    {
        *last = d2_rs_render::video_layer_return_route(root, &frames, &[]);
    }
    let viewports = AnimationViewports::new(root, movement_ms > 0);
    let mut segments: Vec<Segment> = Vec::with_capacity(frames.len());
    let (mut now, mut owner, mut first_tween) = (0, 0, 0);
    for (source, ((frame, offset), route)) in poses.iter().zip(departures).enumerate() {
        let route = route
            .map(|r| (ns(r.duration_ms(movement_ms)), r))
            .filter(|(d, _)| *d > 0)
            .map(|(d, r)| (r, d));
        let length = ns(frame.duration_ms).max(route.as_ref().map_or(0, |r| r.1));
        if !frame.tween_sample {
            if segments.len() > first_tween
                && viewports.group(frame.diagram).is_some()
                && let Some(tracks) = frame.diagram.translation_tracks()
            {
                let incoming = &mut segments[first_tween];
                incoming.end = now;
                incoming.moving_until = now.saturating_sub(incoming.start);
                incoming.tracks = Some(tracks);
                segments.truncate(first_tween + 1);
            }
            first_tween = segments.len() + 1;
        }
        let mut segment = Segment {
            source,
            scene: 0,
            start: now,
            end: now.saturating_add(length),
            elapsed: ns(frame.elapsed_ms) + offset,
            moving_until: 0,
            group: viewports.group(frame.diagram),
            owner,
            route,
            tracks: None,
        };
        now = segment.end;
        if !frame.tween_sample {
            owner += 1;
        } else if *offset != 0
            && let Some(previous) = segments.last_mut()
        {
            segment.start = segment.start.saturating_add(*offset);
            previous.end = segment.start;
        }
        segments.push(segment);
    }
    segments
}

fn put_beside(boards: &[Board], segments: &mut [Segment]) {
    let drawn: Vec<&Board> = boards.iter().filter(|b| b.drawn).collect();
    for (owner, b) in drawn.iter().enumerate() {
        let before = drawn
            .iter()
            .position(|d| Some(&d.path) == b.beside.as_ref());
        let Some(before) = before else { continue };
        let known = segments.iter().filter(|s| s.owner == before);
        let known = known.filter_map(|s| s.group).next();
        let new = segments.iter().filter_map(|s| s.group).max();
        let group = known.unwrap_or(new.map_or(0, |g| g + 1));
        let own = segments.iter().filter(|s| s.owner == owner);
        let old = own.filter_map(|s| s.group).next();
        for s in segments.iter_mut() {
            if [before, owner].contains(&s.owner) || (old.is_some() && s.group == old) {
                s.group = Some(group);
            }
        }
    }
}

fn places(segments: &[Segment], scenes: &[Scene]) -> (Vec<Place>, [f64; 2]) {
    let mut groups: Vec<[f64; 4]> = Vec::new();
    for (s, scene) in segments.iter().zip(scenes) {
        let Some(g) = s.group else { continue };
        if groups.len() <= g {
            groups.resize(g + 1, [f64::MAX, f64::MAX, f64::MIN, f64::MIN]);
        }
        let (b, u) = (&scene.document.view_box, &mut groups[g]);
        *u = [
            u[0].min(b.x),
            u[1].min(b.y),
            u[2].max(b.x + b.width),
            u[3].max(b.y + b.height),
        ];
    }
    let places: Vec<Place> = segments
        .iter()
        .zip(scenes)
        .map(|(s, scene)| {
            let b = &scene.document.view_box;
            let u = s
                .group
                .map_or([b.x, b.y, b.x + b.width, b.y + b.height], |g| groups[g]);
            Place {
                x: b.x - u[0],
                y: b.y - u[1],
                width: b.width,
                height: b.height,
                group: [u[2] - u[0], u[3] - u[1]],
            }
        })
        .collect();
    let content = places.iter().fold([1.0f64, 1.0], |c, p| {
        [c[0].max(p.group[0]), c[1].max(p.group[1])]
    });
    (places, content)
}

impl Player {
    pub fn new(d: &Drawing, cancel: &CancellationToken) -> Result<Self, String> {
        let tour = d.tour.as_ref().filter(|_| d.playing);
        let interval = tour.map_or(PRESSED_INTERVAL_MS, |t| {
            if t.interval_ms > 0 {
                t.interval_ms
            } else {
                PRESSED_INTERVAL_MS
            }
        });
        let movement_ms = tour.map_or(0, |t| t.transition_ms);
        let mut poses = Vec::new();
        walk(&d.tree, interval, &mut poses);
        if poses.is_empty() {
            return Err(tr("there is nothing to draw").into());
        }
        if poses.len() > MAX_SCENES {
            return Err(too_large());
        }
        let mut segments = plan(&d.tree, &poses, movement_ms);
        let frames: Vec<PlaybackFrame<'_>> = poses.iter().map(|p| p.0).collect();
        let icons = playback_icons::plan_scenes(&d.tree, &frames, movement_ms);
        let mut viewports = AnimationViewports::new(&d.tree, movement_ms > 0);
        for f in &frames {
            viewports.include(f.diagram)?;
        }
        let mut builder = Builder::new(d, cancel)?;
        let mut scenes = Vec::with_capacity(segments.len());
        let single = frames.len() == 1;
        for (n, s) in segments.iter_mut().enumerate() {
            s.scene = n;
            if let Some(e) = cancel.error() {
                return Err(e.to_string());
            }
            let frame = &frames[s.source];
            let schedule = icons.get(s.source).and_then(Option::as_ref);
            let scene = builder.build(
                frame.diagram,
                viewports.world_bounds(frame.diagram),
                s.tracks.as_ref(),
                schedule,
            )?;
            if single {
                s.end = FOREVER;
            }
            if scene.animated {
                s.moving_until = u64::MAX;
            }
            s.moving_until = s
                .moving_until
                .max(ns(playback_icons::moving_until_ms(frame.diagram, schedule)));
            scenes.push(scene);
        }
        put_beside(&d.boards, &mut segments);
        let (mut places, content) = places(&segments, &scenes);
        let mut stops: Vec<Stop> = Vec::new();
        let mut paths = d.boards.iter().filter(|b| b.drawn).map(|b| b.path.clone());
        for s in &segments {
            if stops.len() <= s.owner {
                stops.push(Stop {
                    path: paths.next().unwrap_or_default(),
                    arrive: s.start,
                    end: s.end,
                });
            }
            if let Some(stop) = stops.last_mut() {
                stop.arrive = s.start;
                stop.end = s.end;
            }
        }
        let rests: Vec<usize> = (0..stops.len())
            .map(|i| segments.partition_point(|s| s.owner <= i) - 1)
            .collect();
        let sources: Vec<usize> = rests.iter().map(|i| segments[*i].source).collect();
        let ways = ways(&d.tree, &frames, &sources, &d.boards);
        let mut still = rests.clone();
        for ((_, to), _) in &ways.links {
            let (rest, frame) = (rests[*to], &frames[sources[*to]]);
            if still[*to] == rest && playback_icons::moving_until_ms(frame.diagram, None) > 0 {
                let bounds = viewports.world_bounds(frame.diagram);
                still[*to] = scenes.len();
                scenes.push(builder.build(frame.diagram, bounds, None, None)?);
                places.push(places[rest]);
            }
        }
        let mut player = Self {
            period: segments.last().map_or(1, |s| s.end).max(1),
            tour: segments.len(),
            sequence: ways.sequence,
            links: HashMap::new(),
            holds: HashMap::new(),
            stays: Vec::new(),
            asset_bytes: builder.asset_bytes,
            node_bytes: builder.node_bytes,
            base_bytes: 0,
            film: Mutex::new(Film {
                scenes,
                assets: builder.assets,
                bitmaps: builder.bitmaps,
                base: None,
            }),
            segments,
            places,
            content,
            movement_ms,
            stops,
        };
        if movement_ms > 0 {
            player.slide_labels(d);
        }
        for &i in &rests {
            let s = &player.segments[i];
            if s.route.is_some() {
                let (alone, hold) = (s.like(s.owner), ns(frames[s.source].duration_ms));
                let at = player.append(alone, hold);
                player.holds.insert(i, at);
            }
        }
        for (to, scene) in still.into_iter().enumerate() {
            let rest = &player.segments[rests[to]];
            let elapsed = rest.elapsed + player.stops[to].arrive.saturating_sub(rest.start);
            let mut stay = Segment {
                scene,
                elapsed,
                ..rest.like(to)
            };
            if scene != rests[to] {
                stay.moving_until = u64::MAX;
            }
            let at = player.append(stay, AGES);
            player.stays.push(at);
        }
        for ((from, to), route) in ways.links {
            let length = route.as_ref().map_or(0, |r| ns(r.duration_ms(movement_ms)));
            let camera = Segment {
                route: route.clone().map(|r| (r, length)),
                ..player.segments[rests[from]].like(to)
            };
            if route.is_some() {
                let at = (length > 0).then(|| player.append(camera, length));
                player.links.insert((from, to), at);
            }
        }
        let film = player.film.get_mut();
        for s in &mut film.scenes {
            s.layers = d2_layers::layers(&mut s.document, &film.bitmaps);
            let root = s.document.root.as_deref();
            s.assets.retain(|id| {
                !film.bitmaps.contains_key(id) || root.is_some_and(|r| d2_layers::shows(r, id))
            });
            if s.layers.is_some() {
                player.base_bytes = KEPT_PIXELS * 4;
            }
        }
        Ok(player)
    }

    fn append(&mut self, segment: Segment, length: u64) -> Range<u64> {
        let start = self.segments.last().map_or(0, |s| s.end);
        let end = start.saturating_add(length);
        self.segments.push(Segment {
            start,
            end,
            ..segment
        });
        start..end
    }

    pub fn open(&self, to: usize, how: Open) -> Way {
        let link = match how {
            Open::Link(from) => self.links.get(&(from, to)),
            Open::Round | Open::Stay => None,
        };
        let own = self.sequence[to];
        let boards = |from: usize| {
            let tour = self.segments[..self.tour].iter().enumerate().skip(from);
            tour.filter(move |(_, s)| self.sequence[s.owner] == own)
        };
        let run = |from: usize| -> Vec<Range<u64>> {
            let mut out: Vec<Range<u64>> = Vec::new();
            for (i, s) in boards(from) {
                let hold = self.holds.get(&i).cloned().unwrap_or(s.start..s.end);
                match out.last_mut() {
                    Some(l) if l.end == hold.start => l.end = hold.end,
                    _ => out.push(hold),
                }
            }
            out
        };
        let (mut first, mut whole) = (Vec::new(), Vec::new());
        if (link.is_some() || how == Open::Round) && boards(0).nth(1).is_some() {
            let rest = self.segments[..self.tour].partition_point(|s| s.owner <= to) - 1;
            (first, whole) = (run(rest), run(0));
            if first == whole {
                first.clear();
            }
        }
        Way::new(
            link.cloned().flatten(),
            first,
            whole,
            self.stays[to].clone(),
        )
    }

    fn slide_labels(&mut self, d: &Drawing) {
        let mut before = None;
        for (owner, board) in d.boards.iter().filter(|b| b.drawn).enumerate() {
            let from = self.segments.partition_point(|s| s.owner < owner);
            let to = self.segments.partition_point(|s| s.owner <= owner);
            if from == to {
                continue;
            }
            let origin = self.origin(to - 1);
            let scenes = &mut self.film.get_mut().scenes;
            let document = &scenes[to - 1].document;
            let at = vec2(
                (origin[0] - document.view_box.x) as f32,
                (origin[1] - document.view_box.y) as f32,
            );
            let labels = document.root.as_deref().map(end_labels).unwrap_or_default();
            let layer = board.path.rsplit('.').nth(1) == Some("layers");
            if let Some((old, old_at)) = before.replace((labels.clone(), at)).filter(|_| !layer) {
                let (start, end) = (self.segments[from].start, self.segments[to - 1].end);
                let span = ns(self.movement_ms).min(end - start);
                for slide in slides(&old, old_at - at, &labels, &board.diagram) {
                    for (s, scene) in self.segments[from..to]
                        .iter_mut()
                        .zip(&mut scenes[from..to])
                    {
                        if let Some(root) = scene.document.root.as_deref_mut() {
                            slide.play(root, i64::try_from(span).unwrap_or(i64::MAX));
                        }
                        s.moving_until = s.moving_until.max(span);
                    }
                    let leave = self.segments[to - 1]
                        .route
                        .as_ref()
                        .map_or(1, |r| r.1.max(1));
                    let stop = &mut self.stops[owner];
                    stop.arrive = stop.arrive.max((start + span).min(end - leave));
                }
            }
        }
    }

    pub fn size(&self) -> [f64; 2] {
        self.content
    }

    pub fn weight(&self) -> usize {
        self.asset_bytes + self.node_bytes + self.base_bytes
    }

    pub fn room(&self) -> usize {
        let scenes = self.film.lock().scenes.len();
        (ROOMY.saturating_sub(self.asset_bytes) / self.node_bytes.max(1))
            .min(MAX_SCENES.saturating_sub(scenes) / scenes)
    }

    pub fn stop_at(&self, at: u64) -> usize {
        self.segments[self.segment(at)].owner
    }

    pub fn moves(&self) -> bool {
        self.tour > 1 || self.segments[0].moving_until > 0
    }

    pub fn next_change(&self, at: u64) -> u64 {
        let s = &self.segments[self.segment(at)];
        let leave = s.end - s.route.as_ref().map_or(0, |r| r.1);
        let local = s.elapsed.saturating_add(at.saturating_sub(s.start));
        if at >= leave || local < s.moving_until {
            0
        } else {
            leave - at
        }
    }

    pub fn with_board<R>(
        &self,
        stop: usize,
        read: impl FnOnce(&SceneDocument, [f64; 2]) -> R,
    ) -> Option<R> {
        let tour = &self.segments[..self.tour];
        let i = tour.iter().rposition(|s| s.owner == stop)?;
        Some(read(&self.film.lock().scenes[i].document, self.origin(i)))
    }

    fn segment(&self, t: u64) -> usize {
        self.segments
            .partition_point(|s| s.end <= t)
            .min(self.segments.len() - 1)
    }

    fn origin(&self, i: usize) -> [f64; 2] {
        let p = &self.places[i];
        [
            (self.content[0] - p.group[0]) / 2.0 + p.x,
            (self.content[1] - p.group[1]) / 2.0 + p.y,
        ]
    }

    fn scene_of(&self, source: usize) -> usize {
        let found = self.segments.iter().position(|s| s.source == source);
        self.segments[found.unwrap_or(0)].scene
    }

    fn sample(&self, t: u64) -> (usize, u64, Option<Leg>) {
        let i = self.segment(t);
        let s = &self.segments[i];
        let local = s.elapsed + t.saturating_sub(s.start);
        let Some((route, length)) = &s.route else {
            return (i, local, None);
        };
        let leave = s.end - length;
        if t < leave || route.legs.is_empty() {
            return (i, local, None);
        }
        let route_progress = (t - leave) as f64 / *length as f64;
        let (n, progress) = if route.pullback {
            route.pullback_at(route_progress)
        } else {
            route.sample(self.movement_ms, (t - leave) as f64 / NS_PER_MS as f64)
        };
        let n = n.min(route.legs.len() - 1);
        let leg = route.legs[n];
        (
            i,
            if n > 0 { 0 } else { local },
            Some(Leg {
                from: self.scene_of(leg.from),
                to: self.scene_of(leg.to),
                inward: leg.inward,
                portal: (
                    leg.portal_x,
                    leg.portal_y,
                    leg.portal_width,
                    leg.portal_height,
                ),
                progress,
                route_progress,
                index: n,
            }),
        )
    }

    pub fn paint(&self, at: u64, width_px: u32) -> Result<Frame, String> {
        let scale = f64::from(width_px.max(1)) / self.content[0];
        let size = [
            width_px.max(1),
            (self.content[1] * scale).round().max(1.0) as u32,
        ];
        let (i, local, leg) = self.sample(at);
        let mut film = self.film.lock();
        match leg {
            Some(leg) => self.camera(&mut film, (i, local), &leg, scale, size),
            None => self.hold(&mut film, (self.segments[i].scene, local), scale, size),
        }
    }

    fn px(&self, i: usize, scale: f64, size: [u32; 2]) -> ([i32; 2], [u32; 2]) {
        let (p, o) = (&self.places[i], self.origin(i));
        let side = |v: f64, max: u32| ((v * scale).round() as u32).clamp(1, max);
        let wh = [side(p.width, size[0]), side(p.height, size[1])];
        let at = |v: f64, k: usize| ((v * scale).round() as i32).clamp(0, (size[k] - wh[k]) as i32);
        ([at(o[0], 0), at(o[1], 1)], wh)
    }

    fn hold(
        &self,
        film: &mut Film,
        (i, local): (usize, u64),
        scale: f64,
        size: [u32; 2],
    ) -> Result<Frame, String> {
        let (origin, wh) = self.px(i, scale, size);
        let pixels = size.map(|v| v as usize);
        if film.scenes[i].layers.is_some() {
            let time = i64::try_from(local).unwrap_or(i64::MAX);
            let key = (i, size);
            let mut rgba = match film.base.take().filter(|(k, _)| *k == key) {
                Some((_, base)) => base,
                None => {
                    let mut base = filled(pixels, film.scenes[i].matte);
                    self.below(film, i, (scale, size, REST), &mut base)?;
                    base
                }
            };
            if pixels[0] * pixels[1] <= KEPT_PIXELS {
                film.base = Some((key, rgba.clone()));
            }
            self.above(film, i, (scale, size, REST), time, &mut rgba)?;
            return Ok(Frame { size: pixels, rgba });
        }
        let scene = &mut film.scenes[i];
        scene.document.logical_width = f64::from(wh[0]);
        scene.document.logical_height = f64::from(wh[1]);
        let options = FrameOptions {
            time: i64::try_from(local).unwrap_or(i64::MAX),
            ..frame_options(wh)
        };
        let image = scene
            .lend(&mut film.assets, |doc| d2_rs_raster::render(doc, &options))
            .map_err(|e| e.to_string())?;
        let size = pixels;
        if image.width() == size[0] && image.height() == size[1] && image.stride == size[0] * 4 {
            return Ok(Frame {
                size,
                rgba: image.pix,
            });
        }
        let mut rgba = filled(size, scene.matte);
        blit(&mut rgba, size, origin, &image);
        Ok(Frame { size, rgba })
    }

    fn below(
        &self,
        film: &mut Film,
        i: usize,
        (scale, size, pose): (f64, [u32; 2], VideoCameraPose),
        canvas: &mut [u8],
    ) -> Result<(), String> {
        self.part(film, i, (scale, size, pose), (false, 0), canvas)?;
        let (at, wh) = self.px(i, scale, size);
        let view = &film.scenes[i].document.view_box;
        let [w, h] = wh.map(f64::from);
        let k = (w / view.width).min(h / view.height);
        let x = f64::from(at[0]) + (w - view.width * k) / 2.0 - view.x * k;
        let y = f64::from(at[1]) + (h - view.height * k) / 2.0 - view.y * k;
        for l in film.scenes[i].layers.iter().flat_map(|l| &l.lifted) {
            let Some(levels) = film.bitmaps.get(&l.asset) else {
                continue;
            };
            let place = [
                (x + l.at.x * k) * pose.scale + pose.dx,
                (y + l.at.y * k) * pose.scale + pose.dy,
                l.at.width * k * pose.scale,
                l.at.height * k * pose.scale,
            ];
            d2_layers::draw(canvas, size, levels, place);
        }
        Ok(())
    }

    fn above(
        &self,
        film: &mut Film,
        i: usize,
        view: (f64, [u32; 2], VideoCameraPose),
        time: i64,
        canvas: &mut [u8],
    ) -> Result<(), String> {
        self.part(film, i, view, (true, time), canvas)
    }

    fn part(
        &self,
        film: &mut Film,
        i: usize,
        (scale, size, pose): (f64, [u32; 2], VideoCameraPose),
        (above, time): (bool, i64),
        canvas: &mut [u8],
    ) -> Result<(), String> {
        let at = self.matrix(&film.scenes, i, scale, size);
        let scene = &mut film.scenes[i];
        let below = scene.layers.as_ref().map_or(0, |l| l.below);
        scene
            .lend(&mut film.assets, |doc| {
                d2_layers::part(doc, (below, above), |doc| {
                    paint_layer(canvas, size, doc, &frame_options(size), at, pose, time)
                })
            })
            .map_err(|e| e.to_string())
    }

    fn matrix(&self, scenes: &[Scene], i: usize, scale: f64, size: [u32; 2]) -> CameraPlacement {
        let (at, wh) = self.px(i, scale, size);
        Geometry::new(&scenes[i].document, wh.map(f64::from)).placement(at.map(f64::from))
    }

    fn camera(
        &self,
        film: &mut Film,
        (i, local): (usize, u64),
        leg: &Leg,
        scale: f64,
        size: [u32; 2],
    ) -> Result<Frame, String> {
        let Some((route, _)) = &self.segments[i].route else {
            return self.hold(film, (self.segments[i].scene, local), scale, size);
        };
        let scenes = &film.scenes;
        let (parent, child) = if leg.inward {
            (leg.from, leg.to)
        } else {
            (leg.to, leg.from)
        };
        let (parent_at, child_at) = (
            self.matrix(scenes, parent, scale, size),
            self.matrix(scenes, child, scale, size),
        );
        let portal = project_portal(leg.portal, parent_at);
        let canvas = (i64::from(size[0]), i64::from(size[1]));
        let neighbour = |n: Option<usize>| {
            let l = route.legs.get(n?)?;
            Some(project_portal(
                (l.portal_x, l.portal_y, l.portal_width, l.portal_height),
                self.matrix(scenes, self.scene_of(l.to), scale, size),
            ))
        };
        let (parent_pose, child_pose) = if route.pullback {
            d2_rs_render::video_pullback_poses(
                canvas,
                neighbour(leg.index.checked_sub(1)),
                portal,
                neighbour(leg.index.checked_add(1)),
                leg.progress,
            )
        } else {
            d2_rs_render::video_zoom_poses(portal, leg.inward, canvas, leg.progress)
        };
        let (from, to, mix) = if route.pullback {
            let to = (route.legs.last()).map_or(leg.to, |l| self.scene_of(l.to));
            (self.segments[i].scene, to, leg.route_progress)
        } else {
            (leg.from, leg.to, leg.progress)
        };
        let matte = blend(scenes[from].matte, scenes[to].matte, mix);
        let mut rgba = filled(size.map(|v| v as usize), matte);
        let options = frame_options(size);
        let time = i64::try_from(local).unwrap_or(i64::MAX);
        let times = if leg.inward { (time, 0) } else { (0, time) };
        for (n, at, pose, time) in [
            (parent, parent_at, parent_pose, times.0),
            (child, child_at, child_pose, times.1),
        ] {
            if film.scenes[n].layers.is_some() {
                let whole = VideoCameraPose {
                    opacity: 1.0,
                    ..pose
                };
                let mut layer = rgba.clone();
                self.below(film, n, (scale, size, whole), &mut layer)?;
                self.above(film, n, (scale, size, whole), time, &mut layer)?;
                d2_layers::mix(&mut rgba, &layer, pose.opacity);
                continue;
            }
            film.scenes[n]
                .lend(&mut film.assets, |doc| {
                    paint_layer(&mut rgba, size, doc, &options, at, pose, time)
                })
                .map_err(|e| e.to_string())?;
        }
        Ok(Frame {
            size: size.map(|v| v as usize),
            rgba,
        })
    }

    pub fn footer(&self) -> [u8; 4] {
        self.film.lock().scenes[0].footer
    }
}

pub fn progress_colors(footer: [u8; 4], color: Option<&str>) -> [[u8; 4]; 2] {
    let own = color.and_then(d2_rs_export::parse_progress_color);
    let (ink, track) = d2_rs_export::progress_ink_with_color(footer, own);
    [ink, track]
}

fn frame_options(size: [u32; 2]) -> FrameOptions {
    let pixels = i64::from(size[0]) * i64::from(size[1]);
    let options = VideoSceneBuilder::frame_options(1);
    FrameOptions {
        max_pixels: pixels,
        max_offscreen_bytes: options.max_offscreen_bytes.max(pixels * 12),
        ..options
    }
}

fn filled(size: [usize; 2], color: [u8; 4]) -> Vec<u8> {
    color.repeat(size[0] * size[1])
}

fn blit(out: &mut [u8], size: [usize; 2], origin: [i32; 2], image: &NrgbaImage) {
    let at = origin.map(|v| v.max(0) as usize);
    let w = image.width().min(size[0].saturating_sub(at[0])) * 4;
    for y in 0..image.height().min(size[1].saturating_sub(at[1])) {
        let to = ((at[1] + y) * size[0] + at[0]) * 4;
        let from = y * image.stride;
        if let (Some(d), Some(s)) = (out.get_mut(to..to + w), image.pix.get(from..from + w)) {
            d.copy_from_slice(s);
        }
    }
}

fn blend(a: [u8; 4], b: [u8; 4], t: f64) -> [u8; 4] {
    let mix = |k: usize| (f64::from(a[k]) + (f64::from(b[k]) - f64::from(a[k])) * t).round() as u8;
    [mix(0), mix(1), mix(2), 255]
}
