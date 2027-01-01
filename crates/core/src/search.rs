use memchr::memmem;
use parking_lot::Mutex;
use rayon::prelude::*;
use regex::{Regex, RegexBuilder};
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchQuery {
    pub text: String,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub path: Arc<Path>,
    pub line: u32,
    pub col: u32,
    pub line_text: String,
    pub match_range: Range<u32>,
}

impl SearchHit {
    pub fn matched(&self) -> &str {
        let r = self.match_range.start as usize..self.match_range.end as usize;
        self.line_text.get(r).unwrap_or_default()
    }
}

const WINDOW_BEFORE: usize = 80;
const WINDOW_TOTAL: usize = 240;
const FIRST_CHUNK: usize = 8;
const MAX_FILE: u64 = 32 * 1024 * 1024;
const READ_RESERVE: usize = 64 * 1024;

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn fold_char(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    let mut l = c.to_lowercase();
    match (l.next(), l.next()) {
        (Some(x), None) => x,
        _ => c,
    }
}

struct Matcher<'q> {
    query: &'q SearchQuery,
    needle: String,
    finder: memmem::Finder<'static>,
    needle_ascii: bool,
    re: Option<Regex>,
}

fn compile(query: &SearchQuery) -> Result<Regex, String> {
    RegexBuilder::new(&query.text)
        .case_insensitive(!query.case_sensitive)
        .multi_line(true)
        .crlf(true)
        .size_limit(1 << 20)
        .dfa_size_limit(1 << 20)
        .build()
        .map_err(|e| {
            let full = e.to_string();
            let last = full.lines().last().unwrap_or(&full);
            last.strip_prefix("error: ").unwrap_or(last).to_string()
        })
}

pub fn check(query: &SearchQuery) -> Result<(), String> {
    if query.regex && !query.text.is_empty() {
        compile(query)?;
    }
    Ok(())
}

impl<'q> Matcher<'q> {
    fn new(query: &'q SearchQuery) -> Option<Self> {
        if query.text.is_empty() {
            return None;
        }
        let re = if query.regex {
            Some(compile(query).ok()?)
        } else {
            None
        };
        let needle: String = if query.case_sensitive {
            query.text.clone()
        } else {
            query.text.chars().map(fold_char).collect()
        };
        let finder = memmem::Finder::new(needle.as_bytes()).into_owned();
        let needle_ascii = needle.is_ascii();
        Some(Matcher {
            query,
            needle,
            finder,
            needle_ascii,
            re,
        })
    }

    fn word_ok(&self, text: &str, s: usize, e: usize) -> bool {
        if !self.query.whole_word {
            return true;
        }
        let first = text[s..e].chars().next();
        let last = text[s..e].chars().next_back();
        if first.is_some_and(is_word) && text[..s].chars().next_back().is_some_and(is_word) {
            return false;
        }
        if last.is_some_and(is_word) && text[e..].chars().next().is_some_and(is_word) {
            return false;
        }
        true
    }

    fn find_all(
        &self,
        text: &str,
        fold: &mut FoldScratch,
        mut f: impl FnMut(usize, usize) -> bool,
    ) {
        if let Some(re) = &self.re {
            for m in re.find_iter(text) {
                let lead = m
                    .as_str()
                    .bytes()
                    .take_while(|b| matches!(b, b'\r' | b'\n'));
                let st = m.start() + lead.count();
                if st < m.end() && self.word_ok(text, st, m.end()) && !f(st, m.end()) {
                    return;
                }
            }
            return;
        }
        if self.query.case_sensitive {
            for s in self.finder.find_iter(text.as_bytes()) {
                let e = s + self.needle.len();
                if self.word_ok(text, s, e) && !f(s, e) {
                    return;
                }
            }
            return;
        }
        let ascii = text.is_ascii();
        if ascii && !self.needle_ascii {
            return;
        }
        if ascii || self.needle_ascii && !(self.needle.contains('k') && text.contains('\u{212A}')) {
            fold.buf.clear();
            fold.buf.extend_from_slice(text.as_bytes());
            fold.buf.make_ascii_lowercase();
            for s in self.finder.find_iter(&fold.buf) {
                let e = s + self.needle.len();
                if self.word_ok(text, s, e) && !f(s, e) {
                    return;
                }
            }
            return;
        }
        fold.folded.clear();
        fold.folded.reserve(text.len());
        let mut same_len = true;
        for c in text.chars() {
            let fc = fold_char(c);
            same_len &= fc.len_utf8() == c.len_utf8();
            fold.folded.push(fc);
        }
        if same_len {
            for s in self.finder.find_iter(fold.folded.as_bytes()) {
                let e = s + self.needle.len();
                if text.is_char_boundary(s)
                    && text.is_char_boundary(e)
                    && self.word_ok(text, s, e)
                    && !f(s, e)
                {
                    return;
                }
            }
            return;
        }
        fold.map.clear();
        fold.map.reserve(fold.folded.len() + 1);
        for (i, c) in text.char_indices() {
            for _ in 0..fold_char(c).len_utf8() {
                fold.map.push(i);
            }
        }
        fold.map.push(text.len());
        let mut from = 0;
        while let Some(p) = self.finder.find(&fold.folded.as_bytes()[from..]) {
            let fs = from + p;
            let fe = fs + self.needle.len();
            from = fold.folded.ceil_char_boundary(fs + 1);
            if fe >= fold.map.len()
                || !fold.folded.is_char_boundary(fs)
                || !fold.folded.is_char_boundary(fe)
            {
                continue;
            }
            let (s, e) = (fold.map[fs], fold.map[fe]);
            if self.word_ok(text, s, e) && !f(s, e) {
                return;
            }
        }
    }
}

#[derive(Default)]
struct FoldScratch {
    buf: Vec<u8>,
    folded: String,
    map: Vec<usize>,
}

#[derive(Default)]
struct SearchScratch {
    bytes: Vec<u8>,
    fold: FoldScratch,
}

fn make_hit(
    path: &Arc<Path>,
    text: &str,
    line_no: u32,
    line_start: usize,
    s: usize,
    e: usize,
) -> SearchHit {
    let line_end = memchr::memchr(b'\n', &text.as_bytes()[line_start..])
        .map_or(text.len(), |p| line_start + p);
    let mut line = &text[line_start..line_end];
    let e = e.min(line_end);
    if let Some(l) = line.strip_suffix('\r') {
        line = l;
    }
    let ms = (s - line_start).min(line.len());
    let me = (e - line_start).clamp(ms, line.len());
    let col = line[..ms].chars().count() as u32;
    let (mut ws, mut we) = (0, line.len());
    if line.chars().count() > WINDOW_TOTAL {
        let st = line[..ms]
            .char_indices()
            .rev()
            .nth(WINDOW_BEFORE)
            .map_or(0, |(i, _)| i);
        let en = line[st..]
            .char_indices()
            .nth(WINDOW_TOTAL)
            .map_or(line.len(), |(i, _)| st + i)
            .max(me);
        ws = st;
        we = en;
    }
    SearchHit {
        path: path.clone(),
        line: line_no,
        col,
        line_text: line[ws..we].to_string(),
        match_range: (ms - ws) as u32..(me - ws) as u32,
    }
}

pub type OpenTexts = HashMap<PathBuf, Arc<str>>;

fn search_one(
    path: &Path,
    m: &Matcher,
    cancel: &AtomicBool,
    max_hits: usize,
    (open, left_out): (&OpenTexts, &AtomicUsize),
    scratch: &mut SearchScratch,
) -> Vec<SearchHit> {
    let mut hits = Vec::new();
    if cancel.load(Ordering::Relaxed) {
        return hits;
    }
    let text = if let Some(t) = open.get(path) {
        std::borrow::Cow::Borrowed(&**t)
    } else {
        use std::io::Read;
        let Ok(mut file) = std::fs::File::open(path) else {
            return hits;
        };
        if crate::tree::online_only_file(&file) {
            left_out.fetch_add(1, Ordering::Relaxed);
            return hits;
        }
        scratch.bytes.clear();
        scratch.bytes.reserve(READ_RESERVE);
        let head = (&mut file)
            .take(READ_RESERVE as u64)
            .read_to_end(&mut scratch.bytes);
        let whole = head.is_ok()
            && (scratch.bytes.len() < READ_RESERVE
                || file
                    .metadata()
                    .is_ok_and(|md| md.is_file() && md.len() <= MAX_FILE)
                    && file.read_to_end(&mut scratch.bytes).is_ok());
        if !whole || scratch.bytes.len() as u64 > MAX_FILE {
            return hits;
        }
        if memchr::memchr(0, &scratch.bytes[..scratch.bytes.len().min(8192)]).is_some() {
            return hits;
        }
        let body = scratch
            .bytes
            .strip_prefix(b"\xEF\xBB\xBF")
            .unwrap_or(&scratch.bytes);
        let t = String::from_utf8_lossy(body);
        if m.re.is_some() && t.contains("\r\n") {
            std::borrow::Cow::Owned(t.replace("\r\n", "\n"))
        } else {
            t
        }
    };
    let t: &str = &text;
    #[cfg(test)]
    assert!(!t.contains("PANIC_SEARCH"), "injected");
    let (mut line_no, mut line_start, mut pos) = (0u32, 0usize, 0usize);
    let mut shared: Option<Arc<Path>> = None;
    m.find_all(t, &mut scratch.fold, |s, e| {
        for nl in memchr::memchr_iter(b'\n', &t.as_bytes()[pos..s]) {
            line_no += 1;
            line_start = pos + nl + 1;
        }
        pos = s;
        let path = shared.get_or_insert_with(|| Arc::from(path));
        hits.push(make_hit(path, t, line_no, line_start, s, e));
        hits.len() < max_hits
    });
    hits
}

pub fn search_files(
    paths: &[PathBuf],
    query: &SearchQuery,
    cancel: &AtomicBool,
    max_hits: usize,
) -> Vec<SearchHit> {
    let mut out = Vec::new();
    let texts = (&OpenTexts::new(), &AtomicUsize::new(0));
    search_chunks(paths, texts, query, cancel, max_hits, |h| out.extend(h));
    out.truncate(max_hits);
    out
}

fn search_chunks(
    paths: &[PathBuf],
    texts: (&OpenTexts, &AtomicUsize),
    query: &SearchQuery,
    cancel: &AtomicBool,
    max_hits: usize,
    mut sink: impl FnMut(Vec<SearchHit>),
) {
    let Some(m) = Matcher::new(query) else { return };
    if max_hits == 0 {
        return;
    }
    let max_chunk = (rayon::current_num_threads() * 8).max(16);
    let (mut chunk, mut rest) = (FIRST_CHUNK.min(max_chunk), paths);
    let mut total = 0usize;
    while !rest.is_empty() {
        let (c, tail) = rest.split_at(chunk.min(rest.len()));
        rest = tail;
        chunk = (chunk * 2).min(max_chunk);
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let per: Vec<Vec<SearchHit>> = c
            .par_iter()
            .map_init(SearchScratch::default, |scratch, p| {
                search_one(
                    p,
                    &m,
                    cancel,
                    max_hits - total.min(max_hits),
                    texts,
                    scratch,
                )
            })
            .collect();
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let mut batch = Vec::new();
        for h in per {
            for hit in h {
                if total >= max_hits {
                    break;
                }
                total += 1;
                batch.push(hit);
            }
        }
        if !batch.is_empty() {
            sink(batch);
        }
        if total >= max_hits {
            return;
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobError {
    Regex(String),
    Crashed(String),
}

pub struct SearchJob {
    hits: Arc<Mutex<Vec<SearchHit>>>,
    failed: Arc<Mutex<Option<JobError>>>,
    done: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    left_out: Arc<AtomicUsize>,
}

impl SearchJob {
    pub fn start(
        paths: impl Into<Arc<[PathBuf]>>,
        open: OpenTexts,
        query: SearchQuery,
        max_hits: usize,
        notify: Arc<dyn Fn() + Send + Sync>,
    ) -> SearchJob {
        let paths = paths.into();
        let hits = Arc::new(Mutex::new(Vec::new()));
        let done = Arc::new(AtomicBool::new(false));
        let cancel = Arc::new(AtomicBool::new(false));
        let failed = Arc::new(Mutex::new(None));
        let left_out = Arc::new(AtomicUsize::new(0));
        let (h, d, c, fl) = (hits.clone(), done.clone(), cancel.clone(), failed.clone());
        let lo = left_out.clone();
        let spawned = std::thread::Builder::new()
            .name("iron-sheets-search".into())
            .spawn(move || {
                if let Err(e) = check(&query) {
                    *fl.lock() = Some(JobError::Regex(e));
                    d.store(true, Ordering::Release);
                    notify();
                    return;
                }
                let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    search_chunks(&paths, (&open, &lo), &query, &c, max_hits, |batch| {
                        h.lock().extend(batch);
                        notify();
                    });
                }));
                if let Err(e) = run {
                    *fl.lock() = Some(JobError::Crashed(crate::crash::panic_text(e.as_ref())));
                }
                d.store(true, Ordering::Release);
                notify();
            });
        if let Err(e) = spawned {
            *failed.lock() = Some(JobError::Crashed(e.to_string()));
            done.store(true, Ordering::Release);
        }
        SearchJob {
            hits,
            failed,
            done,
            cancel,
            left_out,
        }
    }

    pub fn poll(&self) -> Vec<SearchHit> {
        std::mem::take(&mut *self.hits.lock())
    }

    pub fn failed(&self) -> Option<JobError> {
        self.failed.lock().clone()
    }

    pub fn left_out(&self) -> usize {
        self.left_out.load(Ordering::Relaxed)
    }

    pub fn finished(&self) -> bool {
        self.done.load(Ordering::Acquire)
    }
}

impl Drop for SearchJob {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(t: &str, cs: bool, ww: bool) -> SearchQuery {
        SearchQuery {
            text: t.into(),
            case_sensitive: cs,
            whole_word: ww,
            regex: false,
        }
    }

    fn rx(t: &str, cs: bool, ww: bool) -> SearchQuery {
        SearchQuery {
            regex: true,
            ..q(t, cs, ww)
        }
    }

    fn matched(h: &SearchHit) -> &str {
        &h.line_text[h.match_range.start as usize..h.match_range.end as usize]
    }

    #[test]
    fn regex_finds_patterns_with_case_and_word_toggles() {
        let (_t, v) = setup();
        let no = AtomicBool::new(false);
        let h = search_files(&v, &rx("hel+o_?\\w*", false, false), &no, 100);
        let got: Vec<_> = h.iter().map(matched).collect();
        assert_eq!(
            got,
            [
                "Hello",
                "hello",
                "HELLO",
                "hello",
                "Hello",
                "helloworld",
                "hello_x",
                "hello"
            ]
        );
        assert_eq!(
            search_files(&v, &rx("^Hello", true, false), &no, 100).len(),
            1,
            "case-sensitive, ^ anchors at each line start"
        );
        assert_eq!(
            search_files(&v, &rx("hel+o", false, true), &no, 100).len(),
            6
        );
        let u = search_files(&v, &rx("ä\\w+", false, false), &no, 100);
        assert_eq!(
            u.iter().map(matched).collect::<Vec<_>>(),
            ["Äpfel", "äpfel"]
        );
        assert!(search_files(&v, &rx("z*", false, false), &no, 100).is_empty());
    }

    #[test]
    fn regex_matches_on_crlf_line_breaks_never_panic() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("c.md");
        std::fs::write(&p, "a\r\nb c\r\n\r\nd\n").unwrap();
        let no = AtomicBool::new(false);
        for (re, want) in [
            ("\\s", vec![(1, " ")]),
            ("\\n", vec![]),
            ("\\W", vec![(1, " ")]),
            ("\\s+d", vec![(3, "d")]),
            ("c\\s+", vec![(1, "c")]),
        ] {
            let h = search_files(std::slice::from_ref(&p), &rx(re, false, false), &no, 100);
            let got: Vec<(u32, &str)> = h.iter().map(|x| (x.line, matched(x))).collect();
            assert_eq!(got, want, "{re}");
        }
    }

    #[test]
    fn a_bom_is_not_a_column_of_the_first_line() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("b.md");
        std::fs::write(&p, "\u{feff}alpha beta\n").unwrap();
        let no = AtomicBool::new(false);
        let h = search_files(std::slice::from_ref(&p), &q("beta", false, false), &no, 100);
        assert_eq!(
            h.iter().map(|x| (x.line, x.col)).collect::<Vec<_>>(),
            [(0, 6)]
        );
    }

    #[test]
    fn regex_line_ends_and_line_breaks_match_crlf_files_like_lf_ones() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("c.md");
        std::fs::write(&p, "foo\r\nbar\r\nfox\r\n").unwrap();
        let no = AtomicBool::new(false);
        for (re, want) in [
            ("foo$", vec![(0, "foo")]),
            ("foo\\nbar", vec![(0, "foo")]),
            ("o.$", vec![(0, "oo"), (2, "ox")]),
            ("r$", vec![(1, "r")]),
        ] {
            let h = search_files(std::slice::from_ref(&p), &rx(re, true, false), &no, 100);
            let got: Vec<(u32, &str)> = h.iter().map(|x| (x.line, matched(x))).collect();
            assert_eq!(got, want, "{re}");
        }
    }

    #[test]
    fn bad_or_huge_regex_is_an_error_not_a_panic() {
        assert!(check(&rx("(unclosed", false, false)).is_err());
        assert!(check(&rx("a{1000}{1000}{1000}", false, false)).is_err());
        assert!(check(&rx("ok+", false, false)).is_ok());
        assert!(check(&q("(unclosed", false, false)).is_ok());
        let (_t, v) = setup();
        let no = AtomicBool::new(false);
        assert!(search_files(&v, &rx("(unclosed", false, false), &no, 100).is_empty());
    }

    fn setup() -> (tempfile::TempDir, Vec<PathBuf>) {
        let t = tempfile::tempdir().unwrap();
        let files = [
            ("a.md", "Hello World\nsecond line hello\r\nthird"),
            ("b.md", "no match here\nÄpfel und äpfel\nHELLO hello Hello"),
            ("c.md", "helloworld hello_x hello"),
        ];
        let mut v = vec![];
        for (n, c) in files {
            let p = t.path().join(n);
            std::fs::write(&p, c).unwrap();
            v.push(p);
        }
        std::fs::write(t.path().join("bin.dat"), b"hello\0bin").unwrap();
        v.push(t.path().join("bin.dat"));
        v.push(t.path().join("missing.md"));
        (t, v)
    }

    #[test]
    fn case_insensitive_ordered() {
        let (_t, v) = setup();
        let no = AtomicBool::new(false);
        let h = search_files(&v, &q("hello", false, false), &no, 100);
        let got: Vec<_> = h
            .iter()
            .map(|x| (x.path.file_name().unwrap().to_str().unwrap(), x.line, x.col))
            .collect();
        assert_eq!(
            got,
            vec![
                ("a.md", 0, 0),
                ("a.md", 1, 12),
                ("b.md", 2, 0),
                ("b.md", 2, 6),
                ("b.md", 2, 12),
                ("c.md", 0, 0),
                ("c.md", 0, 11),
                ("c.md", 0, 19)
            ]
        );
        let x = &h[1];
        assert_eq!(x.line_text, "second line hello");
        assert_eq!(
            &x.line_text[x.match_range.start as usize..x.match_range.end as usize],
            "hello"
        );
    }

    #[test]
    fn case_sensitive_and_word() {
        let (_t, v) = setup();
        let no = AtomicBool::new(false);
        assert_eq!(
            search_files(&v, &q("Hello", true, false), &no, 100).len(),
            2
        );
        let w = search_files(&v, &q("hello", false, true), &no, 100);
        assert_eq!(w.len(), 6);
        assert_eq!(search_files(&v, &q("", false, false), &no, 100).len(), 0);
        assert_eq!(search_files(&v, &q("hello", false, false), &no, 3).len(), 3);
    }

    #[test]
    fn unicode_insensitive() {
        let (_t, v) = setup();
        let no = AtomicBool::new(false);
        let h = search_files(&v, &q("ÄPFEL", false, false), &no, 100);
        assert_eq!(h.len(), 2);
        assert_eq!((h[0].col, h[1].col), (0, 10));
        assert_eq!(
            &h[1].line_text[h[1].match_range.start as usize..h[1].match_range.end as usize],
            "äpfel"
        );
        assert_eq!(
            search_files(&v, &q("äpfel", true, false), &no, 100).len(),
            1
        );
        assert!(
            search_files(&v, &q("äpfel", false, false), &AtomicBool::new(true), 100).is_empty()
        );
    }

    #[test]
    fn ascii_needle_in_text_with_other_letters() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.md");
        std::fs::write(&p, "\u{fc}ber MARK \u{130}mark\n5 \u{212A}elvin kelvin\n").unwrap();
        let count = |needle: &str| {
            let q = SearchQuery {
                text: needle.into(),
                case_sensitive: false,
                whole_word: false,
                regex: false,
            };
            search_files(std::slice::from_ref(&p), &q, &AtomicBool::new(false), 100)
                .iter()
                .map(|h| h.matched().to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(count("mark"), ["MARK", "mark"]);
        assert_eq!(count("ber"), ["ber"]);
        assert_eq!(count("KELVIN"), ["\u{212A}elvin", "kelvin"]);
        assert_eq!(count("elvin"), ["elvin", "elvin"]);
    }

    #[test]
    fn length_changing_fold_and_long_lines() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("x.md");
        let long = format!("{} Ⱥbc target {}", "x".repeat(500), "y".repeat(500));
        std::fs::write(&p, format!("Ⱥ Ⱥbc\n{long}")).unwrap();
        let no = AtomicBool::new(false);
        let h = search_files(std::slice::from_ref(&p), &q("ⱥbc", false, false), &no, 10);
        assert_eq!(h.len(), 2);
        assert_eq!((h[0].line, h[0].col), (0, 2));
        assert_eq!(
            &h[0].line_text[h[0].match_range.start as usize..h[0].match_range.end as usize],
            "Ⱥbc"
        );
        let h = search_files(&[p], &q("target", false, false), &no, 10);
        assert_eq!(h[0].line, 1);
        assert!(h[0].line_text.chars().count() <= 241);
        assert_eq!(
            &h[0].line_text[h[0].match_range.start as usize..h[0].match_range.end as usize],
            "target"
        );
        assert_eq!(h[0].col, 505);
    }

    #[test]
    fn hits_of_one_file_share_its_path_and_oversized_files_are_skipped() {
        let (_t, v) = setup();
        let no = AtomicBool::new(false);
        let h = search_files(&v, &q("hello", false, false), &no, 100);
        assert!(Arc::ptr_eq(&h[0].path, &h[1].path));
        assert!(!Arc::ptr_eq(&h[1].path, &h[2].path));
        let t = tempfile::tempdir().unwrap();
        let big = t.path().join("big.md");
        let mut text = vec![b'x'; MAX_FILE as usize];
        text[..6].copy_from_slice(b"hello ");
        std::fs::write(&big, &text).unwrap();
        assert_eq!(
            search_files(
                std::slice::from_ref(&big),
                &q("hello", false, false),
                &no,
                10
            )
            .len(),
            1
        );
        text.push(b'x');
        std::fs::write(&big, &text).unwrap();
        assert!(
            search_files(
                &[big, t.path().to_path_buf()],
                &q("hello", false, false),
                &no,
                10
            )
            .is_empty()
        );
    }

    #[test]
    fn a_panic_in_the_search_thread_finishes_the_job_with_an_error() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("p.md");
        std::fs::write(&p, "PANIC_SEARCH hello").unwrap();
        let job = SearchJob::start(
            vec![p],
            OpenTexts::new(),
            q("hello", false, false),
            100,
            Arc::new(|| {}),
        );
        for _ in 0..500 {
            if job.finished() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(job.finished());
        assert!(matches!(job.failed(), Some(JobError::Crashed(e)) if e.contains("injected")));
        let job = SearchJob::start(
            vec![],
            OpenTexts::new(),
            rx("(", false, false),
            100,
            Arc::new(|| {}),
        );
        for _ in 0..500 {
            if job.finished() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(matches!(job.failed(), Some(JobError::Regex(_))));
    }

    #[test]
    fn job_polls() {
        let (_t, v) = setup();
        let n = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let n2 = n.clone();
        let job = SearchJob::start(
            v,
            OpenTexts::new(),
            q("hello", false, false),
            100,
            Arc::new(move || {
                n2.fetch_add(1, Ordering::Relaxed);
            }),
        );
        let mut total = 0;
        for _ in 0..500 {
            total += job.poll().len();
            if job.finished() {
                total += job.poll().len();
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(total, 8);
        assert!(n.load(Ordering::Relaxed) >= 1);
    }

    #[test]
    fn open_text_replaces_the_file_on_disk() {
        let (t, _) = setup();
        let p = t.path().join("a.md");
        let open = OpenTexts::from([
            (p.clone(), Arc::from("fresh\nunsaved hello here\n")),
            (t.path().join("new.md"), Arc::from("hello unsaved only\n")),
        ]);
        let mut hits = Vec::new();
        search_chunks(
            &[p, t.path().join("new.md")],
            (&open, &AtomicUsize::new(0)),
            &q("hello", false, false),
            &AtomicBool::new(false),
            100,
            |h| hits.extend(h),
        );
        let got: Vec<_> = hits
            .iter()
            .map(|h| {
                (
                    h.path.file_name().unwrap().to_str().unwrap().to_string(),
                    h.line,
                    h.col,
                )
            })
            .collect();
        assert_eq!(
            got,
            vec![("a.md".to_string(), 1, 8), ("new.md".to_string(), 0, 0)],
            "disk text of a.md ignored, line numbers from the buffer"
        );
    }

    #[test]
    fn first_chunk_is_small() {
        let t = tempfile::tempdir().unwrap();
        let paths: Vec<_> = (0..100)
            .map(|i| {
                let p = t.path().join(format!("{i:03}.md"));
                std::fs::write(&p, "needle\n").unwrap();
                p
            })
            .collect();
        let mut sizes = Vec::new();
        search_chunks(
            &paths,
            (&OpenTexts::new(), &AtomicUsize::new(0)),
            &q("needle", false, false),
            &AtomicBool::new(false),
            1000,
            |h| sizes.push(h.len()),
        );
        assert_eq!(sizes.iter().sum::<usize>(), 100);
        assert_eq!(sizes[0], FIRST_CHUNK);
        assert!(
            sizes
                .windows(2)
                .all(|w| w[1] >= w[0] || w[1] == *sizes.last().unwrap()),
            "chunks grow: {sizes:?}"
        );
    }

    #[cfg(windows)]
    #[test]
    fn an_online_only_file_is_left_out_and_counted() {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (t.path().join("a.md"), t.path().join("b.md"));
        std::fs::write(&a, "needle").unwrap();
        std::fs::write(&b, "needle").unwrap();
        crate::tree::set_offline(&b, true);
        let job = SearchJob::start(
            vec![a.clone(), b],
            OpenTexts::new(),
            q("needle", false, false),
            10,
            Arc::new(|| {}),
        );
        while !job.finished() {
            std::thread::yield_now();
        }
        let hits = job.poll();
        assert_eq!(hits.len(), 1);
        assert_eq!(*hits[0].path, *a);
        assert_eq!(job.left_out(), 1);
    }
}
