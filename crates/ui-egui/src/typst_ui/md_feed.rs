use crossbeam_channel::{Receiver, Sender, unbounded};
use iron_sheets_core::config::MathSyntax;
use iron_sheets_core::index::{Index, lexical_join};
use iron_sheets_typst::Engine;
use parking_lot::{Mutex, RwLock};
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub struct Job {
    pub tab: u64,
    pub path: PathBuf,
    pub root: Option<PathBuf>,
    pub text: String,
    pub version: u64,
    pub index: Arc<RwLock<Index>>,
    pub math: MathSyntax,
    pub engine: Arc<Engine>,
}

#[derive(Default)]
struct Slot {
    seq: u64,
    lines: Option<Vec<u32>>,
    missing: Vec<String>,
}

type Slots = Arc<Mutex<FxHashMap<u64, Slot>>>;

#[derive(Default)]
pub struct MdFeed {
    worker: Option<(Sender<(u64, Job)>, Slots)>,
    seq: u64,
}

impl MdFeed {
    pub fn send(&mut self, job: Job) -> bool {
        if self.worker.is_none() {
            let (tx, rx) = unbounded();
            let slots = Slots::default();
            let s = slots.clone();
            let spawned = std::thread::Builder::new()
                .name("md-to-typst".into())
                .spawn(move || run(&rx, &s));
            if spawned.is_err() {
                return false;
            }
            self.worker = Some((tx, slots));
        }
        let Some((tx, slots)) = &self.worker else {
            return false;
        };
        self.seq += 1;
        slots.lock().entry(job.tab).or_default().seq = self.seq;
        let sent = tx.send((self.seq, job)).is_ok();
        if !sent {
            self.worker = None;
        }
        sent
    }

    pub fn take_lines(&self, tab: u64) -> Option<Vec<u32>> {
        self.worker.as_ref()?.1.lock().get_mut(&tab)?.lines.take()
    }

    pub fn missing(&self, tab: u64) -> Vec<String> {
        let slots = self.worker.as_ref().map(|w| w.1.lock());
        slots
            .and_then(|s| Some(s.get(&tab)?.missing.clone()))
            .unwrap_or_default()
    }

    pub fn forget(&self, tab: u64) {
        if let Some((_, slots)) = &self.worker {
            slots.lock().remove(&tab);
        }
    }
}

fn run(rx: &Receiver<(u64, Job)>, slots: &Slots) {
    let mut checked: FxHashMap<String, bool> = FxHashMap::default();
    while let Ok(first) = rx.recv() {
        let mut jobs = vec![first];
        for j in rx.try_iter() {
            jobs.retain(|k| k.1.tab != j.1.tab);
            jobs.push(j);
        }
        for (seq, job) in jobs {
            if slots.lock().get(&job.tab).is_none_or(|s| s.seq != seq) {
                continue;
            }
            if checked.len() > 4096 {
                checked.clear();
            }
            let (source, lines, missing) = convert(&job, &mut checked);
            let mut slots = slots.lock();
            if let Some(slot) = slots.get_mut(&job.tab).filter(|s| s.seq == seq) {
                slot.lines = Some(lines);
                slot.missing = missing;
                job.engine.set_document(
                    job.tab,
                    Some(job.path.clone()),
                    job.root.clone(),
                    source,
                    job.version,
                );
            }
        }
    }
}

fn convert(job: &Job, checked: &mut FxHashMap<String, bool>) -> Converted {
    let run = |ok: &dyn Fn(&str) -> bool| {
        let index = job.index.read();
        let md = MdSource {
            index: &index,
            math: job.math,
        };
        markdown_source(&job.text, &job.path, job.root.as_deref(), &md, ok)
    };
    let unknown = RefCell::new(Vec::new());
    let first = run(&|eq: &str| match checked.get(eq) {
        Some(ok) => *ok,
        None => {
            unknown.borrow_mut().push(eq.to_owned());
            true
        }
    });
    let unknown = unknown.into_inner();
    if unknown.is_empty() {
        return first;
    }
    let eqs: Vec<&str> = unknown.iter().map(String::as_str).collect();
    let results = job.engine.check_equations(&eqs);
    let failed = results.contains(&false);
    checked.extend(unknown.into_iter().zip(results));
    if !failed {
        return first;
    }
    run(&|eq| checked.get(eq).copied().unwrap_or(true))
}

type Converted = (String, Vec<u32>, Vec<String>);

pub struct MdSource<'a> {
    pub index: &'a Index,
    pub math: MathSyntax,
}

pub fn markdown_source(
    text: &str,
    path: &Path,
    root: Option<&Path>,
    md: &MdSource<'_>,
    math_ok: &dyn Fn(&str) -> bool,
) -> Converted {
    let dir = path.parent().unwrap_or(Path::new(""));
    let resolve = |target: &str| -> Option<String> {
        let near = Some(target)
            .filter(|t| t.starts_with("./") || t.starts_with("../"))
            .map(|t| lexical_join(dir, t))
            .filter(|p| p.is_file());
        let found = near.or_else(|| {
            md.index
                .resolve(target, Some(path))
                .and_then(|id| md.index.get(id))
                .map(|m| m.path.clone())
                .or_else(|| md.index.resolve_file(target, Some(path)))
                .or_else(|| Some(lexical_join(dir, target)).filter(|p| p.is_file()))
        })?;
        let rel = std::path::absolute(&found).ok()?;
        let rel = rel.strip_prefix(root?).ok()?;
        let mut out = String::new();
        for c in rel.components() {
            let std::path::Component::Normal(c) = c else {
                return None;
            };
            out.push('/');
            out.push_str(&c.to_string_lossy());
        }
        Some(out)
    };
    let auto = md.math == MathSyntax::Auto;
    let latex = |src: &str| -> Result<String, String> {
        if auto && !iron_sheets_app_core::services::math_looks_like_latex(src) {
            Ok(src.to_string())
        } else {
            iron_sheets_typst::latex_to_typst(src)
        }
    };
    let out = iron_sheets_md::typst_out::to_typst(
        text,
        &iron_sheets_md::typst_out::Hooks {
            resolve: &resolve,
            latex_math: md.math != MathSyntax::Typst,
            latex: &latex,
            math_ok,
        },
    );
    let mut lines = Vec::new();
    let mut k = 0usize;
    let mut at = 0usize;
    for line in out.source.split_inclusive('\n') {
        while k + 1 < out.lines.len() && out.lines[k + 1].1 <= at {
            k += 1;
        }
        lines.push(out.lines.get(k).filter(|e| e.1 <= at).map_or(0, |e| e.0));
        at += line.len();
    }
    lines.push(lines.last().copied().unwrap_or(0));
    (out.source, lines, out.missing)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_decides_a_long_formula_from_its_first_part() {
        let index = Index::default();
        let md = MdSource {
            index: &index,
            math: MathSyntax::Auto,
        };
        let mut text = String::from("$$\n");
        text.push_str(&"x + 1\n".repeat(1_500));
        text.push_str("\\alpha\n$$\n");
        let (out, ..) = markdown_source(&text, Path::new("a.md"), None, &md, &|_| true);
        assert!(
            out.contains("\\alpha"),
            "kept as Typst like the editor and the badge"
        );
    }

    #[test]
    fn a_path_that_goes_up_from_the_note_is_found() {
        let root = tempfile::tempdir().expect("folder");
        let root = root.path();
        for d in ["sub", "assets"] {
            std::fs::create_dir_all(root.join(d)).expect("mkdir");
        }
        for f in [
            "assets/p.png",
            "assets/my pic.png",
            "sub/q.png",
            "Other.typ",
        ] {
            std::fs::write(root.join(f), "x").expect("write");
        }
        let index = Index::default();
        let md = MdSource {
            index: &index,
            math: MathSyntax::Auto,
        };
        let text = "![](../assets/p.png)\n\n![](../sub/../assets/my pic.png)\n\n![](./q.png)\n\n![[../Other.typ]]\n";
        let note = root.join("sub").join("Host.md");
        let (out, ..) = markdown_source(text, &note, Some(root), &md, &|_| true);
        for want in [
            "/assets/p.png",
            "/assets/my pic.png",
            "/sub/q.png",
            "/Other.typ",
        ] {
            assert!(out.contains(&format!("\"{want}\"")), "{want}: {out}");
        }
    }

    #[test]
    fn sized_images_keep_their_shape_on_the_page() {
        let root =
            std::env::temp_dir().join(format!("iron-sheets-feed-size-{}", std::process::id()));
        std::fs::create_dir_all(&root).expect("mkdir");
        for (name, w, h) in [("wide.png", 200, 100), ("tall.png", 50, 200)] {
            let red = image::Rgba([255, 0, 0, 255]);
            let img = image::RgbaImage::from_pixel(w, h, red);
            img.save(root.join(name)).expect("png");
        }
        let engine = Engine::new(iron_sheets_typst::EngineConfig {
            system_fonts: false,
            notify: Arc::new(|| {}),
        });
        let index = Index::default();
        let md = MdSource {
            index: &index,
            math: MathSyntax::Auto,
        };
        let wait = |what: &str, f: &mut dyn FnMut() -> Option<(f32, f32)>| {
            for _ in 0..6000 {
                if let Some(v) = f() {
                    return v;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            panic!("no answer: {what}");
        };
        let (column, page) = (453.5, 700.2);
        for (id, (text, want)) in [
            ("![[wide.png|400]]", (300.0, 150.0)),
            ("ü ![[wide.png|400]] x", (300.0, 150.0)),
            ("<img src=\"wide.png\" height=\"100\">", (150.0, 75.0)),
            (
                "<img src=\"wide.png\" height=\"800\">",
                (column, column / 2.0),
            ),
            ("![[wide.png|900]]", (column, column / 2.0)),
            (
                "<img src=\"wide.png\" width=\"50%\">",
                (column / 2.0, column / 4.0),
            ),
            ("![[tall.png|400]]", (page / 4.0, page)),
            ("![[wide.png|400x400]]", (300.0, 300.0)),
            ("> [!note] ü\n> ![[wide.png|400]]", (300.0, 150.0)),
            ("|ä|b|\n|-|-|\n|![[wide.png\\|200]]|c|", (150.0, 75.0)),
            ("![[wide.png|0x0]]", (200.0, 100.0)),
            ("![[wide.png|1000x500]]", (column, column / 2.0)),
            ("![[wide.png|400x1600]]", (page / 4.0, page)),
        ]
        .into_iter()
        .enumerate()
        {
            let id = id as u64 + 1;
            let note = root.join("n.md");
            let (out, ..) = markdown_source(text, &note, Some(&root), &md, &|_| true);
            engine.set_document(id, Some(root.join("n.typ")), Some(root.clone()), out, 1);
            let got = wait(text, &mut || {
                let iron_sheets_typst::PageState::Ready(p) = engine.page(id, 0, 1.0) else {
                    return None;
                };
                let (mut lo, mut hi) = ([u32::MAX; 2], [0; 2]);
                for (i, px) in p.rgba.as_chunks::<4>().0.iter().enumerate() {
                    if px[0] > 200 && px[1] < 60 {
                        let at = [i as u32 % p.width, i as u32 / p.width];
                        lo = [lo[0].min(at[0]), lo[1].min(at[1])];
                        hi = [hi[0].max(at[0] + 1), hi[1].max(at[1] + 1)];
                    }
                }
                Some((
                    hi[0].wrapping_sub(lo[0]) as f32,
                    hi[1].wrapping_sub(lo[1]) as f32,
                ))
            });
            assert!(
                (got.0 - want.0).abs() < 2.5 && (got.1 - want.1).abs() < 2.5,
                "{text}: {got:?}, wanted {want:?}"
            );
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_dead_worker_is_dropped_and_the_next_send_starts_a_new_one() {
        let engine = Arc::new(Engine::new(iron_sheets_typst::EngineConfig {
            system_fonts: false,
            notify: Arc::new(|| {}),
        }));
        let job = |version| Job {
            tab: 1,
            path: PathBuf::from("a.md"),
            root: None,
            text: "a".into(),
            version,
            index: Arc::default(),
            math: MathSyntax::Typst,
            engine: engine.clone(),
        };
        let (tx, rx) = unbounded();
        drop(rx);
        let mut feed = MdFeed {
            worker: Some((tx, Slots::default())),
            seq: 0,
        };
        assert!(!feed.send(job(1)));
        assert!(feed.worker.is_none());
        assert!(feed.send(job(2)));
    }
}
