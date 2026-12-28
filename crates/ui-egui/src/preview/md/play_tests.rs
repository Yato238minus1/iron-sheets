use super::*;
use egui::{TextureId, ViewportBuilder};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

struct Fake {
    stops: Vec<Stop>,
    painted: AtomicUsize,
    widths: Mutex<Vec<u32>>,
    moving: bool,
    rests_from: u64,
    takes: Duration,
    fails: AtomicBool,
}

impl Film for Fake {
    fn period(&self) -> u64 {
        self.stops.last().map_or(1, |s| s.end)
    }
    fn stops(&self) -> &[Stop] {
        &self.stops
    }
    fn stop_at(&self, at: u64) -> usize {
        let found = self.stops.iter().position(|s| at < s.end);
        found.unwrap_or(self.stops.len() - 1)
    }
    fn open(&self, to: usize, how: Open) -> Way {
        let end = self.period();
        let zoom = matches!(how, Open::Link(_)).then_some(end..end + 300_000_000);
        let own = self.stops[to].arrive..end;
        Way::new(zoom, Vec::new(), vec![own.clone()], own)
    }
    fn next_change(&self, at: u64) -> u64 {
        if at >= self.rests_from {
            u64::MAX
        } else if self.moving {
            0
        } else {
            self.stops[self.stop_at(at)].end - at
        }
    }
    fn text(&self, _: usize) -> Arc<DiagramText> {
        Arc::new(DiagramText::default())
    }
    fn line(&self) -> Option<[Color32; 2]> {
        None
    }
    fn weight(&self) -> usize {
        0
    }
    fn paint(&self, at: u64, width: u32) -> Result<ColorImage, String> {
        self.painted.fetch_add(1, Ordering::SeqCst);
        self.widths.lock().unwrap().push(width);
        std::thread::sleep(self.takes);
        if self.fails.load(Ordering::SeqCst) {
            return Err("no such glyph".into());
        }
        Ok(ColorImage::filled(
            [2, 2],
            Color32::from_gray((at / 100_000_000) as u8),
        ))
    }
}

fn film(paths: &[&str], moving: bool) -> Arc<Fake> {
    slow_film(paths, moving, 0)
}

fn slow_film(paths: &[&str], moving: bool, ms: u64) -> Arc<Fake> {
    Arc::new(fake(paths, moving, ms))
}

fn fake(paths: &[&str], moving: bool, ms: u64) -> Fake {
    let stop = |(i, p): (usize, &&str)| Stop {
        path: (*p).to_string(),
        arrive: i as u64 * 1_000_000_000,
        end: (i as u64 + 1) * 1_000_000_000,
    };
    Fake {
        stops: paths.iter().enumerate().map(stop).collect(),
        painted: AtomicUsize::new(0),
        widths: Mutex::default(),
        moving,
        rests_from: u64::MAX,
        takes: Duration::from_millis(ms),
        fails: AtomicBool::new(false),
    }
}

struct Pass<'a> {
    time: f64,
    here: ViewportId,
    hidden: &'a [ViewportId],
    shows: &'a [(usize, f32, ViewportId)],
}

const ROOT: ViewportId = ViewportId::ROOT;

fn tab_window() -> ViewportId {
    ViewportId::from_hash_of("tab window")
}

fn settle(ctx: &Context, plays: &mut Plays) {
    for _ in 0..2000 {
        plays.poll(ctx);
        if !plays.busy() {
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn run(
    ctx: &Context,
    plays: &mut Plays,
    p: &Pass<'_>,
) -> (Duration, Vec<Option<TextureId>>, Option<f64>) {
    settle(ctx, plays);
    let mut input = egui::RawInput {
        viewport_id: p.here,
        max_texture_side: Some(8192),
        time: Some(p.time),
        ..Default::default()
    };
    for id in [ROOT, p.here, tab_window()].iter().chain(p.hidden) {
        let v = input.viewports.entry(*id).or_default();
        v.minimized = Some(p.hidden.contains(id));
    }
    let mut got = Vec::new();
    let mut wait = None;
    let mut out = ctx.run_ui(input, |ui| {
        if p.here == ROOT && !ctx.embed_viewports() {
            let tab = ViewportBuilder::default();
            ctx.show_viewport_deferred(tab_window(), tab, |_, _| {});
        }
        for (surface, w, window) in p.shows {
            let tex = plays.show((1, *surface), (*w, [100.0, 50.0]), *window, ui.ctx());
            got.push(tex.map(|t| t.id()));
        }
        wait = plays.retire(ui.ctx());
    });
    out.textures_delta.clear();
    let delays = out.viewport_output.values().map(|v| v.repaint_delay);
    (delays.min().unwrap_or(Duration::MAX), got, wait)
}

fn pass(ctx: &Context, plays: &mut Plays, time: f64) -> Duration {
    pass_in(ctx, plays, time, false)
}

fn pass_in(ctx: &Context, plays: &mut Plays, time: f64, minimized: bool) -> Duration {
    let all = [ROOT];
    let p = Pass {
        time,
        here: ROOT,
        hidden: &all[..usize::from(minimized)],
        shows: &[(0, 10.0, ROOT)],
    };
    run(ctx, plays, &p).0
}

fn panes(ctx: &Context, plays: &mut Plays, time: f64, widths: &[f32]) {
    let shows: Vec<_> = widths.iter().map(|w| (0, *w, ROOT)).collect();
    let p = Pass {
        time,
        here: ROOT,
        hidden: &[],
        shows: &shows,
    };
    run(ctx, plays, &p);
}

#[test]
fn boards_that_hold_still_wait_for_the_next_change_and_paused_ones_for_nothing() {
    let (ctx, mut plays, f) = (
        Context::default(),
        Plays::default(),
        film(&["", "x"], false),
    );
    plays.load(1, Some(f.clone()), "");
    for t in 0..4 {
        pass(&ctx, &mut plays, f64::from(t) * 0.001);
    }
    let d = pass(&ctx, &mut plays, 0.004);
    assert!(
        d > Duration::from_millis(900) && d <= Duration::from_secs(1),
        "{d:?}"
    );
    pass(&ctx, &mut plays, 1.01);
    assert_eq!(plays.stop(1), Some(1), "the hold passed as one step");
    plays.act(1, Act::Toggle);
    for t in 0..4 {
        pass(&ctx, &mut plays, 1.02 + f64::from(t) * 0.001);
    }
    let n = f.painted.load(Ordering::SeqCst);
    let d = pass(&ctx, &mut plays, 1.1);
    assert!(d > Duration::from_secs(5), "paused: no repaint, {d:?}");
    pass(&ctx, &mut plays, 9.0);
    assert_eq!(f.painted.load(Ordering::SeqCst), n, "an idle worker");
    assert_eq!(plays.stop(1), Some(1), "time stands still");
}

#[test]
fn two_panes_of_different_width_share_the_widest_picture() {
    let (ctx, mut plays) = (Context::default(), Plays::default());
    let f = film(&["", "x"], false);
    plays.load(1, Some(f.clone()), "");
    plays.act(1, Act::Toggle);
    for order in [[800.0, 600.0], [600.0, 800.0]] {
        for t in 0..6 {
            panes(&ctx, &mut plays, f64::from(t) * 0.02, &order);
        }
        settle(&ctx, &mut plays);
        f.widths.lock().unwrap().clear();
        for t in 6..12 {
            panes(&ctx, &mut plays, f64::from(t) * 0.02, &order);
        }
        assert!(f.widths.lock().unwrap().is_empty(), "both are content");
    }
    for t in 12..16 {
        panes(&ctx, &mut plays, f64::from(t) * 0.02, &[600.0]);
    }
    assert_eq!(*f.widths.lock().unwrap(), [600], "alone it is exact again");
}

#[test]
fn two_windows_of_different_width_share_the_widest_picture() {
    let (ctx, mut plays) = (Context::default(), Plays::default());
    ctx.set_embed_viewports(false);
    let f = film(&["", "x"], false);
    plays.load(1, Some(f.clone()), "");
    plays.act(1, Act::Toggle);
    let mut time = 0.0;
    let mut show = |here, width: Option<f32>| {
        time += 0.02;
        let shows = [(0, width.unwrap_or_default(), here)];
        let p = Pass {
            time,
            here,
            hidden: &[],
            shows: &shows[..usize::from(width.is_some())],
        };
        run(&ctx, &mut plays, &p);
        settle(&ctx, &mut plays);
        std::mem::take(&mut *f.widths.lock().unwrap())
    };
    let (main, tab) = (ROOT, tab_window());
    assert_eq!(show(main, Some(800.0)), [800]);
    for _ in 0..3 {
        for (window, width) in [(main, 800.0), (main, 800.0), (tab, 600.0), (tab, 600.0)] {
            let drawn = show(window, Some(width));
            assert!(drawn.is_empty(), "both are content: {drawn:?}");
        }
    }
    for _ in 0..2 {
        show(main, None);
    }
    assert_eq!(show(tab, Some(600.0)), [600], "alone it is exact again");
}

#[test]
fn a_moving_picture_is_smaller_than_a_resting_one() {
    let (ctx, mut plays) = (Context::default(), Plays::default());
    let f = film(&["", "x"], true);
    plays.load(1, Some(f.clone()), "");
    for t in 0..4 {
        panes(&ctx, &mut plays, f64::from(t) * 0.02, &[4000.0]);
    }
    settle(&ctx, &mut plays);
    let moving = f.widths.lock().unwrap().split_off(0);
    assert!(moving.iter().all(|w| *w == 2048), "{moving:?}");
    plays.act(1, Act::Toggle);
    for t in 4..8 {
        panes(&ctx, &mut plays, f64::from(t) * 0.02, &[4000.0]);
    }
    settle(&ctx, &mut plays);
    let resting = f.widths.lock().unwrap().split_off(0);
    assert_eq!(resting, [4000]);
}

#[test]
fn a_frame_that_rests_for_long_is_painted_once() {
    let (ctx, mut plays) = (Context::default(), Plays::default());
    let f = film(&["", "x"], false);
    plays.load(1, Some(f.clone()), "");
    for t in 0..19 {
        panes(&ctx, &mut plays, f64::from(t) * 0.05, &[4000.0]);
    }
    settle(&ctx, &mut plays);
    assert_eq!(*f.widths.lock().unwrap(), [4000]);
}

#[test]
fn a_picture_that_was_not_shown_goes_on_where_it_stopped() {
    let (ctx, mut plays) = (Context::default(), Plays::default());
    plays.load(1, Some(film(&["", "x", "y"], true)), "");
    for t in 0..5 {
        pass(&ctx, &mut plays, f64::from(t) * 0.016);
    }
    let before = plays.slots[&1].at;
    pass(&ctx, &mut plays, 60.0);
    let gone = plays.slots[&1].at - before;
    assert!(gone < 1_200_000_000, "{gone}");
}

#[test]
fn play_starts_a_diagram_again_that_has_run_to_its_end() {
    let (ctx, mut plays) = (Context::default(), Plays::default());
    let f = Fake {
        rests_from: 100_000_000,
        ..fake(&[""], true, 0)
    };
    plays.load(1, Some(Arc::new(f)), "");
    for t in 0..20 {
        pass(&ctx, &mut plays, f64::from(t) * 0.016);
    }
    assert!(!plays.slots[&1].playing, "stops by itself");
    assert!(plays.slots[&1].at >= 100_000_000);
    assert!(plays.act(1, Act::Toggle));
    assert_eq!(plays.slots[&1].at, 0);
    pass(&ctx, &mut plays, 0.4);
    assert!(plays.slots[&1].playing);
}

#[test]
fn a_minimised_window_draws_nothing_and_its_clock_stands_still() {
    let (ctx, mut plays, f) = (Context::default(), Plays::default(), film(&["", "x"], true));
    plays.load(1, Some(f.clone()), "");
    for t in 0..5 {
        pass(&ctx, &mut plays, f64::from(t) * 0.016);
    }
    let at = plays.slots[&1].at;
    pass_in(&ctx, &mut plays, 0.09, true);
    let n = f.painted.load(Ordering::SeqCst);
    for t in 0..5 {
        pass_in(&ctx, &mut plays, 0.1 + f64::from(t) * 0.1, true);
    }
    let d = pass_in(&ctx, &mut plays, 2.0, true);
    assert!(d > Duration::from_secs(5), "no repaint, {d:?}");
    assert_eq!(plays.slots[&1].at, at);
    assert_eq!(f.painted.load(Ordering::SeqCst), n);
    pass(&ctx, &mut plays, 9.0);
    assert_eq!(plays.slots[&1].at, at, "goes on from there");
}

#[test]
fn an_edit_keeps_the_board_and_a_deleted_board_starts_again() {
    let mut plays = Plays::default();
    plays.load(1, Some(film(&["", "x", "y"], false)), "");
    plays.act(1, Act::Board(2));
    plays.load(1, Some(film(&["", "new", "x", "y"], false)), "");
    assert_eq!(plays.stop(1), Some(3));
    assert_eq!(plays.bar(1).unwrap().playing, Some(false));
    plays.load(1, Some(film(&["", "x"], false)), "");
    assert_eq!(plays.stop(1), Some(0));
    plays.act(1, Act::Seek(0.75));
    assert_eq!(plays.stop(1), Some(1));
    plays.load(1, None, "");
    assert_eq!(plays.bar(1), None);
}

fn seen(ctx: &Context, plays: &mut Plays, from: f64, seconds: f64) -> Vec<usize> {
    let mut out = Vec::new();
    for i in 0..(seconds / 0.05) as usize {
        pass(ctx, plays, from + i as f64 * 0.05);
        out.push(plays.stop(1).unwrap());
    }
    out.dedup();
    out
}

#[test]
fn a_followed_link_plays_its_boards_round_until_the_tour_is_asked_for() {
    let (ctx, mut plays) = (Context::default(), Plays::default());
    let boards = ["", "x", "x.1", "x.2"];
    plays.load(1, Some(film(&boards, true)), "");
    pass(&ctx, &mut plays, 0.0);
    assert_eq!(plays.open(1, 1), Some(true), "with a camera of its own");
    let place = |p: &Plays| p.bar(1).unwrap().line.unwrap().at;
    assert!(place(&plays) <= 1.0);
    assert_eq!(seen(&ctx, &mut plays, 0.0, 6.5), [3, 1, 2, 3, 1, 2, 3, 1]);
    plays.load(1, Some(film(&["", "new", "x", "x.1"], true)), "");
    assert_eq!(seen(&ctx, &mut plays, 6.5, 4.0), [2, 3, 2, 3, 2]);
    while plays.busy() {
        plays.poll(&ctx);
    }
    for t in [160.0, 200.0] {
        show_in((&ctx, &mut plays), t, &[], &[]);
    }
    assert!(!plays.known(1));
    plays.load(1, Some(film(&boards, true)), "");
    assert_eq!(seen(&ctx, &mut plays, 200.0, 3.5), [1, 2, 3, 1]);
    plays.act(1, Act::Toggle);
    assert_eq!(seen(&ctx, &mut plays, 204.0, 3.0).len(), 1, "paused");
    plays.act(1, Act::Toggle);
    assert!(seen(&ctx, &mut plays, 207.0, 4.0).contains(&0), "the tour");
    for act in [Act::Board(1), Act::Seek(0.3)] {
        plays.open(1, 1);
        plays.act(1, act);
        assert_eq!(seen(&ctx, &mut plays, 220.0, 3.0), [1], "{act:?}");
        plays.act(1, Act::Toggle);
        assert!(seen(&ctx, &mut plays, 223.0, 4.0).contains(&0), "{act:?}");
    }
}

#[test]
fn a_layer_grows_out_of_its_shape_and_goes_back_into_it() {
    let ctx = Context::default();
    let tex = crate::tiles::split(ColorImage::filled([1, 1], Color32::RED), 8).load(
        &ctx,
        "t",
        TextureOptions::LINEAR,
    );
    let pic = Rect::from_min_size(pos2(10.0, 20.0), vec2(200.0, 100.0));
    let mut z = Zoom {
        from: tex,
        portal: Rect::from_min_max(pos2(0.25, 0.5), pos2(0.5, 1.0)),
        inward: true,
        seconds: 0.8,
        start: Some(1.0),
        seen: (ROOT, 0),
    };
    let [parent, child] = z.poses(pic, 1.0).unwrap();
    assert_eq!(parent.0, pic);
    assert_eq!(child, (within(pic, z.portal), 0.0));
    let [parent, child] = z.poses(pic, 1.0 + 0.8 * 0.999).unwrap();
    assert!((child.0.width() - 200.0).abs() < 1.0 && child.1 > 0.99);
    assert!((parent.0.width() - 800.0).abs() < 5.0);
    assert!(z.poses(pic, 2.0).is_none());
    for (part, alpha) in [(0.25, 0.0625), (0.5, 0.5), (0.75, 0.9375)] {
        let [_, child] = z.poses(pic, 1.0 + 0.8 * part).unwrap();
        assert!((child.1 - alpha).abs() < 1e-4, "{part}: {}", child.1);
    }
    z.inward = false;
    let [parent, child] = z.poses(pic, 1.0).unwrap();
    assert_eq!((child.0, child.1), (pic, 1.0));
    assert!((parent.0.width() - 800.0).abs() < 1.0);
}

#[test]
fn frames_stay_inside_the_texture_and_pixel_limits() {
    let width = |want, size| frame_width(want, size, 8192, MAX_FRAME_PIXELS);
    assert_eq!(width(500.0, [100.0, 50.0]), 500);
    assert_eq!(width(4000.0, [100.0, 1000.0]), 819);
    let w = width(8000.0, [100.0, 100.0]);
    assert!(w * w <= 8 << 20);
}

fn show_in(
    (ctx, plays): (&Context, &mut Plays),
    time: f64,
    hidden: &[ViewportId],
    shows: &[(usize, f32, ViewportId)],
) -> Vec<Option<TextureId>> {
    let p = Pass {
        time,
        here: ROOT,
        hidden,
        shows,
    };
    run(ctx, plays, &p).1
}

#[test]
fn the_diagram_window_has_its_own_visibility() {
    let window = ViewportId::from_hash_of("diagram window");
    let count = |hidden: &[ViewportId]| {
        let (ctx, mut plays) = (Context::default(), Plays::default());
        let f = film(&["", "x"], true);
        plays.load(1, Some(f.clone()), "");
        for t in 0..10 {
            let shows = [(0, 10.0, ROOT), (2, 20.0, window)];
            show_in((&ctx, &mut plays), f64::from(t) * 0.02, hidden, &shows);
        }
        let of = |w: u32| f.widths.lock().unwrap().iter().filter(|v| **v == w).count();
        (of(10), of(20), plays.slots[&1].at)
    };
    let (note, own, at) = count(&[window]);
    assert!(note > 5 && own == 0 && at > 0, "{note} {own} {at}");
    let (note, own, at) = count(&[ROOT]);
    assert!(note == 0 && own > 5 && at > 0, "{note} {own} {at}");
    assert_eq!(count(&[ROOT, window]), (0, 0, 0));
}

#[test]
fn a_frame_for_the_diagram_window_wakes_the_minimised_main_window() {
    let (ctx, mut plays) = (Context::default(), Plays::default());
    let woken: Arc<Mutex<Vec<ViewportId>>> = Arc::default();
    let log = woken.clone();
    ctx.set_request_repaint_callback(move |i| log.lock().unwrap().push(i.viewport_id));
    plays.load(1, Some(film(&["", "x"], true)), "");
    let shows = [(2, 20.0, ViewportId::from_hash_of("diagram window"))];
    for t in 0..3 {
        show_in((&ctx, &mut plays), f64::from(t) * 0.1, &[ROOT], &shows);
        settle(&ctx, &mut plays);
        std::thread::sleep(Duration::from_millis(20));
        let woken = std::mem::take(&mut *woken.lock().unwrap());
        assert!(
            woken.contains(&ROOT),
            "its next pass asks for the next frame"
        );
    }
}

#[test]
fn a_frame_wakes_only_the_windows_that_show_it() {
    let (ctx, mut plays) = (Context::default(), Plays::default());
    let woken: Arc<Mutex<Vec<ViewportId>>> = Arc::default();
    let log = woken.clone();
    ctx.set_request_repaint_callback(move |i| log.lock().unwrap().push(i.viewport_id));
    ctx.set_embed_viewports(false);
    let (a, b) = (ROOT, tab_window());
    plays.load(1, Some(film(&["", "x"], true)), "");
    let mut time = 0.0;
    let mut show = |here, seek: Option<f32>, shown: bool| {
        time += 0.1;
        if let Some(to) = seek {
            plays.act(1, Act::Seek(to));
        }
        let shows = [(0, 10.0, here)];
        let p = Pass {
            time,
            here,
            hidden: &[],
            shows: &shows[..usize::from(shown)],
        };
        run(&ctx, &mut plays, &p);
        settle(&ctx, &mut plays);
        std::thread::sleep(Duration::from_millis(20));
        std::mem::take(&mut *woken.lock().unwrap())
    };
    let rest = |show: &mut dyn FnMut(ViewportId, Option<f32>, bool) -> Vec<ViewportId>, b_shows| {
        for _ in 0..4 {
            show(a, None, true);
            show(b, None, b_shows);
        }
        assert_eq!(show(a, None, true), [], "idle");
    };
    assert_eq!(show(a, Some(0.1), true), [a]);
    rest(&mut show, true);
    assert_eq!(show(a, Some(0.7), true), [a, b]);
    rest(&mut show, false);
    assert_eq!(show(a, Some(0.2), true), [a], "b shows something else now");
    assert_eq!(crate::platform_egui::wakes(&ctx), 0);
}

#[test]
fn the_old_frame_stays_until_the_new_film_has_one() {
    let (ctx, mut plays) = (Context::default(), Plays::default());
    let note = [(0, 10.0, ROOT)];
    plays.load(1, Some(film(&["", "x"], true)), "");
    assert_eq!(show_in((&ctx, &mut plays), 0.0, &[], &note), [None]);
    let old = show_in((&ctx, &mut plays), 0.02, &[], &note);
    assert!(old[0].is_some());
    plays.load(1, Some(film(&["", "x", "y"], true)), "");
    assert_eq!(show_in((&ctx, &mut plays), 0.04, &[], &note), old);
}

#[test]
fn another_place_starts_with_the_newest_frame_there_is() {
    let (ctx, mut plays) = (Context::default(), Plays::default());
    let f = film(&["", "x"], false);
    plays.load(1, Some(f.clone()), "");
    plays.act(1, Act::Board(1));
    let mut show = |t: f64, shows: &[_]| show_in((&ctx, &mut plays), t, &[], shows);
    show(0.0, &[(0, 10.0, ROOT)]);
    let note = show(0.02, &[(0, 10.0, ROOT)])[0];
    let both = |w: f32| [(0, 10.0, ROOT), (2, w, ROOT)];
    let first = show(0.04, &both(0.0));
    assert!(note.is_some());
    assert_eq!(first[1], note, "the window has no size yet");
    assert_eq!(*f.widths.lock().unwrap(), [10], "and asks for nothing");
    assert_eq!(show(0.06, &both(30.0))[1], note);
    let own = show(0.5, &both(30.0));
    assert_eq!(own[0], note, "each its own size");
    assert_ne!(own[1], note);
}

#[test]
fn a_frame_that_fails_stops_the_film_and_says_so() {
    let (ctx, mut plays, f) = (Context::default(), Plays::default(), film(&["", "x"], true));
    plays.load(1, Some(f.clone()), "");
    f.fails.store(true, Ordering::SeqCst);
    for t in 0..3 {
        pass(&ctx, &mut plays, f64::from(t) * 0.02);
    }
    let bar = plays.bar(1).unwrap();
    assert_eq!(bar.playing, Some(false));
    assert!(bar.trouble.unwrap().contains("no such glyph"));
    assert!(plays.take_news() && !plays.take_news(), "once");
    let n = f.painted.load(Ordering::SeqCst);
    pass(&ctx, &mut plays, 1.0);
    assert_eq!(
        f.painted.load(Ordering::SeqCst),
        n,
        "no second try by itself"
    );
    f.fails.store(false, Ordering::SeqCst);
    assert!(plays.act(1, Act::Toggle));
    for t in 0..3 {
        pass(&ctx, &mut plays, 2.0 + f64::from(t) * 0.02);
    }
    let bar = plays.bar(1).unwrap();
    assert_eq!((bar.playing, bar.trouble), (Some(true), None));
    assert!(f.painted.load(Ordering::SeqCst) > n);
}

#[test]
fn a_film_without_boards_has_a_button_and_no_line_also_after_it_was_stopped() {
    let (ctx, mut plays, f) = (Context::default(), Plays::default(), film(&[""], true));
    plays.load(1, Some(f.clone()), "");
    pass(&ctx, &mut plays, 0.0);
    let bar = plays.bar(1).unwrap();
    assert!(bar.playing == Some(true) && bar.line.is_none());
    assert!(!plays.act(1, Act::Board(0)) && !plays.act(1, Act::Seek(0.5)));
    f.fails.store(true, Ordering::SeqCst);
    for t in 1..4 {
        pass(&ctx, &mut plays, f64::from(t) * 0.02);
    }
    let bar = plays.bar(1).unwrap();
    assert!(bar.trouble.is_some() && bar.line.is_none() && plays.troubled(1));
    f.fails.store(false, Ordering::SeqCst);
    assert!(plays.act(1, Act::Toggle));
    assert_eq!(plays.bar(1).unwrap().playing, Some(true));
    assert!(!plays.troubled(1));
}

#[test]
fn a_slow_film_is_paused_and_says_so_until_an_edit_or_the_button() {
    let (ctx, mut plays) = (Context::default(), Plays::default());
    let slow = slow_film(&["", "x"], true, 260);
    plays.load(1, Some(slow.clone()), "");
    let mut time = 0.0;
    let mut show = |plays: &mut Plays, n: usize| {
        for _ in 0..n {
            time += 0.3;
            pass(&ctx, plays, time);
        }
        plays.bar(1).unwrap()
    };
    assert_eq!(show(&mut plays, 3).playing, Some(true), "two slow frames");
    let bar = show(&mut plays, 1);
    assert_eq!(bar.playing, Some(false));
    assert!(bar.trouble.is_some());
    show(&mut plays, 2);
    let n = slow.painted.load(Ordering::SeqCst);
    show(&mut plays, 3);
    assert_eq!(slow.painted.load(Ordering::SeqCst), n, "it rests");
    plays.load(1, Some(film(&["", "x"], true)), "");
    let bar = show(&mut plays, 6);
    assert_eq!((bar.playing, bar.trouble), (Some(true), None));
}

#[test]
fn films_and_frames_are_given_back_after_a_while() {
    let (ctx, mut plays) = (Context::default(), Plays::default());
    ctx.set_embed_viewports(false);
    let tab = tab_window();
    plays.load(1, Some(film(&["", "x"], false)), "");
    plays.act(1, Act::Board(1));
    let mut show = |time: f64, here, shows: &[_]| {
        let p = Pass {
            time,
            here,
            hidden: &[],
            shows,
        };
        let wait = run(&ctx, &mut plays, &p).2;
        let play = plays.slots.get(&1);
        let faces = play.map(|p| p.faces.each_ref().map(|f| f.tex.is_some()));
        (wait.map(|w| (w * 1000.0).round() / 1000.0), faces)
    };
    let both = [(0, 10.0, ROOT), (2, 20.0, ROOT)];
    for t in 0..3 {
        show(f64::from(t), ROOT, &both);
    }
    let all = Some([true, false, true]);
    assert_eq!(show(50.0, ROOT, &both), (None, all), "both are on screen");
    assert_eq!(show(60.0, ROOT, &both[..1]), (Some(20.0), all));
    let one = Some([true, false, false]);
    assert_eq!(show(80.0, ROOT, &both[..1]), (None, one));
    assert_eq!(show(90.0, tab, &both[..1]).0, None);
    let alone = show(200.0, ROOT, &[]);
    assert_eq!(alone, (None, one), "the other window still has it");
    assert_eq!(show(201.0, tab, &[]).0, Some(29.0));
    assert_eq!(show(220.0, ROOT, &[]), (Some(10.0), one));
    assert_eq!(show(230.0, ROOT, &[]), (None, None));
    plays.load(1, Some(film(&["", "x"], false)), "");
    assert_eq!(plays.board(1), Some("x"), "its place is kept");
}

#[test]
fn a_hold_stands_still_while_the_picture_is_scrolled_away() {
    let (ctx, mut plays) = (Context::default(), Plays::default());
    plays.load(1, Some(film(&["", "x"], false)), "");
    let note = [(0, 10.0, ROOT)];
    for t in 0..3 {
        show_in((&ctx, &mut plays), f64::from(t) * 0.1, &[], &note);
    }
    let at = plays.slots[&1].at;
    for t in 3..7 {
        show_in((&ctx, &mut plays), f64::from(t) * 0.1, &[], &[]);
    }
    show_in((&ctx, &mut plays), 0.7, &[], &note);
    assert_eq!(plays.slots[&1].at, at);
    show_in((&ctx, &mut plays), 1.0, &[], &note);
    assert_eq!(
        plays.slots[&1].at,
        at + 300_000_000,
        "an idle window goes on"
    );
}

#[test]
fn the_note_rests_under_the_fullscreen_viewer() {
    let (ctx, mut plays, f) = (Context::default(), Plays::default(), film(&["", "x"], true));
    plays.load(1, Some(f.clone()), "");
    let both = [(0, 10.0, ROOT), (1, 50.0, ROOT)];
    for t in 0..8 {
        show_in((&ctx, &mut plays), f64::from(t) * 0.02, &[], &both);
    }
    let of = |w: u32| f.widths.lock().unwrap().iter().filter(|v| **v == w).count();
    assert_eq!(of(10), 1, "only before the viewer was there");
    assert!(of(50) > 5);
    for t in 8..12 {
        show_in((&ctx, &mut plays), f64::from(t) * 0.02, &[], &both[..1]);
    }
    assert!(of(10) > 2);
}

#[test]
fn a_way_without_length_ends() {
    let mut p = Play::new(film(&["", "x"], true), true);
    for (parts, again, end) in [
        (vec![5..5, 7..7], 0, 5),
        (vec![0..4, 7..7], 1, 7),
        (vec![0..4, 10..13, 20..22], 1, 11),
    ] {
        p.at = parts[0].start;
        let (first, whole) = parts.split_at(again);
        let way = Way::new(None, first.to_vec(), whole.to_vec(), 0..0);
        p.way = Some((way, 0));
        p.step(4 + 5_000_000_000_000_000 * 5 + 1);
        assert_eq!(p.at, end);
        p.step(0);
        assert_eq!(p.at, end);
    }
}

#[test]
fn a_way_always_ends_in_a_part_to_repeat() {
    for first in [Vec::new(), vec![0..4, 4..9]] {
        let n = first.len();
        let way = Way::new(None, first, Vec::new(), 20..30);
        assert_eq!((way.again, way.parts.len(), way.round), (n, n + 1, false));
        assert_eq!(way.parts[way.again], 20..30);
    }
}

#[test]
fn the_line_has_one_piece_for_every_board_with_a_gap_between_them() {
    let line = Rect::from_min_size(pos2(10.0, 5.0), vec2(300.0, 3.0));
    let ends = |starts: &[f32]| -> Vec<[f32; 2]> {
        let all = pieces(line, starts);
        assert!(all.iter().all(|p| p.y_range() == line.y_range()));
        all.iter().map(|p| [p.min.x, p.max.x]).collect()
    };
    assert_eq!(ends(&[]), [[10.0, 310.0]]);
    assert_eq!(
        ends(&[0.5, 0.75]),
        [[10.0, 157.5], [162.5, 232.5], [237.5, 310.0]]
    );
    assert_eq!(ends(&[0.01, 0.99]), [[10.0, 310.0]], "too short for a gap");
    let many: Vec<f32> = (1..200).map(|i| i as f32 / 200.0).collect();
    assert!(ends(&many).iter().all(|[a, b]| b - a >= 5.0));
}

fn draw_line(
    ctx: &Context,
    plays: &mut Plays,
    time: f64,
    r: Rect,
) -> (Duration, Vec<(Rect, Color32)>) {
    settle(ctx, plays);
    let mut input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))),
        time: Some(time),
        ..Default::default()
    };
    input.viewports.entry(ROOT).or_default();
    let look = Look {
        text: Color32::WHITE,
        fill: Color32::GRAY,
    };
    let mut out = ctx.run_ui(input, |ui| {
        plays.show((1, 0), (10.0, [100.0, 50.0]), ROOT, ui.ctx());
        let state = plays.bar(1).unwrap();
        let line = state.line.as_ref().unwrap();
        let id = egui::Id::NULL.with("line");
        scrub(ui, r, line, &state, id, &look, &mut Vec::new());
    });
    out.textures_delta.clear();
    let delays = out.viewport_output.values().map(|v| v.repaint_delay);
    let rects = out.shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::Rect(r) if r.rect.is_positive() => Some((r.rect, r.fill)),
        _ => None,
    });
    (delays.min().unwrap_or(Duration::MAX), rects.collect())
}

#[test]
fn the_line_shows_its_pieces_without_the_mouse_and_fills_while_a_board_rests() {
    let (ctx, mut plays) = (Context::default(), Plays::default());
    let f = film(&["", "x"], false);
    plays.load(1, Some(f.clone()), "");
    let wide = Rect::from_min_size(pos2(10.0, 50.0), vec2(200.0, 6.0));
    for t in 0..4 {
        draw_line(&ctx, &mut plays, f64::from(t) * 0.001, wide);
    }
    let painted = f.painted.load(Ordering::SeqCst);
    let ms = Duration::from_millis;
    let (wait, rects) = draw_line(&ctx, &mut plays, 0.4, wide);
    let track = rects[0].1;
    let of = |on: bool| -> Vec<[f32; 2]> {
        let some = rects.iter().filter(|(_, c)| (*c == track) == on);
        some.map(|(r, _)| [r.min.x, r.max.x]).collect()
    };
    assert_eq!(of(true), [[10.0, 107.5], [112.5, 210.0]]);
    let done = of(false);
    assert_eq!(done.len(), 1);
    assert!((done[0][1] - 50.0).abs() < 1.0, "{done:?}");
    assert!(wait > ms(200) && wait <= ms(250), "four a second: {wait:?}");
    let narrow = wide.with_max_x(15.0);
    let (wait, _) = draw_line(&ctx, &mut plays, 0.42, narrow);
    assert!(wait > ms(300) && wait < ms(390), "a whole point: {wait:?}");
    let away = wide.translate(vec2(0.0, 900.0));
    let (wait, _) = draw_line(&ctx, &mut plays, 0.42, away);
    assert!(wait > ms(500), "scrolled away: {wait:?}");
    assert_eq!(f.painted.load(Ordering::SeqCst), painted, "no new picture");
    plays.act(1, Act::Toggle);
    for t in 0..4 {
        draw_line(&ctx, &mut plays, 0.61 + f64::from(t) * 0.001, wide);
    }
    let (wait, _) = draw_line(&ctx, &mut plays, 0.7, wide);
    assert!(wait > Duration::from_secs(5), "paused: {wait:?}");
}

#[test]
fn without_autoplay_nothing_moves_until_play_is_pressed() {
    for boards in [&["", "x"][..], &[""]] {
        let (ctx, mut plays, f) = (Context::default(), Plays::default(), film(boards, true));
        plays.set(false, 1.0);
        plays.load(1, Some(f.clone()), "");
        assert_eq!(plays.bar(1).unwrap().playing, Some(false), "{boards:?}");
        for t in 0..4 {
            pass(&ctx, &mut plays, f64::from(t) * 0.02);
        }
        let d = pass(&ctx, &mut plays, 0.5);
        assert!(d > Duration::from_secs(5), "no repaint, {d:?}");
        assert_eq!(f.painted.load(Ordering::SeqCst), 1, "one still picture");
        plays.act(1, Act::Toggle);
        assert_eq!(plays.bar(1).unwrap().playing, Some(true));
        for t in 0..4 {
            pass(&ctx, &mut plays, 0.6 + f64::from(t) * 0.02);
        }
        assert!(plays.slots[&1].at > 0, "{boards:?}");
        plays.load(1, Some(film(boards, true)), "");
        assert_eq!(plays.bar(1).unwrap().playing, Some(true), "after an edit");
        plays.act(1, Act::Toggle);
        assert_eq!(plays.bar(1).unwrap().playing, Some(false));
    }
}

#[test]
fn the_autoplay_switch_reaches_the_diagrams_on_the_page() {
    let mut plays = Plays::default();
    plays.set(false, 1.0);
    plays.load(1, Some(film(&["", "x"], true)), "");
    assert!(plays.set(true, 1.0));
    assert_eq!(plays.bar(1).unwrap().playing, Some(true));
    assert!(!plays.set(true, 2.0), "the speed is no new picture");
    assert!(plays.set(false, 2.0));
    assert_eq!(plays.bar(1).unwrap().playing, Some(false));
}

#[test]
fn a_paused_diagram_that_failed_does_not_start_with_the_next_edit() {
    for running in [false, true] {
        let (ctx, mut plays) = (Context::default(), Plays::default());
        plays.set(running, 1.0);
        let f = film(&["", "x"], true);
        f.fails.store(true, Ordering::SeqCst);
        plays.load(1, Some(f), "");
        pass(&ctx, &mut plays, 0.0);
        settle(&ctx, &mut plays);
        assert!(plays.troubled(1));
        plays.load(1, Some(film(&["", "x"], true)), "");
        assert_eq!(plays.bar(1).unwrap().playing, Some(running));
    }
}

#[test]
fn the_autoplay_switch_also_counts_for_a_diagram_that_failed() {
    for on in [false, true] {
        let (ctx, mut plays) = (Context::default(), Plays::default());
        plays.set(!on, 1.0);
        let f = film(&["", "x"], true);
        f.fails.store(true, Ordering::SeqCst);
        plays.load(1, Some(f), "");
        pass(&ctx, &mut plays, 0.0);
        settle(&ctx, &mut plays);
        assert!(plays.troubled(1));
        plays.set(on, 1.0);
        plays.load(1, Some(film(&["", "x"], true)), "");
        assert_eq!(plays.bar(1).unwrap().playing, Some(on));
    }
}

#[test]
fn a_ride_that_is_stopped_ends_at_the_board_it_goes_to() {
    for by_switch in [false, true] {
        let (ctx, mut plays) = (Context::default(), Plays::default());
        plays.set(by_switch, 1.0);
        let f = film(&["", "x"], true);
        plays.load(1, Some(f.clone()), "");
        pass(&ctx, &mut plays, 0.0);
        plays.open(1, 1);
        pass(&ctx, &mut plays, 0.02);
        settle(&ctx, &mut plays);
        assert!(plays.slots[&1].at >= 2_000_000_000, "on the way");
        if by_switch {
            plays.set(false, 1.0);
        } else {
            f.fails.store(true, Ordering::SeqCst);
            pass(&ctx, &mut plays, 0.06);
            settle(&ctx, &mut plays);
            assert!(plays.troubled(1));
        }
        assert_eq!(plays.slots[&1].at, 1_000_000_000);
        assert_eq!(plays.bar(1).unwrap().playing, Some(false));
    }
}

#[test]
fn a_link_in_a_paused_diagram_zooms_and_then_rests() {
    let (ctx, mut plays) = (Context::default(), Plays::default());
    plays.set(false, 1.0);
    plays.load(1, Some(film(&["", "x"], true)), "");
    pass(&ctx, &mut plays, 0.0);
    assert_eq!(plays.open(1, 1), Some(true), "with the camera");
    assert_eq!(plays.bar(1).unwrap().playing, Some(false));
    let zoom = plays.slots[&1].at;
    pass(&ctx, &mut plays, 0.02);
    pass(&ctx, &mut plays, 0.1);
    assert!(plays.slots[&1].at > zoom, "the camera moves");
    for t in 0..20 {
        pass(&ctx, &mut plays, 0.2 + f64::from(t) * 0.05);
    }
    assert_eq!(plays.slots[&1].at, 1_000_000_000, "rests at the board");
    plays.act(1, Act::Toggle);
    assert_eq!(plays.bar(1).unwrap().playing, Some(true));
}

#[test]
fn the_speed_is_that_of_the_setting() {
    for (speed, want) in [
        (0.5, 0.5),
        (2.0, 2.0),
        (f32::NAN, 1.0),
        (0.0, 0.1),
        (1e9, 5.0),
    ] {
        let (ctx, mut plays) = (Context::default(), Plays::default());
        plays.set(true, speed);
        let nine: Vec<String> = (0..9).map(|i| i.to_string()).collect();
        let nine: Vec<&str> = nine.iter().map(String::as_str).collect();
        plays.load(1, Some(film(&nine, true)), "");
        for t in 0..=50 {
            pass(&ctx, &mut plays, f64::from(t) * 0.02);
        }
        let at = plays.slots[&1].at as f64 / NS;
        assert!((at - want).abs() < 0.05 * want, "{speed}: {at}");
    }
}
