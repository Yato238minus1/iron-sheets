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
        let heads = self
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
            });
        match_heading(heads, name)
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
    let heads = titles.iter().enumerate().map(|(i, title)| {
        let (text, plain) = rendered(title, &name_slug);
        (i, text, Cow::Owned(anchors.anchorize(&plain)))
    });
    let want = name.trim().to_lowercase();
    match_heading(heads, name)
        .or_else(|| titles.iter().position(|t| t.trim().to_lowercase() == want))
}

fn rendered<'a>(title: &'a str, name_slug: &str) -> (String, Cow<'a, str>) {
    if changes_slug(title)
        || title.contains(['*', '`', '~', '=', '\\', '^'])
            && Anchorizer::new().anchorize(title) == name_slug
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

fn match_heading<'a>(
    heads: impl Iterator<Item = (usize, String, Cow<'a, str>)>,
    name: &str,
) -> Option<usize> {
    let name = name.trim();
    let lower = name.to_lowercase();
    let name_slug = Anchorizer::new().anchorize(name);
    let mut by_slug = None;
    for (i, text, slug) in heads {
        if text.trim().to_lowercase() == lower || slug == lower.as_str() {
            return Some(i);
        }
        if by_slug.is_none() && (slug == name_slug.as_str() || slug_base(&slug) == name_slug) {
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
