use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use iron_sheets_app_core::platform::Waker;
use iron_sheets_app_core::services::{CodeClass, CodeHighlighter, CodeHl, CodeRun};
use parking_lot::Mutex;
use rustc_hash::FxHashMap;
use std::hash::BuildHasher;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};
use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet};

const MAX_BYTES: usize = 64 * 1024;
const MAX_LINES: usize = 2000;
const BUDGET: Duration = Duration::from_millis(150);
const IDLE: Duration = Duration::from_secs(60);
const MAX_LINE: usize = 4096;
const MAX_WEIGHT: usize = 1_000_000;
const RECENT: usize = 8;

#[cfg(bundled_syntaxes)]
include!(concat!(env!("OUT_DIR"), "/bundled_syntaxes.rs"));

struct Job {
    key: u64,
    lang: String,
    text: Arc<str>,
}

enum Slot {
    Busy,
    Plain,
    Runs(Arc<[CodeRun]>),
}

fn weight(s: &Slot) -> usize {
    match s {
        Slot::Runs(r) => 1 + r.len(),
        _ => 1,
    }
}

#[derive(Default)]
struct Inner {
    cache: FxHashMap<u64, (Slot, u64)>,
    weight: usize,
    tick: u64,
    recent: Vec<(String, Arc<str>, Arc<[CodeRun]>)>,
    tx: Option<Sender<Job>>,
    done: u64,
    loading: bool,
}

pub struct SyntectHighlighter {
    inner: Arc<Mutex<Inner>>,
    waker: Arc<dyn Waker>,
    idle: Duration,
}

impl SyntectHighlighter {
    pub fn new(waker: Arc<dyn Waker>) -> Self {
        Self::with_idle(waker, IDLE)
    }

    pub fn shared(waker: &Arc<dyn Waker>) -> Arc<SyntectHighlighter> {
        thread_local!(static SHARED: std::cell::OnceCell<Arc<SyntectHighlighter>> = const { std::cell::OnceCell::new() });
        SHARED.with(|c| {
            c.get_or_init(|| Arc::new(SyntectHighlighter::new(waker.clone())))
                .clone()
        })
    }

    pub fn epoch(&self) -> u64 {
        self.inner.lock().done
    }

    pub fn is_loading(&self) -> bool {
        self.inner.lock().loading
    }

    pub fn in_flight(&self) -> usize {
        self.inner
            .lock()
            .cache
            .values()
            .filter(|(s, _)| matches!(s, Slot::Busy))
            .count()
    }

    fn with_idle(waker: Arc<dyn Waker>, idle: Duration) -> Self {
        SyntectHighlighter {
            inner: Default::default(),
            waker,
            idle,
        }
    }
}

fn lang_token(lang: &str) -> String {
    lang.split(|c: char| c.is_whitespace() || c == ',' || c == '{')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
}

impl CodeHighlighter for SyntectHighlighter {
    fn get(&self, lang: &str, text: &str) -> CodeHl {
        let lang = lang_token(lang);
        if lang.is_empty()
            || text.len() > MAX_BYTES
            || text.bytes().filter(|&b| b == b'\n').count() > MAX_LINES
        {
            return CodeHl::Plain;
        }
        let key = rustc_hash::FxBuildHasher.hash_one((&lang, text));
        let mut g = self.inner.lock();
        g.tick += 1;
        let tick = g.tick;
        match g.cache.get_mut(&key) {
            Some((Slot::Plain, used)) => {
                *used = tick;
                return CodeHl::Plain;
            }
            Some((Slot::Runs(r), used)) => {
                *used = tick;
                return CodeHl::Runs(r.clone());
            }
            Some((Slot::Busy, _)) => return CodeHl::Pending(g.base_runs(&lang, text)),
            None => {}
        }
        g.evict();
        g.put(key, Slot::Busy);
        let prev = g.base_runs(&lang, text);
        let job = Job {
            key,
            lang,
            text: text.into(),
        };
        let job = match g.tx.take() {
            Some(tx) => match tx.send(job) {
                Ok(()) => {
                    g.tx = Some(tx);
                    return CodeHl::Pending(prev);
                }
                Err(e) => e.0,
            },
            None => job,
        };
        let (tx, rx) = crossbeam_channel::unbounded();
        let _ = tx.send(job);
        g.tx = Some(tx);
        let (weak, waker, idle) = (Arc::downgrade(&self.inner), self.waker.clone(), self.idle);
        if std::thread::Builder::new()
            .name("codehl".into())
            .spawn(move || worker(rx, weak, waker, idle))
            .is_err()
        {
            g.tx = None;
            g.put(key, Slot::Plain);
            return CodeHl::Plain;
        }
        CodeHl::Pending(prev)
    }
}

impl Inner {
    fn put(&mut self, key: u64, slot: Slot) {
        self.weight += weight(&slot);
        if let Some((old, _)) = self.cache.insert(key, (slot, self.tick)) {
            self.weight -= weight(&old);
        }
    }

    fn take(&mut self, key: u64) {
        if let Some((old, _)) = self.cache.remove(&key) {
            self.weight -= weight(&old);
        }
    }

    fn evict(&mut self) {
        if self.weight < MAX_WEIGHT {
            return;
        }
        let mut idle: Vec<(u64, u64)> = self
            .cache
            .iter()
            .filter(|(_, (s, _))| !matches!(s, Slot::Busy))
            .map(|(k, (_, used))| (*used, *k))
            .collect();
        idle.sort_unstable();
        for (_, k) in idle {
            if self.weight <= MAX_WEIGHT * 3 / 4 {
                break;
            }
            self.take(k);
        }
    }

    fn base_runs(&self, lang: &str, text: &str) -> Option<Arc<[CodeRun]>> {
        let affix = |old: &str| {
            let (a, b) = (old.as_bytes(), text.as_bytes());
            let mut p = a.iter().zip(b).take_while(|(x, y)| x == y).count();
            while !old.is_char_boundary(p) || !text.is_char_boundary(p) {
                p -= 1;
            }
            let mut s = a
                .iter()
                .rev()
                .zip(b.iter().rev())
                .take(a.len().min(b.len()) - p)
                .take_while(|(x, y)| x == y)
                .count();
            while !old.is_char_boundary(old.len() - s) || !text.is_char_boundary(text.len() - s) {
                s -= 1;
            }
            (p, s)
        };
        let (old, runs, p, s) = self
            .recent
            .iter()
            .filter(|(l, ..)| l == lang)
            .map(|(_, t, r)| (t, r, affix(t)))
            .max_by_key(|(_, _, (p, s))| p + s)
            .map(|(t, r, (p, s))| (t, r, p, s))?;
        if (p + s) * 4 < old.len().max(text.len()) * 3 {
            return None;
        }
        let tail = old.len() - s;
        let delta = text.len() as i64 - old.len() as i64;
        let moved: Vec<CodeRun> = runs
            .iter()
            .filter_map(|r| {
                if r.end as usize <= p {
                    Some(*r)
                } else if r.start as usize >= tail {
                    Some(CodeRun {
                        start: (r.start as i64 + delta) as u32,
                        end: (r.end as i64 + delta) as u32,
                        ..*r
                    })
                } else {
                    None
                }
            })
            .collect();
        (!moved.is_empty()).then(|| moved.into())
    }
}

fn similar(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let pre = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let suf = a[pre..]
        .iter()
        .rev()
        .zip(b[pre..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    (pre + suf) * 4 >= a.len().max(b.len()) * 3
}

struct Exit(Weak<Mutex<Inner>>);
impl Drop for Exit {
    fn drop(&mut self) {
        if let Some(a) = self.0.upgrade() {
            let mut g = a.lock();
            g.tx = None;
            let busy: Vec<u64> = g
                .cache
                .iter()
                .filter(|(_, (s, _))| matches!(s, Slot::Busy))
                .map(|(k, _)| *k)
                .collect();
            for k in busy {
                g.take(k);
            }
        }
    }
}

fn worker(rx: Receiver<Job>, inner: Weak<Mutex<Inner>>, waker: Arc<dyn Waker>, idle: Duration) {
    let _exit = Exit(inner.clone());
    let mut sets = Sets::default();
    let mut queue = std::collections::VecDeque::new();
    loop {
        let job = match queue.pop_front().map_or_else(|| rx.recv_timeout(idle), Ok) {
            Ok(j) => j,
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                let Some(a) = inner.upgrade() else { return };
                let mut g = a.lock();
                match rx.try_recv() {
                    Ok(j) => j,
                    Err(_) => {
                        g.tx = None;
                        return;
                    }
                }
            }
        };
        queue.extend(rx.try_iter());
        if queue
            .iter()
            .any(|n| n.lang == job.lang && similar(&n.text, &job.text))
        {
            let Some(a) = inner.upgrade() else { return };
            a.lock().take(job.key);
            continue;
        }
        if sets.core.is_none() && !is_bundled(&job.lang) && !is_typst(&job.lang) {
            let Some(a) = inner.upgrade() else { return };
            a.lock().loading = true;
            waker.wake();
        }
        let runs = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            sets.highlight(&job.lang, &job.text, BUDGET)
        }))
        .unwrap_or_else(|_| {
            sets = Sets::default();
            None
        });
        let Some(a) = inner.upgrade() else { return };
        {
            let mut g = a.lock();
            if let Some(r) = &runs {
                if g.recent.len() >= RECENT {
                    g.recent.remove(0);
                }
                g.recent
                    .push((job.lang.clone(), job.text.clone(), r.clone()));
            }
            g.put(job.key, runs.map_or(Slot::Plain, Slot::Runs));
            g.done += 1;
            g.loading = false;
        }
        waker.wake();
    }
}

#[derive(Default)]
struct Sets {
    core: Option<SyntaxSet>,
    #[cfg(bundled_syntaxes)]
    bundled: Option<Vec<Option<Option<SyntaxSet>>>>,
}

impl Sets {
    fn highlight(&mut self, lang: &str, text: &str, budget: Duration) -> Option<Arc<[CodeRun]>> {
        #[cfg(feature = "typst")]
        if is_typst(lang) {
            return typ_runs(text);
        }
        let (ss, bundled) = self.set_for(lang)?;
        let syn = find_syntax(ss, lang).or_else(|| ss.syntaxes().first().filter(|_| bundled))?;
        #[cfg(test)]
        assert!(!text.contains("PANIC_NOW"), "injected");
        let (mut runs, mut cut) = run(ss, syn, text, budget);
        if cut {
            (runs, cut) = run(ss, syn, text, budget);
        }
        let _ = cut;
        (!runs.is_empty()).then(|| runs.into())
    }

    fn set_for<'a>(&'a mut self, lang: &str) -> Option<(&'a SyntaxSet, bool)> {
        #[cfg(bundled_syntaxes)]
        {
            if let Some(i) = BUNDLED_SYNTAXES.iter().position(|(t, _)| t.contains(&lang)) {
                let slots = self
                    .bundled
                    .get_or_insert_with(|| vec![None; BUNDLED_SYNTAXES.len()]);
                let dump = BUNDLED_SYNTAXES[i].1;
                return slots[i]
                    .get_or_insert_with(|| syntect::dumps::from_uncompressed_data(dump).ok())
                    .as_ref()
                    .map(|s| (s, true));
            }
        }
        let core = self
            .core
            .get_or_insert_with(two_face::syntax::extra_no_newlines);
        find_syntax(core, lang)?;
        Some((core, false))
    }
}

fn is_typst(lang: &str) -> bool {
    cfg!(feature = "typst") && matches!(lang, "typst" | "typ")
}

#[cfg(feature = "typst")]
fn typ_runs(text: &str) -> Option<Arc<[CodeRun]>> {
    use CodeClass::*;
    use iron_sheets_typst::TypTok as T;
    let mut toks = Vec::new();
    iron_sheets_typst::highlight(text, &mut toks);
    let mut out: Vec<CodeRun> = Vec::new();
    for (r, tok) in toks {
        let class = match tok {
            T::Comment => Comment,
            T::String | T::Raw => Str,
            T::Number => Num,
            T::Keyword | T::Heading => Kw,
            T::Function => Func,
            T::Label | T::Ref | T::MathDelim | T::MathOp => Type,
            _ => continue,
        };
        let mut at = r.start;
        for part in text[r].split('\n') {
            let (a, b) = (at, at + part.trim_end_matches('\r').len());
            at += part.len() + 1;
            if b == a {
                continue;
            }
            match out.last_mut() {
                Some(l) if l.end as usize == a && l.class == class => l.end = b as u32,
                _ => out.push(CodeRun {
                    start: a as u32,
                    end: b as u32,
                    class,
                }),
            }
        }
    }
    (!out.is_empty()).then(|| out.into())
}

fn is_bundled(_lang: &str) -> bool {
    #[cfg(bundled_syntaxes)]
    {
        return BUNDLED_SYNTAXES.iter().any(|(t, _)| t.contains(&_lang));
    }
    #[allow(unreachable_code)]
    false
}

pub fn syntax_tokens(arg: &str) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for t in arg
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|t| !t.is_empty())
    {
        if t.contains(['/', '\\', '.']) {
            return Err(format!(
                "{t:?} is not a plain name (the fenced-block language)"
            ));
        }
        if !out.iter().any(|o| o == t) {
            out.push(t.to_string());
        }
    }
    if out.is_empty() {
        return Err("no token given".into());
    }
    Ok(out)
}

fn find_syntax<'a>(ss: &'a SyntaxSet, lang: &str) -> Option<&'a SyntaxReference> {
    if matches!(lang, "bash" | "sh" | "shell" | "zsh" | "console") {
        if let Some(s) = ss.find_syntax_by_name("Bourne Again Shell (bash)") {
            return Some(s);
        }
    }
    ss.find_syntax_by_token(lang).or_else(|| {
        ss.syntaxes()
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(lang))
    })
}

fn classes() -> Vec<(Scope, Option<CodeClass>)> {
    use CodeClass::*;
    let s = |x| Scope::new(x).expect("static scope");
    vec![
        (s("comment"), Some(Comment)),
        (s("string"), Some(Str)),
        (s("constant.numeric"), Some(Num)),
        (s("constant.language"), Some(Kw)),
        (s("keyword.operator"), None),
        (s("keyword"), Some(Kw)),
        (s("storage"), Some(Kw)),
        (s("entity.name.function"), Some(Func)),
        (s("support.function"), Some(Func)),
        (s("entity.name"), Some(Type)),
        (s("support.type"), Some(Type)),
    ]
}

fn class_of(table: &[(Scope, Option<CodeClass>)], st: &ScopeStack) -> Option<CodeClass> {
    st.as_slice()
        .iter()
        .rev()
        .find_map(|sc| {
            table
                .iter()
                .find(|(p, _)| p.is_prefix_of(*sc))
                .map(|(_, c)| *c)
        })
        .flatten()
}

fn run(
    ss: &SyntaxSet,
    syn: &SyntaxReference,
    text: &str,
    budget: Duration,
) -> (Vec<CodeRun>, bool) {
    let table = classes();
    let (mut ps, mut stack) = (ParseState::new(syn), ScopeStack::new());
    let (start, mut out, mut base) = (Instant::now(), Vec::<CodeRun>::new(), 0usize);
    let push = |out: &mut Vec<CodeRun>, a: usize, b: usize, class: Option<CodeClass>| {
        let Some(class) = class.filter(|_| b > a) else {
            return;
        };
        match out.last_mut() {
            Some(l) if l.end as usize == a && l.class == class => l.end = b as u32,
            _ => out.push(CodeRun {
                start: a as u32,
                end: b as u32,
                class,
            }),
        }
    };
    for raw in text.split('\n') {
        if start.elapsed() >= budget {
            return (out, true);
        }
        if raw.len() > MAX_LINE {
            break;
        }
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let Ok(ops) = ps.parse_line(line, ss) else {
            break;
        };
        let (mut last, mut cls) = (0usize, class_of(&table, &stack));
        for (i, op) in ops {
            let i = i.min(line.len());
            push(&mut out, base + last, base + i, cls);
            last = last.max(i);
            if stack.apply(&op).is_err() {
                return (out, false);
            }
            cls = class_of(&table, &stack);
        }
        push(&mut out, base + last, base + line.len(), cls);
        base += raw.len() + 1;
    }
    (out, false)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_syntax_dump_takes_several_tokens() {
        let t = super::syntax_tokens;
        assert_eq!(t("abap"), Ok(vec!["abap".to_string()]));
        assert_eq!(
            t("abap, ab  sap,abap"),
            Ok(["abap", "ab", "sap"].map(String::from).to_vec())
        );
        assert!(t(" , ").is_err());
        assert!(t("abap,x.y").is_err());
        assert!(t("a/b").is_err());
    }

    use super::*;
    use std::time::Duration;

    struct NoWake;
    impl Waker for NoWake {
        fn wake(&self) {}
    }

    fn hl(idle: Duration) -> SyntectHighlighter {
        SyntectHighlighter::with_idle(Arc::new(NoWake), idle)
    }

    fn wait(h: &SyntectHighlighter, lang: &str, text: &str) -> CodeHl {
        for _ in 0..400 {
            match h.get(lang, text) {
                CodeHl::Pending(_) => std::thread::sleep(Duration::from_millis(10)),
                r => return r,
            }
        }
        panic!("still pending");
    }

    fn runs(lang: &str, text: &str) -> Vec<CodeRun> {
        let mut s = Sets::default();
        s.highlight(lang, text, Duration::from_secs(5))
            .map(|r| r.to_vec())
            .unwrap_or_default()
    }

    fn spans<'a>(text: &'a str, r: &[CodeRun]) -> Vec<(CodeClass, &'a str)> {
        r.iter()
            .map(|r| (r.class, &text[r.start as usize..r.end as usize]))
            .collect()
    }

    #[test]
    fn rust_scopes_map_to_classes() {
        let t = "fn main() { let s = \"hi\"; // c\n    42 }";
        let sp = spans(t, &runs("rust", t));
        assert!(sp.contains(&(CodeClass::Kw, "fn")), "{sp:?}");
        assert!(sp.contains(&(CodeClass::Func, "main")), "{sp:?}");
        assert!(
            sp.contains(&(CodeClass::Str, "\"hi\"")),
            "quotes belong to the string: {sp:?}"
        );
        assert!(sp.contains(&(CodeClass::Comment, "// c")), "{sp:?}");
        assert!(sp.contains(&(CodeClass::Num, "42")), "{sp:?}");
    }

    #[test]
    #[cfg(bundled_syntaxes)]
    fn bundled_syntaxes_work_and_have_their_own_sets() {
        let b = "if [ -n \"$X\" ]; then echo hi # c\nfi";
        let sp = spans(b, &runs("bash", b));
        assert!(
            sp.contains(&(CodeClass::Kw, "if")) && sp.iter().any(|(c, _)| *c == CodeClass::Comment),
            "{sp:?}"
        );
        for (tokens, dump) in BUNDLED_SYNTAXES {
            let set = syntect::dumps::from_uncompressed_data(dump).expect("dump loads");
            assert!(
                find_syntax(&set, tokens[0]).is_some(),
                "{tokens:?}: grammar not found by its own token"
            );
            for t in *tokens {
                let sample = "x = \"s\"; // c\n# c\ny = 't';\n";
                assert!(!runs(t, sample).is_empty(), "{t}: no runs");
            }
        }
    }

    #[cfg(feature = "typst")]
    #[test]
    fn typst_fences_use_the_typst_highlighter() {
        let t = "= Head\n#let x = \"s\" // c\n/* a\nb */ 42";
        let sp = spans(t, &runs("typst", t));
        assert!(sp.contains(&(CodeClass::Kw, "#let")), "{sp:?}");
        assert!(sp.contains(&(CodeClass::Str, "\"s\"")), "{sp:?}");
        assert!(sp.contains(&(CodeClass::Comment, "// c")), "{sp:?}");
        assert!(sp.iter().all(|(_, s)| !s.contains('\n')), "{sp:?}");
        assert_eq!(runs("typ", t), runs("typst", t));
    }

    #[test]
    fn aliases_resolve() {
        let core = two_face::syntax::extra_no_newlines();
        for l in [
            "rust", "rs", "bash", "sh", "shell", "zsh", "py", "python", "js", "json", "toml",
            "yaml", "sql", "c", "cpp", "html", "css",
        ] {
            assert!(find_syntax(&core, l).is_some(), "{l}");
        }
        assert!(find_syntax(&core, "nonsense").is_none());
    }

    #[test]
    fn runs_tile_the_text_and_never_cross_a_newline() {
        let t =
            "fn a() {\n    let s = \"multi\nline\";\n    /* block\n comment */\n}\r\nlet é = 'x';";
        let r = runs("rust", t);
        assert!(!r.is_empty());
        let mut end = 0;
        for x in &r {
            assert!(
                x.start < x.end && x.start as usize >= end,
                "sorted and disjoint: {r:?}"
            );
            assert!(t.is_char_boundary(x.start as usize) && t.is_char_boundary(x.end as usize));
            assert!(
                !t[x.start as usize..x.end as usize].contains(['\n', '\r']),
                "{x:?}"
            );
            end = x.end as usize;
        }
        assert!(spans(t, &r).contains(&(CodeClass::Str, "line\"")));
    }

    #[test]
    fn budget_stops_the_parse_and_leaves_the_rest_plain() {
        let t = "let a = 1;\n".repeat(50);
        let mut s = Sets::default();
        assert!(s.highlight("rust", &t, Duration::ZERO).is_none());
        let ss = two_face::syntax::extra_no_newlines();
        let (full, cut) = run(
            &ss,
            find_syntax(&ss, "rust").unwrap(),
            &t,
            Duration::from_secs(5),
        );
        assert!(!cut);
        assert!(full.len() >= 50);
    }

    #[test]
    fn unknown_language_is_plain_and_asked_once() {
        let h = hl(IDLE);
        assert!(
            matches!(h.get("", "x"), CodeHl::Plain),
            "no language: no job"
        );
        assert!(matches!(wait(&h, "no-such-lang", "x = 1"), CodeHl::Plain));
        assert!(matches!(h.get("no-such-lang", "x = 1"), CodeHl::Plain));
        assert_eq!(h.inner.lock().cache.len(), 1);
    }

    #[test]
    fn too_big_blocks_stay_plain_without_a_job() {
        let h = hl(IDLE);
        assert!(matches!(
            h.get("rust", &"a\n".repeat(MAX_LINES + 1)),
            CodeHl::Plain
        ));
        assert!(matches!(
            h.get("rust", &"a".repeat(MAX_BYTES + 1)),
            CodeHl::Plain
        ));
        assert!(h.inner.lock().tx.is_none() && h.inner.lock().cache.is_empty());
    }

    #[test]
    fn worker_exits_when_idle_and_comes_back_on_demand() {
        let h = hl(Duration::from_millis(60));
        assert!(matches!(wait(&h, "rust", "fn a() {}"), CodeHl::Runs(_)));
        for _ in 0..200 {
            if h.inner.lock().tx.is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(h.inner.lock().tx.is_none(), "worker left");
        assert!(matches!(h.get("rust", "fn a() {}"), CodeHl::Runs(_)));
        assert!(matches!(wait(&h, "rust", "fn b() {}"), CodeHl::Runs(_)));
    }

    #[test]
    fn a_panic_leaves_the_block_plain_and_nothing_busy() {
        let h = hl(IDLE);
        assert!(matches!(
            wait(&h, "rust", "fn a() {} // PANIC_NOW"),
            CodeHl::Plain
        ));
        assert!(
            matches!(wait(&h, "rust", "fn b() {}"), CodeHl::Runs(_)),
            "worker still serves"
        );
        assert!(
            !h.inner
                .lock()
                .cache
                .values()
                .any(|(s, _)| matches!(s, Slot::Busy))
        );
    }

    #[test]
    fn long_lines_end_the_coloured_part() {
        let t = format!(
            "let a = 1;\nlet s = \"{}\";\nlet b = 2;",
            "x".repeat(MAX_LINE + 1)
        );
        let r = runs("rust", &t);
        assert!(
            !r.is_empty() && r.iter().all(|x| (x.end as usize) <= "let a = 1;\n".len()),
            "{r:?}"
        );
    }

    #[test]
    fn an_edit_shows_the_old_colours_until_the_new_ones_arrive() {
        let h = hl(IDLE);
        let old = "fn main() {\n    let s = \"hi\";\n}\n";
        assert!(matches!(wait(&h, "rust", old), CodeHl::Runs(_)));
        let new = "fn main() {\n    let s = \"hiy\";\n}\n";
        if let CodeHl::Pending(Some(r)) = h.get("rust", new) {
            for x in r.iter() {
                assert!(
                    new.is_char_boundary(x.start as usize)
                        && new.is_char_boundary(x.end as usize)
                        && (x.end as usize) <= new.len()
                );
            }
            assert!(spans(new, &r).contains(&(CodeClass::Kw, "fn")));
        }
        let other = "struct Completely { different: u8 }\n".repeat(3);
        assert!(h.inner.lock().base_runs("rust", &other).is_none());
        let base = h.inner.lock().base_runs("rust", new).expect("base");
        assert!(spans(new, &base).contains(&(CodeClass::Kw, "fn")));
        let top = format!("// x\n{old}");
        let base = h.inner.lock().base_runs("rust", &top).expect("base");
        assert!(
            spans(&top, &base).contains(&(CodeClass::Str, "\"hi\"")),
            "{:?}",
            spans(&top, &base)
        );
    }

    #[test]
    fn the_cache_evicts_the_least_recently_used_by_weight() {
        let h = hl(IDLE);
        let run = |n: usize| {
            Slot::Runs(
                vec![
                    CodeRun {
                        start: 0,
                        end: 1,
                        class: CodeClass::Kw,
                    };
                    n
                ]
                .into(),
            )
        };
        {
            let mut g = h.inner.lock();
            for k in 0..4u64 {
                g.tick += 1;
                g.put(k, run(MAX_WEIGHT / 4));
            }
            g.tick += 1;
            g.put(9, Slot::Busy);
            g.cache.get_mut(&0).expect("0").1 = g.tick + 1;
            g.tick += 2;
            assert!(g.weight >= MAX_WEIGHT);
        }
        let _ = wait(&h, "rust", "fn a() {}");
        let g = h.inner.lock();
        assert!(g.weight < MAX_WEIGHT, "{}", g.weight);
        assert!(
            g.cache.contains_key(&0) && g.cache.contains_key(&9),
            "recently used and busy entries stay"
        );
        assert!(!g.cache.contains_key(&1) && !g.cache.contains_key(&2));
        assert_eq!(
            g.weight,
            g.cache.values().map(|(s, _)| weight(s)).sum::<usize>()
        );
    }

    fn rss_mb() -> f64 {
        let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        s.lines()
            .find(|l| l.starts_with("VmRSS"))
            .and_then(|l| l.split_whitespace().nth(1)?.parse::<f64>().ok())
            .unwrap_or(0.0)
            / 1024.0
    }

    #[test]
    #[ignore]
    fn measure() {
        let rss0 = rss_mb();
        let t = Instant::now();
        let _ = two_face::syntax::extra_no_newlines();
        println!(
            "set load {:?}, rss {:.1} -> {:.1} MB",
            t.elapsed(),
            rss0,
            rss_mb()
        );
        #[cfg_attr(not(bundled_syntaxes), allow(unused_mut))]
        let mut samples: Vec<(&str, String)> = [("rust", "sample.rs"), ("bash", "sample.sh")]
            .iter()
            .map(|(a, b)| (*a, b.to_string()))
            .collect();
        #[cfg(bundled_syntaxes)]
        for (t, _) in BUNDLED_SYNTAXES {
            samples.push((t[0], format!("sample.{}", t[0])));
        }
        let mut sets = Sets::default();
        for (lang, f) in samples {
            let full = std::fs::read_to_string(
                std::path::Path::new(&std::env::var("SAMPLES").expect("SAMPLES dir")).join(f),
            )
            .expect("sample");
            let small: String = full.lines().take(25).collect::<Vec<_>>().join("\n");
            let t = Instant::now();
            sets.highlight(lang, &small, BUDGET);
            let first = t.elapsed();
            let t = Instant::now();
            sets.highlight(lang, &small, BUDGET);
            let warm = t.elapsed();
            let big: String = full.lines().take(1000).collect::<Vec<_>>().join("\n");
            let t = Instant::now();
            sets.highlight(lang, &big, BUDGET);
            println!(
                "{lang}: first 25 lines {first:?}, warm {warm:?}, 1000 lines {:?}, rss {:.1} MB",
                t.elapsed(),
                rss_mb()
            );
        }
        drop(sets);
        println!("after drop rss {:.1} MB", rss_mb());
        let h = hl(IDLE);
        let _ = wait(&h, "rust", "fn a() {}");
        let t = Instant::now();
        for _ in 0..1000 {
            let _ = h.get("rust", "fn a() {}");
        }
        println!("cache hit get: {:?}", t.elapsed() / 1000);
    }

    #[test]
    fn edits_queued_behind_a_running_job_are_skipped() {
        let h = hl(Duration::from_secs(5));
        let texts: Vec<String> = (0..8)
            .map(|i| {
                format!("fn main() {{\n    let a = 1;\n    let b = 2;\n    let c{i} = 3;\n}}\n")
            })
            .collect();
        for t in &texts {
            h.get("rust", t);
        }
        assert!(matches!(wait(&h, "rust", &texts[7]), CodeHl::Runs(_)));
        assert!(h.epoch() < 8, "epoch {}", h.epoch());
    }
}
