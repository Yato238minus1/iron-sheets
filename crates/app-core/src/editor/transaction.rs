use super::selection::Selections;
use std::ops::Range;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub range: Range<usize>,
    pub insert: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Typing,
    Ime,
    Paste,
    Command,
    Replace,
    Undo,
    SelectiveUndo,
    Remote(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Assoc {
    Before,
    After,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    Unsorted,
    OutOfBounds,
    NotCharBoundary,
    TooLarge,
    ReadOnly,
}

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            EditError::Unsorted => "edits overlap or are out of order",
            EditError::OutOfBounds => "edit outside the text",
            EditError::NotCharBoundary => "edit inside a character",
            EditError::TooLarge => "text too large",
            EditError::ReadOnly => "document is read-only",
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Transaction {
    pub edits: Vec<Edit>,
    pub select: Option<Selections>,
    pub origin: Origin,
}

impl Transaction {
    pub fn one(range: Range<usize>, insert: impl Into<String>, origin: Origin) -> Transaction {
        Transaction {
            edits: vec![Edit {
                range,
                insert: insert.into(),
            }],
            select: None,
            origin,
        }
    }

    pub fn validate(&self, text: &str) -> Result<(), EditError> {
        let mut prev_end = 0;
        for e in &self.edits {
            if e.range.start > e.range.end || e.range.start < prev_end {
                return Err(EditError::Unsorted);
            }
            if e.range.end > text.len() {
                return Err(EditError::OutOfBounds);
            }
            if !text.is_char_boundary(e.range.start) || !text.is_char_boundary(e.range.end) {
                return Err(EditError::NotCharBoundary);
            }
            prev_end = e.range.end;
        }
        Ok(())
    }

    pub fn delta(&self) -> isize {
        self.edits
            .iter()
            .map(|e| e.insert.len() as isize - e.range.len() as isize)
            .sum()
    }

    pub fn map(&self, pos: usize, assoc: Assoc) -> usize {
        map_pos(
            self.edits.iter().map(|e| (e.range.clone(), e.insert.len())),
            pos,
            assoc,
        )
    }

    pub fn invert(&self, text: &str) -> Transaction {
        let mut shift = 0isize;
        let edits = self
            .edits
            .iter()
            .map(|e| {
                let start = (e.range.start as isize + shift) as usize;
                shift += e.insert.len() as isize - e.range.len() as isize;
                Edit {
                    range: start..start + e.insert.len(),
                    insert: text[e.range.clone()].to_string(),
                }
            })
            .collect();
        Transaction {
            edits,
            select: None,
            origin: Origin::Undo,
        }
    }
}

pub fn map_pos(
    edits: impl IntoIterator<Item = (Range<usize>, usize)>,
    pos: usize,
    assoc: Assoc,
) -> usize {
    let mut shift = 0isize;
    for (r, ins) in edits {
        let (s, t) = (r.start, r.end);
        if pos < s {
            break;
        }
        if pos > t {
            shift += ins as isize - (t - s) as isize;
            continue;
        }
        let after = if s == t {
            assoc == Assoc::After
        } else if pos == s {
            false
        } else if pos == t {
            true
        } else {
            assoc == Assoc::After
        };
        return (s as isize + shift) as usize + if after { ins } else { 0 };
    }
    (pos as isize + shift) as usize
}
