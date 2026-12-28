use crate::bignote_perf::status_mb;
use crate::common::*;
use egui::Event;
use iron_sheets::App;
use iron_sheets::command::Command;
use iron_sheets::state::AppOptions;
use iron_sheets_core::config::ViewMode;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

fn private_mb() -> f64 {
    status_mb("RssAnon:") + status_mb("VmSwap:")
}

struct Run {
    ctx: egui::Context,
    app: App,
    n: u64,
}

impl Run {
    fn new(o: AppOptions) -> (Run, f64) {
        let t = Instant::now();
        let ctx = egui::Context::default();
        let app = App::new(&ctx, o);
        (Run { ctx, app, n: 0 }, ms(t.elapsed()))
    }

    fn frame(&mut self, events: Vec<Event>) -> f64 {
        self.n += 1;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1100.0, 720.0),
            )),
            time: Some(self.n as f64 / 60.0),
            events,
            focused: true,
            ..Default::default()
        };
        let t = Instant::now();
        let mut out = self.ctx.run_ui(input, |ui| self.app.frame(ui));
        drop(
            self.ctx
                .tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point),
        );
        out.textures_delta.clear();
        ms(t.elapsed())
    }

    fn indexed(&self) -> bool {
        let i = &self.app.state.indexer;
        i.idle() && !i.status().scanning && i.status().last_scan_ms > 0.0
    }

    fn paced(&mut self, events: Vec<Event>) -> f64 {
        let t = Instant::now();
        let f = self.frame(events);
        std::thread::sleep(Duration::from_millis(16).saturating_sub(t.elapsed()));
        f
    }

    fn frames(&mut self, n: usize) -> f64 {
        (0..n).map(|_| self.paced(vec![])).fold(0.0, f64::max)
    }

    fn run(&mut self, c: Command) -> f64 {
        self.app.state.commands.push(c);
        self.frames(12)
    }

    fn open(&mut self, path: PathBuf, mode: ViewMode) -> f64 {
        let a = self.run(Command::OpenPath {
            path,
            new_tab: true,
            line: None,
        });
        a.max(self.run(Command::SetViewMode(mode)))
    }
}

fn threads() -> BTreeMap<String, (usize, f64)> {
    let mut out: BTreeMap<String, (usize, f64)> = BTreeMap::new();
    for t in std::fs::read_dir("/proc/self/task")
        .into_iter()
        .flatten()
        .flatten()
    {
        let read = |f: &str| std::fs::read_to_string(t.path().join(f)).unwrap_or_default();
        let ns: f64 = read("schedstat")
            .split(' ')
            .next()
            .and_then(|n| n.parse().ok())
            .unwrap_or(0.0);
        let e = out.entry(read("comm").trim().to_string()).or_default();
        e.0 += 1;
        e.1 += ns / 1e6;
    }
    out
}

fn many(fx: &Fx, dirs: usize, each: usize) {
    for d in 0..dirs {
        let dir = fx.notes().join(format!("d{d:03}"));
        std::fs::create_dir_all(&dir).expect("mkdir");
        for n in 0..each {
            let text = format!(
                "# N {n}\n\n[[n{d:03}-000]] #t{}\n\n{}",
                n % 5,
                "Some words of an ordinary note.\n".repeat(20)
            );
            std::fs::write(dir.join(format!("n{d:03}-{n:03}.md")), text).expect("write");
        }
    }
}

fn start(what: &str, o: AppOptions) -> Run {
    let (mem, before) = (private_mb(), threads());
    let (mut r, new) = Run::new(o);
    let first = r.frame(vec![]);
    let t = Instant::now();
    let mut index = None;
    let after: Vec<f64> = (0..30)
        .map(|_| {
            let f = r.paced(vec![]);
            if r.indexed() {
                index.get_or_insert(ms(t.elapsed()));
            }
            f
        })
        .collect();
    let worst = after.iter().copied().fold(0.0, f64::max);
    let at = after.iter().position(|f| *f == worst).unwrap_or(0) + 2;
    let now: Vec<String> = threads()
        .into_iter()
        .filter(|(k, v)| before.get(k).is_none_or(|b| b.0 < v.0))
        .map(|(k, v)| format!("{k} x{} {:.1}", v.0, v.1))
        .collect();
    let early = private_mb() - mem;
    while !r.indexed() {
        r.paced(vec![]);
        assert!(t.elapsed() < Duration::from_secs(60), "index");
    }
    let index = index.unwrap_or(ms(t.elapsed()));
    r.frames(120);
    let marks: Vec<String> = r
        .app
        .state
        .perf
        .milestones
        .iter()
        .map(|(n, t)| format!("{n} {t:.1}"))
        .collect();
    eprintln!(
        "START {what}: new {new:.1}, first frame {first:.1}, sum {:.1} ms; next 30: longest {worst:.1} (frame {at}); index {index:.0} ms; private +{early:.0} MB, after 2 s +{:.0} MB\n  marks: {}\n  threads (CPU ms): {}",
        new + first,
        private_mb() - mem,
        marks.join(", "),
        now.join(", ")
    );
    r
}

fn opts(fx: &Fx) -> AppOptions {
    let mut o = fx.opts(vec![fx.notes()]);
    o.index_start_timeout = Duration::from_secs(1);
    o
}

#[test]
fn start_small() {
    let fx = Fx::new();
    start("small, first ever", opts(&fx)).app.on_quit();
    for _ in 0..3 {
        start("small, again", opts(&fx)).app.on_quit();
    }
}

#[test]
fn start_20k() {
    let fx = Fx::new();
    many(&fx, 200, 100);
    for run in ["cold", "warm", "warm", "warm"] {
        start(&format!("20k {run}"), opts(&fx)).app.on_quit();
    }
}

#[test]
fn start_tabs() {
    let fx = Fx::new();
    many(&fx, 2, 100);
    let (mut r, _) = Run::new(opts(&fx));
    for n in 0..100 {
        r.app.state.commands.push(Command::OpenPath {
            path: fx
                .notes()
                .join(format!("d{:03}/n{:03}-{n:03}.md", n % 2, n % 2)),
            new_tab: true,
            line: None,
        });
        r.frames(3);
    }
    r.app.on_quit();
    drop(r);
    for mode in [ViewMode::Source, ViewMode::Split] {
        for _ in 0..3 {
            let mut r = start(&format!("100 tabs, {mode:?}"), opts(&fx));
            assert_eq!(r.app.state.tabs.tabs.len(), 100);
            r.run(Command::SetViewMode(mode));
            r.app.on_quit();
        }
    }
}

#[test]
#[ignore = "minutes long, prints numbers only"]
fn start_day() {
    let fx = Fx::new();
    many(&fx, 20, 100);
    let kinds: Vec<(&str, PathBuf, String, ViewMode)> = [
        (
            "text",
            "Text.md",
            crate::general::note_100k(),
            ViewMode::Split,
        ),
        (
            "math",
            "Formulas.md",
            (0..300)
                .map(|i| format!("Line $x_{i} + sum_(k=1)^{i} k$\n\n$$ frac({i}, 2) $$\n\n"))
                .collect(),
            ViewMode::Split,
        ),
        (
            "code",
            "Code.md",
            (0..60)
                .map(|i| format!("```rust\nfn f{i}() {{ let x = {i}; }}\n```\n\n"))
                .collect(),
            ViewMode::Split,
        ),
        (
            "mermaid",
            "Diagram.md",
            (0..5)
                .map(|i| format!("```mermaid\ngraph TD\nA{i}-->B{i}\nB{i}-->C\n```\n\n"))
                .collect(),
            ViewMode::Split,
        ),
        (
            "typst",
            "Paper.typ",
            "= Head\n\nSome words $x^2$ and more.\n\n".repeat(400),
            ViewMode::Split,
        ),
    ]
    .into_iter()
    .map(|(k, n, t, m)| (k, fx.notes().join(n), t, m))
    .collect();
    for (_, p, t, _) in &kinds {
        std::fs::write(p, t).expect("write");
    }
    let mut r = start("2000 notes", opts(&fx));
    let mem = || (private_mb(), status_mb("VmRSS:"));
    eprintln!("DAY start: {:.0} / {:.0} MB", mem().0, mem().1);
    for (kind, path, _, mode) in &kinds {
        let worst = r.open(path.clone(), *mode);
        r.frames(200);
        let open = mem();
        r.run(Command::CloseAllTabs);
        r.frames(200);
        eprintln!(
            "DAY {kind}: longest frame {worst:.1} ms, open {:.0} / {:.0}, closed {:.0} / {:.0} MB",
            open.0,
            open.1,
            mem().0,
            mem().1
        );
    }
    let rounds = std::env::var("ROUNDS").ok().and_then(|n| n.parse().ok());
    for round in 0..rounds.unwrap_or(30) {
        let mut worst = 0.0f64;
        for (_, path, _, mode) in &kinds {
            worst = worst.max(r.open(path.clone(), *mode));
            r.app.state.focus_editor = true;
            r.frames(2);
            for c in "some typed words ".chars() {
                worst = worst.max(r.paced(vec![Event::Text(c.into())]));
                r.frames(2);
            }
            r.frames(20);
        }
        let query = Some(format!("words {}", round % 7));
        worst = worst.max(r.run(Command::GlobalSearch { query }));
        r.frames(20);
        for n in 0..5 {
            let name = format!("d{:03}/n{:03}-{n:03}.md", round % 20, round % 20);
            worst = worst.max(r.open(fx.notes().join(name), ViewMode::Live));
        }
        worst = worst.max(r.run(Command::CloseAllTabs));
        r.frames(30);
        if round % 5 == 0 {
            eprintln!(
                "DAY round {round}: longest frame {worst:.1} ms, {:.0} / {:.0} MB, {} threads",
                mem().0,
                mem().1,
                threads().values().map(|t| t.0).sum::<usize>()
            );
        }
    }
}

#[test]
#[ignore = "minutes long, prints numbers only"]
fn start_loops() {
    let only = std::env::var("LOOP").unwrap_or_default();
    let table = format!("| a | b |\n|-|-|\n{}", "| some | words |\n".repeat(60));
    for (kind, name, before, typed, after, mode) in [
        (
            "formula",
            "Long.md",
            "Top\n\n$$ x ",
            "+ a_1 + b^2 + sum_k c + d + e + f + g + h + sqrt(z) + 1 \\ ",
            " $$\n\nBelow.\n",
            ViewMode::Split,
        ),
        (
            "table",
            "Table.md",
            table.as_str(),
            "words and | more | ",
            "|\n",
            ViewMode::Split,
        ),
        (
            "mermaid",
            "Diagram.md",
            "```mermaid\ngraph TD\nA-->B\nB-->C[",
            "words in the box ",
            "]\n```\n",
            ViewMode::Split,
        ),
        (
            "typst",
            "Paper.typ",
            "= Head\n\n",
            "Some $x^2$ words. ",
            "\n\nThe end.\n",
            ViewMode::Split,
        ),
        (
            "live",
            "Live.md",
            "Top\n\n",
            "Some words, $x^2$ and [a link](b). ",
            "\n\nThe end.\n",
            ViewMode::Live,
        ),
    ] {
        if !kind.starts_with(&only) {
            continue;
        }
        let fx = Fx::new();
        let path = fx.notes().join(name);
        std::fs::write(&path, format!("{before}{after}")).expect("write");
        let mut r = Run::new(opts(&fx)).0;
        r.open(path, mode);
        let tab = r.app.state.tabs.active_tab_mut().expect("tab");
        tab.pending_cursor = Some(before.len()..before.len());
        r.app.state.focus_editor = true;
        r.frames(60);
        let mut line = format!("LOOP {kind}: private {:.0}", private_mb());
        for (n, c) in typed.chars().cycle().take(1500).enumerate() {
            r.paced(vec![Event::Text(c.into())]);
            r.frames(3);
            if n % 300 == 299 {
                line.push_str(&format!(" -> {:.0}", private_mb()));
            }
        }
        r.run(Command::CloseAllTabs);
        r.frames(200);
        eprintln!("{line} MB, closed {:.0}", private_mb());
    }
}

#[test]
#[ignore = "minutes long, prints numbers only"]
fn start_many_notes() {
    let fx = Fx::new();
    many(&fx, 10, 100);
    let mut r = start("1000 notes", opts(&fx));
    for n in 0..1000 {
        let name = format!("d{:03}/n{:03}-{:03}.md", n / 100, n / 100, n % 100);
        r.app.state.commands.push(Command::OpenPath {
            path: fx.notes().join(name),
            new_tab: true,
            line: None,
        });
        r.app
            .state
            .commands
            .push(Command::SetViewMode(ViewMode::Split));
        r.frames(6);
        if n % 10 == 9 {
            r.app.state.commands.push(Command::CloseAllTabs);
            r.frames(4);
        }
        if n % 200 == 199 {
            eprintln!("LOOP {} notes: private {:.0} MB", n + 1, private_mb());
        }
    }
}
