use super::mermaid::DiagramText;
use crate::icons::Icon;
use crossbeam_channel::{Receiver, Sender, unbounded};
use egui::{
    Color32, ColorImage, Context, CursorIcon, FontId, Key, Pos2, Rect, Sense, TextureHandle,
    TextureOptions, ViewportId, ViewportInfo, pos2, vec2,
};
use iron_sheets_app_core::i18n::{fill, tr};
use rustc_hash::FxHashMap;
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

const FRAME: f64 = 1.0 / 60.0;
const SLACK: f64 = 0.1;
const REST: f64 = 30.0;
pub const MAX_FRAME_PIXELS: f64 = 8.0 * 1024.0 * 1024.0;
const MAX_MOVING_PIXELS: f64 = MAX_FRAME_PIXELS / 4.0;
const SHORT: u64 = 250_000_000;
const SLOW: f64 = 0.25;
const REFILL: f64 = 0.25;
const LATE: f64 = 0.25;
const NS: f64 = 1e9;
const NEVER: u64 = 1 << 48;
pub const SURFACES: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stop {
    pub path: String,
    pub arrive: u64,
    pub end: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Way {
    parts: Vec<Range<u64>>,
    again: usize,
    pub camera: bool,
    pub round: bool,
}

impl Way {
    #[cfg(any(test, feature = "d2"))]
    pub fn new(
        ride: Option<Range<u64>>,
        first: Vec<Range<u64>>,
        mut whole: Vec<Range<u64>>,
        rest: Range<u64>,
    ) -> Self {
        let (camera, round) = (ride.is_some(), !whole.is_empty());
        if !round {
            whole.push(rest);
        }
        let mut parts: Vec<Range<u64>> = ride.into_iter().chain(first).collect();
        let again = parts.len();
        parts.extend(whole);
        Way {
            parts,
            again,
            camera,
            round,
        }
    }

    #[cfg(all(test, feature = "d2"))]
    pub fn parts(&self) -> (&[Range<u64>], &[Range<u64>]) {
        self.parts.split_at(self.again)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Open {
    Link(usize),
    Round,
    Stay,
}

pub trait Film: Send + Sync {
    fn period(&self) -> u64;
    fn stops(&self) -> &[Stop];
    fn stop_at(&self, at: u64) -> usize;
    fn next_change(&self, at: u64) -> u64;
    fn open(&self, to: usize, how: Open) -> Way;
    fn text(&self, stop: usize) -> Arc<DiagramText>;
    fn line(&self) -> Option<[Color32; 2]>;
    fn weight(&self) -> usize;
    fn paint(&self, at: u64, width: u32) -> Result<ColorImage, String>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct BarState {
    pub boards: Arc<[String]>,
    pub at: usize,
    pub playing: Option<bool>,
    pub line: Option<Line>,
    pub trouble: Option<Arc<str>>,
}

impl BarState {
    pub fn stamp(&self) -> impl std::hash::Hash + use<> {
        let line = self.line.as_ref().map(|l| l.at.to_bits());
        (
            self.at,
            self.playing,
            line,
            self.trouble.clone(),
            self.boards.len(),
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub at: f32,
    pub starts: Arc<[f32]>,
    pub colors: Option<[Color32; 2]>,
    pub runs: Option<((ViewportId, u64), f64)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Board(usize),
    Toggle,
    Seek(f32),
}

#[derive(Clone)]
struct Place {
    board: String,
    into: u64,
    way: Option<Open>,
}

struct Ask {
    key: (u64, usize),
    film: Arc<dyn Film>,
    at: u64,
    width: u32,
    windows: Vec<ViewportId>,
}

struct Answer {
    key: (u64, usize),
    film: usize,
    shown: (u64, u32),
    seconds: f64,
    frame: Result<ColorImage, String>,
}

#[derive(Default)]
struct Face {
    tex: Option<TextureHandle>,
    shown: Option<(u64, u32)>,
    asked: Option<Vec<ViewportId>>,
    asked_at: f64,
    count: u64,
    wants: Vec<((ViewportId, u64), [f32; 2])>,
    used: f64,
}

impl Face {
    fn widest(&mut self, pass: (ViewportId, u64), width: f32, ctx: &Context) -> f32 {
        let own = self.wants.iter().position(|(w, _)| w.0 == pass.0);
        let own = own.map(|i| self.wants.swap_remove(i));
        let (last, [mut now, mut before]) = own.unwrap_or((pass, [0.0; 2]));
        if last != pass {
            (now, before) = (0.0, now);
        }
        self.wants.retain(|(w, _)| is_open(w, ctx));
        self.wants.push((pass, [now.max(width), before]));
        let all = self.wants.iter().flat_map(|(_, widths)| widths);
        all.copied().fold(0.0, f32::max)
    }

    fn shown_in(&self, (window, pass): (ViewportId, u64)) -> bool {
        let mut last = self.wants.iter().map(|(w, _)| w);
        last.any(|w| w.0 == window && w.1 + 1 >= pass)
    }
}

struct Play {
    film: Arc<dyn Film>,
    boards: Arc<[String]>,
    starts: Arc<[f32]>,
    at: u64,
    way: Option<(Way, usize)>,
    playing: bool,
    resume: bool,
    arriving: bool,
    seen: Option<f64>,
    due: f64,
    shown: f64,
    windows: Vec<(ViewportId, u64)>,
    driver: (ViewportId, u64),
    broken: bool,
    slow: u32,
    trouble: Option<Arc<str>>,
    faces: [Face; SURFACES],
}

pub struct Plays {
    slots: FxHashMap<u64, Play>,
    resting: FxHashMap<u64, (Place, bool)>,
    work: Option<Sender<Ask>>,
    out: Sender<Answer>,
    done: Receiver<Answer>,
    news: bool,
    autoplay: bool,
    speed: f64,
}

impl Default for Plays {
    fn default() -> Self {
        let (out, done) = unbounded();
        Plays {
            slots: FxHashMap::default(),
            resting: FxHashMap::default(),
            work: None,
            out,
            done,
            news: false,
            autoplay: true,
            speed: 1.0,
        }
    }
}

fn film_id(f: &Arc<dyn Film>) -> usize {
    Arc::as_ptr(f).cast::<()>() as usize
}

pub fn hidden(window: ViewportId, ctx: &Context) -> bool {
    let shown = |i: &egui::InputState| i.raw.viewports.get(&window).and_then(ViewportInfo::visible);
    ctx.input(shown) == Some(false)
}

impl Play {
    fn new(film: Arc<dyn Film>, playing: bool) -> Self {
        let (boards, starts) = signs(&film);
        Play {
            film,
            boards,
            starts,
            at: 0,
            way: None,
            playing,
            resume: false,
            arriving: false,
            seen: None,
            due: 0.0,
            shown: f64::MAX,
            windows: Vec::new(),
            driver: (ViewportId::ROOT, 0),
            broken: false,
            slow: 0,
            trouble: None,
            faces: Default::default(),
        }
    }

    fn swap(&mut self, film: Arc<dyn Film>) {
        let place = self.place();
        (self.boards, self.starts) = signs(&film);
        self.film = film;
        self.go(&place);
        self.playing = self.runs() || self.resume;
        self.calm();
        for f in &mut self.faces {
            (f.shown, f.asked) = (None, None);
        }
    }

    fn runs(&self) -> bool {
        self.playing && !self.arriving
    }

    fn land(&mut self) {
        if let Some((way, part @ 0)) = &mut self.way
            && way.camera
        {
            (*part, self.at) = (1, way.parts[1].start);
        }
        self.arriving = false;
    }

    fn calm(&mut self) {
        (self.broken, self.slow, self.trouble) = (false, 0, None);
        (self.resume, self.arriving) = (false, false);
    }

    fn halt(&mut self, why: &str) {
        self.resume |= self.runs();
        self.land();
        (self.playing, self.trouble) = (false, Some(why.into()));
    }

    fn fail(&mut self, error: &str) {
        self.broken = true;
        self.halt(&fill(tr("Not animated: {error}"), &[("error", error)]));
    }

    fn place(&self) -> Place {
        let stop = &self.film.stops()[self.film.stop_at(self.at)];
        let open = |(way, _): &(Way, usize)| if way.round { Open::Round } else { Open::Stay };
        Place {
            board: stop.path.clone(),
            into: self.on_tour().saturating_sub(stop.arrive),
            way: self.way.as_ref().map(open),
        }
    }

    fn go(&mut self, place: &Place) {
        (self.at, self.way) = (0, None);
        let mut stops = self.film.stops().iter();
        let Some(i) = stops.position(|s| s.path == place.board) else {
            return;
        };
        let s = &self.film.stops()[i];
        self.at = (s.arrive + place.into).min(s.end.saturating_sub(1));
        if let Some(how) = place.way {
            self.enter(self.film.open(i, how));
        }
    }

    fn on_tour(&self) -> u64 {
        if self.at < self.film.period() {
            return self.at;
        }
        self.film.stops()[self.film.stop_at(self.at)].arrive
    }

    fn enter(&mut self, way: Way) {
        let part = way.parts.iter().position(|p| p.contains(&self.at));
        if part.is_none() {
            self.at = way.parts[0].start;
        }
        self.way = Some((way, part.unwrap_or(0)));
    }

    fn stays(&mut self, (window, pass): (ViewportId, u64), ctx: &Context) -> bool {
        if let Some(w) = self.windows.iter_mut().find(|w| w.0 == window) {
            return std::mem::replace(&mut w.1, pass) + 1 >= pass;
        }
        self.windows.retain(|w| is_open(w, ctx));
        self.windows.push((window, pass));
        false
    }

    fn advance(&mut self, now: f64, stays: bool, speed: f64) {
        if let Some(seen) = self.seen
            && self.playing
            && stays
        {
            let step = (now - seen).clamp(0.0, (self.due - seen).max(0.0) + SLACK);
            self.step((step * speed * NS) as u64);
        }
        self.seen = Some(now);
        self.due = self.due.max(now);
    }

    fn step(&mut self, mut by: u64) {
        let Some((way, part)) = &mut self.way else {
            self.at = (self.at + by) % self.film.period().max(1);
            return;
        };
        let round: u64 = way.parts[way.again..].iter().map(|p| p.end - p.start).sum();
        while let Some(more) = by.checked_sub(way.parts[*part].end - self.at) {
            by = more;
            *part += 1;
            if self.arriving {
                (self.playing, self.arriving) = (false, false);
                self.at = way.parts[*part].start;
                return;
            }
            if *part == way.parts.len() {
                *part = way.again;
                by = by.checked_rem(round).unwrap_or(0);
            }
            self.at = way.parts[*part].start;
            if round == 0 && *part == way.again {
                return;
            }
        }
        self.at += by;
    }

    fn texture(&self, surface: usize, current: bool) -> Option<TextureHandle> {
        let own = &self.faces[surface];
        let painted = self.faces.iter().filter(|f| f.tex.is_some());
        let newest = painted.max_by(|a, b| a.asked_at.total_cmp(&b.asked_at))?;
        if own.tex.is_some() && (current || own.asked_at + LATE >= newest.asked_at) {
            return own.tex.clone();
        }
        newest.tex.clone()
    }
}

fn signs(film: &Arc<dyn Film>) -> (Arc<[String]>, Arc<[f32]>) {
    let (stops, all) = (film.stops(), film.period().max(1) as f32);
    let boards = stops.iter().map(|s| s.path.clone()).collect();
    let before = &stops[..stops.len().saturating_sub(1)];
    (boards, before.iter().map(|s| s.end as f32 / all).collect())
}

pub fn is_shown(w: &(ViewportId, u64), ctx: &Context) -> bool {
    let here = (ctx.viewport_id(), ctx.cumulative_pass_nr());
    *w == here || (w.0 != here.0 && is_open(w, ctx))
}

fn is_open((window, pass): &(ViewportId, u64), ctx: &Context) -> bool {
    let there = ctx.input(|i| i.raw.viewports.contains_key(window));
    there && pass + 1 >= ctx.cumulative_pass_nr_for(*window) && !hidden(*window, ctx)
}

pub fn frame_width(want: f32, size: [f32; 2], side: usize, pixels: f64) -> u32 {
    let [w, h] = size.map(|v| f64::from(v.max(1.0)));
    let side = side as f64;
    f64::from(want)
        .min(side)
        .min(side * w / h)
        .min((pixels * w / h).sqrt())
        .floor()
        .max(1.0) as u32
}

impl Plays {
    #[cfg(test)]
    pub fn busy(&self) -> bool {
        let asked = |p: &Play| p.faces.iter().any(|f| f.asked.is_some());
        self.slots.values().any(asked)
    }

    pub fn known(&self, slot: u64) -> bool {
        self.slots.contains_key(&slot)
    }

    #[cfg(any(test, feature = "d2"))]
    pub fn set(&mut self, autoplay: bool, speed: f32) -> bool {
        self.speed = match f64::from(speed) {
            s if s.is_finite() => s.clamp(0.1, 5.0),
            _ => 1.0,
        };
        if autoplay == self.autoplay {
            return false;
        }
        self.autoplay = autoplay;
        self.resting.clear();
        for p in self.slots.values_mut() {
            if p.trouble.is_some() {
                p.resume = autoplay;
                continue;
            }
            p.playing = autoplay;
            if autoplay {
                p.arriving = false;
            } else {
                p.land();
            }
        }
        true
    }

    pub fn speed(&self) -> f64 {
        self.speed
    }

    pub fn begin(&mut self, slot: u64, board: &str) {
        let place = Place {
            board: board.to_owned(),
            into: 0,
            way: None,
        };
        self.resting.insert(slot, (place, true));
    }

    pub fn begun(&self, slot: u64) -> bool {
        !self.known(slot) && self.resting.get(&slot).is_some_and(|(_, on)| *on)
    }

    pub fn forget(&mut self, slot: u64) {
        self.slots.remove(&slot);
        self.resting.remove(&slot);
    }

    pub fn load(&mut self, slot: u64, film: Option<Arc<dyn Film>>, board: &str) {
        match (film, self.slots.get_mut(&slot)) {
            (None, _) => {
                self.slots.remove(&slot);
            }
            (Some(f), Some(p)) if film_id(&p.film) == film_id(&f) => {}
            (Some(f), Some(p)) => p.swap(f),
            (Some(f), None) => {
                let mut p = Play::new(f, self.autoplay);
                match self.resting.remove(&slot) {
                    Some((place, playing)) => {
                        p.playing = playing;
                        p.go(&place);
                    }
                    None => p.go(&Place {
                        board: board.to_owned(),
                        into: 0,
                        way: None,
                    }),
                }
                self.slots.insert(slot, p);
            }
        }
    }

    pub fn retire(&mut self, ctx: &Context) -> Option<f64> {
        self.poll(ctx);
        let Plays { slots, resting, .. } = self;
        let now = ctx.input(|i| i.time);
        let on = |w: &(ViewportId, u64)| is_shown(w, ctx);
        let mut wait = f64::MAX;
        let mut old = |shown: bool, since: &mut f64| {
            *since = if shown { now } else { since.min(now) };
            let left = *since + REST - now;
            if !shown && left > 0.0 {
                wait = wait.min(left);
            }
            left <= 0.0
        };
        slots.retain(|slot, p| {
            let asked = p.faces.iter().any(|f| f.asked.is_some());
            for f in p.faces.iter_mut().filter(|f| f.tex.is_some()) {
                let shown = f.wants.iter().any(|(w, _)| on(w));
                if old(shown, &mut f.used) && f.asked.is_none() {
                    (f.tex, f.shown) = (None, None);
                }
            }
            let gone = old(p.windows.iter().any(on), &mut p.shown) && !asked;
            if gone {
                if resting.len() > 1024 {
                    resting.clear();
                }
                resting.insert(*slot, (p.place(), p.runs() || p.resume));
            }
            !gone
        });
        (wait < f64::MAX).then_some(wait)
    }

    pub fn waiting(&self, (slot, surface): (u64, usize)) -> bool {
        let face = self.slots.get(&slot).map(|p| &p.faces[surface]);
        face.is_some_and(|f| f.asked.is_some() || f.shown.is_none())
    }

    pub fn take_texture(
        &mut self,
        (slot, surface): (u64, usize),
    ) -> Option<crate::tiles::Tiled<TextureHandle>> {
        let face = &mut self.slots.get_mut(&slot)?.faces[surface];
        face.shown = None;
        face.tex.take().map(crate::tiles::Tiled::whole)
    }

    pub fn take_news(&mut self) -> bool {
        std::mem::take(&mut self.news)
    }

    pub fn stop(&self, slot: u64) -> Option<usize> {
        let p = self.slots.get(&slot)?;
        Some(p.film.stop_at(p.at))
    }

    pub fn board(&self, slot: u64) -> Option<&str> {
        let p = self.slots.get(&slot).filter(|p| p.boards.len() > 1)?;
        p.boards.get(p.film.stop_at(p.at)).map(String::as_str)
    }

    pub fn troubled(&self, slot: u64) -> bool {
        self.slots.get(&slot).is_some_and(|p| p.trouble.is_some())
    }

    pub fn bar(&self, slot: u64) -> Option<BarState> {
        let p = self.slots.get(&slot)?;
        let many = p.boards.len() > 1;
        let period = p.film.period().max(1);
        let runs = p.playing && p.at < period;
        Some(BarState {
            boards: p.boards.clone(),
            at: p.film.stop_at(p.at),
            playing: Some(p.runs()),
            line: many.then(|| Line {
                at: p.on_tour() as f32 / period as f32,
                starts: p.starts.clone(),
                colors: p.film.line(),
                runs: runs.then_some((p.driver, period as f64 / NS / self.speed)),
            }),
            trouble: p.trouble.clone(),
        })
    }

    pub fn act(&mut self, slot: u64, act: Act) -> bool {
        let Some(p) = self.slots.get_mut(&slot) else {
            return false;
        };
        if p.boards.len() < 2 && act != Act::Toggle {
            return false;
        }
        let runs = p.runs();
        p.calm();
        match act {
            Act::Toggle => {
                p.playing = !runs;
                if p.playing {
                    (p.at, p.way) = (p.on_tour(), None);
                    if p.film.next_change(p.at) >= NEVER {
                        p.at = 0;
                    }
                }
            }
            Act::Board(i) => {
                if let Some(s) = p.film.stops().get(i) {
                    (p.at, p.way, p.playing) = (s.arrive, None, false);
                }
            }
            Act::Seek(f) => {
                let period = p.film.period().max(1);
                let at = ((f64::from(f.clamp(0.0, 1.0)) * period as f64) as u64).min(period - 1);
                (p.at, p.way, p.playing) = (at, None, false);
            }
        }
        true
    }

    pub fn open(&mut self, slot: u64, to: usize) -> Option<bool> {
        let p = self.slots.get_mut(&slot)?;
        if p.boards.len() < 2 {
            return None;
        }
        let runs = self.autoplay || p.runs();
        p.calm();
        let way = p.film.open(to, Open::Link(p.film.stop_at(p.at)));
        let camera = way.camera;
        p.at = way.parts[0].start;
        p.arriving = camera && !runs;
        (p.way, p.playing) = (Some((way, 0)), camera || runs);
        Some(camera)
    }

    pub fn frames(&self, slot: u64, surface: usize) -> u64 {
        self.slots.get(&slot).map_or(0, |p| p.faces[surface].count)
    }

    pub fn poll(&mut self, ctx: &Context) {
        while let Ok(a) = self.done.try_recv() {
            let (slot, surface) = a.key;
            let known = self.slots.get_mut(&slot);
            let Some(p) = known.filter(|p| film_id(&p.film) == a.film) else {
                continue;
            };
            let calm = p.trouble.is_none();
            let face = &mut p.faces[surface];
            face.asked = None;
            match a.frame {
                Ok(img) => {
                    match &mut face.tex {
                        Some(t) => t.set(img, TextureOptions::LINEAR),
                        None => {
                            let name = format!("diagram-play-{slot:x}-{surface}");
                            face.tex = Some(ctx.load_texture(name, img, TextureOptions::LINEAR));
                        }
                    }
                    face.shown = Some(a.shown);
                    face.count += 1;
                    let slow = p.playing && a.seconds > SLOW;
                    p.slow = if slow { p.slow + 1 } else { 0 };
                    if p.slow == 3 {
                        p.halt(tr("Paused, because drawing it takes too long"));
                    }
                }
                Err(e) => p.fail(&e),
            }
            if calm && p.trouble.is_some() {
                self.news = true;
                ctx.request_repaint();
            }
        }
    }

    pub fn show(
        &mut self,
        (slot, surface): (u64, usize),
        (width, size): (f32, [f32; 2]),
        window: ViewportId,
        ctx: &Context,
    ) -> Option<TextureHandle> {
        self.poll(ctx);
        let p = self.slots.get_mut(&slot)?;
        let now = ctx.input(|i| i.time);
        let pass = (ctx.viewport_id(), ctx.cumulative_pass_nr());
        if hidden(window, ctx) {
            return p.texture(surface, false);
        }
        let stays = p.stays(pass, ctx);
        p.advance(now, stays, self.speed);
        p.driver = pass;
        let covered = surface == 0 && p.faces[1].shown_in(pass);
        if covered || width <= 0.0 {
            return p.texture(surface, false);
        }
        let next = p.film.next_change(p.at);
        p.playing &= next < NEVER;
        let at = p.at;
        let face = &mut p.faces[surface];
        let pixels = if (p.playing && next < SHORT) || p.trouble.is_some() {
            MAX_MOVING_PIXELS
        } else {
            MAX_FRAME_PIXELS
        };
        let want = face.widest(pass, width, ctx);
        let side = ctx.input(|i| i.max_texture_side);
        let width = frame_width(want, size, side, pixels);
        let current = face.shown.is_some_and(|(shown, w)| {
            (w == width || (p.playing && w > width))
                && (shown == at || (shown < at && at - shown < p.film.next_change(shown)))
        });
        let wait = if p.playing && next > 0 {
            Some((next as f64 / NS / self.speed).min(3600.0))
        } else {
            p.playing.then_some(FRAME)
        };
        let early = face.asked_at + FRAME * 0.9 - now;
        let mut again = None;
        if let Some(windows) = &face.asked {
            again = (!windows.contains(&pass.0)).then_some(2.0 * FRAME);
        } else if p.broken {
        } else if current {
            again = wait;
        } else if p.playing && next == 0 && early > 0.0 && face.shown.is_some() {
            again = Some(early);
        } else {
            let open = p.windows.iter().filter(|w| **w == pass || is_open(w, ctx));
            let windows: Vec<_> = open.map(|w| w.0).collect();
            let ask = Ask {
                key: (slot, surface),
                film: p.film.clone(),
                at,
                width,
                windows: windows.clone(),
            };
            (face.asked, face.asked_at) = (Some(windows), now);
            p.due = p.due.max(now + 1.0);
            if !send(&mut self.work, &self.out, ctx, ask) {
                p.faces[surface].asked = None;
                p.fail(tr("the drawing thread did not start"));
                self.news = true;
            }
        }
        if let Some(w) = again {
            p.due = p.due.max(now + w);
            ctx.request_repaint_after(Duration::from_secs_f64(w));
        }
        p.texture(surface, current)
    }
}

fn send(work: &mut Option<Sender<Ask>>, out: &Sender<Answer>, ctx: &Context, ask: Ask) -> bool {
    let ask = match work {
        Some(w) => match w.send(ask) {
            Ok(()) => return true,
            Err(e) => e.0,
        },
        None => ask,
    };
    start(work, out, ctx).is_some_and(|w| w.send(ask).is_ok())
}

fn start<'a>(
    work: &'a mut Option<Sender<Ask>>,
    out: &Sender<Answer>,
    ctx: &Context,
) -> Option<&'a Sender<Ask>> {
    let (tx, rx) = unbounded::<Ask>();
    let (out, ctx) = (out.clone(), ctx.clone());
    std::thread::Builder::new()
        .name("iron-sheets-diagram-play".into())
        .stack_size(16 << 20)
        .spawn(move || {
            while let Ok(a) = rx.recv() {
                let began = Instant::now();
                let paint = std::panic::AssertUnwindSafe(|| a.film.paint(a.at, a.width));
                let frame = std::panic::catch_unwind(paint)
                    .unwrap_or_else(|_| Err(tr("the drawing library crashed").into()));
                let answer = Answer {
                    key: a.key,
                    film: film_id(&a.film),
                    shown: (a.at, a.width),
                    seconds: began.elapsed().as_secs_f64(),
                    frame,
                };
                if out.send(answer).is_err() {
                    return;
                }
                for w in a.windows {
                    ctx.request_repaint_of(w);
                }
            }
        })
        .ok()?;
    *work = Some(tx);
    work.as_ref()
}

pub struct Look {
    pub text: Color32,
    pub fill: Color32,
}

pub fn bar(
    ui: &egui::Ui,
    rect: Rect,
    state: &BarState,
    id: egui::Id,
    look: &Look,
    hits: &mut Vec<(Rect, String)>,
) -> Option<Act> {
    let n = state.boards.len().max(1);
    let mut act = None;
    let line_h = if state.line.is_some() { 6.0 } else { 0.0 };
    let row = rect.with_max_y(rect.max.y - line_h);
    let side = row.height() - 4.0;
    let mut x = rect.min.x;
    let play = state.playing.map(|on| {
        let (tip, icon) = if on {
            (tr("Pause"), Icon::Pause)
        } else if state.boards.len() > 1 {
            (tr("Play the boards"), Icon::Play)
        } else {
            (tr("Play"), Icon::Play)
        };
        ("play", tip, icon, Act::Toggle)
    });
    let many = state.boards.len() > 1;
    let buttons = [
        many.then(|| {
            (
                "0",
                tr("Previous board"),
                Icon::Left,
                Act::Board((state.at + n - 1) % n),
            )
        }),
        play,
        many.then(|| {
            (
                "1",
                tr("Next board"),
                Icon::Right,
                Act::Board((state.at + 1) % n),
            )
        }),
    ];
    for (key, tip, icon, a) in buttons.into_iter().flatten() {
        let b = Rect::from_min_size(pos2(x, row.min.y + 2.0), vec2(side * 1.3, side));
        x = b.max.x + 4.0;
        let rs = ui
            .interact(b, id.with(("diagram-board", key)), Sense::click())
            .on_hover_text(tip)
            .on_hover_cursor(CursorIcon::PointingHand);
        crate::icons::name(&rs, tip);
        let strong = rs.hovered() || rs.has_focus();
        let fill = if strong { 0.7 } else { 0.45 };
        ui.painter()
            .rect_filled(b, 3.0, look.fill.gamma_multiply(fill));
        if rs.has_focus() {
            ui.painter().rect_stroke(
                b,
                3.0,
                ui.visuals().selection.stroke,
                egui::StrokeKind::Inside,
            );
        }
        crate::icons::paint(ui.painter(), b, icon, look.text);
        hits.push((b, format!("diagram-board-{key}")));
        if rs.clicked() {
            act = Some(a);
        }
    }
    let name = match state.boards.get(state.at).map_or("", String::as_str) {
        "" => tr("Main board"),
        b => b,
    };
    let row = row.with_max_x(row.max.x.max(ui.max_rect().max.x));
    let (text, color) = match &state.trouble {
        Some(t) => (t.to_string(), Color32::from_rgb(220, 70, 70)),
        None if !many => return act,
        None => (format!("{name}  {}/{n}", state.at + 1), look.text),
    };
    if let Some(t) = &state.trouble {
        let area = row.with_min_x(x + 4.0).intersect(ui.clip_rect());
        let rs = ui.interact(area, id.with("diagram-trouble"), Sense::hover());
        rs.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &**t));
        rs.on_hover_text(&**t);
    }
    ui.painter()
        .with_clip_rect(row.intersect(ui.clip_rect()))
        .text(
            pos2(x + 4.0, row.center().y),
            egui::Align2::LEFT_CENTER,
            text,
            FontId::new(row.height() * 0.5, crate::theme::families().preview),
            color,
        );
    if let Some(l) = &state.line {
        let r = Rect::from_min_max(pos2(rect.min.x, row.max.y), rect.max);
        act = scrub(ui, r, l, state, id, look, hits).or(act);
    }
    act
}

fn pieces(line: Rect, starts: &[f32]) -> Vec<Rect> {
    let gap = line.height() + 2.0;
    let mut all = Vec::new();
    let mut rest = line;
    for s in starts {
        let left = line.min.x + line.width() * s - gap / 2.0;
        if left - rest.min.x >= gap && line.max.x - left >= 2.0 * gap {
            all.push(rest.with_max_x(left));
            rest.min.x = left + gap;
        }
    }
    all.push(rest);
    all
}

fn scrub(
    ui: &egui::Ui,
    r: Rect,
    l: &Line,
    state: &BarState,
    id: egui::Id,
    look: &Look,
    hits: &mut Vec<(Rect, String)>,
) -> Option<Act> {
    let rs = ui
        .interact(r, id.with("diagram-scrub"), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::PointingHand);
    let place = fill(
        tr("Board {n} of {count}"),
        &[
            ("n", &(state.at + 1).to_string()),
            ("count", &state.boards.len().to_string()),
        ],
    );
    rs.widget_info(|| {
        let mut w = egui::WidgetInfo::slider(true, f64::from(l.at) * 100.0, tr("Position"));
        w.hint_text = Some(place.clone());
        w
    });
    hits.push((r, "diagram-scrub".into()));
    let strong = rs.hovered() || rs.has_focus() || rs.dragged();
    let [ink, track] = l.colors.unwrap_or([
        look.text.gamma_multiply(if strong { 1.0 } else { 0.5 }),
        look.fill.gamma_multiply(0.45),
    ]);
    let h = if strong { 4.0 } else { 3.0 };
    let line = Rect::from_center_size(r.center(), vec2(r.width(), h));
    let now = line.min.x + line.width() * l.at;
    if let Some((driver, seconds)) = l.runs
        && ui.is_rect_visible(r)
        && is_shown(&driver, ui.ctx())
    {
        let points = f64::from(line.width().max(1.0));
        let left = 1.0 - (points * f64::from(l.at)).fract();
        let wait = (left * seconds / points).max(REFILL);
        ui.ctx()
            .request_repaint_after_for(Duration::from_secs_f64(wait), driver.0);
    }
    for piece in pieces(line, &l.starts) {
        ui.painter().rect_filled(piece, 0.0, track);
        let done = piece.with_max_x(now.min(piece.max.x));
        ui.painter().rect_filled(done, 0.0, ink);
    }
    if rs.has_focus() {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                rs.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    ..Default::default()
                },
            );
        });
        let n = state.boards.len();
        let step = ui.input(|i| {
            i.num_presses(Key::ArrowRight) as isize - i.num_presses(Key::ArrowLeft) as isize
        });
        if step != 0 {
            let to = (state.at as isize + step).clamp(0, n as isize - 1);
            return Some(Act::Board(to as usize));
        }
    }
    let p = rs
        .interact_pointer_pos()
        .filter(|_| rs.clicked() || rs.dragged())?;
    Some(Act::Seek((p.x - r.min.x) / r.width().max(1.0)))
}

pub type Poses = (crate::tiles::Tiled<TextureHandle>, bool, [(Rect, f32); 2]);

pub fn paint_zoom(
    painter: &egui::Painter,
    pic: Rect,
    (from, inward, poses): &Poses,
    to: Option<&crate::tiles::Tiled<TextureHandle>>,
) {
    let clip = painter.with_clip_rect(pic.intersect(painter.clip_rect()));
    let layers = if *inward {
        [Some(from), to]
    } else {
        [to, Some(from)]
    };
    for (l, (r, alpha)) in layers.into_iter().zip(poses) {
        if let Some(l) = l {
            l.paint_tinted(&clip, *r, Color32::WHITE.gamma_multiply(*alpha));
        }
    }
}

#[derive(Clone)]
pub struct Zoom {
    pub from: crate::tiles::Tiled<TextureHandle>,
    pub portal: Rect,
    pub inward: bool,
    pub seconds: f64,
    pub start: Option<f64>,
    pub seen: (ViewportId, u64),
}

pub const ZOOM_SECONDS: f64 = 0.35;

pub fn eased(t: f64) -> f64 {
    if t < 0.5 {
        4.0 * t.powi(3)
    } else {
        1.0 - 4.0 * (1.0 - t).powi(3)
    }
}

pub fn within(outer: Rect, part: Rect) -> Rect {
    let at = |p: Pos2| outer.lerp_inside(p.to_vec2());
    Rect::from_min_max(at(part.min), at(part.max))
}

fn around(portal: Rect, part: Rect) -> Rect {
    let k = vec2(
        portal.width() / part.width().max(1e-3),
        portal.height() / part.height().max(1e-3),
    );
    let min = portal.min - vec2(part.min.x * k.x, part.min.y * k.y);
    Rect::from_min_size(min, k)
}

impl Zoom {
    pub fn poses(&self, pic: Rect, now: f64) -> Option<[(Rect, f32); 2]> {
        let t = ((now - self.start?) / self.seconds).clamp(0.0, 1.0);
        if t >= 1.0 {
            return None;
        }
        let t = eased(t) as f32;
        let k = if self.inward { t } else { 1.0 - t };
        let small = within(pic, self.portal);
        let portal = Rect::from_min_max(small.min.lerp(pic.min, k), small.max.lerp(pic.max, k));
        let parent = around(portal, self.portal);
        Some([(parent, 1.0), (portal, k)])
    }
}

#[cfg(test)]
#[path = "play_tests.rs"]
mod tests;
