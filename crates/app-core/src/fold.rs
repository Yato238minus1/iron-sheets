use std::cell::RefCell;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

pub type Ranges = Arc<[Range<usize>]>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FoldOp {
    All,
    None,
    Caret,
    At(PathBuf, usize),
}

#[derive(Default)]
pub struct Folds {
    heads: Vec<usize>,
    generation: u64,
    hidden: RefCell<Option<(u64, u64, Ranges)>>,
    headings: RefCell<Option<(u64, Arc<[usize]>)>>,
}

pub fn heading_level(line: &str) -> Option<u8> {
    let t = line.trim_end_matches(['\n', '\r']);
    let s = t.trim_start_matches(' ');
    if t.len() - s.len() > 3 {
        return None;
    }
    let n = s.bytes().take_while(|&b| b == b'#').count();
    ((1..=6).contains(&n) && (n == s.len() || s[n..].starts_with([' ', '\t']))).then_some(n as u8)
}

fn fence(line: &str) -> Option<(u8, usize)> {
    let s = line.trim_start_matches(' ');
    if line.len() - s.len() > 3 {
        return None;
    }
    let c = *s.as_bytes().first()?;
    let n = s.bytes().take_while(|&b| b == c).count();
    ((c == b'`' || c == b'~') && n >= 3).then_some((c, n))
}

fn line_end(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |i| at + i)
}

fn front_matter_end(text: &str) -> usize {
    if !text.starts_with("---\n") && !text.starts_with("---\r\n") {
        return 0;
    }
    let mut at = line_end(text, 0) + 1;
    while at < text.len() {
        let end = line_end(text, at);
        if matches!(text[at..end].trim_end(), "---" | "...") {
            return end + 1;
        }
        at = end + 1;
    }
    0
}

fn scan(text: &str, from: usize, mut f: impl FnMut(usize, u8) -> bool) {
    let mut open: Option<(u8, usize)> = None;
    let mut at = if from == 0 {
        front_matter_end(text)
    } else {
        from
    };
    while at < text.len() {
        let end = line_end(text, at);
        let line = &text[at..end];
        match (open, fence(line)) {
            (None, Some(f)) => open = Some(f),
            (Some((c, n)), Some((c2, n2)))
                if c == c2 && n2 >= n && line.trim().bytes().all(|b| b == c) =>
            {
                open = None
            }
            (None, None) => {
                if let Some(l) = heading_level(line)
                    && !f(at, l)
                {
                    return;
                }
            }
            _ => {}
        }
        at = end + 1;
    }
}

pub fn headings(text: &str) -> Vec<usize> {
    let mut out = Vec::new();
    scan(text, 0, |at, _| {
        out.push(at);
        true
    });
    out
}

pub fn section(text: &str, head: usize) -> Option<Range<usize>> {
    if head > text.len() || (head > 0 && text.as_bytes()[head - 1] != b'\n') {
        return None;
    }
    let eol = text[head..].find('\n').map(|i| head + i)?;
    let level = heading_level(&text[head..eol])?;
    let start = eol + 1;
    let mut end = text.len() + 1;
    scan(text, start, |at, l| {
        if l <= level {
            end = at;
        }
        l > level
    });
    (end.min(text.len()) > start).then_some(start..end)
}

pub fn has_body(text: &str, head: usize) -> bool {
    let Some(level) = text
        .get(head..)
        .map(|t| &t[..t.find('\n').unwrap_or(t.len())])
        .and_then(heading_level)
    else {
        return false;
    };
    let start = line_end(text, head) + 1;
    start < text.len()
        && heading_level(&text[start..line_end(text, start)]).is_none_or(|l| l > level)
}

pub fn covering(ranges: &[Range<usize>], at: usize) -> Option<&Range<usize>> {
    let i = ranges.partition_point(|r| r.end <= at);
    ranges.get(i).filter(|r| r.start <= at)
}

pub fn hidden_ranges(text: &str, heads: &[usize]) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    for &h in heads {
        if out.last().is_some_and(|r| h < r.end) {
            continue;
        }
        if let Some(r) = section(text, h) {
            out.push(r);
        }
    }
    out
}

fn line_start(text: &str, p: usize) -> usize {
    let p = p.min(text.len());
    text.as_bytes()[..p]
        .iter()
        .rposition(|&b| b == b'\n')
        .map_or(0, |i| i + 1)
}

impl Folds {
    pub fn is_empty(&self) -> bool {
        self.heads.is_empty()
    }

    pub fn heads(&self) -> &[usize] {
        &self.heads
    }

    pub fn is_folded(&self, head: usize) -> bool {
        self.heads.binary_search(&head).is_ok()
    }

    pub fn shows_folded(&self, text: &str, version: u64, head: usize) -> bool {
        self.is_folded(head)
            && covering(&self.hidden(text, version), line_end(text, head) + 1)
                .is_some_and(|r| r.start == line_end(text, head) + 1)
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    fn set(&mut self, heads: Vec<usize>) {
        self.heads = heads;
        self.generation += 1;
    }

    pub fn is_heading(&self, text: &str, version: u64, at: usize) -> bool {
        let mut c = self.headings.borrow_mut();
        if c.as_ref().is_none_or(|(v, _)| *v != version) {
            *c = Some((version, headings(text).into()));
        }
        c.as_ref()
            .is_some_and(|(_, h)| h.binary_search(&at).is_ok())
    }

    pub fn toggle(&mut self, text: &str, version: u64, head: usize) -> bool {
        let mut heads = self.heads.clone();
        match heads.binary_search(&head) {
            Ok(i) => {
                heads.remove(i);
            }
            Err(i) if self.is_heading(text, version, head) && section(text, head).is_some() => {
                heads.insert(i, head)
            }
            Err(_) => return false,
        }
        self.set(heads);
        true
    }

    pub fn fold_all(&mut self, text: &str) {
        let heads = headings(text)
            .into_iter()
            .filter(|&h| section(text, h).is_some())
            .collect();
        self.set(heads);
    }

    pub fn unfold_all(&mut self) {
        if !self.heads.is_empty() {
            self.set(Vec::new());
        }
    }

    pub fn hidden(&self, text: &str, version: u64) -> Ranges {
        let mut c = self.hidden.borrow_mut();
        match c.as_ref() {
            Some((v, g, r)) if *v == version && *g == self.generation => r.clone(),
            _ => {
                let r: Ranges = hidden_ranges(text, &self.heads).into();
                *c = Some((version, self.generation, r.clone()));
                r
            }
        }
    }

    pub fn reveal(&mut self, text: &str, version: u64, at: usize) -> bool {
        if self.heads.is_empty() || covering(&self.hidden(text, version), at).is_none() {
            return false;
        }
        let mut heads = self.heads.clone();
        heads.retain(|&h| !section(text, h).is_some_and(|r| r.contains(&at)));
        self.set(heads);
        true
    }

    pub(crate) fn map(&mut self, edits: &[(Range<usize>, usize)], text: &str) {
        if self.heads.is_empty() {
            return;
        }
        self.heads
            .retain(|&h| !edits.iter().any(|(r, _)| r.start <= h && h < r.end));
        for h in &mut self.heads {
            let p = crate::editor::transaction::map_pos(
                edits.iter().cloned(),
                *h,
                crate::editor::transaction::Assoc::After,
            );
            *h = line_start(text, p);
        }
        self.heads.dedup();
    }
}

pub(crate) fn run(state: &mut crate::state::CoreMut<'_>, op: FoldOp) {
    let path = match &op {
        FoldOp::At(p, _) => p.clone(),
        _ => match state.tabs.active_path() {
            Some(p) => p.to_path_buf(),
            None => return,
        },
    };
    let caret = state
        .tabs
        .active
        .and_then(|t| state.tabs.tabs.get(t))
        .filter(|t| t.path == path)
        .map(|t| t.sel.primary().head);
    let Some(doc) = state.docs.get_mut(&path) else {
        return;
    };
    let (text, version) = (&doc.text, doc.version);
    match op {
        FoldOp::All => doc.folds.fold_all(text),
        FoldOp::None => doc.folds.unfold_all(),
        FoldOp::Caret => {
            let heads = headings(text);
            let at = caret.unwrap_or(0);
            if let Some(&h) = heads.get(heads.partition_point(|&h| h <= at).wrapping_sub(1)) {
                doc.folds.toggle(text, version, h);
            }
        }
        FoldOp::At(_, h) => {
            doc.folds.toggle(text, version, h);
        }
    }
    let hidden = doc.folds.hidden(text, version);
    for t in state.tabs.tabs.iter_mut().filter(|t| t.path == path) {
        let head = t
            .pending_cursor
            .as_ref()
            .map_or(t.sel.primary().head, |c| c.start);
        if let Some(r) = covering(&hidden, head) {
            let at = r.start - 1;
            match t.pending_cursor {
                Some(_) => t.pending_cursor = Some(at..at),
                None => t.set_sel(crate::editor::selection::Selections::caret(at)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &str = "# A\na1\n## B\nb1\nb2\n## C\nc1\n# D\nd1\n";

    fn at(text: &str, line: &str) -> usize {
        text.find(line).expect("line")
    }

    #[test]
    fn levels_follow_atx_rules() {
        assert_eq!(heading_level("# a"), Some(1));
        assert_eq!(heading_level("###### a"), Some(6));
        assert_eq!(heading_level("####### a"), None);
        assert_eq!(heading_level("#a"), None);
        assert_eq!(heading_level("   ## a"), Some(2));
        assert_eq!(heading_level("    ## a"), None);
        assert_eq!(heading_level("##"), Some(2));
        assert_eq!(heading_level("## a\r"), Some(2));
    }

    #[test]
    fn a_section_runs_to_the_next_heading_of_the_same_or_higher_level() {
        let b = at(NOTE, "## B");
        assert_eq!(section(NOTE, b), Some(at(NOTE, "b1")..at(NOTE, "## C")));
        let a = at(NOTE, "# A");
        assert_eq!(section(NOTE, a), Some(at(NOTE, "a1")..at(NOTE, "# D")));
        let d = at(NOTE, "# D");
        assert_eq!(section(NOTE, d), Some(at(NOTE, "d1")..NOTE.len() + 1));
        assert_eq!(section(NOTE, at(NOTE, "a1")), None, "not a heading");
        assert_eq!(section("# A\n## B\n", 0), Some(4..10));
        assert_eq!(section("# A\n# B\n", 0), None, "an empty section");
        assert_eq!(section("# A", 0), None);
    }

    #[test]
    fn a_heading_has_a_body_unless_a_same_or_higher_heading_follows() {
        assert!(has_body(NOTE, at(NOTE, "## B")));
        assert!(has_body("# A\n## B\n", 0));
        assert!(!has_body("# A\n# B\n", 0));
        assert!(!has_body("# A\n", 0));
        assert!(!has_body(NOTE, at(NOTE, "b1")));
        let mut f = Folds::default();
        f.toggle(NOTE, 1, at(NOTE, "# A"));
        f.toggle(NOTE, 1, at(NOTE, "## B"));
        assert!(f.shows_folded(NOTE, 1, at(NOTE, "# A")));
        assert!(!f.shows_folded(NOTE, 1, at(NOTE, "## B")), "inside a fold");
        assert!(!f.shows_folded(NOTE, 1, at(NOTE, "# D")));
    }

    #[test]
    fn headings_in_code_fences_and_front_matter_do_not_count() {
        let t = "---\n# yaml\n---\n# A\n```sh\n# comment\n```\nx\n~~~\n# no\n~~~\n# B\n";
        assert_eq!(headings(t), vec![at(t, "# A"), at(t, "# B")]);
        assert_eq!(section(t, at(t, "# A")), Some(at(t, "```sh")..at(t, "# B")));
    }

    #[test]
    fn nested_folds_merge_and_reveal_unfolds_only_what_hides_the_caret() {
        let mut f = Folds::default();
        let (a, b) = (at(NOTE, "# A"), at(NOTE, "## B"));
        assert!(f.toggle(NOTE, 1, b));
        assert!(f.toggle(NOTE, 1, a));
        assert!(!f.toggle(NOTE, 1, at(NOTE, "b1")), "only headings fold");
        assert_eq!(
            f.hidden(NOTE, 1).first(),
            Some(&(at(NOTE, "a1")..at(NOTE, "# D")))
        );
        assert!(!f.reveal(NOTE, 1, at(NOTE, "# D")));
        assert!(f.reveal(NOTE, 1, at(NOTE, "c1")));
        assert_eq!(f.heads(), &[b], "## B does not hide c1");
        assert_eq!(
            f.hidden(NOTE, 1).first(),
            Some(&(at(NOTE, "b1")..at(NOTE, "## C")))
        );
        f.fold_all(NOTE);
        assert_eq!(f.heads().len(), 4);
        f.unfold_all();
        assert!(f.hidden(NOTE, 1).is_empty());
    }

    #[test]
    fn folds_follow_edits_above_and_at_the_heading() {
        let mut f = Folds::default();
        let b = at(NOTE, "## B");
        f.toggle(NOTE, 1, b);
        let t = format!("xx\n{NOTE}");
        f.map(&[(0..0, 3)], &t);
        assert_eq!(f.heads(), &[b + 3]);
        let t2 = format!("{}\n{}", &t[..b + 3], &t[b + 3..]);
        f.map(&[(b + 3..b + 3, 1)], &t2);
        assert_eq!(
            f.heads(),
            &[b + 4],
            "Enter at the heading start moves it down"
        );
        let t3 = format!("{}#{}", &t2[..b + 4], &t2[b + 4..]);
        f.map(&[(b + 4..b + 4, 1)], &t3);
        assert_eq!(f.heads(), &[b + 4], "typing in the heading keeps its line");
        let mut g = Folds::default();
        g.toggle(NOTE, 1, b);
        let t4 = format!("{}{}", &NOTE[..b], &NOTE[at(NOTE, "## C")..]);
        g.map(&[(b..at(NOTE, "## C"), 0)], &t4);
        assert!(
            g.heads().is_empty(),
            "deleting the folded heading drops its fold"
        );
        assert_eq!(
            f.hidden(&t3, 9).first().map(|r| r.start),
            Some(at(&t3, "b1"))
        );
    }
}
