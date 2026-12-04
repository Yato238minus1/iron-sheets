use crate::git::{DiffMark, diff_lines};
use crate::i18n::tr;
use iron_sheets_core::textio::{self, LineEnding};
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileStyle {
    pub ending: LineEnding,
    pub bom: bool,
}

impl FileStyle {
    pub fn of(raw: &[u8]) -> FileStyle {
        let (ending, bom) = textio::detect_style(raw);
        FileStyle { ending, bom }
    }
}

pub const STALE: &str = crate::tr_noop!("The note changed since this change was shown; try again");

fn touches(a: (u32, u32), b: (u32, u32)) -> bool {
    if a.0 == a.1 || b.0 == b.1 {
        a.0 <= b.1 && b.0 <= a.1
    } else {
        a.0 < b.1 && b.0 < a.1
    }
}

#[derive(Clone, Copy)]
struct Line<'a> {
    content: &'a [u8],
    term: Option<&'static [u8]>,
}

fn raw_lines(b: &[u8]) -> Vec<Line<'_>> {
    let mut pieces: Vec<&[u8]> = b.split(|&c| c == b'\n').collect();
    let last = pieces.pop().unwrap_or_default();
    let mut lines: Vec<Line> = pieces
        .into_iter()
        .map(|p| match p.strip_suffix(b"\r") {
            Some(c) => Line {
                content: c,
                term: Some(b"\r\n"),
            },
            None => Line {
                content: p,
                term: Some(b"\n"),
            },
        })
        .collect();
    lines.push(Line {
        content: last,
        term: None,
    });
    lines
}

fn join_raw(lines: &[Line], ending: LineEnding) -> Vec<u8> {
    let fallback: &[u8] = if ending == LineEnding::Crlf {
        b"\r\n"
    } else {
        b"\n"
    };
    let mut out = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        out.extend_from_slice(l.content);
        if i + 1 < lines.len() {
            out.extend_from_slice(l.term.unwrap_or(fallback));
        }
    }
    out
}

fn norm(raw: &[u8], binary: &str) -> Result<String, String> {
    textio::decode_text_lf(raw.to_vec()).ok_or_else(|| binary.to_string())
}

pub fn revert_edit(text: &str, old: &str, mark: &DiffMark) -> Option<(Range<usize>, String)> {
    if !diff_lines(old, text).contains(mark) {
        return None;
    }
    let starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    let n = starts.len();
    let (s, e) = (mark.start as usize, mark.end as usize);
    let old_lines: Vec<&str> = old.split('\n').collect();
    let repl = old_lines
        .get(mark.old_start as usize..mark.old_end as usize)?
        .join("\n");
    let has_old = mark.old_end > mark.old_start;
    Some(match (s < e, has_old) {
        (true, true) => (
            starts[s]..if e < n { starts[e] - 1 } else { text.len() },
            repl,
        ),
        (true, false) if e < n => (starts[s]..starts[e], String::new()),
        (true, false) => (starts[s].saturating_sub(1)..text.len(), String::new()),
        (false, _) if s < n => (starts[s]..starts[s], repl + "\n"),
        (false, _) => (text.len()..text.len(), format!("\n{repl}")),
    })
}

pub fn stage_blob(
    index: &[u8],
    head: Option<&[u8]>,
    text: &str,
    style: FileStyle,
    mark: &DiffMark,
) -> Result<Vec<u8>, String> {
    if let Some(h) = head {
        if !diff_lines(
            &norm(h, tr("The committed version is a binary file"))?,
            text,
        )
        .contains(mark)
        {
            return Err(tr(STALE).into());
        }
    }
    let index_norm = norm(index, tr("The staged version is a binary file"))?;
    let hunks: Vec<DiffMark> = diff_lines(&index_norm, text)
        .into_iter()
        .filter(|g| touches((g.start, g.end), (mark.start, mark.end)))
        .collect();
    if hunks.is_empty() {
        return Err(tr("That change is already staged").into());
    }
    let buffer = textio::encode_text(text, style.ending, style.bom);
    let (b_lines, mut lines) = (raw_lines(&buffer), raw_lines(index));
    if lines.len() != index_norm.split('\n').count() || b_lines.len() != text.split('\n').count() {
        return Err(tr("Could not split the file into lines").into());
    }
    for g in hunks.iter().rev() {
        lines.splice(
            g.old_start as usize..g.old_end as usize,
            b_lines[g.start as usize..g.end as usize].iter().copied(),
        );
    }
    Ok(join_raw(&lines, style.ending))
}

pub fn unstage_blob(
    index: &[u8],
    head: &[u8],
    text: &str,
    mark: &DiffMark,
) -> Result<Vec<u8>, String> {
    let (index_norm, head_norm) = (
        norm(index, tr("The staged version is a binary file"))?,
        norm(head, tr("The committed version is a binary file"))?,
    );
    if !diff_lines(&head_norm, text).contains(mark) {
        return Err(tr(STALE).into());
    }
    let (s, e) = (mark.start, mark.end);
    let mut shift = 0i64;
    for g in diff_lines(&index_norm, text) {
        if touches((g.start, g.end), (s, e)) {
            return Err(tr("That change is not staged").into());
        }
        if g.end <= s {
            shift += i64::from(g.end - g.start) - i64::from(g.old_end - g.old_start);
        }
    }
    let (mut lines, head_lines) = (raw_lines(index), raw_lines(head));
    let at = i64::from(s) - shift;
    let (at, len) = (
        usize::try_from(at).map_err(|_| tr(STALE))?,
        (e - s) as usize,
    );
    if at + len > lines.len()
        || lines.len() != index_norm.split('\n').count()
        || head_lines.len() != head_norm.split('\n').count()
    {
        return Err(tr("Could not split the file into lines").into());
    }
    lines.splice(
        at..at + len,
        head_lines[mark.old_start as usize..mark.old_end as usize]
            .iter()
            .copied(),
    );
    Ok(join_raw(&lines, FileStyle::of(index).ending))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(text: &str, edit: (Range<usize>, String)) -> String {
        let mut t = text.to_string();
        t.replace_range(edit.0, &edit.1);
        t
    }

    #[test]
    fn reverting_all_hunks_restores_the_old_text_for_every_shape() {
        let mut texts = vec![String::new()];
        let mut layer = vec![String::new()];
        for _ in 0..4 {
            layer = layer
                .iter()
                .flat_map(|t| ["a", "b", "c"].map(|l| format!("{t}{l}\n")))
                .collect();
            texts.extend(layer.iter().cloned());
            texts.extend(layer.iter().map(|t| t.trim_end_matches('\n').to_string()));
        }
        let mut checked = 0;
        for old in &texts {
            for new in &texts {
                let mut cur = new.clone();
                for _ in 0..10 {
                    let Some(m) = diff_lines(old, &cur).pop() else {
                        break;
                    };
                    let Some(edit) = revert_edit(&cur, old, &m) else {
                        panic!("{old:?} -> {cur:?}: {m:?}")
                    };
                    cur = apply(&cur, edit);
                }
                assert_eq!(&cur, old, "{old:?} -> {new:?}");
                checked += 1;
            }
        }
        assert!(checked > 1000, "{checked}");
    }

    #[test]
    fn revert_edit_is_none_for_a_stale_mark() {
        let m = diff_lines("a\nb\n", "a\nX\n")[0];
        assert!(revert_edit("a\nX\n", "a\nb\n", &m).is_some());
        assert!(
            revert_edit("a\nX\nmore\n", "a\nb\n", &m).is_none(),
            "the buffer has another hunk now: the mark no longer matches"
        );
        assert!(revert_edit("a\nb\n", "a\nb\n", &m).is_none());
    }

    #[test]
    fn revert_edit_exact_edits() {
        let edit = |old: &str, new: &str| revert_edit(new, old, &diff_lines(old, new)[0]).unwrap();
        assert_eq!(edit("a\nb\nc\n", "a\nX\nc\n"), (2..3, "b".into()));
        assert_eq!(
            edit("a\nb\n", "a\n"),
            (2..2, "b\n".into()),
            "deleted line comes back before the empty last line"
        );
        assert_eq!(
            edit("a\nb", "a"),
            (1..1, "\nb".into()),
            "no final newline: separator first"
        );
        assert_eq!(edit("a\n", "a\nx\n"), (2..4, String::new()));
        assert_eq!(edit("", "x\ny"), (0..3, String::new()));
    }

    fn marks_of(a: &str, b: &str) -> Vec<DiffMark> {
        diff_lines(a, b)
    }

    #[test]
    fn staging_composes_the_index_for_each_shape_and_keeps_crlf_and_bom() {
        let lf = FileStyle {
            ending: LineEnding::Lf,
            bom: false,
        };
        let (idx, buf) = ("a\nb\nc\nd\n", "a\nB\nc\nD\n");
        let m = marks_of(idx, buf);
        assert_eq!(
            stage_blob(idx.as_bytes(), None, buf, lf, &m[0]).unwrap(),
            b"a\nB\nc\nd\n"
        );
        assert_eq!(
            stage_blob(idx.as_bytes(), None, buf, lf, &m[1]).unwrap(),
            b"a\nb\nc\nD\n"
        );
        let (idx, buf) = ("a\nb\n", "x\na\nb\ny\n");
        let m = marks_of(idx, buf);
        assert_eq!(
            stage_blob(idx.as_bytes(), None, buf, lf, &m[0]).unwrap(),
            b"x\na\nb\n"
        );
        assert_eq!(
            stage_blob(idx.as_bytes(), None, buf, lf, &m[1]).unwrap(),
            b"a\nb\ny\n"
        );
        let (idx, buf) = ("a\nb\nc", "a\nc");
        assert_eq!(
            stage_blob(idx.as_bytes(), None, buf, lf, &marks_of(idx, buf)[0]).unwrap(),
            b"a\nc"
        );
        let (idx, buf) = ("a\nb\n", "a\nb");
        assert_eq!(
            stage_blob(idx.as_bytes(), None, buf, lf, &marks_of(idx, buf)[0]).unwrap(),
            b"a\nb"
        );
        let crlf = FileStyle {
            ending: LineEnding::Crlf,
            bom: true,
        };
        let idx = b"\xEF\xBB\xBFa\r\nb\r\nc\r\n";
        let buf = "a\nB\nc\nd\n";
        let m = marks_of("a\nb\nc\n", buf);
        assert_eq!(
            stage_blob(idx, None, buf, crlf, &m[0]).unwrap(),
            b"\xEF\xBB\xBFa\r\nB\r\nc\r\n"
        );
        assert_eq!(
            stage_blob(idx, None, buf, crlf, &m[1]).unwrap(),
            b"\xEF\xBB\xBFa\r\nb\r\nc\r\nd\r\n"
        );
        let plain = FileStyle {
            ending: LineEnding::Crlf,
            bom: false,
        };
        assert_eq!(
            stage_blob(
                b"a\r\nb",
                None,
                "a\nb\nc",
                plain,
                &marks_of("a\nb", "a\nb\nc")[0]
            )
            .unwrap(),
            b"a\r\nb\r\nc"
        );
        assert_eq!(
            stage_blob(
                b"a\r\nb\r\n",
                None,
                "a\nb",
                plain,
                &marks_of("a\nb\n", "a\nb")[0]
            )
            .unwrap(),
            b"a\r\nb"
        );
        let buf = "A\nb\nc\n";
        assert_eq!(
            stage_blob(idx, None, buf, crlf, &marks_of("a\nb\nc\n", buf)[0]).unwrap(),
            b"\xEF\xBB\xBFA\r\nb\r\nc\r\n"
        );
    }

    #[test]
    fn staging_what_is_staged_already_or_unrelated_is_refused() {
        let lf = FileStyle {
            ending: LineEnding::Lf,
            bom: false,
        };
        let (idx, buf) = ("a\nB\nc\nd\n", "a\nB\nc\nD\n");
        let head_marks = marks_of("a\nb\nc\nd\n", buf);
        assert_eq!(
            stage_blob(idx.as_bytes(), None, buf, lf, &head_marks[0]),
            Err("That change is already staged".into())
        );
        assert_eq!(
            stage_blob(idx.as_bytes(), None, buf, lf, &head_marks[1]).unwrap(),
            b"a\nB\nc\nD\n"
        );
        assert!(
            stage_blob(b"a\0b", None, "x", lf, &head_marks[0]).is_err(),
            "a binary index version is refused"
        );
    }

    #[test]
    fn staging_refuses_a_mark_that_is_no_change_against_head_any_more() {
        let lf = FileStyle {
            ending: LineEnding::Lf,
            bom: false,
        };
        let (head, buf) = ("a\nb\nc\n", "a\nB\nc\n");
        let m = marks_of(head, buf)[0];
        assert!(stage_blob(head.as_bytes(), Some(head.as_bytes()), buf, lf, &m).is_ok());
        assert_eq!(
            stage_blob(head.as_bytes(), Some(head.as_bytes()), "a\nB\nC\n", lf, &m),
            Err(STALE.into()),
            "the buffer moved on"
        );
    }

    #[test]
    fn unstaging_takes_a_staged_hunk_back_and_refuses_an_unstaged_one() {
        let head = "a\nb\nc\nd\ne\n";
        let buf = "a\nB\nc\nd\nE\nf\n";
        let m = marks_of(head, buf);
        assert_eq!(m.len(), 2);
        assert_eq!(
            unstage_blob(buf.as_bytes(), head.as_bytes(), buf, &m[0]).unwrap(),
            b"a\nb\nc\nd\nE\nf\n"
        );
        assert_eq!(
            unstage_blob(buf.as_bytes(), head.as_bytes(), buf, &m[1]).unwrap(),
            b"a\nB\nc\nd\ne\n"
        );
        let idx = "a\nb\nc\nd\nE\nf\n";
        assert_eq!(
            unstage_blob(idx.as_bytes(), head.as_bytes(), buf, &m[0]),
            Err("That change is not staged".into())
        );
        assert_eq!(
            unstage_blob(idx.as_bytes(), head.as_bytes(), buf, &m[1]).unwrap(),
            b"a\nb\nc\nd\ne\n"
        );
        let idx = "x\ny\na\nb\nc\nd\nE\nf\n";
        let shifted = marks_of(idx, buf);
        assert!(
            shifted
                .iter()
                .any(|g| g.kind == crate::git::DiffKind::Deleted)
        );
        assert_eq!(
            unstage_blob(idx.as_bytes(), head.as_bytes(), buf, &m[1]).unwrap(),
            b"x\ny\na\nb\nc\nd\ne\n"
        );
        assert_eq!(
            unstage_blob(buf.as_bytes(), head.as_bytes(), "a\nB\n", &m[0]),
            Err(STALE.into())
        );
        let head = b"a\r\nb\r\n";
        let buf = "a\nX\n";
        let m = marks_of("a\nb\n", buf);
        assert_eq!(
            unstage_blob(b"a\r\nX\r\n", head, buf, &m[0]).unwrap(),
            b"a\r\nb\r\n"
        );
    }
}
