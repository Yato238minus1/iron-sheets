use crate::parse::{Pre, parse_full};
use comrak::Anchorizer;
use smallvec::SmallVec;
use std::borrow::Cow;
use std::hash::{Hash, Hasher};
use std::ops::{BitOr, BitOrAssign, Range};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Document {
    pub blocks: Vec<Block>,
    pub line_count: u32,
}

impl Document {
    pub fn outline(&self) -> impl Iterator<Item = (u8, &str, u32)> {
        self.blocks.iter().filter_map(|b| match &b.kind {
            BlockKind::Heading { level, content, .. } => {
                Some((*level, content.text.as_str(), b.lines.start))
            }
            _ => None,
        })
    }

    pub fn find_heading(&self, name: &str) -> Option<usize> {
        let heads: Vec<_> = self
            .blocks
            .iter()
            .enumerate()
            .filter_map(|(i, b)| match &b.kind {
                BlockKind::Heading { content, slug, .. } => Some((
                    i,
                    content.text.replace('\u{FFFC}', ""),
                    Cow::Borrowed(slug.as_str()),
                )),
                _ => None,
            })
            .collect();
        heading_path(&heads, name)
    }

    pub fn find_block(&self, id: &str) -> Option<Range<usize>> {
        let tag = format!("^{id}");
        let end = self
            .blocks
            .iter()
            .enumerate()
            .position(|(k, b)| match &b.kind {
                BlockKind::Paragraph(i) | BlockKind::Heading { content: i, .. } => {
                    let text = i.text.trim_end();
                    text.ends_with(&tag)
                        && !i.spans.iter().any(|s| {
                            s.link.is_some() && s.range.contains(&((text.len() - tag.len()) as u32))
                        })
                        && self
                            .blocks
                            .get(k + 1)
                            .is_none_or(|n| n.spacing != Spacing::None)
                }
                _ => false,
            })?;
        let start = self.blocks[..=end]
            .iter()
            .rposition(|b| b.spacing != Spacing::None)
            .unwrap_or(0);
        Some(start..end + 1)
    }

    pub fn find_fragment(&self, fragment: &str) -> Option<usize> {
        match fragment.trim().strip_prefix('^') {
            Some(id) => self.find_block(id.trim()).map(|r| r.start),
            None => self.find_heading(fragment),
        }
    }

    pub fn block_at_line(&self, line: u32) -> Option<usize> {
        let i = self.blocks.partition_point(|b| b.lines.start <= line);
        let i = i.checked_sub(1)?;
        (line < self.blocks[i].lines.end).then_some(i)
    }
}

pub fn block_line(text: &str, id: &str) -> Option<u32> {
    let tag = format!("^{id}");
    if !text.contains(&tag) {
        return None;
    }
    let mut fence: Option<(char, usize)> = None;
    let mut from = (0, 0);
    let mut left = 2 * text.len() + (1 << 20);
    let mut at = 0;
    for (n, line) in (0u32..).zip(text.split_inclusive('\n')) {
        let start = at;
        at += line.len();
        let body = line.trim_start_matches([' ', '\t', '>']);
        let mark = body.chars().next().filter(|c| matches!(c, '`' | '~'));
        let run = mark.map_or(0, |c| body.len() - body.trim_start_matches(c).len());
        match (fence, mark) {
            (Some((c, open)), Some(m))
                if m == c && run >= open && body[run..].trim().is_empty() =>
            {
                fence = None;
            }
            (None, Some(c)) if run >= 3 => fence = Some((c, run)),
            (None, _) if body.trim().is_empty() => from = (at, n + 1),
            (None, _) if line.trim_end().ends_with(&tag) => {
                let end = text[at..].find('\n').map_or(text.len(), |i| at + i);
                let window = &text[from.0.min(start)..end];
                left = left.checked_sub(window.len())?;
                let indent = window.len() - window.trim_start_matches([' ', '\t']).len();
                let flat: String = window
                    .split_inclusive('\n')
                    .map(|l| {
                        let own = l.len() - l.trim_start_matches([' ', '\t']).len();
                        &l[own.min(indent)..]
                    })
                    .collect();
                let doc = crate::parse::parse(&flat);
                if let Some(r) = doc.find_block(id) {
                    return Some(from.1 + doc.blocks[r.start].lines.start);
                }
            }
            _ => {}
        }
    }
    None
}

pub fn heading_index(titles: &[&str], name: &str) -> Option<usize> {
    let name_slug = Anchorizer::new().anchorize(name.trim());
    let mut anchors = Anchorizer::new();
    let last_slug = match name.rsplit_once('#') {
        Some((_, last)) => Anchorizer::new().anchorize(last.trim()),
        None => String::new(),
    };
    let heads: Vec<_> = titles
        .iter()
        .enumerate()
        .map(|(i, title)| {
            let (text, plain) = rendered(title, &[&name_slug, &last_slug]);
            (i, text, Cow::Owned(anchors.anchorize(&plain)))
        })
        .collect();
    let want = name.trim().to_lowercase();
    heading_path(&heads, name)
        .or_else(|| titles.iter().position(|t| t.trim().to_lowercase() == want))
}

fn rendered<'a>(title: &'a str, slugs: &[&str]) -> (String, Cow<'a, str>) {
    if changes_slug(title)
        || title.contains(['*', '`', '~', '=', '\\', '^'])
            && slugs.contains(&Anchorizer::new().anchorize(title).as_str())
    {
        let src = format!("# {title}");
        let (doc, plains, _) = parse_full(&src, &Pre::new(&src), true);
        let head = doc.blocks.into_iter().next().map(|b| b.kind);
        if let (Some(BlockKind::Heading { content, .. }), Some(plain)) =
            (head, plains.into_iter().next())
        {
            return (content.text.replace('\u{FFFC}', ""), Cow::Owned(plain));
        }
    }
    (title.to_string(), Cow::Borrowed(title))
}

fn changes_slug(title: &str) -> bool {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    title.contains(['[', '<', '&', '$', '%'])
        || title.matches(':').nth(1).is_some()
        || title.match_indices('_').any(|(i, _)| {
            !word(title[..i].chars().next_back()) || !word(title[i + 1..].chars().next())
        })
}

const HEADING_LEVELS: usize = 6;

type Head<'a> = (usize, String, Cow<'a, str>);

fn heading_path(heads: &[Head<'_>], name: &str) -> Option<usize> {
    let at = match_heading(heads, name).or_else(|| {
        let parts = || name.split('#').filter(|p| !p.trim().is_empty());
        if !(2..=HEADING_LEVELS).contains(&parts().take(HEADING_LEVELS + 1).count()) {
            return None;
        }
        parts().try_fold(None, |above: Option<usize>, part| {
            let from = above.map_or(0, |a| a + 1);
            Some(Some(from + match_heading(&heads[from..], part)?))
        })?
    })?;
    Some(heads[at].0)
}

fn match_heading(heads: &[Head<'_>], name: &str) -> Option<usize> {
    let name = name.trim();
    let lower = name.to_lowercase();
    let name_slug = Anchorizer::new().anchorize(name);
    let mut by_slug = None;
    for (i, (_, text, slug)) in heads.iter().enumerate() {
        if text.trim().to_lowercase() == lower || *slug == lower.as_str() {
            return Some(i);
        }
        if by_slug.is_none() && (*slug == name_slug.as_str() || slug_base(slug) == name_slug) {
            by_slug = Some(i);
        }
    }
    by_slug
}

fn slug_base(slug: &str) -> &str {
    match slug.rsplit_once('-') {
        Some((base, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => base,
        _ => slug,
    }
}

fn plain_lines(text: &str) -> impl Iterator<Item = (u32, usize, &str)> {
    let mut fence: Option<(char, usize)> = None;
    let mut at = 0;
    (0u32..)
        .zip(text.split_inclusive('\n'))
        .filter_map(move |(n, line)| {
            let start = at;
            at += line.len();
            let body = line.trim_start_matches([' ', '\t', '>']);
            let mark = body.chars().next().filter(|c| matches!(c, '`' | '~'));
            let run = mark.map_or(0, |c| body.len() - body.trim_start_matches(c).len());
            match (fence, mark) {
                (Some((c, open)), m) => {
                    if m == Some(c) && run >= open && body[run..].trim().is_empty() {
                        fence = None;
                    }
                    None
                }
                (None, Some(c)) if run >= 3 => {
                    fence = Some((c, run));
                    None
                }
                _ => Some((n, start, line)),
            }
        })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoteDef<'a> {
    pub label: &'a str,
    pub body: &'a str,
    pub line: u32,
}

fn note_def(line: &str) -> Option<(&str, &str)> {
    let (label, body) = line
        .trim_start_matches([' ', '\t', '>'])
        .strip_prefix("[^")?
        .split_once("]:")?;
    let named = !label.is_empty() && !label.contains([']', '[', ' ', '\t']);
    named.then(|| (label, body.trim()))
}

pub fn footnote_defs(text: &str) -> Vec<NoteDef<'_>> {
    if memchr::memmem::find(text.as_bytes(), b"[^").is_none() {
        return Vec::new();
    }
    let mut seen = rustc_hash::FxHashSet::default();
    plain_lines(text)
        .filter_map(|(line, _, l)| {
            let (label, body) = note_def(l)?;
            seen.insert(label.to_lowercase())
                .then_some(NoteDef { label, body, line })
        })
        .collect()
}

pub fn block_ids(text: &str) -> Vec<(&str, &str)> {
    if memchr::memchr(b'^', text.as_bytes()).is_none() {
        return Vec::new();
    }
    plain_lines(text)
        .filter_map(|(_, _, l)| {
            let l = l.trim();
            let (before, id) = l.rsplit_once('^')?;
            let named =
                !id.is_empty() && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-');
            (named && (before.is_empty() || before.ends_with([' ', '\t'])))
                .then(|| (id, before.trim()))
        })
        .collect()
}

pub fn footnote_jump(text: &str, at: usize) -> Option<u32> {
    if !text.is_char_boundary(at) {
        return None;
    }
    let start = crate::edit::line_start(text, at);
    let line = text[start..].split('\n').next()?;
    let col = at - start;
    let open = line
        .get(..(col + 2).min(line.len()))
        .unwrap_or(&line[..col]);
    let open = open.rfind("[^")?;
    let label = line[open + 2..].split(']').next()?;
    let close = open + 2 + label.len();
    if col > close || !line[close..].starts_with(']') || label.contains([' ', '\t', '[']) {
        return None;
    }
    let same = |l: &str| l.to_lowercase() == label.to_lowercase();
    let defs = footnote_defs(text);
    let def = defs.iter().find(|d| same(d.label))?;
    let on_def = line[close..].starts_with("]:") && note_def(line).is_some_and(|(l, _)| same(l));
    if !on_def {
        return Some(def.line);
    }
    plain_lines(text).find_map(|(n, _, l)| {
        l.match_indices("[^")
            .filter_map(|(i, _)| l[i + 2..].split_once(']'))
            .any(|(name, rest)| same(name) && !(rest.starts_with(':') && note_def(l).is_some()))
            .then_some(n)
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub kind: BlockKind,
    pub lines: Range<u32>,
    pub containers: SmallVec<[Container; 2]>,
    pub spacing: Spacing,
    pub hash: u64,
    pub col: u32,
    pub align: Align,
}

impl Block {
    pub fn continues_line_of(&self, prev: &Block) -> bool {
        self.spacing == Spacing::None
            && self.lines.start < prev.lines.end
            && matches!(self.kind, BlockKind::Paragraph(_))
            && matches!(prev.kind, BlockKind::Paragraph(_))
            && self.containers.len() == prev.containers.len()
            && self
                .containers
                .iter()
                .zip(&prev.containers)
                .all(|(a, b)| a.id == b.id && !a.first)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Spacing {
    None,
    Tight,
    Normal,
    Loose,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Container {
    pub id: u32,
    pub kind: ContainerKind,
    pub first: bool,
}

impl Hash for Container {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.kind.hash(state);
        self.first.hash(state);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ContainerKind {
    Quote,
    Alert {
        kind: AlertKind,
        title: Option<String>,
        folded: Option<bool>,
    },
    ListItem {
        ordered: Option<u32>,
        bullet: u8,
        digits: u8,
        task: Option<Task>,
    },
    Footnote {
        label: String,
        number: Option<u32>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum AlertKind {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
    Details,
    Other(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Task {
    pub checked: bool,
    pub offset: u32,
}

impl Hash for Task {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.checked.hash(state);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum BlockKind {
    Paragraph(Inlines),
    Heading {
        level: u8,
        content: Inlines,
        slug: String,
    },
    Code {
        lang: String,
        text: String,
    },
    Math {
        source: String,
    },
    Typst {
        source: String,
    },
    Table {
        aligns: Vec<Align>,
        header: Vec<Inlines>,
        rows: Vec<Vec<Inlines>>,
        spans: Vec<CellSpan>,
    },
    Rule,
    Image {
        src: String,
        alt: String,
        title: Option<String>,
        wiki: bool,
        size: Option<crate::ImageSize>,
    },
    Embed {
        target: String,
    },
    Html {
        text: String,
    },
    FrontMatter {
        text: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CellSpan {
    pub row: u32,
    pub col: u32,
    pub rows: u32,
    pub cols: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Align {
    None,
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Inlines {
    pub text: String,
    pub spans: Vec<Span>,
    pub links: Vec<Link>,
    pub objects: Vec<InlineObject>,
}

impl Inlines {
    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.objects.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Span {
    pub range: Range<u32>,
    pub style: Style,
    pub link: Option<u16>,
    pub color: Option<[u8; 3]>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Link {
    pub target: LinkTarget,
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum LinkTarget {
    Url(String),
    Wiki {
        note: String,
        heading: Option<String>,
        block: Option<String>,
    },
    Footnote(String),
    Tag(String),
    Abbr,
}

impl LinkTarget {
    pub fn fragment(&self) -> Option<String> {
        match self {
            LinkTarget::Wiki { heading, block, .. } => heading
                .clone()
                .or_else(|| block.as_ref().map(|b| format!("^{b}"))),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct InlineObject {
    pub at: u32,
    pub kind: ObjectKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ObjectKind {
    Math {
        source: String,
    },
    Image {
        src: String,
        alt: String,
        title: Option<String>,
        wiki: bool,
        size: Option<crate::ImageSize>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Style(u16);

impl Style {
    pub const EMPTY: Style = Style(0);
    pub const BOLD: Style = Style(1 << 0);
    pub const ITALIC: Style = Style(1 << 1);
    pub const STRIKE: Style = Style(1 << 2);
    pub const CODE: Style = Style(1 << 3);
    pub const SUP: Style = Style(1 << 4);
    pub const SUB: Style = Style(1 << 5);
    pub const UNDERLINE: Style = Style(1 << 6);
    pub const HIGHLIGHT: Style = Style(1 << 7);
    pub const KBD: Style = Style(1 << 8);
    pub const TAG: Style = Style(1 << 9);
    pub const DIM: Style = Style(1 << 10);
    pub const SMALL: Style = Style(1 << 11);
    pub const SOFT_BREAK: Style = Style(1 << 12);
    pub(crate) const COUNT: usize = 12;

    const NAMES: [(Style, &'static str); Self::COUNT + 1] = [
        (Style::BOLD, "BOLD"),
        (Style::ITALIC, "ITALIC"),
        (Style::STRIKE, "STRIKE"),
        (Style::CODE, "CODE"),
        (Style::SUP, "SUP"),
        (Style::SUB, "SUB"),
        (Style::UNDERLINE, "UNDERLINE"),
        (Style::HIGHLIGHT, "HIGHLIGHT"),
        (Style::KBD, "KBD"),
        (Style::TAG, "TAG"),
        (Style::DIM, "DIM"),
        (Style::SMALL, "SMALL"),
        (Style::SOFT_BREAK, "SOFT_BREAK"),
    ];

    pub const fn bits(self) -> u16 {
        self.0
    }
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
    pub const fn contains(self, other: Style) -> bool {
        self.0 & other.0 == other.0
    }
    pub const fn intersects(self, other: Style) -> bool {
        self.0 & other.0 != 0
    }
    pub fn insert(&mut self, other: Style) {
        self.0 |= other.0;
    }
    pub fn remove(&mut self, other: Style) {
        self.0 &= !other.0;
    }
}

impl BitOr for Style {
    type Output = Style;
    fn bitor(self, rhs: Style) -> Style {
        Style(self.0 | rhs.0)
    }
}

impl BitOrAssign for Style {
    fn bitor_assign(&mut self, rhs: Style) {
        self.0 |= rhs.0;
    }
}

impl std::fmt::Debug for Style {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.is_empty() {
            return f.write_str("(none)");
        }
        let mut first = true;
        for (s, n) in Self::NAMES {
            if self.contains(s) {
                if !first {
                    f.write_str("|")?;
                }
                f.write_str(n)?;
                first = false;
            }
        }
        Ok(())
    }
}
