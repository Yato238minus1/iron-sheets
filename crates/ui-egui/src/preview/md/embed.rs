use crossbeam_channel::{Receiver, Sender, unbounded};
use egui::Context;
use iron_sheets_app_core::docs::{Doc, DocStore};
use iron_sheets_md::model::*;
use rustc_hash::{FxHashMap, FxHashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, PartialEq, Eq)]
pub enum Part {
    Whole,
    Heading(String),
    Block(String),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Target {
    pub name: String,
    pub part: Part,
}

pub fn parse_target(t: &str) -> Target {
    let t = t.split('|').next().unwrap_or(t);
    let (name, part) = match t.split_once('#') {
        None => (t, Part::Whole),
        Some((n, r)) => match r.trim().strip_prefix('^') {
            Some(id) => (n, Part::Block(id.to_string())),
            None if r.trim().is_empty() => (n, Part::Whole),
            None => (n, Part::Heading(r.trim().to_string())),
        },
    };
    Target {
        name: name.trim().to_string(),
        part,
    }
}

pub fn slice(doc: &Document, part: &Part) -> Range<usize> {
    let n = doc.blocks.len();
    match part {
        Part::Whole => 0..n,
        Part::Heading(h) => {
            let Some(s) = doc.find_heading(h) else {
                return 0..0;
            };
            let BlockKind::Heading { level, .. } = &doc.blocks[s].kind else {
                return 0..0;
            };
            let e = (s + 1..n).find(|&j| matches!(&doc.blocks[j].kind, BlockKind::Heading { level: l, .. } if l <= level)).unwrap_or(n);
            s..e
        }
        Part::Block(id) => {
            let tag = format!("^{id}");
            let found = doc
                .blocks
                .iter()
                .enumerate()
                .position(|(k, b)| match &b.kind {
                    BlockKind::Paragraph(i) | BlockKind::Heading { content: i, .. } => {
                        i.text.trim_end().ends_with(&tag)
                            && doc
                                .blocks
                                .get(k + 1)
                                .is_none_or(|n| n.spacing != Spacing::None)
                    }
                    _ => false,
                });
            found.map_or(0..0, |i| {
                let s = doc.blocks[..=i]
                    .iter()
                    .rposition(|b| b.spacing != Spacing::None)
                    .unwrap_or(0);
                s..i + 1
            })
        }
    }
}

use iron_sheets_core::FileKind;
pub use iron_sheets_core::config::EmbedMode as Mode;

const TYP_SOURCE_LINES: usize = 24;

pub fn typ_source(path: &Path, source: bool) -> bool {
    FileKind::from_path(path) == FileKind::Typst
        && (source
            || !cfg!(all(
                feature = "typst",
                feature = "pdf",
                feature = "pdf-view"
            )))
}

pub fn typ_source_md(text: &str) -> String {
    let ticks = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(ticks.max(2) + 1);
    let mut lines = text.lines();
    let shown: Vec<&str> = lines.by_ref().take(TYP_SOURCE_LINES).collect();
    let rest = lines.count();
    let mut md = format!("{fence}typst\n{}\n{fence}\n", shown.join("\n"));
    if rest > 0 {
        md.push('\n');
        md.push_str(&iron_sheets_app_core::i18n::trn(
            "\u{2026} {n} more line",
            "\u{2026} {n} more lines",
            rest,
        ));
        md.push('\n');
    }
    md
}

fn parse_for(path: &Path, text: &str) -> Arc<Document> {
    Arc::new(match FileKind::from_path(path) {
        FileKind::Typst => iron_sheets_md::parse(&typ_source_md(text)),
        FileKind::D2 => iron_sheets_md::parse(&super::d2_file::fenced(text)),
        _ => iron_sheets_md::parse(text),
    })
}

const RESCAN: Duration = Duration::from_millis(500);

fn open_stamp(d: &Doc, on_save: bool) -> u64 {
    (d.version << 1 | u64::from(on_save && d.is_dirty())) | 1 << 63
}

fn file_stamp(path: &Path) -> u64 {
    let Ok(m) = std::fs::metadata(path) else {
        return 0;
    };
    let t = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos() as u64);
    ((t ^ m.len().rotate_left(40)) & !(1 << 63)).max(1)
}

pub enum Lookup {
    Ready(Arc<Document>),
    Waiting,
    Missing,
}

enum Job {
    Stat(PathBuf),
    Parse(PathBuf, Option<(u64, String)>),
}

enum Reply {
    Stat(PathBuf, u64),
    Parsed(PathBuf, u64, Option<Arc<Document>>),
}

fn run(job: Job) -> Reply {
    match job {
        Job::Stat(p) => {
            let s = file_stamp(&p);
            Reply::Stat(p, s)
        }
        Job::Parse(p, Some((s, text))) => {
            let d = parse_for(&p, &text);
            Reply::Parsed(p, s, Some(d))
        }
        Job::Parse(p, None) => {
            let s = file_stamp(&p);
            let d = (s != 0)
                .then(|| {
                    let max = iron_sheets_core::index::MAX_NOTE_BYTES;
                    iron_sheets_core::textio::load_text_bounded(&p, max).ok()
                })
                .flatten()
                .map(|t| parse_for(&p, &t.text));
            Reply::Parsed(p, s, d)
        }
    }
}

fn worker(rx: Receiver<Job>, tx: Sender<Reply>, ctx: Option<Context>) {
    while let Ok(job) = rx.recv() {
        let path = match &job {
            Job::Stat(p) | Job::Parse(p, _) => p.clone(),
        };
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(job)))
            .unwrap_or(Reply::Parsed(path, 0, None));
        if tx.send(r).is_err() {
            return;
        }
        if rx.is_empty()
            && let Some(c) = &ctx
        {
            crate::platform_egui::wake_root(c);
        }
    }
}

#[derive(Default)]
pub struct EmbedCache {
    pub mode: Mode,
    pub max_depth: u32,
    pub host: u64,
    pub on_save: bool,
    pub typ_source: bool,
    pub max_rows: u32,
    pub page_w: u32,
    pub page_h: u32,
    pub open: FxHashMap<u64, bool>,
    pub toggles: u64,
    nested_gen: u64,
    docs: FxHashMap<PathBuf, (u64, Option<Arc<Document>>, u64)>,
    tick: u64,
    targets: FxHashMap<u64, Option<PathBuf>>,
    watch: FxHashMap<PathBuf, (Option<u64>, u64)>,
    asked: FxHashSet<PathBuf>,
    jobs: Option<(Sender<Job>, Receiver<Reply>)>,
    ctx: Option<Context>,
    res_epoch: u64,
    names: Option<u64>,
    flips: u64,
    last_gen: u64,
    last_scan: Option<Instant>,
}

fn any_image(b: &Block) -> bool {
    let image = |o: &InlineObject| matches!(o.kind, ObjectKind::Image { .. });
    matches!(b.kind, BlockKind::Image { .. }) || any_inlines(b, |i| i.objects.iter().any(image))
}

pub fn local_url(u: &str) -> bool {
    !u.starts_with('#') && !u.contains(':')
}

fn any_file_link(b: &Block) -> bool {
    let file = |l: &Link| match &l.target {
        LinkTarget::Wiki { note, .. } => !note.is_empty(),
        LinkTarget::Url(u) => local_url(u),
        _ => false,
    };
    any_inlines(b, |i| i.links.iter().any(file))
}

fn any_inlines(b: &Block, inl: impl Fn(&Inlines) -> bool) -> bool {
    match &b.kind {
        BlockKind::Paragraph(i) | BlockKind::Heading { content: i, .. } => inl(i),
        BlockKind::Table { header, rows, .. } => {
            header.iter().chain(rows.iter().flatten()).any(inl)
        }
        _ => false,
    }
}

fn flips(old: Option<u64>, new: u64) -> u64 {
    u64::from((old == Some(0)) != (new == 0))
}

impl EmbedCache {
    pub fn slot(&self, b: &Block) -> u64 {
        b.hash ^ self.host.rotate_left(17)
    }

    pub fn names_key(&self) -> u64 {
        let k = 0xD6E8_FEB8_6659_FD93;
        self.names.map_or(0, |n| {
            (n + 1)
                .wrapping_mul(k)
                .wrapping_add(self.flips)
                .wrapping_mul(k)
        })
    }

    pub fn hash(&self, b: &Block) -> u64 {
        let slot = self.slot(b);
        let tracked = self.targets.get(&slot);
        let embed = matches!(b.kind, BlockKind::Embed { .. });
        let image = any_image(b);
        let names = match embed || image || any_file_link(b) {
            true => self.names_key(),
            false => 0,
        };
        if !embed && tracked.is_none() && !image {
            return b.hash ^ names;
        }
        let epoch = match tracked {
            Some(Some(p)) => self.watch.get(p).map_or(0, |w| w.1) << 2 | 1,
            _ => self.res_epoch << 2,
        };
        let settings = std::hash::BuildHasher::hash_one(
            &rustc_hash::FxBuildHasher,
            (
                self.mode as u8,
                self.max_depth,
                self.typ_source,
                self.max_rows,
                self.page_w,
                self.page_h,
                self.is_open(self.slot(b)),
            ),
        );
        let nested = match b.kind {
            BlockKind::Embed { .. } => self.nested_gen.wrapping_mul(0xA076_1D64_78BD_642F),
            _ => 0,
        };
        b.hash
            ^ self.host.rotate_left(17)
            ^ settings
            ^ nested
            ^ names
            ^ epoch.wrapping_mul(0x9E37_79B9_7F4A_7C15)
    }

    pub fn is_open(&self, key: u64) -> bool {
        self.open
            .get(&key)
            .copied()
            .unwrap_or(self.mode != Mode::Collapsed)
    }

    pub fn toggle(&mut self, (key, default): (u64, bool), top_level: bool) {
        self.toggles += 1;
        let open = self.open.entry(key).or_insert(default);
        *open = !*open;
        if !top_level {
            self.nested_gen += 1;
        }
    }

    fn send(&mut self, job: Job) {
        let job = match &self.jobs {
            Some((tx, _)) => match tx.send(job) {
                Ok(()) => return,
                Err(e) => e.0,
            },
            None => job,
        };
        let (tx, jobs) = unbounded();
        let (out, rx) = unbounded();
        let c = self.ctx.clone();
        let started = std::thread::Builder::new()
            .name("iron-sheets-md-embed".into())
            .spawn(move || worker(jobs, out, c))
            .is_ok();
        if started {
            let _ = tx.send(job);
            self.jobs = Some((tx, rx));
        } else {
            let r = run(job);
            self.apply(r);
        }
    }

    fn set_stamp(&mut self, path: PathBuf, s: u64) {
        let w = self.watch.entry(path).or_insert((None, 0));
        if w.0 != Some(s) {
            self.flips += flips(w.0, s);
            *w = (Some(s), w.1 + 1);
        }
    }

    fn apply(&mut self, r: Reply) {
        match r {
            Reply::Stat(p, s) => self.set_stamp(p, s),
            Reply::Parsed(p, s, d) => {
                self.asked.remove(&p);
                if self.docs.len() >= 64
                    && !self.docs.contains_key(&p)
                    && let Some(old) = self.docs.iter().min_by_key(|e| e.1.2).map(|e| e.0.clone())
                {
                    self.docs.remove(&old);
                }
                self.docs.insert(p.clone(), (s, d, self.tick));
                let w = self.watch.entry(p).or_insert((None, 0));
                self.flips += flips(w.0, s);
                *w = (Some(s), w.1 + 1);
            }
        }
    }

    fn known(&self, path: &Path, open: &DocStore) -> Option<u64> {
        match open.get(path) {
            Some(d) => Some(open_stamp(d, self.on_save)),
            None => self.watch.get(path).and_then(|w| w.0),
        }
    }

    fn wake_with(&mut self, ctx: &Context) {
        if self.ctx.is_none() {
            self.ctx = Some(ctx.clone());
        }
    }

    pub fn stamp_of(&mut self, path: &Path, open: &DocStore, ctx: &Context) -> Option<u64> {
        self.wake_with(ctx);
        let s = self.known(path, open);
        if !self.watch.contains_key(path) {
            self.watch.insert(path.to_path_buf(), (s, 0));
            if s.is_none() {
                self.send(Job::Stat(path.to_path_buf()));
            }
        }
        s
    }

    pub fn relative_first(
        &mut self,
        note: &Path,
        target: &str,
        found: Option<PathBuf>,
        open: &DocStore,
        ctx: &Context,
    ) -> (Option<PathBuf>, bool) {
        if !target.starts_with("./") && !target.starts_with("../") {
            return (found, false);
        }
        let base = note.parent().unwrap_or_else(|| Path::new(""));
        let near = iron_sheets_core::index::lexical_join(base, target);
        if found.as_ref() == Some(&near) {
            return (found, false);
        }
        match self.stamp_of(&near, open, ctx) {
            Some(0) => (found, false),
            Some(_) => (Some(near), false),
            None => (found, true),
        }
    }

    pub fn register(&mut self, b: &Block, target: Option<&Path>, open: &DocStore, ctx: &Context) {
        let slot = self.slot(b);
        self.targets.insert(slot, target.map(Path::to_path_buf));
        if let Some(p) = target {
            self.stamp_of(p, open, ctx);
        }
    }

    pub fn poll(&mut self) {
        let replies: Vec<Reply> = self
            .jobs
            .as_ref()
            .map(|(_, rx)| rx.try_iter().collect())
            .unwrap_or_default();
        for r in replies {
            self.apply(r);
        }
    }

    pub fn file_changed(&mut self, path: &Path) {
        if self.watch.contains_key(path) {
            self.send(Job::Stat(path.to_path_buf()));
        }
    }

    pub fn shows_source(&self, path: &Path) -> bool {
        typ_source(path, self.typ_source)
    }

    pub fn set_names(&mut self, generation: u64) {
        self.names = Some(generation);
    }

    pub fn names_known(&self) -> bool {
        self.names.is_some()
    }

    pub fn bump_resolution(&mut self) {
        self.res_epoch += 1;
    }

    pub fn refresh(&mut self, open: &DocStore, index_gen: u64) -> bool {
        self.poll();
        let mut later = false;
        let mut scan = false;
        if index_gen != self.last_gen {
            if self.last_scan.is_none_or(|t| t.elapsed() >= RESCAN) {
                self.last_gen = index_gen;
                self.last_scan = Some(Instant::now());
                self.res_epoch += 1;
                scan = true;
            } else {
                later = true;
            }
        }
        let (mut stale, on_save) = (Vec::new(), self.on_save);
        for (p, w) in &mut self.watch {
            match (open.get(p), w.0) {
                (Some(d), s) if s != Some(open_stamp(d, on_save)) => {
                    let new = open_stamp(d, on_save);
                    self.flips += flips(s, new);
                    *w = (Some(new), w.1 + 1);
                }
                (None, Some(s)) if s & 1 << 63 != 0 => {
                    w.0 = None;
                    stale.push(p.clone());
                }
                (None, Some(_)) if scan => stale.push(p.clone()),
                _ => {}
            }
        }
        for p in stale {
            self.send(Job::Stat(p));
        }
        later
    }

    pub fn doc(&mut self, path: &Path, open: &DocStore, ctx: &Context) -> Lookup {
        self.wake_with(ctx);
        let want = self.known(path, open);
        if want == Some(0) {
            return Lookup::Missing;
        }
        self.tick += 1;
        let fresh = match self.docs.get_mut(path) {
            Some(e) => {
                e.2 = self.tick;
                Some(e.0) == want
            }
            None => false,
        };
        if !fresh && self.asked.insert(path.to_path_buf()) {
            let on_save = self.on_save;
            let text = open
                .get(path)
                .map(|d| (open_stamp(d, on_save), d.text.clone()));
            self.send(Job::Parse(path.to_path_buf(), text));
        }
        match self.docs.get(path) {
            Some((_, Some(d), _)) => Lookup::Ready(d.clone()),
            Some((_, None, _)) => Lookup::Missing,
            None if self.known(path, open) == Some(0) => Lookup::Missing,
            None => Lookup::Waiting,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets() {
        assert_eq!(
            parse_target("Note"),
            Target {
                name: "Note".into(),
                part: Part::Whole
            }
        );
        assert_eq!(
            parse_target("Note#Head ing|x").part,
            Part::Heading("Head ing".into())
        );
        assert_eq!(parse_target("Note#^abc").part, Part::Block("abc".into()));
        assert_eq!(parse_target("Note#").part, Part::Whole);
    }

    #[test]
    fn a_huge_embedded_note_is_not_read() {
        let t = tempfile::tempdir().unwrap();
        let note = t.path().join("huge.md");
        std::fs::write(&note, "# title\n").unwrap();
        let parsed = || {
            matches!(
                run(Job::Parse(note.clone(), None)),
                Reply::Parsed(_, _, Some(_))
            )
        };
        assert!(parsed());
        let file = std::fs::OpenOptions::new().write(true).open(&note).unwrap();
        file.set_len(64 * 1024 * 1024).unwrap();
        assert!(!parsed());
    }

    #[test]
    fn slices() {
        let d = iron_sheets_md::parse(
            "intro\n\n# A\n\na1\n\n## A1\n\ndeep\n\n# B\n\nb1\n\nlast ^id1\n",
        );
        assert_eq!(slice(&d, &Part::Whole), 0..d.blocks.len());
        assert_eq!(slice(&d, &Part::Heading("A".into())), 1..5);
        assert_eq!(slice(&d, &Part::Heading("A1".into())), 3..5);
        assert_eq!(slice(&d, &Part::Heading("B".into())), 5..8);
        assert_eq!(slice(&d, &Part::Heading("Nope".into())), 0..0);
        assert_eq!(slice(&d, &Part::Block("id1".into())), 7..8);
        assert_eq!(slice(&d, &Part::Block("zz".into())), 0..0);
    }

    #[test]
    fn typst_source_is_one_fenced_block_cut_after_a_few_lines() {
        let d = iron_sheets_md::parse(&typ_source_md("= Title\n```raw```\n#let x = 1\n"));
        assert_eq!(d.blocks.len(), 1);
        let BlockKind::Typst { source } = &d.blocks[0].kind else {
            panic!("not a typst block: {:?}", d.blocks[0].kind);
        };
        assert_eq!(source.trim_end(), "= Title\n```raw```\n#let x = 1");
        let long: String = (0..30).map(|i| format!("line {i}\n")).collect();
        let d = iron_sheets_md::parse(&typ_source_md(&long));
        assert_eq!(d.blocks.len(), 2);
        assert!(
            matches!(&d.blocks[0].kind, BlockKind::Typst { source } if source.lines().count() == TYP_SOURCE_LINES)
        );
        assert!(
            matches!(&d.blocks[1].kind, BlockKind::Paragraph(i) if i.text.contains("6 more lines"))
        );
    }

    #[test]
    fn a_block_id_embeds_every_chunk_of_a_long_paragraph() {
        let mut t = String::from("Intro\n\n");
        for i in 0..2000 {
            t.push_str(&format!("long line {i} of the paragraph\n"));
        }
        t.push_str("end ^tail\n\nAfter\n");
        let d = iron_sheets_md::parse(&t);
        let r = slice(&d, &Part::Block("tail".into()));
        assert_eq!(r, 1..d.blocks.len() - 1);
        assert!(r.len() > 10);
    }

    #[test]
    fn a_block_id_inside_a_long_paragraph_is_not_its_end() {
        let mut t = String::new();
        for i in 0..2000 {
            let id = if i == 63 { " ^mid" } else { "" };
            t.push_str(&format!("long line {i} of the paragraph{id}\n"));
        }
        let d = iron_sheets_md::parse(&t);
        assert!(d.blocks.len() > 10);
        assert_eq!(slice(&d, &Part::Block("mid".into())), 0..0);
    }

    #[test]
    fn unregistered_and_registered_epochs_never_share_a_key() {
        let d = iron_sheets_md::parse("![[E]]\n");
        let b = &d.blocks[0];
        let mut c = EmbedCache {
            res_epoch: 1,
            ..Default::default()
        };
        let before = c.hash(b);
        let p = PathBuf::from("E.md");
        c.targets.insert(c.slot(b), Some(p.clone()));
        c.watch.insert(p, (Some(7), 1));
        assert_ne!(c.hash(b), before);
    }

    fn settled(c: &mut EmbedCache, p: &Path, open: &DocStore, ctx: &Context) -> Lookup {
        for _ in 0..500 {
            c.refresh(open, 0);
            match c.doc(p, open, ctx) {
                Lookup::Waiting => std::thread::sleep(Duration::from_millis(2)),
                l => return l,
            }
        }
        Lookup::Waiting
    }

    #[test]
    fn closed_notes_are_parsed_on_the_worker() {
        let dir =
            std::env::temp_dir().join(format!("iron-sheets-embed-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let p = dir.join("E.md");
        std::fs::write(&p, "# E\n\nbody\n").expect("write");
        let (ctx, open) = (Context::default(), DocStore::new(dir.clone()));
        let mut c = EmbedCache::default();
        assert!(
            matches!(c.doc(&p, &open, &ctx), Lookup::Waiting),
            "no read on the caller"
        );
        let Lookup::Ready(d) = settled(&mut c, &p, &open, &ctx) else {
            panic!("not parsed");
        };
        assert_eq!(d.blocks.len(), 2);
        assert!(c.asked.is_empty());
        let gone = dir.join("Gone.md");
        assert!(matches!(
            settled(&mut c, &gone, &open, &ctx),
            Lookup::Missing
        ));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_open_note_shows_its_last_parse_until_the_new_one_arrives() {
        let dir =
            std::env::temp_dir().join(format!("iron-sheets-embed-open-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let p = dir.join("E.md");
        std::fs::write(&p, "one\n").expect("write");
        let (ctx, mut open) = (Context::default(), DocStore::new(dir.clone()));
        open.open(&p).expect("open");
        let mut c = EmbedCache::default();
        assert!(matches!(settled(&mut c, &p, &open, &ctx), Lookup::Ready(_)));
        let before = c.watch.get(&p).map(|w| w.1);
        if let Some(d) = open.get_mut(&p) {
            d.apply_edit(0..0, "zero\n\n");
        }
        c.refresh(&open, 0);
        assert_ne!(
            c.watch.get(&p).map(|w| w.1),
            before,
            "an edit changes the key"
        );
        let Lookup::Ready(old) = c.doc(&p, &open, &ctx) else {
            panic!("the last parse stays shown");
        };
        assert_eq!(old.blocks.len(), 1);
        let arrived = (0..500).any(|_| {
            c.refresh(&open, 0);
            let two = matches!(c.doc(&p, &open, &ctx), Lookup::Ready(d) if d.blocks.len() == 2);
            if !two {
                std::thread::sleep(Duration::from_millis(2));
            }
            two
        });
        assert!(arrived, "the new parse replaces the old one");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn every_block_with_an_image_follows_the_index_epoch() {
        let d = iron_sheets_md::parse(
            "![](pic.png)\n\n![[pic.png]]\n\n![[draw.excalidraw]]\n\ntext ![[b.png]] here\n\ntext\n",
        );
        let mut c = EmbedCache::default();
        let before: Vec<u64> = d.blocks.iter().map(|b| c.hash(b)).collect();
        c.bump_resolution();
        let after: Vec<u64> = d.blocks.iter().map(|b| c.hash(b)).collect();
        for i in 0..4 {
            assert_ne!(after[i], before[i], "block {i} resolves through the index");
        }
        assert_eq!(after[4], before[4], "a text block keeps its layout");
    }

    #[test]
    fn a_resolved_wiki_image_is_laid_out_again_when_the_index_changes() {
        let d = iron_sheets_md::parse("![[pic.png]]\n");
        let open = DocStore::default();
        let mut c = EmbedCache::default();
        c.refresh(&open, 1);
        let resolved_to_a = c.hash(&d.blocks[0]);
        c.last_scan = None;
        c.refresh(&open, 2);
        assert_ne!(
            c.hash(&d.blocks[0]),
            resolved_to_a,
            "a closer pic.png indexed later gets a fresh layout that resolves to it"
        );
    }
}
