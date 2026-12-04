use crate::docs::{Applied, Doc};
use crate::editor::transaction::{Edit, Origin, Transaction};
use crate::i18n::{fill, tr};
use parking_lot::Mutex;
use std::sync::Arc;
use yrs::types::Delta;
use yrs::types::text::TextEvent;
use yrs::undo::UndoManager;
use yrs::updates::decoder::Decode;
use yrs::updates::encoder::Encode;
use yrs::{
    Any, IndexedSequence, Observable, Out, ReadTxn, StateVector, Text, TextRef, Transact, Update,
};

pub mod net;
pub mod session;
pub mod wire;

pub const MAX_SHARED_BYTES: usize = 5 * 1024 * 1024;
pub const MAX_UPDATE_BYTES: usize = 8 * 1024 * 1024;
const UNDO_GROUP_MS: u64 = 1000;
const LOCAL: &str = "local";
const REMOTE: &str = "remote";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CollabError {
    NotShared,
    AlreadyShared,
    NotEmpty,
    ReadOnly,
    TooLarge,
    Bad(String),
    Ended(String),
}

impl std::fmt::Display for CollabError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CollabError::NotShared => f.write_str(tr("the note is not shared")),
            CollabError::AlreadyShared => f.write_str(tr("the note is already shared")),
            CollabError::NotEmpty => {
                f.write_str(tr("a shared note can only be joined into an empty note"))
            }
            CollabError::ReadOnly => f.write_str(tr("the note is read-only")),
            CollabError::TooLarge => f.write_str(&fill(
                tr("too large to share (limit {mb} MB)"),
                &[("mb", &(MAX_SHARED_BYTES >> 20).to_string())],
            )),
            CollabError::Bad(e) => {
                f.write_str(&fill(tr("bad data from a peer: {error}"), &[("error", e)]))
            }
            CollabError::Ended(e) => {
                f.write_str(&fill(tr("sharing ended: {reason}"), &[("reason", e)]))
            }
        }
    }
}

type Inbox = Arc<Mutex<Vec<Option<Vec<Edit>>>>>;

pub struct Binding {
    ydoc: yrs::Doc,
    text: TextRef,
    undo: UndoManager<()>,
    outbox: Arc<Mutex<Vec<Vec<u8>>>>,
    inbox: Inbox,
    close_next: bool,
    host: bool,
    clock: Arc<std::sync::atomic::AtomicU64>,
    epoch: std::time::Instant,
}

fn is(txn: &yrs::TransactionMut, origin: &str) -> bool {
    txn.origin()
        .is_some_and(|o| o.as_ref() == origin.as_bytes())
}

fn edits_of(delta: &[Delta]) -> Option<Vec<Edit>> {
    let mut out: Vec<Edit> = Vec::new();
    let mut pos = 0usize;
    let mut push = |range: std::ops::Range<usize>, insert: &str| match out.last_mut() {
        Some(last) if last.range.end == range.start => {
            last.range.end = range.end;
            last.insert.push_str(insert);
        }
        _ => out.push(Edit {
            range,
            insert: insert.to_owned(),
        }),
    };
    for d in delta {
        match d {
            Delta::Retain(n, _) => pos += *n as usize,
            Delta::Deleted(n) => {
                push(pos..pos + *n as usize, "");
                pos += *n as usize;
            }
            Delta::Inserted(Out::Any(Any::String(s)), _) => push(pos..pos, s),
            Delta::Inserted(..) => return None,
        }
    }
    Some(out)
}

impl Binding {
    fn new(seed: &str, host: bool) -> Result<Binding, CollabError> {
        let ydoc = yrs::Doc::new();
        let text = ydoc.get_or_insert_text("note");
        if !seed.is_empty() {
            text.insert(&mut ydoc.transact_mut(), 0, seed);
        }
        let outbox: Arc<Mutex<Vec<Vec<u8>>>> = Arc::default();
        let inbox: Inbox = Arc::default();
        let o = outbox.clone();
        ydoc.observe_update_v1("out", move |txn, e| {
            if !is(txn, REMOTE) && !std::thread::panicking() {
                o.lock().push(e.update.clone());
            }
        })
        .map_err(|e| CollabError::Ended(e.to_string()))?;
        let i = inbox.clone();
        text.observe("in", move |txn, e: &TextEvent| {
            if !is(txn, LOCAL) && !std::thread::panicking() {
                i.lock().push(edits_of(e.delta(txn)));
            }
        });
        let clock: Arc<std::sync::atomic::AtomicU64> = Arc::default();
        let c = clock.clone();
        let mut undo = UndoManager::with_options(yrs::undo::Options {
            capture_timeout_millis: UNDO_GROUP_MS,
            timestamp: Arc::new(move || c.load(std::sync::atomic::Ordering::Relaxed)),
            ..Default::default()
        });
        undo.expand_scope(&ydoc, &text);
        undo.include_origin(LOCAL);
        Ok(Binding {
            ydoc,
            text,
            undo,
            outbox,
            inbox,
            close_next: false,
            host,
            clock,
            epoch: std::time::Instant::now(),
        })
    }

    pub(crate) fn local(&mut self, tx: &Transaction, now: std::time::Instant) {
        let ms = now.saturating_duration_since(self.epoch).as_millis() as u64 + 1;
        self.clock.store(ms, std::sync::atomic::Ordering::Relaxed);
        let typing = tx.origin == Origin::Typing;
        if !typing || self.close_next {
            self.undo.reset();
        }
        self.close_next = !typing
            || tx
                .edits
                .iter()
                .any(|e| e.insert.chars().any(char::is_whitespace));
        let mut t = self.ydoc.transact_mut_with(LOCAL);
        for e in tx.edits.iter().rev() {
            if !e.range.is_empty() {
                self.text
                    .remove_range(&mut t, e.range.start as u32, e.range.len() as u32);
            }
            if !e.insert.is_empty() {
                self.text.insert(&mut t, e.range.start as u32, &e.insert);
            }
        }
    }

    pub(crate) fn close_group(&mut self) {
        self.undo.reset();
    }

    pub(crate) fn len(&self) -> usize {
        self.text.len(&self.ydoc.transact()) as usize
    }

    #[cfg(test)]
    fn string(&self) -> String {
        use yrs::GetString;
        self.text.get_string(&self.ydoc.transact())
    }
}

impl Doc {
    pub fn share(&mut self) -> Result<(), CollabError> {
        if self.collab.is_some() {
            return Err(CollabError::AlreadyShared);
        }
        if self.read_only {
            return Err(CollabError::ReadOnly);
        }
        if self.text.len() > MAX_SHARED_BYTES {
            return Err(CollabError::TooLarge);
        }
        self.collab = Some(Box::new(Binding::new(&self.text, true)?));
        self.collab_ended = None;
        Ok(())
    }

    pub fn join(&mut self) -> Result<(), CollabError> {
        if self.collab.is_some() {
            return Err(CollabError::AlreadyShared);
        }
        if self.read_only {
            return Err(CollabError::ReadOnly);
        }
        if !self.text.is_empty() {
            return Err(CollabError::NotEmpty);
        }
        self.collab = Some(Box::new(Binding::new("", false)?));
        self.collab_ended = None;
        Ok(())
    }

    pub fn unshare(&mut self) {
        self.collab = None;
    }

    pub(crate) fn end_collab(&mut self, why: CollabError) {
        self.collab = None;
        self.collab_ended = Some(why);
    }

    pub fn collab_ended(&self) -> Option<&CollabError> {
        self.collab_ended.as_ref()
    }

    pub fn is_shared(&self) -> bool {
        self.collab.is_some()
    }

    pub fn is_guest(&self) -> bool {
        self.collab.as_ref().is_some_and(|b| !b.host)
    }

    pub fn collab_take_updates(&mut self) -> Vec<Vec<u8>> {
        self.collab
            .as_ref()
            .map(|b| std::mem::take(&mut *b.outbox.lock()))
            .unwrap_or_default()
    }

    pub fn collab_state_vector(&self) -> Result<Vec<u8>, CollabError> {
        let b = self.collab.as_ref().ok_or(CollabError::NotShared)?;
        Ok(b.ydoc.transact().state_vector().encode_v1())
    }

    pub fn collab_diff(&self, sv: &[u8]) -> Result<Vec<u8>, CollabError> {
        let b = self.collab.as_ref().ok_or(CollabError::NotShared)?;
        if sv.len() > MAX_UPDATE_BYTES {
            return Err(CollabError::TooLarge);
        }
        let sv = std::panic::catch_unwind(|| StateVector::decode_v1(sv))
            .map_err(|_| CollabError::Bad("state vector".into()))?
            .map_err(|e| CollabError::Bad(e.to_string()))?;
        Ok(b.ydoc.transact().encode_diff_v1(&sv))
    }

    pub fn collab_sticky(&self, at: usize) -> Option<yrs::StickyIndex> {
        let b = self.collab.as_ref()?;
        b.text.sticky_index(
            &b.ydoc.transact(),
            u32::try_from(at).ok()?,
            yrs::Assoc::After,
        )
    }

    pub fn collab_resolve(&self, pos: &yrs::StickyIndex) -> Option<usize> {
        let b = self.collab.as_ref()?;
        let at = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            pos.get_offset(&b.ydoc.transact()).map(|o| o.index as usize)
        }))
        .ok()??;
        Some(self.text.floor_char_boundary(at))
    }

    pub fn collab_receive(&mut self, update: &[u8]) -> Result<(), CollabError> {
        if self.collab.is_none() {
            return Err(CollabError::NotShared);
        }
        match decode_update(update) {
            Ok(u) => self.collab_apply(u),
            Err(CollabError::TooLarge) => {
                self.end_collab(CollabError::TooLarge);
                Err(CollabError::TooLarge)
            }
            Err(e) => Err(e),
        }
    }

    pub fn collab_apply(&mut self, update: Update) -> Result<(), CollabError> {
        let b = self.collab.as_mut().ok_or(CollabError::NotShared)?;
        let merged = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            b.ydoc
                .transact_mut_with(REMOTE)
                .apply_update(update)
                .map_err(|e| CollabError::Bad(e.to_string()))
        }));
        let Ok(merged) = merged else {
            let e = CollabError::Ended(tr("the CRDT failed on a peer's update").into());
            self.end_collab(e.clone());
            return Err(e);
        };
        self.collab_drain(Origin::Remote(0))?;
        merged
    }

    fn collab_drain(&mut self, origin: Origin) -> Result<Option<Transaction>, CollabError> {
        let Some(b) = self.collab.as_ref() else {
            return Ok(None);
        };
        let batches = std::mem::take(&mut *b.inbox.lock());
        let mut last = None;
        for edits in batches {
            let tx = edits.map(|edits| Transaction {
                edits,
                select: None,
                origin,
            });
            if let Some(tx) = tx.filter(|tx| self.apply_raw(tx).is_ok()) {
                last = Some(tx);
            } else {
                let e = CollabError::Ended(tr("a peer's change does not fit this note").into());
                self.end_collab(e.clone());
                return Err(e);
            }
        }
        if self
            .collab
            .as_ref()
            .is_some_and(|b| b.len() != self.text.len())
        {
            let e = CollabError::Ended(tr("the shared text and the note differ").into());
            self.end_collab(e.clone());
            return Err(e);
        }
        if self.text.len() > MAX_SHARED_BYTES {
            self.end_collab(CollabError::TooLarge);
            return Err(CollabError::TooLarge);
        }
        Ok(last)
    }
}

pub fn decode_update(bytes: &[u8]) -> Result<Update, CollabError> {
    if bytes.len() > MAX_UPDATE_BYTES {
        return Err(CollabError::TooLarge);
    }
    std::panic::catch_unwind(|| Update::decode_v1(bytes))
        .map_err(|_| CollabError::Bad("update".into()))?
        .map_err(|e| CollabError::Bad(e.to_string()))
}

pub(crate) fn step(doc: &mut Doc, redo: bool) -> Option<Applied> {
    let b = doc.collab.as_mut()?;
    let changed = if redo {
        b.undo.redo_blocking()
    } else {
        b.undo.undo_blocking()
    };
    if !changed {
        return None;
    }
    let tx = doc.collab_drain(Origin::Undo).ok()??;
    Some(Applied {
        version: doc.version,
        select: None,
        tx: Some(tx),
    })
}

pub(crate) fn reload(doc: &mut Doc, l: &iron_sheets_core::textio::LoadedText) -> bool {
    let new = &l.text;
    let (p, s) = iron_sheets_md::diff_texts(&doc.text, new);
    let tx = Transaction::one(
        p..doc.text.len() - s,
        &new[p..new.len() - s],
        Origin::Command,
    );
    let ok = !l.lossy && doc.apply(tx).is_ok();
    match doc.collab.as_mut() {
        Some(b) if ok => b.undo.clear_all(),
        _ => doc.end_collab(CollabError::Ended(
            if l.lossy {
                tr("the file on disk is no longer valid text")
            } else {
                tr("the file on disk could not be taken in")
            }
            .into(),
        )),
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::action::{EditAction, perform_at};
    use crate::editor::selection::{Sel, Selections};
    use std::time::{Duration, Instant};

    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self, n: usize) -> usize {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((self.0 >> 33) as usize) % n.max(1)
        }
    }

    fn mirrored(d: &Doc) -> bool {
        d.collab.as_ref().is_some_and(|b| b.string() == d.text)
    }

    fn pair(text: &str) -> (Doc, Doc) {
        let mut a = Doc::scratch(text);
        a.share().expect("share");
        let mut b = Doc::scratch("");
        b.join().expect("join");
        sync(&mut a, &mut b);
        (a, b)
    }

    fn sync(a: &mut Doc, b: &mut Doc) {
        let d = a
            .collab_diff(&b.collab_state_vector().expect("sv"))
            .expect("diff");
        b.collab_receive(&d).expect("b receives");
        let d = b
            .collab_diff(&a.collab_state_vector().expect("sv"))
            .expect("diff");
        a.collab_receive(&d).expect("a receives");
        a.collab_take_updates();
        b.collab_take_updates();
    }

    fn send(from: &mut Doc, to: &mut Doc) {
        for u in from.collab_take_updates() {
            to.collab_receive(&u).expect("receive");
        }
    }

    fn type_at(d: &mut Doc, at: usize, s: &str, now: Instant) {
        perform_at(
            d,
            &Selections::caret(at),
            &EditAction::Insert(s.into()),
            true,
            now,
        )
        .expect("typed");
    }

    #[test]
    fn delta_becomes_sorted_merged_edits() {
        let d = [
            Delta::Retain(2, None),
            Delta::Deleted(3),
            Delta::Inserted(Out::Any(Any::from("é")), None),
            Delta::Retain(1, None),
            Delta::Inserted(Out::Any(Any::from("x")), None),
        ];
        let e = edits_of(&d).expect("plain text");
        assert_eq!(
            e,
            vec![
                Edit {
                    range: 2..5,
                    insert: "é".into()
                },
                Edit {
                    range: 6..6,
                    insert: "x".into()
                }
            ]
        );
        assert!(edits_of(&[Delta::Inserted(Out::Any(Any::Bool(true)), None)]).is_none());
    }

    #[test]
    fn join_gets_the_text_and_edits_flow_both_ways() {
        let (mut a, mut b) = pair("héllo 字 world\n");
        assert_eq!(b.text, a.text);
        assert!(b.is_dirty(), "the joined copy is unsaved until written");
        let now = Instant::now();
        type_at(&mut a, 0, "A", now);
        let end = b.text.len();
        type_at(&mut b, end, "B", now);
        send(&mut a, &mut b);
        send(&mut b, &mut a);
        assert_eq!(a.text, "Ahéllo 字 world\nB");
        assert_eq!(a.text, b.text);
        assert!(mirrored(&a) && mirrored(&b));
        assert_eq!(b.join(), Err(CollabError::AlreadyShared));
        let mut c = Doc::scratch("x");
        assert_eq!(
            c.join(),
            Err(CollabError::NotEmpty),
            "never merged into an existing text"
        );
    }

    #[test]
    fn remote_edits_are_not_in_the_history_and_undo_takes_own_edits_only() {
        let mut d = Doc::scratch("abc");
        d.apply(Transaction::one(0..0, "x", Origin::Remote(1)))
            .expect("apply");
        assert_eq!(d.history.undo_groups(), 0);

        let (mut a, mut b) = pair("middle");
        let t = Instant::now();
        type_at(&mut a, 0, "aaa ", t);
        send(&mut a, &mut b);
        let end = b.text.len();
        type_at(&mut b, end, " bbb", t);
        send(&mut b, &mut a);
        assert_eq!(a.text, "aaa middle bbb");
        assert_eq!(
            a.history.undo_groups(),
            0,
            "a shared note does not use the plain history"
        );
        let r = a.undo().expect("A undoes");
        assert!(r.tx.is_some_and(|tx| tx.origin == Origin::Undo));
        assert_eq!(a.text, "middle bbb", "only A's own text went");
        send(&mut a, &mut b);
        assert_eq!(b.text, "middle bbb");
        assert!(b.undo().is_some());
        assert_eq!(b.text, "middle");
        assert!(
            b.undo().is_none(),
            "B has nothing else to undo: the join is not an own edit"
        );
        send(&mut b, &mut a);
        assert!(a.redo().is_some());
        send(&mut a, &mut b);
        assert_eq!(
            (a.text.as_str(), b.text.as_str()),
            ("aaa middle", "aaa middle")
        );
        assert!(mirrored(&a) && mirrored(&b));
    }

    #[test]
    fn undo_groups_close_on_request() {
        let (mut a, _b) = pair("");
        let t = Instant::now();
        type_at(&mut a, 0, "a", t);
        a.close_history_group();
        type_at(&mut a, 1, "b", t + Duration::from_millis(10));
        a.undo().expect("undo");
        assert_eq!(a.text, "a");
        type_at(&mut a, 1, "bc", t);
        perform_at(
            &mut a,
            &Selections::caret(3),
            &EditAction::Paste("PASTE".into()),
            true,
            t,
        )
        .expect("paste");
        type_at(&mut a, 8, " ", t);
        type_at(&mut a, 9, "d", t);
        for want in ["abcPASTE ", "abcPASTE", "abc", "a"] {
            a.undo().expect("undo");
            assert_eq!(a.text, want);
        }
        type_at(&mut a, 1, "x", t + Duration::from_secs(10));
        type_at(&mut a, 2, "y", t + Duration::from_millis(10_500));
        type_at(&mut a, 3, "z", t + Duration::from_secs(12));
        a.undo().expect("undo");
        assert_eq!(a.text, "axy", "2 s later: a step of its own");
        a.undo().expect("undo");
        assert_eq!(a.text, "a", "0.5 s apart: one step");
    }

    #[test]
    fn own_edits_stay_under_the_cap_and_a_peer_above_it_ends_the_session() {
        let (mut a, _b) = pair(&"a".repeat(MAX_SHARED_BYTES - 2));
        assert_eq!(
            a.apply(Transaction::one(0..0, "xyz", Origin::Paste)).err(),
            Some(crate::editor::transaction::EditError::TooLarge)
        );
        assert!(a.apply(Transaction::one(0..0, "xy", Origin::Paste)).is_ok());
        assert!(a.is_shared());
        let (mut c, _d) = pair("x");
        assert_eq!(
            c.collab_receive(&vec![0; MAX_UPDATE_BYTES + 1]),
            Err(CollabError::TooLarge)
        );
        assert!(
            !c.is_shared() && c.collab_ended() == Some(&CollabError::TooLarge),
            "a dropped update would stall every later one"
        );
    }

    #[test]
    fn selections_of_every_tab_follow_remote_edits() {
        let (mut a, mut b) = pair("alpha beta gamma");
        let mut t1 = crate::tabs::Tab::new(1, a.path.clone());
        let mut t2 = crate::tabs::Tab::new(2, a.path.clone());
        t1.set_sel(Selections::caret(11));
        t2.set_sel(Selections::new(vec![Sel::new(6, 10)], 0));
        t1.sel_version = a.version;
        t2.sel_version = a.version;
        type_at(&mut b, 0, "π ", Instant::now());
        perform_at(
            &mut b,
            &Selections::new(vec![Sel::new(9, 13)], 0),
            &EditAction::Insert("BETA".into()),
            true,
            Instant::now(),
        )
        .expect("replace");
        send(&mut b, &mut a);
        assert_eq!(a.text, "π alpha BETA gamma");
        t1.composition = Some(crate::editor::ime::Composition {
            at: 11,
            text: "か".into(),
            cursor: None,
        });
        t1.follow(&a);
        t2.follow(&a);
        assert_eq!(
            t1.composition.as_ref().map(|c| &a.text[c.at..]),
            Some("gamma"),
            "the preedit stays before gamma"
        );
        assert_eq!(&a.text[t1.sel.primary().head..], "gamma");
        assert_eq!(
            t2.sel.primary().range(),
            9..13,
            "the replaced word stays selected"
        );
    }

    #[test]
    fn a_peers_position_stays_on_its_character_through_edits_on_both_sides() {
        let (mut a, mut b) = pair("alpha gamma");
        let pos = a.collab_sticky(6).expect("pos");
        let end = a.collab_sticky(a.text.len()).expect("end");
        assert_eq!(
            (b.collab_resolve(&pos), b.collab_resolve(&end)),
            (Some(6), Some(11))
        );
        type_at(&mut a, 0, "π ", Instant::now());
        send(&mut a, &mut b);
        type_at(&mut b, 3, "beta ", Instant::now());
        assert_eq!(
            &b.text[b.collab_resolve(&pos).expect("resolved")..],
            "gamma"
        );
        assert_eq!(b.collab_resolve(&end), Some(b.text.len()));
        let n = a.text.len();
        type_at(&mut a, n, "!", Instant::now());
        let unseen = a.collab_sticky(a.text.len() - 1).expect("pos");
        assert_eq!(b.collab_resolve(&unseen), None);
        let (c, _d) = pair("other");
        assert_eq!(b.collab_resolve(&c.collab_sticky(2).expect("pos")), None);
    }

    #[test]
    fn crlf_notes_keep_their_own_line_ending_on_save() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (pa, pb) = (dir.path().join("host.md"), dir.path().join("guest.md"));
        std::fs::write(&pa, "\u{feff}one\r\ntwo\r\n").expect("write");
        std::fs::write(&pb, "").expect("write");
        let mut s = crate::docs::DocStore::default();
        s.open(&pa).expect("open a").share().expect("share");
        s.open(&pb).expect("open b").join().expect("join");
        let (sa, sb) = (
            s.get(&pa).expect("a").collab_state_vector().expect("sv"),
            s.get(&pb).expect("b").collab_state_vector().expect("sv"),
        );
        let d = s.get(&pa).expect("a").collab_diff(&sb).expect("diff");
        s.get_mut(&pb)
            .expect("b")
            .collab_receive(&d)
            .expect("receive");
        let d = s.get(&pb).expect("b").collab_diff(&sa).expect("diff");
        s.get_mut(&pa)
            .expect("a")
            .collab_receive(&d)
            .expect("receive");
        assert_eq!(
            s.get(&pb).expect("b").text,
            "one\ntwo\n",
            "the shared text is LF without BOM"
        );
        let b = s.get_mut(&pb).expect("b");
        b.collab_take_updates();
        b.apply_edit(4..4, "1.5\n").then_some(()).expect("edit");
        for u in b.collab_take_updates() {
            s.get_mut(&pa)
                .expect("a")
                .collab_receive(&u)
                .expect("receive");
        }
        s.save(&pa).expect("save a");
        s.save(&pb).expect("save b");
        assert_eq!(
            std::fs::read_to_string(&pa).expect("read"),
            "\u{feff}one\r\n1.5\r\ntwo\r\n"
        );
        assert_eq!(
            std::fs::read_to_string(&pb).expect("read"),
            "one\n1.5\ntwo\n"
        );
        std::fs::write(&pa, "one\r\n1.5\r\ntwo\r\nthree\r\n").expect("write");
        s.reload(&pa).expect("reload");
        assert!(s.get(&pa).expect("a").is_shared());
        for u in s.get_mut(&pa).expect("a").collab_take_updates() {
            s.get_mut(&pb)
                .expect("b")
                .collab_receive(&u)
                .expect("receive");
        }
        assert_eq!(s.get(&pb).expect("b").text, "one\n1.5\ntwo\nthree\n");
        assert!(
            s.get_mut(&pa).expect("a").undo().is_none(),
            "a reload is not undoable"
        );
        std::fs::write(&pa, b"one\xff\n").expect("write");
        s.reload(&pa).expect("reload");
        let a = s.get(&pa).expect("a");
        assert!(a.read_only && !a.is_shared());
    }

    #[test]
    fn hostile_bytes_never_panic_and_keep_the_note() {
        let (mut a, _b) = pair("keep me");
        let mut r = Lcg(7);
        for n in 0..300 {
            let bytes: Vec<u8> = (0..r.next(64)).map(|_| r.next(256) as u8).collect();
            let _ = a.collab_receive(&bytes);
            let _ = a.collab_diff(&bytes);
            if !a.is_shared() {
                a.share().expect("share again");
            }
            assert_eq!(a.text, "keep me", "case {n}");
        }
        let (mut a, mut b) = pair("x");
        type_at(&mut b, 1, "yz", Instant::now());
        let u = b.collab_take_updates().concat();
        for cut in 0..u.len() {
            let _ = a.collab_receive(&u[..cut]);
        }
        assert_eq!(a.text, "x");
        assert!(mirrored(&a));
        let mut big = Doc::scratch(&"a".repeat(MAX_SHARED_BYTES + 1));
        assert_eq!(big.share(), Err(CollabError::TooLarge));
    }

    #[test]
    fn peers_converge_under_random_interleavings() {
        const BITS: [&str; 12] = [
            "a", "word ", " ", "\n", "é", "字", "🦀", "\r\n", "ab\ncd", "ß", "\t", "x",
        ];
        for seed in 0..40u64 {
            let mut r = Lcg(seed + 1);
            let n = 2 + r.next(3);
            let mut peers = vec![Doc::scratch("start 🦀 text\n")];
            peers[0].share().expect("share");
            for _ in 1..n {
                let mut d = Doc::scratch("");
                d.join().expect("join");
                let u = peers[0]
                    .collab_diff(&d.collab_state_vector().expect("sv"))
                    .expect("diff");
                d.collab_receive(&u).expect("receive");
                peers.push(d);
            }
            let mut wire: Vec<(usize, Vec<u8>)> = Vec::new();
            let mut t = Instant::now();
            for step in 0..150 {
                let p = r.next(n);
                let d = &mut peers[p];
                let a = d.text.floor_char_boundary(r.next(d.text.len() + 1));
                let b = d.text.floor_char_boundary(a + r.next(6));
                let ins: String = (0..r.next(3))
                    .map(|_| BITS[r.next(BITS.len())])
                    .collect::<String>()
                    .replace("\r\n", "\n");
                t += Duration::from_millis(r.next(1500) as u64);
                match r.next(10) {
                    0 => {
                        d.undo();
                    }
                    1 => {
                        d.redo();
                    }
                    _ => {
                        perform_at(
                            d,
                            &Selections::new(vec![Sel::new(a, b)], 0),
                            &EditAction::Insert(ins),
                            true,
                            t,
                        )
                        .expect("edit");
                    }
                }
                assert!(mirrored(d), "seed {seed} step {step}: own edit mirrored");
                for u in d.collab_take_updates() {
                    for to in (0..n).filter(|&to| to != p) {
                        match r.next(10) {
                            0 => {}
                            1 => wire.extend([(to, u.clone()), (to, u.clone())]),
                            _ => wire.push((to, u.clone())),
                        }
                    }
                }
                for _ in 0..r.next(wire.len() + 1) {
                    let (to, u) = wire.swap_remove(r.next(wire.len()));
                    peers[to].collab_receive(&u).expect("receive");
                    assert!(
                        mirrored(&peers[to]),
                        "seed {seed} step {step}: remote edit applied"
                    );
                }
            }
            for (to, u) in wire.drain(..) {
                peers[to].collab_receive(&u).expect("receive");
            }
            for i in 1..n {
                let (h, rest) = peers.split_at_mut(i);
                sync(&mut h[0], &mut rest[0]);
            }
            for i in 1..n {
                let (h, rest) = peers.split_at_mut(i);
                sync(&mut h[0], &mut rest[0]);
            }
            for d in &peers {
                assert_eq!(d.text, peers[0].text, "seed {seed}: converged");
                assert!(mirrored(d) && !d.text.contains('\r'), "seed {seed}");
            }
        }
    }
}
