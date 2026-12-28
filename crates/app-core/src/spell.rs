use crate::i18n::{fill, tr};
use crate::modules::{Deco, DecoStyle, Module, ModuleCx, SPELL};
use crate::platform::Waker;
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, unbounded};
use rustc_hash::{FxBuildHasher, FxHashMap, FxHashSet};
use spellbook::Dictionary;
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::hash::BuildHasher;
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime};

pub const EXIT_BUDGET: Duration = Duration::from_secs(2);
const DEBOUNCE: Duration = Duration::from_millis(400);
const HOLD: Duration = Duration::from_millis(60);
const MAX_CACHED: usize = 8192;
const MAX_SUGGESTIONS: usize = 5;
const MAX_VERDICTS: usize = 65_536;
const MAX_VERDICT_LEN: usize = 64;

#[cfg(feature = "spell-download")]
pub mod download;

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_apostrophe(c: char) -> bool {
    c == '\'' || c == '\u{2019}'
}

fn mark_run(rest: &str) -> usize {
    let Some(&c) = rest.as_bytes().first() else {
        return 0;
    };
    let n = rest.bytes().take_while(|&b| b == c).count();
    let ok = match c {
        b'*' => n <= 3,
        b'~' | b'=' => n == 2,
        _ => false,
    };
    if ok && rest[n..].chars().next().is_some_and(char::is_alphanumeric) {
        n
    } else {
        0
    }
}

fn gender_tail(rest: &str) -> usize {
    let Some(sep) = rest
        .chars()
        .next()
        .filter(|c| matches!(c, ':' | '*' | '_' | '/' | '\u{b7}'))
    else {
        return 0;
    };
    let after = &rest[sep.len_utf8()..];
    let tails: &[&str] = if sep == '_' {
        &["innen", "Innen"]
    } else {
        &["innen", "Innen", "in", "In"]
    };
    tails
        .iter()
        .find(|t| {
            after.starts_with(**t) && !after[t.len()..].chars().next().is_some_and(is_word_char)
        })
        .map_or(0, |t| sep.len_utf8() + t.len())
}

fn plain(w: &str) -> std::borrow::Cow<'_, str> {
    plain_gendered(w).0
}

fn plain_gendered(w: &str) -> (std::borrow::Cow<'_, str>, bool) {
    if !w.contains(['*', '~', '=', '_', ':', '/', '\u{b7}']) {
        return (w.into(), false);
    }
    let mut gendered = false;
    let noun = w.chars().next().is_some_and(char::is_uppercase);
    let mut out = String::with_capacity(w.len());
    let mut i = 0;
    while let Some(c) = w[i..].chars().next() {
        let g = if noun && i > 0 {
            gender_tail(&w[i..])
        } else {
            0
        };
        if g > 0 {
            out.extend(
                w[i + c.len_utf8()..i + g]
                    .chars()
                    .flat_map(char::to_lowercase),
            );
            gendered = true;
            i += g;
            continue;
        }
        if !matches!(c, '*' | '~' | '=') {
            out.push(c);
        }
        i += c.len_utf8();
    }
    (out.into(), gendered)
}

pub fn candidates(text: &str, skip: &[Range<usize>]) -> Vec<Range<usize>> {
    candidates_with(text, skip, true)
}

pub fn candidates_with(text: &str, skip: &[Range<usize>], join: bool) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut si = 0;
    let (mut chunk_end, mut chunk_ok) = (0usize, true);
    let mut it = text.char_indices().peekable();
    while let Some((start, c)) = it.next() {
        if !is_word_char(c) {
            continue;
        }
        let mut end = start + c.len_utf8();
        let noun = c.is_uppercase();
        while let Some(&(j, d)) = it.peek() {
            let g = if noun { gender_tail(&text[j..]) } else { 0 };
            let m = if join && matches!(d, '*' | '~' | '=') {
                mark_run(&text[j..])
            } else {
                0
            };
            if g > 0 || m > 0 {
                end = j + g.max(m);
                while it.peek().is_some_and(|&(k, _)| k < end) {
                    it.next();
                }
                if g > 0 {
                    break;
                }
                continue;
            }
            let inner_apostrophe = is_apostrophe(d)
                && text[j + d.len_utf8()..]
                    .chars()
                    .next()
                    .is_some_and(char::is_alphanumeric);
            if !is_word_char(d) && !inner_apostrophe {
                break;
            }
            end = j + d.len_utf8();
            it.next();
        }
        while si < skip.len() && skip[si].end <= start {
            si += 1;
        }
        if start >= chunk_end {
            let a = text[..start]
                .char_indices()
                .rfind(|&(_, c)| c.is_whitespace())
                .map_or(0, |(i, c)| i + c.len_utf8());
            chunk_end = text[end..]
                .find(char::is_whitespace)
                .map_or(text.len(), |i| end + i);
            let chunk = &text[a..chunk_end];
            chunk_ok = !(chunk.contains("://")
                || chunk.contains('@')
                || chunk.contains('/')
                || chunk.contains('\\')
                || chunk.starts_with("www."));
        }
        if skip.get(si).is_some_and(|s| s.start < end) || !chunk_ok || !is_prose(text, start, end) {
            continue;
        }
        out.push(start..end);
    }
    out
}

fn quoted(text: &str, skip: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut open: Option<(usize, char)> = None;
    let mut si = 0;
    for (i, c) in text.char_indices() {
        while si < skip.len() && skip[si].end <= i {
            si += 1;
        }
        if skip.get(si).is_some_and(|r| r.start <= i) {
            continue;
        }
        match open {
            None if matches!(c, '"' | '\u{201c}' | '\u{201e}') => {
                open = Some((i + c.len_utf8(), c));
            }
            None => {}
            Some((s, o)) => {
                let close = match o {
                    '"' => c == '"',
                    '\u{201c}' => c == '\u{201d}',
                    _ => matches!(c, '\u{201c}' | '\u{201d}'),
                };
                if close {
                    out.push(s..i);
                    open = None;
                }
            }
        }
    }
    out
}

fn widened(
    text: &str,
    skip: &[Range<usize>],
    quotes: bool,
    marker: Option<Range<usize>>,
) -> Vec<Range<usize>> {
    let mut all = if quotes {
        Vec::new()
    } else {
        quoted(text, skip)
    };
    all.extend_from_slice(skip);
    all.extend(marker);
    all.sort_by_key(|r| r.start);
    let mut out: Vec<Range<usize>> = Vec::with_capacity(all.len());
    for r in all {
        match out.last_mut() {
            Some(l) if r.start <= l.end => l.end = l.end.max(r.end),
            _ => out.push(r),
        }
    }
    out
}

fn is_prose(text: &str, start: usize, end: usize) -> bool {
    let tok = plain(&text[start..end]);
    if tok.chars().count() < 2 || tok.chars().any(|c| c.is_numeric() || c == '_') {
        return false;
    }
    let mut prev_lower = false;
    let mut upper = 0;
    let mut letters = 0;
    for c in tok.chars() {
        if c.is_uppercase() {
            if prev_lower {
                return false;
            }
            upper += 1;
        }
        prev_lower = c.is_lowercase();
        letters += usize::from(c.is_alphabetic());
    }
    if upper == letters && letters <= 3 {
        return false;
    }
    let before = text[..start].chars().next_back();
    let after = text[end..].chars().next();
    if matches!(before, Some('#' | '@' | '\\' | '<' | '/')) {
        return false;
    }
    let dot_before = before == Some('.')
        && text[..start]
            .chars()
            .rev()
            .nth(1)
            .is_some_and(char::is_alphanumeric);
    let dot_after = after == Some('.')
        && text[end + 1..]
            .chars()
            .next()
            .is_some_and(char::is_alphanumeric);
    !(dot_before || dot_after)
}

fn compound(text: &str, r: Range<usize>) -> Range<usize> {
    let inside = |c: char| is_word_char(c) || is_apostrophe(c) || c == '-';
    let edge = |c: char| is_apostrophe(c) || c == '-';
    let start = text[..r.start]
        .char_indices()
        .rev()
        .take_while(|&(_, c)| inside(c))
        .last()
        .map_or(r.start, |(i, _)| i);
    let end = text[r.end..]
        .char_indices()
        .find(|&(_, c)| !inside(c))
        .map_or(text.len(), |(i, _)| r.end + i);
    let w = &text[start..end];
    let s = start + (w.len() - w.trim_start_matches(edge).len());
    s..s + w.trim_matches(edge).len()
}

pub fn candidate_at(
    line: &str,
    skip: &[Range<usize>],
    at: usize,
    join: bool,
) -> Option<Range<usize>> {
    candidates_with(line, skip, join)
        .into_iter()
        .find(|r| r.start <= at && at <= r.end)
}

pub fn word_at(text: &str, at: usize) -> Option<Range<usize>> {
    let at = at.min(text.len());
    let inside = |c: char| c.is_alphanumeric() || is_apostrophe(c) || c == '_';
    let start = text[..at]
        .char_indices()
        .rev()
        .take_while(|&(_, c)| inside(c))
        .last()
        .map_or(at, |(i, _)| i);
    let end = text[at..]
        .char_indices()
        .find(|&(_, c)| !inside(c))
        .map_or(text.len(), |(i, _)| at + i);
    let w = &text[start..end];
    let trimmed = w.trim_matches(is_apostrophe);
    if trimmed.is_empty() {
        return None;
    }
    let s = start + (w.len() - w.trim_start_matches(is_apostrophe).len());
    Some(s..s + trimmed.len())
}

fn joined(compound: &str) -> Option<String> {
    let mut out = String::with_capacity(compound.len());
    for (i, part) in compound.split('-').filter(|p| !p.is_empty()).enumerate() {
        let mut cs = part.chars();
        match cs.next() {
            Some(c) if i > 0 && c.is_uppercase() => out.extend(c.to_lowercase().chain(cs)),
            Some(_) if i > 0 => return None,
            _ => out.push_str(part),
        }
    }
    Some(out)
}

fn forms(entry: &str) -> Vec<String> {
    let (stem, ends) = entry.split_once('/').unwrap_or((entry, ""));
    let stem = stem.trim();
    if stem.is_empty() {
        return Vec::new();
    }
    std::iter::once(stem.to_string())
        .chain(
            ends.split(',')
                .map(str::trim)
                .filter(|e| !e.is_empty())
                .map(|e| format!("{stem}{e}")),
        )
        .collect()
}

fn key_of(text: &str, skip: &[Range<usize>], join: bool) -> u64 {
    FxBuildHasher.hash_one((text, skip, join))
}

type Bad = Arc<[Range<usize>]>;

#[derive(Default)]
struct ParaCache {
    map: FxHashMap<u64, (Bad, Cell<u64>)>,
    tick: Cell<u64>,
}

impl ParaCache {
    fn stamp(&self) -> u64 {
        self.tick.set(self.tick.get() + 1);
        self.tick.get()
    }

    fn get(&self, key: u64) -> Option<&Bad> {
        let (bad, used) = self.map.get(&key)?;
        used.set(self.stamp());
        Some(bad)
    }

    fn insert(&mut self, key: u64, bad: Bad) {
        let t = self.stamp();
        self.map.insert(key, (bad, Cell::new(t)));
        if self.map.len() > MAX_CACHED {
            let mut used: Vec<u64> = self.map.values().map(|(_, u)| u.get()).collect();
            let half = used.len() / 2;
            let cut = *used.select_nth_unstable(half).1;
            self.map.retain(|_, (_, u)| u.get() > cut);
        }
    }

    fn clear(&mut self) {
        self.map.clear();
    }

    fn len(&self) -> usize {
        self.map.len()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LangState {
    Loaded { ms: u32 },
    Off,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LangInfo {
    pub id: String,
    pub state: LangState,
    pub dic: PathBuf,
}

pub fn dict_dir(personal: &Path) -> PathBuf {
    personal.parent().unwrap_or(Path::new("")).join("hunspell")
}

fn expand_home(dir: &str) -> PathBuf {
    match dir.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
            let home = std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .unwrap_or_default();
            Path::new(&home).join(rest.trim_start_matches(['/', '\\']))
        }
        _ => PathBuf::from(dir),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WordList {
    Everywhere,
    Workspace,
}

#[derive(Default)]
struct List {
    path: PathBuf,
    entries: Vec<String>,
    mtime: Option<SystemTime>,
}

impl List {
    fn load(&mut self, path: PathBuf) {
        self.mtime = file_time(&path);
        match std::fs::read_to_string(&path) {
            Ok(t) => {
                let lines = t.lines().map(str::trim).filter(|l| !l.is_empty());
                self.entries = lines.map(String::from).collect();
            }
            Err(e) if path == self.path && e.kind() != std::io::ErrorKind::NotFound => {}
            Err(_) => self.entries.clear(),
        }
        self.path = path;
    }
}

fn file_time(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

#[derive(Default)]
struct Engine {
    pool: FxHashMap<PathBuf, Dictionary>,
    active: Vec<(String, PathBuf)>,
    personal: FxHashSet<String>,
    lists: [List; 2],
    notices: Vec<String>,
    verdicts: FxHashMap<String, bool>,
}

fn aff_encoding(aff: &[u8]) -> String {
    aff.split(|&b| b == b'\n')
        .find_map(|l| {
            let l = l.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(l).trim_ascii();
            l.strip_prefix(b"SET")
                .filter(|v| v.first().is_some_and(u8::is_ascii_whitespace))
        })
        .map(|v| String::from_utf8_lossy(v.trim_ascii()).into_owned())
        .unwrap_or_default()
}

fn latin(bytes: &[u8], euro: bool) -> String {
    bytes
        .iter()
        .map(|&b| match (euro, b) {
            (true, 0xA4) => '\u{20AC}',
            (true, 0xA6) => '\u{160}',
            (true, 0xA8) => '\u{161}',
            (true, 0xB4) => '\u{17D}',
            (true, 0xB8) => '\u{17E}',
            (true, 0xBC) => '\u{152}',
            (true, 0xBD) => '\u{153}',
            (true, 0xBE) => '\u{178}',
            _ => char::from(b),
        })
        .collect()
}

fn decode(mut bytes: Vec<u8>, set: &str) -> Result<(String, bool), String> {
    if bytes.starts_with(b"\xEF\xBB\xBF") {
        bytes.drain(..3);
    }
    match set.to_ascii_uppercase().replace(['-', '_'], "").as_str() {
        "" => Ok(String::from_utf8(bytes)
            .map_or_else(|e| (latin(e.as_bytes(), false), true), |t| (t, false))),
        "UTF8" => String::from_utf8(bytes).map(|t| (t, false)).map_err(|e| {
            fill(
                tr("not valid UTF-8: {error}"),
                &[("error", &e.utf8_error().to_string())],
            )
        }),
        "ISO88591" => Ok((latin(&bytes, false), true)),
        "ISO885915" => Ok((latin(&bytes, true), true)),
        _ => String::from_utf8(bytes).map(|t| (t, false)).map_err(|_| {
            fill(
                tr("encoding {set} is not supported (UTF-8, ISO8859-1 and ISO8859-15 are)"),
                &[("set", set)],
            )
        }),
    }
}

fn load_dictionary(dic: &Path) -> Result<Dictionary, String> {
    let affix = |e: String| fill(tr("affix file: {error}"), &[("error", &e)]);
    let dict = |e: String| fill(tr("dictionary file: {error}"), &[("error", &e)]);
    let aff = std::fs::read(dic.with_extension("aff")).map_err(|e| affix(e.to_string()))?;
    let set = aff_encoding(&aff);
    let (mut aff, latin) = decode(aff, &set).map_err(affix)?;
    if latin
        && !aff
            .lines()
            .any(|l| l.split_whitespace().next() == Some("FLAG"))
    {
        aff.insert_str(0, "FLAG UTF-8\n");
    }
    let words = std::fs::read(dic).map_err(|e| dict(e.to_string()))?;
    let (words, _) = decode(words, &set).map_err(dict)?;
    match catch_unwind(AssertUnwindSafe(|| Dictionary::new(&aff, &words))) {
        Ok(Ok(d)) => Ok(d),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err(tr("the dictionary parser crashed").into()),
    }
}

impl Engine {
    fn configure(&mut self, dirs: &[String], off: &[String], words: [PathBuf; 2]) -> Vec<LangInfo> {
        for (l, path) in self.lists.iter_mut().zip(words) {
            l.load(path);
        }
        self.expand_entries();
        self.verdicts.clear();
        let mut found: Vec<(String, PathBuf)> = Vec::new();
        let own = dict_dir(&self.lists[0].path);
        for d in std::iter::once(own).chain(dirs.iter().map(|d| expand_home(d))) {
            let Ok(rd) = std::fs::read_dir(d) else {
                continue;
            };
            for e in rd.flatten() {
                let p = e.path();
                let Some(id) = p
                    .extension()
                    .filter(|x| *x == "dic")
                    .and(p.file_stem())
                    .map(|s| s.to_string_lossy().into_owned())
                else {
                    continue;
                };
                if p.with_extension("aff").is_file() && !found.iter().any(|(i, _)| *i == id) {
                    found.push((id, p));
                }
            }
        }
        found.sort();
        self.active.clear();
        let wanted: FxHashSet<&PathBuf> = found
            .iter()
            .filter(|(id, _)| !off.contains(id))
            .map(|(_, p)| p)
            .collect();
        self.pool.retain(|p, _| wanted.contains(p));
        let mut langs = Vec::new();
        for (id, path) in found {
            let state = if off.contains(&id) {
                LangState::Off
            } else if self.pool.contains_key(&path) {
                self.active.push((id.clone(), path.clone()));
                LangState::Loaded { ms: 0 }
            } else {
                let t = Instant::now();
                match load_dictionary(&path) {
                    Ok(d) => {
                        self.pool.insert(path.clone(), d);
                        self.active.push((id.clone(), path.clone()));
                        LangState::Loaded {
                            ms: t.elapsed().as_millis() as u32,
                        }
                    }
                    Err(e) => {
                        self.notices.push(fill(
                            tr("Spell check: dictionary {id} not used: {error}"),
                            &[("id", &id), ("error", &e)],
                        ));
                        LangState::Failed(e)
                    }
                }
            };
            langs.push(LangInfo {
                id,
                state,
                dic: path,
            });
        }
        langs
    }

    fn expand_entries(&mut self) {
        let all = self.lists.iter().flat_map(|l| &l.entries);
        self.personal = all.flat_map(|e| forms(e)).collect();
    }

    fn fail(&mut self, i: usize) {
        let (id, path) = self.active.remove(i);
        self.pool.remove(&path);
        self.verdicts.clear();
        self.notices.push(fill(
            tr("Spell check: dictionary {id} failed and is switched off"),
            &[("id", &id)],
        ));
    }

    fn accepted(&mut self, raw: &str) -> bool {
        let key = raw.replace('\u{2019}', "'");
        if let Some(&ok) = self.verdicts.get(&key) {
            return ok;
        }
        let (word, gender) = plain_gendered(&key);
        let word = word.into_owned();
        let langs = self.active.len();
        let ok =
            self.lookup(&word) || (gender && key.len() <= MAX_VERDICT_LEN && self.gendered(&word));
        if langs == self.active.len() && key.len() <= MAX_VERDICT_LEN {
            if self.verdicts.len() >= MAX_VERDICTS {
                self.verdicts.clear();
            }
            self.verdicts.insert(key, ok);
        }
        ok
    }

    fn lookup(&mut self, word: &str) -> bool {
        if self.personal.contains(word) || self.personal.contains(&word.to_lowercase()) {
            return true;
        }
        let mut crashed = Vec::new();
        let mut ok = self.active.is_empty();
        for (i, (_, p)) in self.active.iter().enumerate() {
            match catch_unwind(AssertUnwindSafe(|| self.pool[p].check(word))) {
                Ok(true) => {
                    ok = true;
                    break;
                }
                Ok(false) => {}
                Err(_) => crashed.push(i),
            }
        }
        for i in crashed.into_iter().rev() {
            self.fail(i);
        }
        ok
    }

    fn gendered(&mut self, word: &str) -> bool {
        for suffix in ["innen", "in"] {
            let Some(stem) = word.strip_suffix(suffix) else {
                continue;
            };
            if stem.chars().next().is_some_and(char::is_uppercase)
                && stem.chars().count() >= 3
                && (self.lookup(stem) || self.lookup(&format!("{stem}e")))
            {
                return true;
            }
        }
        false
    }

    fn misspelled(&mut self, text: &str, words: &[Range<usize>]) -> Vec<Range<usize>> {
        let mut out = Vec::new();
        let mut whole: Option<(Range<usize>, bool)> = None;
        for r in words {
            let w = &text[r.clone()];
            let (before, after) = (
                text[..r.start].ends_with('-'),
                text[r.end..].starts_with('-'),
            );
            if before || after {
                if whole.as_ref().is_none_or(|(c, _)| c.end <= r.start) {
                    let c = compound(text, r.clone());
                    let ok = c != *r
                        && (self.accepted(&text[c.clone()])
                            || joined(&text[c.clone()]).is_some_and(|j| self.accepted(&j)));
                    whole = Some((c, ok));
                }
                if whole.as_ref().is_some_and(|(_, ok)| *ok)
                    || (after && self.accepted(&format!("{w}-")))
                    || (before && self.accepted(&format!("-{w}")))
                {
                    continue;
                }
            }
            if !self.accepted(w)
                && !(text[r.end..].starts_with('.') && self.accepted(&format!("{w}.")))
            {
                out.push(r.clone());
            }
        }
        out
    }

    fn suggestions(&mut self, word: &str) -> Option<Vec<String>> {
        if self.accepted(word) {
            return None;
        }
        let word = plain(word).replace('\u{2019}', "'");
        let mut out: Vec<String> = Vec::new();
        let mut crashed = Vec::new();
        for (i, (_, p)) in self.active.iter().enumerate() {
            let mut got = Vec::new();
            if catch_unwind(AssertUnwindSafe(|| self.pool[p].suggest(&word, &mut got))).is_err() {
                crashed.push(i);
            }
            for s in got {
                if !out.contains(&s) {
                    out.push(s);
                }
            }
        }
        for i in crashed.into_iter().rev() {
            self.fail(i);
        }
        let mut fine = Vec::new();
        for s in out {
            if fine.len() < MAX_SUGGESTIONS && self.misspelled(&s, &candidates(&s, &[])).is_empty()
            {
                fine.push(s);
            }
        }
        Some(fine)
    }

    fn lists_changed(&mut self) -> bool {
        let mut changed = false;
        for l in &mut self.lists {
            let now = file_time(&l.path);
            changed |= now != l.mtime;
            l.mtime = now;
        }
        changed
    }

    fn words(&self, list: WordList) -> Vec<String> {
        let mut w = self.lists[list as usize].entries.clone();
        w.sort();
        w.dedup();
        w
    }

    fn reread(&mut self, list: WordList) {
        let l = &mut self.lists[list as usize];
        if file_time(&l.path) != l.mtime {
            l.load(l.path.clone());
            self.expand_entries();
            self.verdicts.clear();
        }
    }

    fn remove_word(&mut self, list: WordList, word: &str) {
        self.reread(list);
        let l = &mut self.lists[list as usize];
        let n = l.entries.len();
        l.entries.retain(|e| e != word);
        if l.entries.len() == n {
            return;
        }
        self.expand_entries();
        self.verdicts.clear();
        let l = &mut self.lists[list as usize];
        let path = &l.path;
        let r = std::fs::read_to_string(path).and_then(|text| {
            let kept: String = text
                .lines()
                .filter(|l| l.trim() != word)
                .flat_map(|l| [l, "\n"])
                .collect();
            iron_sheets_core::textio::atomic_write(path, kept.as_bytes())
        });
        l.mtime = file_time(path);
        if let Err(e) = r {
            self.notices.push(fill(
                tr("Spell check: cannot remove \"{word}\" from {path}: {error}"),
                &[
                    ("word", word),
                    ("path", &path.display().to_string()),
                    ("error", &e.to_string()),
                ],
            ));
        }
    }

    fn add_word(&mut self, list: WordList, word: &str) {
        let word = plain(word.trim());
        let word = word.as_ref();
        self.reread(list);
        let l = &mut self.lists[list as usize];
        if word.is_empty() || l.entries.iter().any(|e| e == word) {
            return;
        }
        l.entries.push(word.to_string());
        self.personal.extend(forms(word));
        self.verdicts.clear();
        let path = &l.path;
        use std::io::Write;
        let made = path.parent().map_or(Ok(()), std::fs::create_dir_all);
        let lead = if std::fs::read(path).is_ok_and(|b| b.last().is_some_and(|&c| c != b'\n')) {
            "\n"
        } else {
            ""
        };
        let r = made
            .and_then(|()| {
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(path)
            })
            .and_then(|mut f| writeln!(f, "{lead}{word}"));
        l.mtime = file_time(path);
        if let Err(e) = r {
            self.notices.push(fill(
                tr("Spell check: cannot save \"{word}\" to {path}: {error}"),
                &[
                    ("word", word),
                    ("path", &path.display().to_string()),
                    ("error", &e.to_string()),
                ],
            ));
        }
    }
}

enum Job {
    Config {
        era: u64,
        dirs: Vec<String>,
        off: Vec<String>,
        words: [PathBuf; 2],
    },
    Check {
        era: u64,
        key: u64,
        text: String,
        words: Vec<Range<usize>>,
        due: Instant,
    },
    Suggest {
        era: u64,
        word: String,
    },
    Add {
        era: u64,
        list: WordList,
        word: String,
    },
    Remove {
        era: u64,
        list: WordList,
        word: String,
    },
    Typing,
}

enum Msg {
    Checked {
        era: u64,
        key: u64,
        bad: Vec<Range<usize>>,
    },
    Suggested {
        era: u64,
        word: String,
        list: Option<Vec<String>>,
    },
    Langs(Vec<LangInfo>),
    Words([Vec<String>; 2]),
    ListsChanged,
    Notice(String),
}

static CHECKS_RUN: AtomicUsize = AtomicUsize::new(0);

fn worker(rx: Receiver<Job>, tx: Sender<Msg>, waker: Arc<dyn Waker>) {
    let mut eng = Engine::default();
    let mut era = 0u64;
    let mut quiet = Instant::now();
    let mut pending: Vec<Job> = Vec::new();
    let both = |e: &Engine| [WordList::Everywhere, WordList::Workspace].map(|l| e.words(l));
    loop {
        fn when(j: &Job, quiet: Instant) -> Instant {
            if let Job::Check { due, .. } = j {
                (*due).max(quiet)
            } else {
                quiet
            }
        }
        let next = pending.iter().map(|j| when(j, quiet)).min();
        let first = match next {
            Some(t) => rx.recv_timeout(t.saturating_duration_since(Instant::now())),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let mut sent = false;
        let mut batch = match first {
            Ok(j) => vec![j],
            Err(RecvTimeoutError::Timeout) => Vec::new(),
            Err(RecvTimeoutError::Disconnected) => return,
        };
        batch.extend(rx.try_iter());
        for j in batch {
            match j {
                Job::Config {
                    era: g,
                    dirs,
                    off,
                    words,
                } => {
                    era = g;
                    let langs = eng.configure(&dirs, &off, words);
                    sent |= tx.send(Msg::Langs(langs)).is_ok();
                    sent |= tx.send(Msg::Words(both(&eng))).is_ok();
                }
                Job::Add { era: g, list, word } => {
                    era = g;
                    eng.add_word(list, &word);
                    sent |= tx.send(Msg::Words(both(&eng))).is_ok();
                }
                Job::Remove { era: g, list, word } => {
                    era = g;
                    eng.remove_word(list, &word);
                    sent |= tx.send(Msg::Words(both(&eng))).is_ok();
                }
                Job::Suggest { era: g, word } => {
                    let list = eng.suggestions(&word);
                    sent |= tx.send(Msg::Suggested { era: g, word, list }).is_ok();
                }
                Job::Typing => quiet = Instant::now() + DEBOUNCE,
                c @ Job::Check { .. } => pending.push(c),
            }
        }
        let now = Instant::now();
        let (ready, later): (Vec<Job>, Vec<Job>) =
            pending.drain(..).partition(|j| when(j, quiet) <= now);
        pending = later;
        if !ready.is_empty() && eng.lists_changed() {
            sent |= tx.send(Msg::ListsChanged).is_ok();
        }
        for j in ready {
            if let Job::Check {
                era: g,
                key,
                text,
                words,
                ..
            } = j
            {
                if g != era {
                    continue;
                }
                CHECKS_RUN.fetch_add(1, Ordering::Relaxed);
                let bad = eng.misspelled(&text, &words);
                sent |= tx.send(Msg::Checked { era: g, key, bad }).is_ok();
            }
        }
        for n in eng.notices.drain(..) {
            sent |= tx.send(Msg::Notice(n)).is_ok();
        }
        if sent {
            waker.wake();
        }
    }
}

fn ctx_hash(text: &str, r: &Range<usize>) -> u64 {
    use std::hash::Hasher;
    let side = |c: Option<char>| c.filter(|c| !c.is_whitespace()).unwrap_or(' ');
    let mut h = rustc_hash::FxHasher::default();
    h.write_u32(side(text[..r.start].chars().next_back()) as u32);
    for c in text[r.clone()].chars() {
        h.write_u32(if c == '\u{2019}' { '\'' } else { c } as u32);
    }
    h.write_u32(side(text[r.end..].chars().next()) as u32);
    h.finish()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WordMenu {
    Fine,
    Pending,
    Bad(Vec<String>),
}

pub struct SpellModule {
    tx: Option<Sender<Job>>,
    rx: Option<Receiver<Msg>>,
    cfg: Option<(Vec<String>, Vec<String>, [PathBuf; 2])>,
    era: u64,
    cache: ParaCache,
    queued: RefCell<FxHashSet<u64>>,
    flagged: RefCell<FxHashSet<u64>>,
    suggestions: RefCell<FxHashMap<String, Option<Vec<String>>>>,
    asked: RefCell<FxHashSet<String>>,
    epoch: u64,
    quotes: bool,
    callouts: bool,
    join: bool,
    scope_gen: u64,
    last_doc: Option<(PathBuf, u64)>,
    unsaved: bool,
    langs: Option<Vec<LangInfo>>,
    words: Option<[Vec<String>; 2]>,
    notices: VecDeque<String>,
    waker: Option<Arc<dyn Waker>>,
    #[cfg(feature = "spell-download")]
    dl: Downloads,
}

#[cfg(feature = "spell-download")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fetching {
    Running,
    Removing,
    Failed(String),
}

#[cfg(feature = "spell-download")]
type Done = (String, bool, Result<(), String>);

#[cfg(feature = "spell-download")]
struct Downloads {
    fetch: download::Fetch,
    jobs: Vec<(String, Fetching)>,
    tx: Sender<Done>,
    rx: Receiver<Done>,
}

impl Default for SpellModule {
    fn default() -> Self {
        SpellModule::new()
    }
}

impl SpellModule {
    pub fn new() -> SpellModule {
        SpellModule {
            tx: None,
            rx: None,
            cfg: None,
            era: 0,
            cache: ParaCache::default(),
            queued: RefCell::default(),
            flagged: RefCell::default(),
            suggestions: RefCell::default(),
            asked: RefCell::default(),
            epoch: 0,
            quotes: false,
            callouts: false,
            join: true,
            scope_gen: 0,
            last_doc: None,
            unsaved: false,
            langs: None,
            words: None,
            notices: VecDeque::new(),
            waker: None,
            #[cfg(feature = "spell-download")]
            dl: {
                let (tx, rx) = unbounded();
                Downloads {
                    fetch: download::http(),
                    jobs: Vec::new(),
                    tx,
                    rx,
                }
            },
        }
    }

    pub fn configure(&mut self, dirs: &[String], off: &[String], words: [PathBuf; 2]) {
        self.cfg = Some((dirs.to_vec(), off.to_vec(), words));
        self.reset();
        self.send_config();
    }

    pub fn joins_formatted(&self) -> bool {
        self.join
    }

    pub fn set_scope(&mut self, quotes: bool, callouts: bool, join: bool) {
        if (self.quotes, self.callouts, self.join) != (quotes, callouts, join) {
            (self.quotes, self.callouts, self.join) = (quotes, callouts, join);
            self.flagged.get_mut().clear();
            self.scope_gen += 1;
            self.epoch += 1;
        }
    }

    fn send_config(&self) {
        if let (Some(tx), Some((dirs, off, words))) = (&self.tx, &self.cfg) {
            let _ = tx.send(Job::Config {
                era: self.era,
                dirs: dirs.clone(),
                off: off.clone(),
                words: words.clone(),
            });
        }
    }

    fn reset(&mut self) {
        self.era += 1;
        self.cache.clear();
        self.queued.get_mut().clear();
        self.flagged.get_mut().clear();
        self.suggestions.get_mut().clear();
        self.asked.get_mut().clear();
        self.epoch += 1;
    }

    pub fn langs(&self) -> Option<&[LangInfo]> {
        self.langs.as_deref()
    }

    pub fn cached(&self) -> usize {
        self.cache.len()
    }

    pub fn checks_run() -> usize {
        CHECKS_RUN.load(Ordering::Relaxed)
    }

    pub fn word_menu(&self, text: &str, range: Range<usize>) -> WordMenu {
        let Some(word) = text.get(range.clone()) else {
            return WordMenu::Fine;
        };
        if !self.flagged.borrow().contains(&ctx_hash(text, &range)) {
            return WordMenu::Fine;
        }
        if plain(word) != word {
            return WordMenu::Bad(Vec::new());
        }
        if let Some(r) = self.suggestions.borrow().get(word) {
            return r.clone().map_or(WordMenu::Fine, WordMenu::Bad);
        }
        if self.asked.borrow_mut().insert(word.to_string()) {
            if let Some(tx) = &self.tx {
                let _ = tx.send(Job::Suggest {
                    era: self.era,
                    word: word.to_string(),
                });
            }
        }
        WordMenu::Pending
    }

    pub fn finish(&mut self, budget: Duration) {
        self.tx = None;
        let until = Instant::now() + budget;
        if let Some(rx) = self.rx.take().filter(|_| self.unsaved) {
            while rx.recv_deadline(until).is_ok() {}
        }
    }

    pub fn add_word(&mut self, list: WordList, word: &str) {
        self.unsaved = true;
        let era = self.era + 1;
        if let Some(tx) = &self.tx {
            let _ = tx.send(Job::Add {
                era,
                list,
                word: word.to_string(),
            });
        }
        self.reset();
    }

    pub fn remove_word(&mut self, list: WordList, word: &str) {
        self.unsaved = true;
        let era = self.era + 1;
        if let Some(tx) = &self.tx {
            let _ = tx.send(Job::Remove {
                era,
                list,
                word: word.to_string(),
            });
        }
        self.reset();
    }

    pub fn words(&self, list: WordList) -> Option<&[String]> {
        self.words.as_ref().map(|w| &*w[list as usize])
    }

    pub fn words_path(&self, list: WordList) -> Option<&Path> {
        self.cfg.as_ref().map(|c| &*c.2[list as usize])
    }

    pub fn dict_dir(&self) -> Option<PathBuf> {
        self.words_path(WordList::Everywhere).map(dict_dir)
    }

    #[cfg(feature = "spell-download")]
    pub fn set_fetch(&mut self, fetch: download::Fetch) {
        self.dl.fetch = fetch;
    }

    #[cfg(feature = "spell-download")]
    pub fn fetches(&self) -> &[(String, Fetching)] {
        &self.dl.jobs
    }

    #[cfg(feature = "spell-download")]
    pub fn install(&mut self, id: &str) {
        let (Some(e), Some(dir)) = (download::entry(id), self.dict_dir()) else {
            return;
        };
        if self
            .dl
            .jobs
            .iter()
            .any(|(i, f)| i == id && !matches!(f, Fetching::Failed(_)))
        {
            return;
        }
        self.dl.jobs.retain(|(i, _)| i != id);
        self.dl.jobs.push((id.to_string(), Fetching::Running));
        let fetch = self.dl.fetch.clone();
        self.spawn(id, true, move || download::install(&*fetch, e, &dir));
    }

    #[cfg(feature = "spell-download")]
    pub fn uninstall(&mut self, id: &str) {
        let Some(dir) = self.dict_dir() else { return };
        if self.dl.jobs.iter().any(|(i, _)| i == id) {
            return;
        }
        self.dl.jobs.push((id.to_string(), Fetching::Removing));
        let owned = id.to_string();
        self.spawn(id, false, move || download::remove(&dir, &owned));
    }

    #[cfg(feature = "spell-download")]
    fn spawn(
        &mut self,
        id: &str,
        install: bool,
        job: impl FnOnce() -> Result<(), String> + Send + 'static,
    ) {
        let tx = self.dl.tx.clone();
        let waker = self.waker.clone();
        let owned = id.to_string();
        let r = std::thread::Builder::new()
            .name("iron-sheets-spell-download".into())
            .spawn(move || {
                let _ = tx.send((owned, install, job()));
                if let Some(w) = waker {
                    w.wake();
                }
            });
        if let Err(e) = r {
            let _ = self
                .dl
                .tx
                .send((id.to_string(), install, Err(e.to_string())));
        }
    }

    #[cfg(feature = "spell-download")]
    fn poll_downloads(&mut self) -> bool {
        let done: Vec<Done> = self.dl.rx.try_iter().collect();
        for (id, install, r) in &done {
            match r {
                Ok(()) => {}
                Err(e) if *install => {
                    if let Some(j) = self.dl.jobs.iter_mut().find(|(i, _)| i == id) {
                        j.1 = Fetching::Failed(e.clone());
                    }
                }
                Err(e) => {
                    self.dl.jobs.retain(|(i, _)| i != id);
                    self.notices.push_back(fill(
                        tr("Spell check: cannot remove dictionary {id}: {error}"),
                        &[("id", id), ("error", e)],
                    ));
                }
            }
        }
        if done.iter().any(|(_, _, r)| r.is_ok()) {
            self.reset();
            self.send_config();
        }
        !done.is_empty()
    }
}

impl Module for SpellModule {
    fn id(&self) -> &'static str {
        SPELL
    }

    fn start(&mut self, cx: &mut ModuleCx) {
        if self.tx.is_some() {
            return;
        }
        let (jtx, jrx) = unbounded();
        let (mtx, mrx) = unbounded();
        let waker = cx.waker.clone();
        match std::thread::Builder::new()
            .name("iron-sheets-spell".into())
            .spawn(move || worker(jrx, mtx, waker))
        {
            Ok(_) => {
                self.tx = Some(jtx);
                self.rx = Some(mrx);
                self.waker = Some(cx.waker.clone());
                self.send_config();
            }
            Err(e) => self.notices.push_back(fill(
                tr("Spell check: cannot start its thread: {error}"),
                &[("error", &e.to_string())],
            )),
        }
    }

    fn on_doc_changed(&mut self, path: &Path, version: u64) {
        let typing = self
            .last_doc
            .as_ref()
            .is_some_and(|(p, v)| p == path && *v != version);
        self.last_doc = Some((path.to_path_buf(), version));
        if let (true, Some(tx)) = (typing, &self.tx) {
            let _ = tx.send(Job::Typing);
        }
    }

    fn on_command(&mut self, id: &str, _path: &Path, arg: &str, _cx: &mut ModuleCx) {
        let list = match id {
            "spell.add" => WordList::Everywhere,
            "spell.add_workspace" => WordList::Workspace,
            _ => return,
        };
        if !arg.is_empty() {
            self.add_word(list, arg);
        }
    }

    fn poll(&mut self) -> bool {
        #[cfg(feature = "spell-download")]
        let downloaded = self.poll_downloads();
        #[cfg(not(feature = "spell-download"))]
        let downloaded = false;
        let Some(rx) = &self.rx else {
            return downloaded;
        };
        let msgs: Vec<Msg> = rx.try_iter().collect();
        let mut any = downloaded;
        let mut results = false;
        for m in msgs {
            any = true;
            match m {
                Msg::Checked { era, key, bad } if era == self.era => {
                    self.queued.get_mut().remove(&key);
                    self.cache.insert(key, bad.into());
                    results = true;
                }
                Msg::Suggested { era, word, list } if era == self.era => {
                    self.suggestions.get_mut().insert(word, list);
                }
                Msg::Langs(l) => {
                    #[cfg(feature = "spell-download")]
                    if let Some(dir) = self.dict_dir() {
                        let own = |id: &str| {
                            l.iter()
                                .any(|x| x.id == id && x.dic.parent() == Some(dir.as_path()))
                        };
                        self.dl.jobs.retain(|(i, f)| match f {
                            Fetching::Running => !own(i),
                            Fetching::Removing => own(i),
                            Fetching::Failed(_) => true,
                        });
                    }
                    self.langs = Some(l);
                }
                Msg::Words(w) => self.words = Some(w),
                Msg::ListsChanged => {
                    self.reset();
                    self.send_config();
                }
                Msg::Notice(n) => self.notices.push_back(n),
                _ => {}
            }
        }
        if results {
            self.epoch += 1;
        }
        any
    }

    fn in_flight(&self) -> usize {
        self.queued.borrow().len()
    }

    fn decorate(
        &self,
        path: &Path,
        text: &str,
        skip: &[Range<usize>],
        out: &mut Vec<Deco>,
    ) -> bool {
        self.decorate_in(path, text, skip, &|| false, out)
    }

    fn decorate_in(
        &self,
        _path: &Path,
        text: &str,
        skip: &[Range<usize>],
        quote_callout: &dyn Fn() -> bool,
        out: &mut Vec<Deco>,
    ) -> bool {
        if !self.callouts && quote_callout() {
            return false;
        }
        let marker = iron_sheets_md::live::callout_marker(text);
        let wide;
        let skip = if self.quotes && marker.is_none() {
            skip
        } else {
            wide = widened(text, skip, self.quotes, marker);
            &wide
        };
        if self.tx.is_none()
            || self.langs.as_ref().is_some_and(|l| {
                !l.iter()
                    .any(|l| matches!(l.state, LangState::Loaded { .. }))
            })
        {
            return false;
        }
        let key = key_of(text, skip, self.join);
        if let Some(bad) = self.cache.get(key) {
            if !bad.is_empty() {
                let mut flagged = self.flagged.borrow_mut();
                for r in bad.iter().filter(|r| text.get((*r).clone()).is_some()) {
                    flagged.insert(ctx_hash(text, r));
                    out.push(Deco::new(r.clone(), DecoStyle::Squiggle));
                }
            }
            return false;
        }
        let words = candidates_with(text, skip, self.join);
        if words.is_empty() {
            return false;
        }
        let flagged = self.flagged.borrow();
        for r in words.iter().filter(|_| !flagged.is_empty()) {
            if flagged.contains(&ctx_hash(text, r)) {
                out.push(Deco::new(r.clone(), DecoStyle::Squiggle));
            }
        }
        drop(flagged);
        if self.queued.borrow_mut().insert(key) {
            if let Some(tx) = &self.tx {
                let _ = tx.send(Job::Check {
                    era: self.era,
                    key,
                    text: text.to_owned(),
                    words,
                    due: Instant::now() + HOLD,
                });
            }
        }
        true
    }

    fn epoch(&self) -> u64 {
        self.epoch
    }

    fn generation(&self) -> u64 {
        self.era + self.scope_gen
    }

    fn take_notice(&mut self) -> Option<String> {
        self.notices.pop_front()
    }

    fn as_any(&self) -> Option<&dyn Any> {
        Some(self)
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AFF: &str = "SET UTF-8\nSFX S Y 1\nSFX S 0 s .\n";
    const EN: &str =
        "12\nthe\nquick\nbrown\nfox/S\njumps\nover\nlazy\ndog/S\nhello\nworld\nnote\nis\n";
    const DE: &str = "8\nder\nschnelle\nbraune\nFuchs\nspringt\nueber\nHund\nWelt\n";

    fn folder(files: &[(&str, &str)]) -> tempfile::TempDir {
        let d = tempfile::tempdir().expect("tempdir");
        for (n, c) in files {
            std::fs::write(d.path().join(n), c).expect("write fixture");
        }
        d
    }

    fn dicts() -> tempfile::TempDir {
        folder(&[
            ("en_X.dic", EN),
            ("en_X.aff", AFF),
            ("de_X.dic", DE),
            ("de_X.aff", AFF),
            ("orphan.dic", "1\nx\n"),
        ])
    }

    fn engine(d: &tempfile::TempDir, off: &[&str]) -> (Engine, Vec<LangInfo>) {
        let mut e = Engine::default();
        let off: Vec<String> = off.iter().map(std::string::ToString::to_string).collect();
        let langs = e.configure(
            &[d.path().to_string_lossy().into_owned()],
            &off,
            [d.path().join("words.txt"), d.path().join("ws.txt")],
        );
        (e, langs)
    }

    fn bad(e: &mut Engine, text: &str) -> Vec<String> {
        let w = candidates(text, &[]);
        e.misspelled(text, &w)
            .into_iter()
            .map(|r| text[r].to_string())
            .collect()
    }

    fn words(text: &str, skip: &[Range<usize>]) -> Vec<String> {
        candidates(text, skip)
            .into_iter()
            .map(|r| text[r].to_string())
            .collect()
    }

    #[test]
    fn words_after_multibyte_spaces_do_not_panic() {
        assert_eq!(
            words("ab\u{a0}cd 10\u{202f}km Haus", &[]),
            ["ab", "cd", "km", "Haus"]
        );
    }

    #[test]
    fn tokenizer_skips_what_is_not_prose() {
        assert_eq!(
            words("The quick, brown fox's don\u{2019}t", &[]),
            ["The", "quick", "brown", "fox's", "don\u{2019}t"]
        );
        assert_eq!(
            words(
                "42 abc123 3rd snake_case camelCase iPhone USB NASA a I",
                &[]
            ),
            ["NASA"]
        );
        assert_eq!(
            words(
                "see https://example.org/path and me@host.org or /usr/bin/ls foo.rs e.g. #tag @bob \\alpha <div>",
                &[]
            ),
            ["see", "and", "or"]
        );
        assert_eq!(
            words("well-known e-mail -x y- a--b", &[]),
            ["well", "known", "mail"]
        );
        let t = "alpha `beta` gamma";
        let code = 6..12;
        assert_eq!(words(t, std::slice::from_ref(&code)), ["alpha", "gamma"]);
        assert_eq!(words("Über straße", &[]), ["Über", "straße"]);
    }

    const GENDER_AFF: &str = "SET UTF-8\nSFX F Y 2\nSFX F e in e\nSFX F e innen e\n";
    const GENDER_DIC: &str = "6\nTeamkollege/F\nLehrer\nund\ninnen\nThe\nPlugin\n";

    #[test]
    fn german_gender_forms_are_right_when_the_joined_word_or_its_stem_is() {
        let d = folder(&[("de_X.dic", GENDER_DIC), ("de_X.aff", GENDER_AFF)]);
        let (mut e, _) = engine(&d, &[]);
        assert_eq!(
            bad(
                &mut e,
                "Teamkolleg:innen Teamkolleg*innen Teamkolleg_innen Teamkolleg:Innen Teamkolleginnen Teamkollegin Lehrer:innen und Lehrer*in"
            ),
            Vec::<String>::new()
        );
        assert_eq!(
            bad(&mut e, "Teamkoleg:innen Lehrr*innen Rabatt:innen"),
            ["Teamkoleg:innen", "Lehrr*innen", "Rabatt:innen"]
        );
        assert_eq!(words("check_in a:in", &[]), ["in"]);
        assert_eq!(
            bad(&mut e, "Thein Lehrinnen Lehrerinnen"),
            ["Thein", "Lehrinnen", "Lehrerinnen"]
        );
        assert_eq!(
            words("Plugin_in Data_In Lehrer_innen", &[]),
            ["Lehrer_innen"]
        );
        let long = format!("A{}", "in".repeat(20_000));
        let t = std::time::Instant::now();
        assert_eq!(bad(&mut e, &format!("{long} {long}:innen")).len(), 2);
        assert!(t.elapsed() < std::time::Duration::from_secs(2));
    }

    #[test]
    fn a_word_with_a_formatted_part_is_checked_whole() {
        let d = folder(&[("en_X.dic", "3\ncreate\nthe\nnote\n"), ("en_X.aff", AFF)]);
        let (mut e, _) = engine(&d, &[]);
        let t = "**Cre**ate the *n*ote ~~cr~~eate ==cre==ate **Crate**";
        assert_eq!(
            words(t, &[]),
            ["Cre**ate", "the", "n*ote", "cr~~eate", "cre==ate", "Crate"]
        );
        assert_eq!(bad(&mut e, t), ["Crate"]);
        assert_eq!(
            candidates_with(t, &[], false)
                .into_iter()
                .map(|r| &t[r])
                .collect::<Vec<_>>(),
            [
                "Cre", "ate", "the", "ote", "cr", "eate", "cre", "ate", "Crate"
            ]
        );
        assert_eq!(words("a=b 2*3 snake_case", &[]), Vec::<String>::new());
        assert_eq!(e.suggestions("Cre**ate"), None);
    }

    #[test]
    fn word_at_finds_the_word_under_the_caret() {
        let t = "say 'hello' don't, x";
        assert_eq!(word_at(t, 7).map(|r| &t[r]), Some("hello"));
        assert_eq!(word_at(t, 11).map(|r| &t[r]), Some("hello"));
        assert_eq!(word_at(t, 14).map(|r| &t[r]), Some("don't"));
        assert_eq!(word_at("  ", 1), None);
    }

    #[test]
    fn a_word_is_right_if_any_enabled_dictionary_accepts_it() {
        let d = dicts();
        let (mut e, langs) = engine(&d, &[]);
        assert_eq!(
            langs.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(),
            ["de_X", "en_X"],
            "orphan.dic has no .aff"
        );
        assert!(
            langs
                .iter()
                .all(|l| matches!(l.state, LangState::Loaded { .. }))
        );
        assert_eq!(bad(&mut e, "the Fuchs jumps ueber dogs qwxz"), ["qwxz"]);
        let (mut e, langs) = engine(&d, &["de_X"]);
        assert_eq!(langs[0].state, LangState::Off);
        assert_eq!(bad(&mut e, "the Fuchs dogs"), ["Fuchs"]);
    }

    #[test]
    fn a_broken_dictionary_is_reported_and_the_others_still_work() {
        let d = folder(&[
            ("en_X.dic", EN),
            ("en_X.aff", AFF),
            ("bad_X.dic", "\u{0}\u{0}not a count\n"),
            ("bad_X.aff", "SFX x x x x x x x\nFLAG banana\n"),
        ]);
        let (mut e, langs) = engine(&d, &[]);
        let bad_l = langs
            .iter()
            .find(|l| l.id == "bad_X")
            .map(|l| l.state.clone());
        assert!(matches!(bad_l, Some(LangState::Failed(_))), "{bad_l:?}");
        assert_eq!(bad(&mut e, "hello wrld"), ["wrld"]);
    }

    #[test]
    fn a_hyphenated_word_is_right_as_a_whole_or_when_each_part_is() {
        let d = folder(&[
            ("en_X.dic", "5\nco-op\nwell\nknown\nmail\nthe\n"),
            ("en_X.aff", AFF),
        ]);
        let (mut e, _) = engine(&d, &[]);
        assert_eq!(
            bad(
                &mut e,
                "the co-op well-known e-mail well-knwon e-mial cop-op teh-2 -knwon- well--knwon"
            ),
            ["knwon", "mial", "cop", "op", "teh", "knwon", "knwon"]
        );
        let line = "well-knwon-".repeat(50_000);
        let t = Instant::now();
        assert_eq!(bad(&mut e, &line).len(), 50_000);
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "took {:?}",
            t.elapsed()
        );
    }

    const DE_AFF: &str = "SET UTF-8\nTRY esianrtolcdugmphbyfvkwzADKTZ-\nCOMPOUNDBEGIN x\nCOMPOUNDEND z\nONLYINCOMPOUND o\nNEEDAFFIX h\nCOMPOUNDMIN 2\nSFX j Y 2\nSFX j 0 0/xo .\nSFX j 0 -/z .\n";
    const DE_DIC: &str = "7\nAdress/hj\nDaten\ndaten/zo\nKunden/xo\nTelefon\nNummer\nund\n";

    #[test]
    fn a_hyphenated_compound_is_right_when_its_first_part_exists_only_with_the_hyphen_or_in_compounds()
     {
        let d = folder(&[("de_X.dic", DE_DIC), ("de_X.aff", DE_AFF)]);
        let (mut e, _) = engine(&d, &[]);
        assert_eq!(
            bad(
                &mut e,
                "Adress-Daten Adress- und Telefon-Nummer Kunden-Daten Kundendaten"
            ),
            Vec::<String>::new()
        );
        assert_eq!(
            bad(
                &mut e,
                "Adress Kunden Adress-Datn Adresss-Daten Kunden-Datn Telefon-nummer Kunden-daten"
            ),
            [
                "Adress", "Kunden", "Datn", "Adresss", "Kunden", "Datn", "nummer", "Kunden",
                "daten"
            ]
        );
    }

    #[test]
    fn every_suggestion_is_right_when_inserted() {
        let d = folder(&[("de_X.dic", DE_DIC), ("de_X.aff", DE_AFF)]);
        let (mut e, _) = engine(&d, &[]);
        let mut seen = 0;
        for w in ["Adress", "Adresss", "Adres", "Datn", "Kunden", "Telefom"] {
            for s in e.suggestions(w).unwrap_or_default() {
                seen += 1;
                assert!(
                    bad(&mut e, &s).is_empty(),
                    "{w}: suggestion {s:?} is flagged"
                );
            }
        }
        assert!(seen > 0);
        assert!(
            e.suggestions("Adress")
                .is_some_and(|s| s.contains(&"Adress-".to_string())),
            "{:?}",
            e.suggestions("Adress")
        );
    }

    #[test]
    fn a_personal_entry_with_endings_accepts_every_form() {
        let d = dicts();
        std::fs::write(
            d.path().join("words.txt"),
            "Zorbix\nzeilenbasiert/e, es,en,,er\n",
        )
        .expect("words");
        let (mut e, _) = engine(&d, &[]);
        assert!(
            bad(
                &mut e,
                "Zorbix zeilenbasiert Zeilenbasierte zeilenbasiertes zeilenbasierten Zeilenbasierter"
            )
            .is_empty()
        );
        assert_eq!(
            bad(&mut e, "zeilenbasiertem zeilenbasiertee"),
            ["zeilenbasiertem", "zeilenbasiertee"]
        );
        assert_eq!(
            e.words(WordList::Everywhere),
            ["Zorbix", "zeilenbasiert/e, es,en,,er"]
        );
        e.add_word(WordList::Everywhere, "Gitarre/n");
        assert!(bad(&mut e, "Gitarren").is_empty());
        e.remove_word(WordList::Everywhere, "zeilenbasiert/e, es,en,,er");
        assert_eq!(bad(&mut e, "zeilenbasierte"), ["zeilenbasierte"]);
        assert_eq!(
            std::fs::read_to_string(d.path().join("words.txt")).expect("words"),
            "Zorbix\nGitarre/n\n"
        );
    }

    #[test]
    fn latin1_dictionaries_are_decoded_by_their_set_line() {
        let latin = |s: &str| -> Vec<u8> {
            s.chars()
                .map(|c| u8::try_from(u32::from(c)).expect("latin-1 fixture"))
                .collect()
        };
        let d = folder(&[]);
        let aff = "SET ISO8859-1\nSFX S Y 1\nSFX S 0 s .\n";
        std::fs::write(
            d.path().join("de_L.aff"),
            latin("SET ISO8859-1\nSFX Ä Y 1\nSFX Ä 0 s .\nSFX Ö Y 1\nSFX Ö 0 en .\n"),
        )
        .expect("aff");
        std::fs::write(
            d.path().join("de_L.dic"),
            latin("3\nÜbung/Ä\nstraße\nMädchen/ÄÖ\n"),
        )
        .expect("dic");
        std::fs::write(d.path().join("fr_L.aff"), aff.replace("8859-1", "8859-15")).expect("aff");
        std::fs::write(
            d.path().join("fr_L.dic"),
            [b"2\n\xBDuvre\nc\xBDur\n".as_slice()].concat(),
        )
        .expect("dic");
        std::fs::write(d.path().join("ru_K.aff"), "SET KOI8-R\n").expect("aff");
        std::fs::write(d.path().join("ru_K.dic"), b"1\n\xF0\xD2\xC9\n").expect("dic");
        std::fs::write(d.path().join("cs_A.aff"), "SET ISO8859-2\n").expect("aff");
        std::fs::write(d.path().join("cs_A.dic"), "1\nahoj\n").expect("dic");
        let (mut e, langs) = engine(&d, &[]);
        let state = |id: &str| langs.iter().find(|l| l.id == id).map(|l| l.state.clone());
        assert!(
            matches!(state("de_L"), Some(LangState::Loaded { .. })),
            "{langs:?}"
        );
        assert!(
            matches!(state("fr_L"), Some(LangState::Loaded { .. })),
            "{langs:?}"
        );
        assert!(
            matches!(state("cs_A"), Some(LangState::Loaded { .. })),
            "plain ASCII loads whatever SET says: {langs:?}"
        );
        assert!(
            matches!(state("ru_K"), Some(LangState::Failed(ref m)) if m.contains("KOI8-R")),
            "{langs:?}"
        );
        assert_eq!(e.notices.len(), 1, "{:?}", e.notices);
        assert_eq!(
            bad(
                &mut e,
                "Übungs straße Mädchens Mädchenen œuvre cœur ahoj Strasse Übungen"
            ),
            ["Strasse", "Übungen"]
        );
    }

    #[test]
    fn a_dictionary_without_a_set_line_is_utf8_or_else_latin1() {
        let d = folder(&[("a_U.aff", "TRY abc\n"), ("a_U.dic", "1\nÜbung\n")]);
        std::fs::write(d.path().join("b_L.aff"), "TRY abc\n").expect("aff");
        std::fs::write(d.path().join("b_L.dic"), b"1\nstra\xDFe\n").expect("dic");
        std::fs::write(d.path().join("c_B.aff"), "\u{FEFF}SET UTF-8\n").expect("aff");
        std::fs::write(d.path().join("c_B.dic"), "\u{FEFF}1\nMädchen\n").expect("dic");
        let (mut e, langs) = engine(&d, &[]);
        assert!(
            langs
                .iter()
                .all(|l| matches!(l.state, LangState::Loaded { .. })),
            "{langs:?}"
        );
        assert!(bad(&mut e, "Übung straße Mädchen").is_empty());
    }

    #[test]
    fn the_paragraph_cache_keeps_what_was_used_recently() {
        let bad: Bad = vec![0..1, 2..3].into();
        let mut c = ParaCache::default();
        for k in 0..MAX_CACHED as u64 {
            c.insert(k, bad.clone());
        }
        assert!(c.get(0).is_some());
        c.insert(MAX_CACHED as u64, bad);
        assert!(c.get(0).is_some(), "used just now");
        assert!(c.get(MAX_CACHED as u64).is_some(), "inserted just now");
        assert!(c.get(1).is_none(), "the least recently used goes first");
        assert!(c.len() <= MAX_CACHED);
        c.clear();
        assert_eq!(c.len(), 0);
    }

    #[test]
    fn an_abbreviation_with_its_dot_is_right_when_the_dictionary_lists_it_with_the_dot() {
        let d = folder(&[("de_X.dic", "4\nbzw.\nusw.\nund\nso\n"), ("de_X.aff", AFF)]);
        let (mut e, _) = engine(&d, &[]);
        assert_eq!(
            bad(&mut e, "so bzw. und usw. bzw usw, bzwx."),
            ["bzw", "usw", "bzwx"]
        );
        std::fs::write(d.path().join("words.txt"), "etc.\n").expect("words");
        let (mut e, _) = engine(&d, &[]);
        assert_eq!(bad(&mut e, "und etc. etc"), ["etc"]);
    }

    #[test]
    fn verdicts_are_cached_per_word_and_forgotten_when_the_words_change() {
        let d = dicts();
        let (mut e, _) = engine(&d, &[]);
        assert_eq!(bad(&mut e, "hello wrld hello"), ["wrld"]);
        assert_eq!(e.verdicts.len(), 2);
        e.add_word(WordList::Everywhere, "wrld");
        assert!(e.verdicts.is_empty());
        assert!(bad(&mut e, "hello wrld").is_empty());
        engine_reconfigure(&mut e, &d);
        assert!(e.verdicts.is_empty());
    }

    fn engine_reconfigure(e: &mut Engine, d: &tempfile::TempDir) {
        e.configure(
            &[d.path().to_string_lossy().into_owned()],
            &[],
            [d.path().join("words.txt"), d.path().join("ws.txt")],
        );
    }

    #[test]
    fn no_dictionary_means_no_squiggles() {
        let d = folder(&[]);
        let (mut e, langs) = engine(&d, &[]);
        assert!(langs.is_empty());
        assert!(bad(&mut e, "qwxz").is_empty());
    }

    #[test]
    fn personal_words_are_kept_in_a_file_and_match_any_case_of_a_lowercase_entry() {
        let d = dicts();
        let (mut e, _) = engine(&d, &[]);
        assert_eq!(bad(&mut e, "Zorbix"), ["Zorbix"]);
        e.add_word(WordList::Everywhere, "zorbix");
        e.add_word(WordList::Everywhere, "zorbix");
        assert!(bad(&mut e, "zorbix Zorbix ZORBIX").is_empty());
        assert_eq!(
            std::fs::read_to_string(d.path().join("words.txt")).expect("words file"),
            "zorbix\n"
        );
        let (mut again, _) = engine(&d, &[]);
        assert!(bad(&mut again, "zorbix").is_empty(), "loaded from the file");
    }

    #[test]
    fn a_workspace_word_goes_to_its_own_file_and_counts_only_there() {
        let d = dicts();
        let (mut e, _) = engine(&d, &[]);
        e.add_word(WordList::Workspace, "zorbix");
        e.add_word(WordList::Everywhere, "blorp");
        assert!(bad(&mut e, "Zorbix blorp").is_empty());
        let read = |n: &str| std::fs::read_to_string(d.path().join(n)).unwrap_or_default();
        assert_eq!(
            (read("words.txt"), read("ws.txt")),
            ("blorp\n".into(), "zorbix\n".into())
        );
        assert_eq!(e.words(WordList::Workspace), ["zorbix"]);
        e.configure(
            &[d.path().to_string_lossy().into_owned()],
            &[],
            [d.path().join("words.txt"), d.path().join("other.txt")],
        );
        assert_eq!(bad(&mut e, "Zorbix blorp"), ["Zorbix"], "another workspace");
        e.remove_word(WordList::Workspace, "blorp");
        assert!(bad(&mut e, "blorp").is_empty(), "each list keeps its words");
    }

    #[test]
    fn a_word_list_edited_by_hand_is_read_again_at_the_next_check() {
        let d = dicts();
        let mut m = module(&d);
        ask(&m, "the wrld");
        wait(&mut m, |m| {
            ask(m, "the wrld") == (vec!["wrld".into()], false)
        });
        std::fs::write(d.path().join("words.txt"), "wrld\n").expect("words");
        ask(&m, "the wrld is");
        wait(&mut m, |m| ask(m, "the wrld is") == (vec![], false));
        assert_eq!(ask(&m, "the wrld").0, Vec::<String>::new());
        assert_eq!(
            m.words(WordList::Everywhere),
            Some(&["wrld".to_string()][..])
        );
    }

    #[test]
    fn a_word_from_another_window_counts_after_an_own_edit_too() {
        let d = dicts();
        let (mut e, _) = engine(&d, &[]);
        let file = d.path().join("words.txt");
        let other = |text: &str| {
            std::fs::write(&file, text).expect("words");
            let later = SystemTime::now() + Duration::from_secs(5);
            let f = std::fs::File::options()
                .write(true)
                .open(&file)
                .expect("open");
            f.set_modified(later).expect("time");
        };
        other("wrld\n");
        e.add_word(WordList::Everywhere, "blorp");
        assert!(bad(&mut e, "wrld blorp").is_empty());
        other("wrld\nblorp\nqwzx\n");
        e.remove_word(WordList::Everywhere, "blorp");
        assert_eq!(bad(&mut e, "wrld blorp qwzx"), ["blorp"]);
        assert_eq!(e.words(WordList::Everywhere), ["qwzx", "wrld"]);
    }

    #[test]
    fn a_word_is_added_on_its_own_line_even_when_the_file_lacks_the_final_newline() {
        let d = dicts();
        std::fs::write(d.path().join("words.txt"), "alpha").expect("words");
        let (mut e, _) = engine(&d, &[]);
        e.add_word(WordList::Everywhere, "beta");
        assert_eq!(
            std::fs::read_to_string(d.path().join("words.txt")).expect("words"),
            "alpha\nbeta\n"
        );
    }

    #[test]
    fn a_long_line_without_spaces_is_tokenized_in_linear_time() {
        let line = "ab,".repeat(200_000);
        let t = Instant::now();
        assert_eq!(candidates(&line, &[]).len(), 200_000);
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "took {:?}",
            t.elapsed()
        );
    }

    #[test]
    fn suggestions_are_at_most_five_and_none_for_a_right_word() {
        let d = dicts();
        let (mut e, _) = engine(&d, &[]);
        assert_eq!(e.suggestions("hello"), None);
        let s = e.suggestions("helo").expect("misspelled");
        assert!(
            s.contains(&"hello".to_string()) && s.len() <= MAX_SUGGESTIONS,
            "{s:?}"
        );
    }

    fn module(d: &tempfile::TempDir) -> SpellModule {
        struct NoWake;
        impl Waker for NoWake {
            fn wake(&self) {}
        }
        let waker: Arc<dyn Waker> = Arc::new(NoWake);
        let mut cmds = Vec::new();
        let mut m = SpellModule::new();
        m.configure(
            &[d.path().to_string_lossy().into_owned()],
            &[],
            [d.path().join("words.txt"), d.path().join("ws.txt")],
        );
        m.start(&mut ModuleCx {
            waker: &waker,
            commands: &mut cmds,
        });
        m
    }

    fn wait(m: &mut SpellModule, mut done: impl FnMut(&SpellModule) -> bool) {
        let t = Instant::now();
        while !done(m) {
            assert!(
                t.elapsed() < Duration::from_secs(10),
                "worker did not answer"
            );
            m.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn ask(m: &SpellModule, text: &str) -> (Vec<String>, bool) {
        let mut out = Vec::new();
        let pending = m.decorate(Path::new("a.md"), text, &[], &mut out);
        (
            out.iter()
                .map(|d| text[d.range.clone()].to_string())
                .collect(),
            pending,
        )
    }

    #[test]
    fn paragraphs_are_checked_once_per_text_and_an_edit_elsewhere_rechecks_nothing() {
        let d = dicts();
        let mut m = module(&d);
        let (p1, p2, p3) = ("hello wrld", "the quick fox", "lazy dogz");
        for p in [p1, p2, p3] {
            assert!(ask(&m, p).1, "a miss is pending");
        }
        let e0 = m.epoch();
        wait(&mut m, |m| m.in_flight() == 0);
        assert!(m.epoch() > e0);
        assert_eq!(ask(&m, p1), (vec!["wrld".to_string()], false));
        assert_eq!(ask(&m, p2), (vec![], false));
        assert_eq!(ask(&m, p3), (vec!["dogz".to_string()], false));
        let runs = SpellModule::checks_run();
        for p in [p1, p2, p3] {
            assert!(!ask(&m, p).1);
        }
        assert!(ask(&m, "hello wrld!").1);
        wait(&mut m, |m| m.in_flight() == 0);
        assert!(SpellModule::checks_run() > runs);
        assert_eq!(ask(&m, "hello wrld!").0, ["wrld"]);
        assert_eq!(ask(&m, "42 `x` 1/2"), (vec![], false));
        assert_eq!(m.in_flight(), 0);
    }

    fn ask_in(m: &SpellModule, text: &str, callout: bool) -> Vec<String> {
        let mut out = Vec::new();
        m.decorate_in(Path::new("a.md"), text, &[], &|| callout, &mut out);
        out.iter()
            .map(|d| text[d.range.clone()].to_string())
            .collect()
    }

    #[test]
    fn quoted_words_and_quote_callouts_are_skipped_unless_switched_on() {
        let d = dicts();
        let mut m = module(&d);
        let t = "the \"wrld\" \u{201c}dogz\u{201d} \u{201e}quikc\u{201c} helo";
        ask_in(&m, t, false);
        ask_in(&m, "the wrld", false);
        wait(&mut m, |m| m.in_flight() == 0);
        assert_eq!(ask_in(&m, t, false), ["helo"]);
        assert!(ask_in(&m, "the wrld", true).is_empty());
        assert_eq!(ask_in(&m, "the wrld", false), ["wrld"]);
        let g0 = m.generation();
        m.set_scope(true, true, true);
        assert!(m.generation() > g0, "the editor lays out again");
        ask_in(&m, t, false);
        wait(&mut m, |m| m.in_flight() == 0);
        assert_eq!(ask_in(&m, t, false), ["wrld", "dogz", "quikc", "helo"]);
        assert_eq!(ask_in(&m, "the wrld", true), ["wrld"]);
    }

    #[test]
    fn formatted_parts_are_checked_apart_when_switched_off() {
        let d = dicts();
        let mut m = module(&d);
        let t = "the **qu**ick fox";
        ask(&m, t);
        wait(&mut m, |m| m.in_flight() == 0);
        assert!(ask(&m, t).0.is_empty());
        let g0 = m.generation();
        m.set_scope(false, false, false);
        assert!(m.generation() > g0);
        ask(&m, t);
        wait(&mut m, |m| m.in_flight() == 0);
        assert_eq!(ask(&m, t).0, ["qu", "ick"]);
    }

    #[test]
    fn the_callout_type_is_never_a_spelling_mistake() {
        let d = dicts();
        let mut m = module(&d);
        m.set_scope(true, true, true);
        let t = "> [!QUOTE]- Hello wrld";
        ask_in(&m, t, true);
        wait(&mut m, |m| m.in_flight() == 0);
        assert_eq!(ask_in(&m, t, true), ["wrld"]);
    }

    #[test]
    fn quoted_ranges_pair_straight_and_typographic_quotes() {
        let t = "a \"b c\" d \u{201c}e\u{201d} \u{201e}f\u{201c} \"open";
        let q: Vec<&str> = quoted(t, &[]).into_iter().map(|r| &t[r]).collect();
        assert_eq!(q, ["b c", "e", "f"]);
        let code = 6..9;
        let merged = widened("x \"y\" `z`", std::slice::from_ref(&code), false, None);
        assert_eq!(merged, [3..4, code]);
        let all = 0..5;
        let merged = widened("`\"a\"`", std::slice::from_ref(&all), false, None);
        assert_eq!(merged, std::slice::from_ref(&all));
        let t = "Type `\"` then the \"wrld\" word";
        let code = t.find('`').expect("code")..t.find("` ").expect("code end") + 1;
        let q: Vec<&str> = quoted(t, std::slice::from_ref(&code))
            .into_iter()
            .map(|r| &t[r])
            .collect();
        assert_eq!(q, ["wrld"], "a quote in a code span opens nothing");
    }

    #[test]
    fn an_edited_paragraph_keeps_its_known_squiggles_until_the_new_check_arrives() {
        let d = dicts();
        let mut m = module(&d);
        assert!(ask(&m, "hello wrld the quikc").1);
        wait(&mut m, |m| m.in_flight() == 0);
        assert_eq!(ask(&m, "hello wrld the quikc").0, ["wrld", "quikc"]);
        m.on_doc_changed(Path::new("a.md"), 1);
        m.on_doc_changed(Path::new("a.md"), 2);
        let (shown, pending) = ask(&m, "hello wrld the quikc qq");
        assert!(pending, "the new text is still checked");
        assert_eq!(
            shown,
            ["wrld", "quikc"],
            "known squiggles stay while typing"
        );
        assert_eq!(ask(&m, "helo wrld").0, ["wrld"], "an unknown word waits");
        wait(&mut m, |m| m.in_flight() == 0);
        assert_eq!(
            ask(&m, "hello wrld the quikc qq").0,
            ["wrld", "quikc", "qq"]
        );
        assert_eq!(ask(&m, "helo wrld").0, ["helo", "wrld"]);
    }

    #[test]
    fn without_a_dictionary_nothing_is_asked_of_the_worker() {
        let d = folder(&[]);
        let mut m = module(&d);
        wait(&mut m, |m| m.langs().is_some());
        assert_eq!(ask(&m, "qwxz qwxz"), (vec![], false));
        assert_eq!(m.in_flight(), 0);
    }

    #[test]
    fn typing_holds_the_check_back_and_adding_a_word_clears_the_flag() {
        let d = dicts();
        let mut m = module(&d);
        m.on_doc_changed(Path::new("a.md"), 1);
        m.on_doc_changed(Path::new("a.md"), 2);
        let t = Instant::now();
        assert!(ask(&m, "hello wrld").1);
        wait(&mut m, |m| m.in_flight() == 0);
        assert!(
            t.elapsed() >= DEBOUNCE - Duration::from_millis(60),
            "answered after {:?}",
            t.elapsed()
        );
        assert_eq!(ask(&m, "hello wrld").0, ["wrld"]);
        assert_eq!(m.word_menu("hello wrld", 0..5), WordMenu::Fine);
        assert_eq!(m.word_menu("hello wrld", 6..10), WordMenu::Pending);
        wait(&mut m, |m| {
            m.word_menu("hello wrld", 6..10) != WordMenu::Pending
        });
        assert!(matches!(m.word_menu("hello wrld", 6..10), WordMenu::Bad(_)));
        m.add_word(WordList::Everywhere, "wrld");
        wait(&mut m, |m| !ask(m, "hello wrld").1);
        assert!(ask(&m, "hello wrld").0.is_empty());
    }

    #[test]
    fn a_joined_word_offers_no_suggestion_that_would_drop_its_markers() {
        let d = dicts();
        let mut m = module(&d);
        wait(&mut m, |m| m.langs().is_some());
        let t = "hello **wr**ld";
        wait(&mut m, |m| !ask(m, t).1);
        assert_eq!(ask(&m, t).0, ["wr**ld"]);
        assert_eq!(m.word_menu(t, 8..14), WordMenu::Bad(Vec::new()));
    }

    #[test]
    fn the_menu_and_interim_squiggles_follow_the_clicked_occurrence_not_the_bare_word() {
        let d = folder(&[("de_X.dic", "4\nbzw.\nusw.\nund\nso\n"), ("de_X.aff", AFF)]);
        let mut m = module(&d);
        let (a, b) = ("so bzw und", "so bzw. und");
        ask(&m, a);
        ask(&m, b);
        wait(&mut m, |m| m.in_flight() == 0);
        assert_eq!(ask(&m, a).0, ["bzw"]);
        assert!(ask(&m, b).0.is_empty());
        assert_ne!(m.word_menu(a, 3..6), WordMenu::Fine);
        assert_eq!(m.word_menu(b, 3..6), WordMenu::Fine, "bzw. is right");
        let (edited, _) = ask(&m, "so bzw. und so");
        assert!(edited.is_empty(), "no interim squiggle from the other bzw");
        let (edited, _) = ask(&m, "so bzw und so");
        assert_eq!(edited, ["bzw"], "the same occurrence keeps its squiggle");
    }

    #[test]
    #[ignore]
    fn bench_paragraph_cache() {
        let bad: Bad = vec![0..4, 5..9].into();
        let mut c = ParaCache::default();
        let n = 200_000u64;
        let t = Instant::now();
        for k in 0..n {
            c.insert(k.wrapping_mul(0x9E37_79B9_7F4A_7C15), bad.clone());
        }
        let insert = t.elapsed().as_secs_f64() * 1e9 / n as f64;
        let resident: Vec<u64> = (n - 50..n)
            .map(|k| k.wrapping_mul(0x9E37_79B9_7F4A_7C15))
            .collect();
        let rounds = 40_000;
        let t = Instant::now();
        let mut hits = 0usize;
        for _ in 0..rounds {
            for &k in &resident {
                hits += usize::from(c.get(std::hint::black_box(k)).is_some());
            }
        }
        let get = t.elapsed().as_secs_f64() * 1e9 / (rounds * resident.len()) as f64;
        let texts: Vec<String> = (0..1000)
            .map(|i| format!("the quick brown fox jumps over the lazy dog and hello {i}"))
            .collect();
        let t = Instant::now();
        for _ in 0..rounds / 1000 {
            for text in &texts {
                hits += usize::from(
                    c.get(key_of(std::hint::black_box(text), &[], true))
                        .is_some(),
                );
            }
        }
        let keyed = t.elapsed().as_secs_f64() * 1e9 / (rounds / 1000 * 1000) as f64;
        eprintln!(
            "paragraph cache: insert {insert:.1} ns, hit {get:.1} ns, hash + miss of a 60-byte paragraph {keyed:.1} ns ({hits} hits, {} kept)",
            c.len()
        );
    }

    #[test]
    #[ignore]
    fn bench_decorate_an_edited_paragraph() {
        let d = dicts();
        let mut m = module(&d);
        let para: String = (0..60)
            .map(|i| if i % 10 == 0 { "wrld " } else { "hello " })
            .collect();
        let rounds = 20_000;
        for known in [0usize, 1000] {
            m.flagged.get_mut().clear();
            m.flagged.get_mut().extend(
                (0..known)
                    .map(|i| format!(" bad{i} "))
                    .chain((known > 0).then(|| " wrld ".to_string()))
                    .map(|w| ctx_hash(&w, &(1..w.len() - 1))),
            );
            let mut out = Vec::new();
            let t = Instant::now();
            for i in 0..rounds {
                out.clear();
                let text = format!("{para}{i}x");
                m.decorate(
                    Path::new("a.md"),
                    std::hint::black_box(&text),
                    &[],
                    &mut out,
                );
            }
            let ns = t.elapsed().as_secs_f64() * 1e9 / f64::from(rounds);
            eprintln!(
                "decorate, cache miss on a 60-word paragraph, {known} known bad words: {ns:.0} ns ({} squiggles kept)",
                out.len()
            );
            m.queued.get_mut().clear();
        }
    }

    #[test]
    #[ignore]
    fn bench_recheck_after_one_edit() {
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let vocab: Vec<String> = (0..50_000)
            .map(|_| {
                let n = 4 + next() % 8;
                (0..n)
                    .map(|_| char::from(b'a' + (next() % 26) as u8))
                    .collect()
            })
            .collect();
        let mut dic = format!("{}\n", vocab.len());
        for w in &vocab {
            dic.push_str(w);
            dic.push_str("/S\n");
        }
        let d = folder(&[("xx_B.dic", &dic), ("xx_B.aff", AFF)]);
        let (mut e, _) = engine(&d, &[]);
        let words: Vec<String> = (0..2000)
            .map(|i| {
                let w = &vocab[next() as usize % vocab.len()];
                if i % 40 == 0 {
                    format!("{w}qz")
                } else {
                    w.clone()
                }
            })
            .collect();
        let para = words.join(" ");
        let edited = format!("{para}x");
        let run = |e: &mut Engine, t: &str| {
            let s = Instant::now();
            let n = e.misspelled(t, &candidates(t, &[])).len();
            (s.elapsed().as_secs_f64() * 1000.0, n)
        };
        let (mut colds, mut warms, mut n, mut m) = (Vec::new(), Vec::new(), 0, 0);
        for _ in 0..20 {
            e.verdicts.clear();
            let c = run(&mut e, &para);
            let w = run(&mut e, &edited);
            colds.push(c.0);
            warms.push(w.0);
            (n, m) = (c.1, w.1);
        }
        colds.sort_by(f64::total_cmp);
        warms.sort_by(f64::total_cmp);
        let (cold, warm) = (colds[10], warms[10]);
        eprintln!(
            "2000-word paragraph: first check {cold:.3} ms ({n} bad), after a one-char edit {warm:.3} ms ({m} bad), median of 20"
        );
    }

    #[test]
    #[ignore]
    fn bench_spell() {
        fn ms(t: Instant) -> f64 {
            t.elapsed().as_secs_f64() * 1000.0
        }
        let fixture = dicts();
        let t = Instant::now();
        let (_, langs) = engine(&fixture, &[]);
        eprintln!("fixture: load {:.2} ms ({} languages)", ms(t), langs.len());
        let sys = Path::new("/usr/share/hunspell");
        for name in ["en_US", "en_US-large"] {
            if !sys.join(format!("{name}.dic")).is_file() {
                continue;
            }
            let mut e = Engine::default();
            let t = Instant::now();
            let langs = e.configure(
                &[sys.to_string_lossy().into_owned()],
                &["en_US".into(), "en_US-large".into()]
                    .iter()
                    .filter(|i| **i != name)
                    .cloned()
                    .collect::<Vec<String>>(),
                ["words.txt", "ws.txt"].map(|n| Path::new("/nonexistent").join(n)),
            );
            eprintln!(
                "{name}: scan + load {:.1} ms ({:?})",
                ms(t),
                langs.iter().find(|l| l.id == name).map(|l| &l.state)
            );
            let dic = std::fs::read_to_string(sys.join(format!("{name}.dic"))).unwrap_or_default();
            let vocab: Vec<&str> = dic
                .lines()
                .skip(1)
                .map(|l| l.split('/').next().unwrap_or(""))
                .filter(|w| w.len() > 2 && w.chars().all(char::is_alphabetic))
                .step_by(7)
                .collect();
            let (mut note, mut i) = (String::new(), 0usize);
            while note.len() < 100_000 {
                let w = vocab[(i * 7919) % vocab.len()];
                if i % 40 == 39 {
                    note.push_str(&format!("{w}qz"));
                } else {
                    note.push_str(w);
                }
                note.push(if i % 12 == 11 { '\n' } else { ' ' });
                i += 1;
            }
            let paras: Vec<&str> = note.lines().collect();
            let t = Instant::now();
            let all: usize = paras.iter().map(|p| candidates(p, &[]).len()).sum();
            eprintln!(
                "tokenizer, all {} paragraphs ({} words): {:.2} ms",
                paras.len(),
                all,
                ms(t)
            );
            let visible = &paras[paras.len() / 2..paras.len() / 2 + 50];
            let t = Instant::now();
            let n: usize = visible
                .iter()
                .map(|p| e.misspelled(p, &candidates(p, &[])).len())
                .sum();
            eprintln!(
                "check, 50 visible paragraphs: {:.2} ms ({n} misspelled)",
                ms(t)
            );
            let t = Instant::now();
            let n: usize = paras
                .iter()
                .map(|p| e.misspelled(p, &candidates(p, &[])).len())
                .sum();
            eprintln!("check, whole 100 KB note: {:.1} ms ({n} misspelled)", ms(t));
            let t = Instant::now();
            let s = e.suggestions("helo");
            eprintln!("suggest helo: {:.2} ms {s:?}", ms(t));
            let t = Instant::now();
            let s = e.suggestions("recieve");
            eprintln!("suggest recieve: {:.2} ms {s:?}", ms(t));
        }
    }

    #[test]
    fn the_dictionary_folder_next_to_the_word_list_is_searched_first() {
        let d = dicts();
        let own = d.path().join("hunspell");
        std::fs::create_dir_all(&own).expect("own folder");
        std::fs::write(own.join("en_X.aff"), AFF).expect("aff");
        std::fs::write(own.join("en_X.dic"), "1\nzebra\n").expect("dic");
        let (mut e, langs) = engine(&d, &[]);
        let en = langs.iter().find(|l| l.id == "en_X").expect("en_X");
        assert_eq!(en.dic, own.join("en_X.dic"));
        assert_eq!(bad(&mut e, "zebra quick"), ["quick"]);
    }

    #[test]
    fn removing_a_personal_word_rewrites_the_list_and_flags_it_again() {
        let d = dicts();
        let list = d.path().join("words.txt");
        std::fs::write(&list, "Zork\nqwzx\nFrob").expect("words");
        let (mut e, _) = engine(&d, &[]);
        assert_eq!(e.words(WordList::Everywhere), ["Frob", "Zork", "qwzx"]);
        assert!(bad(&mut e, "qwzx Zork").is_empty());
        e.remove_word(WordList::Everywhere, "qwzx");
        assert_eq!(bad(&mut e, "qwzx Zork"), ["qwzx"]);
        assert_eq!(
            std::fs::read_to_string(&list).expect("list"),
            "Zork\nFrob\n"
        );
        e.add_word(WordList::Everywhere, "blorp");
        assert_eq!(e.words(WordList::Everywhere), ["Frob", "Zork", "blorp"]);
        assert!(e.notices.is_empty(), "{:?}", e.notices);
    }

    #[test]
    fn an_unreadable_word_list_keeps_its_words_until_it_is_gone() {
        let d = dicts();
        let list = d.path().join("words.txt");
        std::fs::write(&list, "Zork\n").expect("words");
        let (mut e, _) = engine(&d, &[]);
        std::fs::write(&list, b"Zork\n\xFF\n").expect("not UTF-8");
        engine_reconfigure(&mut e, &d);
        assert_eq!(e.words(WordList::Everywhere), ["Zork"]);
        assert!(bad(&mut e, "Zork").is_empty());
        std::fs::remove_file(&list).expect("remove");
        engine_reconfigure(&mut e, &d);
        assert_eq!(bad(&mut e, "Zork"), ["Zork"]);
    }

    #[test]
    fn an_unreadable_word_list_is_not_overwritten_by_a_removal() {
        let d = dicts();
        let list = d.path().join("words.txt");
        std::fs::write(&list, "Zork\n").expect("words");
        let (mut e, _) = engine(&d, &[]);
        std::fs::write(&list, b"Zork\n\xFF\n").expect("not UTF-8");
        e.remove_word(WordList::Everywhere, "Zork");
        assert_eq!(std::fs::read(&list).expect("list"), b"Zork\n\xFF\n");
        assert_eq!(e.notices.len(), 1);
    }
}
