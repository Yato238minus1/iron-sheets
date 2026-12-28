use super::selection::Selections;
use super::transaction::{Assoc, Edit, Origin, Transaction};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

const GROUP_WINDOW: Duration = Duration::from_secs(1);
const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_GROUPS: usize = 10_000;
const EDIT_COST: usize = 64;

#[derive(Debug, Clone)]
struct Entry {
    tx: Arc<Transaction>,
    restore: Option<Selections>,
    other: Option<Selections>,
    origin: Origin,
    at: Instant,
    wall: u64,
    closed: bool,
    bytes: usize,
    undid: Vec<u64>,
}

pub fn wall_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedGroup {
    pub edits: Vec<(u32, u32, String)>,
    pub origin: u8,
    pub at_ms: u64,
    pub restore: Option<SavedSel>,
    pub other: Option<SavedSel>,
    pub peer: u64,
    pub undid: Vec<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSel {
    pub ranges: Vec<(u32, u32)>,
    pub primary: u32,
}

impl SavedSel {
    fn of(s: &Selections) -> SavedSel {
        SavedSel {
            ranges: s
                .ranges()
                .iter()
                .map(|r| (r.anchor as u32, r.head as u32))
                .collect(),
            primary: s.primary_index() as u32,
        }
    }

    fn load(self) -> Selections {
        let ranges = self
            .ranges
            .into_iter()
            .map(|(a, h)| super::selection::Sel::new(a as usize, h as usize))
            .collect();
        Selections::new(ranges, self.primary as usize)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    pub undo: Vec<SavedGroup>,
    pub redo: Vec<SavedGroup>,
    pub peers: Vec<(u64, String)>,
}

impl Saved {
    pub fn is_empty(&self) -> bool {
        self.undo.is_empty() && self.redo.is_empty()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub groups: usize,
    pub bytes: usize,
    pub since_ms: u64,
}

pub fn origin_code(o: Origin) -> u8 {
    match o {
        Origin::Typing => 0,
        Origin::Ime => 1,
        Origin::Paste => 2,
        Origin::Command => 3,
        Origin::Replace => 4,
        Origin::Undo => 5,
        Origin::Remote(_) => 6,
        Origin::SelectiveUndo => 7,
    }
}

fn origin_of(c: u8, peer: u64) -> Origin {
    match c {
        0 => Origin::Typing,
        1 => Origin::Ime,
        2 => Origin::Paste,
        4 => Origin::Replace,
        5 => Origin::Undo,
        6 => Origin::Remote(peer),
        7 => Origin::SelectiveUndo,
        _ => Origin::Command,
    }
}

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    undo: Vec<Entry>,
    redo: Vec<Entry>,
    names: BTreeMap<u64, String>,
}

impl Snapshot {
    pub fn is_empty(&self) -> bool {
        self.undo.is_empty() && self.redo.is_empty()
    }

    pub fn to_saved(&self) -> Saved {
        let conv = |v: &[Entry]| v.iter().map(save_group).collect();
        let undo: Vec<SavedGroup> = conv(&self.undo);
        let redo: Vec<SavedGroup> = conv(&self.redo);
        let used: BTreeSet<u64> = undo
            .iter()
            .chain(&redo)
            .flat_map(|g| std::iter::once(g.peer).chain(g.undid.iter().copied()))
            .collect();
        Saved {
            undo,
            redo,
            peers: self
                .names
                .iter()
                .filter(|(id, _)| used.contains(id))
                .map(|(id, n)| (*id, n.clone()))
                .collect(),
        }
    }
}

fn save_group(e: &Entry) -> SavedGroup {
    SavedGroup {
        edits: e
            .tx
            .edits
            .iter()
            .map(|x| (x.range.start as u32, x.range.end as u32, x.insert.clone()))
            .collect(),
        origin: origin_code(e.origin),
        at_ms: e.wall,
        restore: e.restore.as_ref().map(SavedSel::of),
        other: e.other.as_ref().map(SavedSel::of),
        peer: match e.origin {
            Origin::Remote(p) => p,
            _ => 0,
        },
        undid: e.undid.clone(),
    }
}

fn load_group(g: SavedGroup, now: Instant) -> Entry {
    let tx = Transaction {
        edits: g
            .edits
            .into_iter()
            .map(|(s, e, insert)| Edit {
                range: s as usize..e as usize,
                insert,
            })
            .collect(),
        select: None,
        origin: Origin::Undo,
    };
    Entry {
        bytes: cost(&tx),
        tx: Arc::new(tx),
        restore: g.restore.map(SavedSel::load),
        other: g.other.map(SavedSel::load),
        origin: origin_of(g.origin, g.peer),
        at: now,
        wall: g.at_ms,
        closed: true,
        undid: g.undid,
    }
}

fn keep_newest(q: &VecDeque<Entry>, l: Limits) -> usize {
    let mut bytes = 0;
    let mut n = 0;
    for e in q.iter().rev() {
        bytes += e.bytes;
        if n >= l.groups || bytes > l.bytes || e.wall < l.since_ms {
            break;
        }
        n += 1;
    }
    q.len() - n
}

pub struct StepView<'a> {
    pub inverse: &'a Transaction,
    pub origin: Origin,
    pub at_ms: u64,
    pub undid: &'a [u64],
}

#[derive(Debug, Clone, PartialEq)]
pub struct UndoPlan {
    pub steps: Vec<usize>,
    pub txs: Vec<Transaction>,
}

type Shape = Vec<(Range<usize>, usize)>;

fn forward_shape(inverse: &Transaction) -> Shape {
    let mut shift = 0isize;
    inverse
        .edits
        .iter()
        .map(|e| {
            let s = (e.range.start as isize + shift) as usize;
            shift += e.insert.len() as isize - e.range.len() as isize;
            (s..s + e.insert.len(), e.range.len())
        })
        .collect()
}

fn post_ranges(fwd: &Shape) -> Shape {
    let mut shift = 0isize;
    fwd.iter()
        .map(|(r, ins)| {
            let at = (r.start as isize + shift) as usize;
            shift += *ins as isize - r.len() as isize;
            (at..at + ins, r.len())
        })
        .collect()
}

fn map_sorted(edits: &Shape, points: impl Iterator<Item = (usize, Assoc)>) -> Vec<usize> {
    let (mut i, mut shift) = (0, 0isize);
    points
        .map(|(p, assoc)| {
            while i < edits.len() && p > edits[i].0.end {
                shift += edits[i].1 as isize - edits[i].0.len() as isize;
                i += 1;
            }
            match edits.get(i) {
                Some((r, ins)) if p >= r.start => {
                    let after = if r.is_empty() {
                        assoc == Assoc::After
                    } else if p == r.start {
                        false
                    } else if p == r.end {
                        true
                    } else {
                        assoc == Assoc::After
                    };
                    (r.start as isize + shift) as usize + if after { *ins } else { 0 }
                }
                _ => (p as isize + shift) as usize,
            }
        })
        .collect()
}

fn map_ranges(ranges: &mut Shape, through: &Shape) {
    let pts = ranges
        .iter()
        .flat_map(|(r, _)| [(r.start, Assoc::Before), (r.end, Assoc::After)]);
    let m = map_sorted(through, pts);
    for (k, (r, _)) in ranges.iter_mut().enumerate() {
        *r = m[2 * k]..m[2 * k + 1];
    }
}

fn touches(a: &Shape, b: &Shape) -> bool {
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        let (x, y) = (&a[i].0, &b[j].0);
        if x.end < y.start {
            i += 1;
        } else if y.end < x.start {
            j += 1;
        } else {
            return true;
        }
    }
    false
}

fn merged(mut v: Shape) -> Shape {
    v.sort_by_key(|(r, _)| (r.start, r.end));
    let mut out: Shape = Vec::with_capacity(v.len());
    for (r, n) in v {
        match out.last_mut() {
            Some((l, _)) if r.start <= l.end => l.end = l.end.max(r.end),
            _ => out.push((r, n)),
        }
    }
    out
}

#[derive(Clone)]
struct Step {
    fwd: Shape,
    inv: Arc<Transaction>,
}

#[derive(Clone)]
struct Chain {
    steps: Vec<Option<Step>>,
}

impl Chain {
    fn closure(&self, k: usize) -> BTreeSet<usize> {
        let mut set = BTreeSet::from([k]);
        let Some(Some(first)) = self.steps.get(k) else {
            return set;
        };
        let mut dirty = post_ranges(&first.fwd);
        for (j, step) in self.steps.iter().enumerate().skip(k + 1) {
            let Some(st) = step.as_ref() else {
                continue;
            };
            let hit = touches(&st.fwd, &dirty);
            map_ranges(&mut dirty, &st.fwd);
            if hit {
                set.insert(j);
                dirty.extend(post_ranges(&st.fwd));
                dirty = merged(dirty);
            }
        }
        set
    }

    fn remove(&mut self, d: usize) -> Result<Transaction, Vec<usize>> {
        let Some(step) = self.steps[d].as_ref() else {
            return Err(Vec::new());
        };
        let inv = step.inv.clone();
        let mut u: Shape = post_ranges(&step.fwd)
            .into_iter()
            .zip(&inv.edits)
            .map(|((r, _), e)| (r, e.insert.len()))
            .collect();
        let mut conflicts = Vec::new();
        let mut rebased = Vec::new();
        for (j, step) in self.steps.iter().enumerate().skip(d + 1) {
            let Some(st) = step.as_ref() else {
                continue;
            };
            if touches(&st.fwd, &u) {
                conflicts.push(j);
            } else if conflicts.is_empty() {
                let mut nf = st.fwd.clone();
                map_ranges(&mut nf, &u);
                rebased.push((j, nf));
            }
            map_ranges(&mut u, &st.fwd);
        }
        if !conflicts.is_empty() {
            return Err(conflicts);
        }
        self.steps[d] = None;
        for (j, nf) in rebased {
            if let Some(s) = self.steps[j].as_mut() {
                s.fwd = nf;
            }
        }
        Ok(Transaction {
            edits: u
                .into_iter()
                .zip(&inv.edits)
                .map(|((range, _), e)| Edit {
                    range,
                    insert: e.insert.clone(),
                })
                .collect(),
            select: None,
            origin: Origin::SelectiveUndo,
        })
    }
}

fn cost(tx: &Transaction) -> usize {
    tx.edits
        .iter()
        .map(|e| e.insert.len() + e.range.len() + EDIT_COST)
        .sum()
}

fn merge(last: &Transaction, new: &Transaction) -> Option<Vec<Edit>> {
    if last.edits.len() != new.edits.len() {
        return None;
    }
    let mut shift = 0isize;
    let mut out = Vec::with_capacity(new.edits.len());
    for (p, n) in last.edits.iter().zip(&new.edits) {
        let at = (p.range.start as isize + shift) as usize;
        out.push(merge_one(at..at + p.range.len(), &p.insert, n)?);
        shift += n.range.len() as isize - n.insert.len() as isize;
    }
    Some(out)
}

fn merge_one(p: std::ops::Range<usize>, p_insert: &str, n: &Edit) -> Option<Edit> {
    if n.insert.is_empty() && !n.range.is_empty() && !p.is_empty() && n.range.start == p.end {
        return Some(Edit {
            range: p.start..n.range.end,
            insert: p_insert.to_owned(),
        });
    }
    if n.range.is_empty() && !n.insert.is_empty() && p.is_empty() {
        let at = n.range.start;
        if at + n.insert.len() == p.start {
            return Some(Edit {
                range: at..at,
                insert: format!("{}{}", n.insert, p_insert),
            });
        }
        if at == p.start {
            return Some(Edit {
                range: at..at,
                insert: format!("{}{}", p_insert, n.insert),
            });
        }
    }
    None
}

fn view(e: &Entry) -> StepView<'_> {
    StepView {
        inverse: &e.tx,
        origin: e.origin,
        at_ms: e.wall,
        undid: &e.undid,
    }
}

pub fn plan_undo(undo: &[Arc<Transaction>], k: usize) -> Option<UndoPlan> {
    if k >= undo.len() {
        return None;
    }
    let base = Chain {
        steps: undo
            .iter()
            .map(|tx| {
                Some(Step {
                    fwd: forward_shape(tx),
                    inv: tx.clone(),
                })
            })
            .collect(),
    };
    let mut set = base.closure(k);
    'grow: loop {
        let mut chain = base.clone();
        let mut txs = Vec::with_capacity(set.len());
        for &d in set.iter().rev() {
            match chain.remove(d) {
                Ok(t) => txs.push(t),
                Err(c) if !c.is_empty() => {
                    set.extend(c);
                    continue 'grow;
                }
                Err(_) => return None,
            }
        }
        return Some(UndoPlan {
            steps: set.into_iter().collect(),
            txs,
        });
    }
}

pub fn apply_to(text: &mut String, tx: &Transaction) -> bool {
    if tx.validate(text).is_err() {
        return false;
    }
    for e in tx.edits.iter().rev() {
        text.replace_range(e.range.clone(), &e.insert);
    }
    true
}

pub fn reconstruct(current: &str, newer: &[Arc<Transaction>]) -> Option<(String, String)> {
    let (first, rest) = newer.split_first()?;
    let mut t = current.to_owned();
    for tx in rest.iter().rev() {
        if !apply_to(&mut t, tx) {
            return None;
        }
    }
    let after = t.clone();
    apply_to(&mut t, first).then_some((t, after))
}

pub fn one_edit(old: &str, new: &str, origin: Origin) -> Option<Transaction> {
    let pre = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    let pre = old.floor_char_boundary(pre);
    let max = old.len().min(new.len()) - pre;
    let suf = old
        .bytes()
        .rev()
        .zip(new.bytes().rev())
        .take(max)
        .take_while(|(a, b)| a == b)
        .count();
    let mut suf_at = old.len() - suf;
    while !old.is_char_boundary(suf_at) {
        suf_at += 1;
    }
    let suf = old.len() - suf_at;
    (old != new).then(|| Transaction::one(pre..old.len() - suf, &new[pre..new.len() - suf], origin))
}

#[derive(Debug)]
pub struct History {
    undo: VecDeque<Entry>,
    redo: VecDeque<Entry>,
    undo_bytes: usize,
    redo_bytes: usize,
    max_bytes: usize,
    max_groups: usize,
    lost: u64,
    names: BTreeMap<u64, String>,
}

impl Default for History {
    fn default() -> History {
        History::with_limits(MAX_BYTES, MAX_GROUPS)
    }
}

impl History {
    pub fn with_limits(max_bytes: usize, max_groups: usize) -> History {
        History {
            undo: VecDeque::new(),
            redo: VecDeque::new(),
            undo_bytes: 0,
            redo_bytes: 0,
            max_bytes,
            max_groups,
            lost: 0,
            names: BTreeMap::new(),
        }
    }

    pub fn undo_groups(&self) -> usize {
        self.undo.len()
    }

    pub fn redo_groups(&self) -> usize {
        self.redo.len()
    }

    pub fn undo_bytes(&self) -> usize {
        self.undo_bytes
    }

    #[cfg(test)]
    pub(crate) fn oldest_bytes(&self) -> usize {
        self.undo.front().map_or(0, |e| e.bytes)
    }

    pub fn redo_bytes(&self) -> usize {
        self.redo_bytes
    }

    pub fn clear(&mut self) {
        let lost = self.lost + 1;
        let names = std::mem::take(&mut self.names);
        *self = History::with_limits(self.max_bytes, self.max_groups);
        self.lost = lost;
        self.names = names;
    }

    pub fn close_group(&mut self) {
        if let Some(e) = self.undo.back_mut() {
            e.closed = true;
        }
    }

    pub fn record(
        &mut self,
        forward: &Transaction,
        inverse: Transaction,
        before: Option<Selections>,
        now: Instant,
    ) {
        self.redo.clear();
        self.redo_bytes = 0;
        let typing = matches!(forward.origin, Origin::Typing | Origin::Remote(_));
        let breaks = forward
            .edits
            .iter()
            .any(|e| e.insert.chars().any(char::is_whitespace));
        if let Some(last) = self.undo.back_mut().filter(|l| {
            typing
                && l.origin == forward.origin
                && !l.closed
                && now.duration_since(l.at) < GROUP_WINDOW
        }) {
            if let Some(edits) = merge(&last.tx, &inverse) {
                Arc::make_mut(&mut last.tx).edits = edits;
                last.other = forward.select.clone();
                last.at = now;
                last.wall = wall_ms();
                last.closed = breaks;
                let bytes = cost(&last.tx);
                self.undo_bytes = self.undo_bytes - last.bytes + bytes;
                last.bytes = bytes;
                self.trim();
                return;
            }
        }
        let bytes = cost(&inverse);
        self.undo_bytes += bytes;
        self.undo.push_back(Entry {
            tx: Arc::new(inverse),
            restore: before,
            other: forward.select.clone(),
            origin: forward.origin,
            at: now,
            wall: wall_ms(),
            closed: breaks || !typing,
            bytes,
            undid: Vec::new(),
        });
        self.trim();
    }

    pub fn step(
        &mut self,
        redo: bool,
        now: Instant,
        apply: impl FnOnce(&Transaction) -> Option<Transaction>,
    ) -> Option<Option<Selections>> {
        let e = if redo {
            self.redo.pop_back()
        } else {
            self.undo.pop_back()
        }?;
        if redo {
            self.redo_bytes -= e.bytes;
        } else {
            self.undo_bytes -= e.bytes;
        }
        let inverse = apply(&e.tx)?;
        let bytes = cost(&inverse);
        let back = Entry {
            tx: Arc::new(inverse),
            restore: e.other,
            other: e.restore.clone(),
            origin: Origin::Undo,
            at: now,
            wall: wall_ms(),
            closed: true,
            bytes,
            undid: Vec::new(),
        };
        if redo {
            self.undo_bytes += bytes;
            self.undo.push_back(back);
        } else {
            self.redo_bytes += bytes;
            self.redo.push_back(back);
        }
        self.trim();
        Some(e.restore)
    }

    pub fn undo_step(&self, i: usize) -> Option<StepView<'_>> {
        self.undo.get(i).map(view)
    }

    pub fn redo_step(&self, i: usize) -> Option<StepView<'_>> {
        self.redo.get(i).map(view)
    }

    pub fn export(&self, l: Limits) -> Snapshot {
        let take = |q: &VecDeque<Entry>| q.range(keep_newest(q, l)..).cloned().collect();
        Snapshot {
            undo: take(&self.undo),
            redo: take(&self.redo),
            names: self.names.clone(),
        }
    }

    pub fn import(&mut self, saved: Saved, now: Instant) {
        for (id, name) in saved.peers {
            self.names.entry(id).or_insert(name);
        }
        let fresh = self.undo.is_empty() && self.redo.is_empty();
        let mut undo: VecDeque<Entry> =
            saved.undo.into_iter().map(|g| load_group(g, now)).collect();
        self.undo_bytes += undo.iter().map(|e| e.bytes).sum::<usize>();
        undo.append(&mut self.undo);
        self.undo = undo;
        if fresh {
            for e in saved.redo.into_iter().map(|g| load_group(g, now)) {
                self.redo_bytes += e.bytes;
                self.redo.push_back(e);
            }
        }
        self.trim();
    }

    pub fn name_peer(&mut self, id: u64, name: &str) {
        if self.names.get(&id).is_none_or(|n| n != name) {
            self.names.insert(id, name.to_owned());
        }
    }

    pub fn peer_name(&self, id: u64) -> Option<&str> {
        self.names.get(&id).map(String::as_str)
    }

    pub fn peers(&self) -> impl Iterator<Item = (u64, &str)> {
        self.names.iter().map(|(id, n)| (*id, n.as_str()))
    }

    pub fn mark_undid(&mut self, peers: Vec<u64>) {
        if let Some(e) = self.undo.back_mut() {
            e.undid = peers;
            e.closed = true;
        }
    }

    pub fn last_step(&self) -> Option<Arc<Transaction>> {
        self.undo.back().map(|e| e.tx.clone())
    }

    pub fn undo_tx(&self, k: usize) -> Option<Arc<Transaction>> {
        self.undo.get(k).map(|e| e.tx.clone())
    }

    pub fn position_of(&self, tx: &Arc<Transaction>) -> Option<usize> {
        self.undo.iter().rposition(|e| Arc::ptr_eq(&e.tx, tx))
    }

    pub fn lost(&self) -> u64 {
        self.lost
    }

    pub fn plan_undo(&self, k: usize) -> Option<UndoPlan> {
        plan_undo(&self.undo_steps(), k)
    }

    pub fn undo_steps(&self) -> Vec<Arc<Transaction>> {
        self.undo.iter().map(|e| e.tx.clone()).collect()
    }

    pub fn reconstruct(&self, current: &str, k: usize) -> Option<(String, String)> {
        reconstruct(current, &self.newer_than(k))
    }

    pub fn newer_than(&self, k: usize) -> Vec<Arc<Transaction>> {
        self.undo
            .range(k.min(self.undo.len())..)
            .map(|e| e.tx.clone())
            .collect()
    }

    fn trim(&mut self) {
        while let Some(e) = self.undo.front() {
            if self.undo.len() <= self.max_groups && self.undo_bytes - e.bytes <= self.max_bytes {
                break;
            }
            self.undo_bytes -= e.bytes;
            self.undo.pop_front();
            self.lost += 1;
        }
    }
}
