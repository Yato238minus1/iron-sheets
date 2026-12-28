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
            let (source, lines) = convert(&job, &mut checked);
            let mut slots = slots.lock();
            if let Some(slot) = slots.get_mut(&job.tab).filter(|s| s.seq == seq) {
                slot.lines = Some(lines);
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

fn convert(job: &Job, checked: &mut FxHashMap<String, bool>) -> (String, Vec<u32>) {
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
) -> (String, Vec<u32>) {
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
    (out.source, lines)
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
        let (out, _) = markdown_source(&text, Path::new("a.md"), None, &md, &|_| true);
        assert!(
            out.contains("\\alpha"),
            "kept as Typst like the editor and the badge"
        );
    }

    #[test]
    fn a_path_that_goes_up_from_the_note_is_found() {
        let root = std::env::temp_dir().join(format!("iron-sheets-feed-up-{}", std::process::id()));
        let root = root.as_path();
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
        let (out, _) = markdown_source(text, &note, Some(root), &md, &|_| true);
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
