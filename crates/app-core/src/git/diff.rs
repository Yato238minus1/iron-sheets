use super::MAX_DIFF_BYTES;
use super::model::{DiffKind, DiffMark};
use super::process::{git_cmd, output};
use iron_sheets_core::textio;
use rustc_hash::FxBuildHasher;
use std::hash::BuildHasher;
use std::path::Path;

const MAX_MYERS_D: usize = 2048;

pub(super) fn compute_diff_for_file(
    git_bin: &str,
    repo_root: &Path,
    rel_posix: &str,
    head_oid: Option<&str>,
    is_added: bool,
    new_text: &str,
) -> (Vec<DiffMark>, String) {
    if new_text.len() > MAX_DIFF_BYTES {
        return Default::default();
    }
    if is_added || head_oid.is_none() {
        if is_added {
            let lines = new_text.split('\n').count() as u32;
            if lines > 0 {
                return (
                    vec![DiffMark {
                        start: 0,
                        end: lines,
                        old_start: 0,
                        old_end: 0,
                        kind: DiffKind::Added,
                    }],
                    String::new(),
                );
            }
        }
        return Default::default();
    }
    let spec = format!("HEAD:{rel_posix}");
    let out = match output(git_cmd(git_bin, repo_root).args(["show", &spec])) {
        Ok(o) if o.status.success() => o,
        _ => return Default::default(),
    };
    if out.stdout.len() > MAX_DIFF_BYTES {
        return Default::default();
    }
    let Some(old_text) = textio::decode_text_lf(out.stdout) else {
        return Default::default();
    };
    if old_text == new_text {
        return Default::default();
    }
    (diff_lines(&old_text, new_text), old_text)
}

#[derive(Clone, Copy)]
struct LineItem<'a> {
    hash: u64,
    text: &'a str,
}

impl<'a> LineItem<'a> {
    fn new(text: &'a str) -> Self {
        LineItem {
            hash: FxBuildHasher.hash_one(text),
            text,
        }
    }
}

impl PartialEq for LineItem<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.hash == other.hash && self.text == other.text
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiffOp {
    Equal(usize),
    Delete(usize),
    Insert(usize),
}

pub fn diff_lines(old: &str, new: &str) -> Vec<DiffMark> {
    if old == new {
        return Vec::new();
    }
    let a: Vec<LineItem<'_>> = old.split('\n').map(LineItem::new).collect();
    let b: Vec<LineItem<'_>> = new.split('\n').map(LineItem::new).collect();
    let mut ops = Vec::new();
    myers_diff(&a, &b, &mut ops);
    coalesce_ops(&ops)
}

fn coalesce_ops(ops: &[DiffOp]) -> Vec<DiffMark> {
    let mut marks = Vec::new();
    let (mut new_line, mut old_line): (u32, u32) = (0, 0);
    let mut del_run: usize = 0;
    let mut ins_run: usize = 0;
    let (mut ins_start, mut old_start): (u32, u32) = (0, 0);

    let flush = |marks: &mut Vec<DiffMark>,
                 del_run: &mut usize,
                 ins_run: &mut usize,
                 ins_start: u32,
                 old_start: u32| {
        let (start, end, old_end) = (
            ins_start,
            ins_start + *ins_run as u32,
            old_start + *del_run as u32,
        );
        let kind = match (*del_run > 0, *ins_run > 0) {
            (true, true) => Some(DiffKind::Modified),
            (false, true) => Some(DiffKind::Added),
            (true, false) => Some(DiffKind::Deleted),
            _ => None,
        };
        marks.extend(kind.map(|kind| DiffMark {
            start,
            end,
            old_start,
            old_end,
            kind,
        }));
        *del_run = 0;
        *ins_run = 0;
    };

    for &op in ops {
        match op {
            DiffOp::Equal(n) => {
                if n > 0 {
                    flush(&mut marks, &mut del_run, &mut ins_run, ins_start, old_start);
                    new_line += n as u32;
                    old_line += n as u32;
                    ins_start = new_line;
                }
            }
            DiffOp::Delete(n) => {
                if del_run == 0 && ins_run == 0 {
                    ins_start = new_line;
                    old_start = old_line;
                }
                del_run += n;
                old_line += n as u32;
            }
            DiffOp::Insert(n) => {
                if del_run == 0 && ins_run == 0 {
                    ins_start = new_line;
                    old_start = old_line;
                }
                ins_run += n;
                new_line += n as u32;
            }
        }
    }
    flush(&mut marks, &mut del_run, &mut ins_run, ins_start, old_start);
    marks
}

fn push_op(ops: &mut Vec<DiffOp>, op: DiffOp) {
    match (ops.last_mut(), op) {
        (Some(DiffOp::Equal(a)), DiffOp::Equal(b)) => *a += b,
        (Some(DiffOp::Delete(a)), DiffOp::Delete(b)) => *a += b,
        (Some(DiffOp::Insert(a)), DiffOp::Insert(b)) => *a += b,
        (_, DiffOp::Equal(0) | DiffOp::Delete(0) | DiffOp::Insert(0)) => {}
        _ => ops.push(op),
    }
}

fn myers_diff(a: &[LineItem<'_>], b: &[LineItem<'_>], ops: &mut Vec<DiffOp>) {
    let mut a0 = 0usize;
    let mut a1 = a.len();
    let mut b0 = 0usize;
    let mut b1 = b.len();

    while a0 < a1 && b0 < b1 && a[a0] == b[b0] {
        a0 += 1;
        b0 += 1;
    }
    let mut suffix = 0usize;
    while a0 < a1 && b0 < b1 && a[a1 - 1] == b[b1 - 1] {
        a1 -= 1;
        b1 -= 1;
        suffix += 1;
    }

    push_op(ops, DiffOp::Equal(a0));

    let a_mid = &a[a0..a1];
    let b_mid = &b[b0..b1];
    let n = a_mid.len();
    let m = b_mid.len();

    if n == 0 {
        push_op(ops, DiffOp::Insert(m));
    } else if m == 0 {
        push_op(ops, DiffOp::Delete(n));
    } else if let Some((x, y, u, v)) = find_middle_snake(a_mid, b_mid) {
        myers_diff(&a_mid[..x], &b_mid[..y], ops);
        push_op(ops, DiffOp::Equal(u - x));
        myers_diff(&a_mid[u..], &b_mid[v..], ops);
    } else {
        push_op(ops, DiffOp::Delete(n));
        push_op(ops, DiffOp::Insert(m));
    }

    push_op(ops, DiffOp::Equal(suffix));
}

fn find_middle_snake(
    a: &[LineItem<'_>],
    b: &[LineItem<'_>],
) -> Option<(usize, usize, usize, usize)> {
    let n = a.len() as isize;
    let m = b.len() as isize;
    let max_d = ((n + m + 1) / 2).min(MAX_MYERS_D as isize);
    let delta = n - m;
    let odd = (delta & 1) != 0;
    let offset = max_d + 1;
    let size = (2 * max_d + 3) as usize;
    let mut vf = vec![0isize; size];
    let mut vb = vec![0isize; size];

    for d in 0..=max_d {
        let mut k = -d;
        while k <= d {
            let idx = (k + offset) as usize;
            let mut x = if k == -d || (k != d && vf[idx - 1] < vf[idx + 1]) {
                vf[idx + 1]
            } else {
                vf[idx - 1] + 1
            };
            let mut y = x - k;
            let (x0, y0) = (x, y);
            while x < n && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            vf[idx] = x;
            let kb = delta - k;
            if odd && kb.abs() < d && x <= n && y <= m && x0 >= 0 && y0 >= 0 {
                let b_idx = (kb + offset) as usize;
                let x_rev = vb[b_idx];
                let y_rev = x_rev - kb;
                if x_rev >= 0 && y_rev >= 0 && x_rev <= n && y_rev <= m && x >= n - x_rev {
                    return Some((x0 as usize, y0 as usize, x as usize, y as usize));
                }
            }
            k += 2;
        }

        let mut k = -d;
        while k <= d {
            let idx = (k + offset) as usize;
            let mut x_rev = if k == -d || (k != d && vb[idx - 1] < vb[idx + 1]) {
                vb[idx + 1]
            } else {
                vb[idx - 1] + 1
            };
            let mut y_rev = x_rev - k;
            let (u, v) = (n - x_rev, m - y_rev);
            while x_rev < n
                && y_rev < m
                && a[(n - 1 - x_rev) as usize] == b[(m - 1 - y_rev) as usize]
            {
                x_rev += 1;
                y_rev += 1;
            }
            vb[idx] = x_rev;
            let kf = delta - k;
            if !odd && kf.abs() <= d && x_rev <= n && y_rev <= m && u >= 0 && v >= 0 {
                let f_idx = (kf + offset) as usize;
                let fx = vf[f_idx];
                let fy = fx - kf;
                if fx >= 0 && fy >= 0 && fx <= n && fy <= m && fx >= n - x_rev {
                    return Some((
                        (n - x_rev) as usize,
                        (m - y_rev) as usize,
                        u as usize,
                        v as usize,
                    ));
                }
            }
            k += 2;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply_ops_to_lines<'a>(a: &[&'a str], b: &[&'a str], ops: &[DiffOp]) -> Vec<&'a str> {
        let mut out = Vec::new();
        let mut ia = 0usize;
        let mut ib = 0usize;
        for &op in ops {
            match op {
                DiffOp::Equal(n) => {
                    for _ in 0..n {
                        assert_eq!(a[ia], b[ib]);
                        out.push(a[ia]);
                        ia += 1;
                        ib += 1;
                    }
                }
                DiffOp::Delete(n) => {
                    ia += n;
                }
                DiffOp::Insert(n) => {
                    for _ in 0..n {
                        out.push(b[ib]);
                        ib += 1;
                    }
                }
            }
        }
        assert_eq!(ia, a.len());
        assert_eq!(ib, b.len());
        out
    }

    #[test]
    fn line_diff_handles_adds_modifies_deletes_crlf_and_random_inputs() {
        assert!(diff_lines("a\nb\n", "a\nb\n").is_empty());
        assert_eq!(
            diff_lines("a\nb\n", "x\na\nb\n"),
            vec![DiffMark {
                start: 0,
                end: 1,
                old_start: 0,
                old_end: 0,
                kind: DiffKind::Added
            }]
        );
        assert_eq!(
            diff_lines("a\nb\nc", "a\nX\nc"),
            vec![DiffMark {
                start: 1,
                end: 2,
                old_start: 1,
                old_end: 2,
                kind: DiffKind::Modified
            }]
        );
        assert_eq!(
            diff_lines("a\nb\nc", "a\nc"),
            vec![DiffMark {
                start: 1,
                end: 1,
                old_start: 1,
                old_end: 2,
                kind: DiffKind::Deleted
            }]
        );
        assert_eq!(
            diff_lines("a\nb\nc", "b\nc"),
            vec![DiffMark {
                start: 0,
                end: 0,
                old_start: 0,
                old_end: 1,
                kind: DiffKind::Deleted
            }]
        );
        assert_eq!(
            diff_lines("a\nb", "a"),
            vec![DiffMark {
                start: 1,
                end: 1,
                old_start: 1,
                old_end: 2,
                kind: DiffKind::Deleted
            }]
        );

        let head_norm =
            textio::decode_text_lf(b"\xEF\xBB\xBFone\r\ntwo\r\nthree\r\n".to_vec()).unwrap();
        assert!(diff_lines(&head_norm, "one\ntwo\nthree\n").is_empty());
        assert_eq!(
            diff_lines(&head_norm, "one\nTWO\nthree\n"),
            vec![DiffMark {
                start: 1,
                end: 2,
                old_start: 1,
                old_end: 2,
                kind: DiffKind::Modified
            }]
        );
        assert!(textio::decode_text_lf(b"abc\0def".to_vec()).is_none());

        let vocab = [
            "alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta",
        ];
        let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut next_u32 = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 32) as u32
        };
        for _ in 0..500 {
            let la = (next_u32() % 40) as usize;
            let lb = (next_u32() % 40) as usize;
            let va: Vec<&str> = (0..la)
                .map(|_| vocab[(next_u32() as usize) % vocab.len()])
                .collect();
            let vb: Vec<&str> = (0..lb)
                .map(|_| vocab[(next_u32() as usize) % vocab.len()])
                .collect();
            let ia: Vec<LineItem<'_>> = va.iter().copied().map(LineItem::new).collect();
            let ib: Vec<LineItem<'_>> = vb.iter().copied().map(LineItem::new).collect();
            let mut ops = Vec::new();
            myers_diff(&ia, &ib, &mut ops);
            let reconstructed = apply_ops_to_lines(&va, &vb, &ops);
            assert_eq!(reconstructed, vb);
        }
    }
}
