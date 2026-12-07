#![cfg(feature = "collab")]
use iron_sheets_app_core::docs::{Doc, DocStore};
use iron_sheets_app_core::editor::action::{EditAction, perform_at};
use iron_sheets_app_core::editor::selection::Selections;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::{Duration, Instant};

static LIVE: AtomicIsize = AtomicIsize::new(0);
struct Counting;
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        LIVE.fetch_add(l.size() as isize, Ordering::Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size() as isize, Ordering::Relaxed);
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static A: Counting = Counting;

fn live() -> isize {
    LIVE.load(Ordering::Relaxed)
}

fn boundary(t: &str, mut i: usize) -> usize {
    i = i.min(t.len());
    while !t.is_char_boundary(i) {
        i -= 1;
    }
    i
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

fn store(dir: &std::path::Path, name: &str, text: &str) -> (DocStore, std::path::PathBuf) {
    let p = dir.join(name);
    std::fs::write(&p, text).expect("write");
    let mut s = DocStore::default();
    s.open(&p).expect("open");
    (s, p)
}

fn per_key(d: &mut Doc, n: usize) -> Duration {
    let t = Instant::now();
    let at = boundary(&d.text, d.text.len() / 2);
    for i in 0..n {
        type_at(d, at + i, "x", t + Duration::from_millis(i as u64 * 300));
        d.collab_take_updates();
    }
    t.elapsed() / n as u32
}

#[test]
#[ignore]
fn collab_perf() {
    let dir = tempfile::tempdir().expect("tempdir");
    let line = "Some words of a note, with é and 字 in it, and a [[link]].\n";
    for size in [
        100 * 1024,
        iron_sheets_app_core::collab::MAX_SHARED_BYTES - 64 * 1024,
    ] {
        let text = line.repeat(size / line.len() + 1);
        let (mut sp, pp) = store(dir.path(), "plain.md", &text);
        let base = per_key(sp.get_mut(&pp).expect("plain"), 2000);
        let (mut sa, pa) = store(dir.path(), "a.md", &text);
        let a = sa.get_mut(&pa).expect("a");
        let before = live();
        let t = Instant::now();
        a.share().expect("share");
        let bind = t.elapsed();
        let mem = live() - before;
        let shared = per_key(a, 2000);
        let mut r = 3u64;
        for i in 0..2000 {
            r = r
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let at = boundary(&a.text, (r >> 33) as usize % a.text.len());
            type_at(a, at, "z", Instant::now() + Duration::from_secs(i * 2));
        }
        a.collab_take_updates();
        let mem_edited = live() - before;
        let (mut sb, pb) = store(dir.path(), "b.md", "");
        let b = sb.get_mut(&pb).expect("b");
        b.join().expect("join");
        let t = Instant::now();
        let u = a
            .collab_diff(&b.collab_state_vector().expect("sv"))
            .expect("diff");
        b.collab_receive(&u).expect("receive");
        let join = t.elapsed();
        let at = boundary(&b.text, b.text.len() / 3);
        let mut remote = Duration::ZERO;
        for i in 0..500 {
            type_at(
                a,
                at + i,
                "y",
                Instant::now() + Duration::from_secs(i as u64 * 2),
            );
            let t = Instant::now();
            for u in a.collab_take_updates() {
                b.collab_receive(&u).expect("receive");
            }
            remote += t.elapsed();
        }
        let t = Instant::now();
        let pos: Vec<_> = (0..100)
            .map(|i| a.collab_sticky(a.text.len() - i).expect("pos"))
            .collect();
        let sticky = t.elapsed() / 100;
        let t = Instant::now();
        assert!(pos.iter().all(|p| b.collab_resolve(p).is_some()));
        let resolve = t.elapsed() / 100;
        println!(
            "presence {} KB after 2500 scattered edits: sticky position {sticky:?}, resolve {resolve:?}",
            text.len() / 1024
        );
        println!(
            "collab {} KB: bind {bind:?} (+{} KB = {:.2}x text; {:.2}x after 4000 edits), keystroke plain {base:?} / shared {shared:?} (overhead {:?}), join (diff + apply) {join:?} ({} KB update), remote 1-char edit applied {:?}",
            text.len() / 1024,
            mem / 1024,
            mem as f64 / text.len() as f64,
            mem_edited as f64 / text.len() as f64,
            shared.saturating_sub(base),
            u.len() / 1024,
            remote / 500
        );
        assert_eq!(a.text, b.text);
        let mut relay = Duration::ZERO;
        for i in 0..500 {
            type_at(
                a,
                at + i,
                "w",
                Instant::now() + Duration::from_secs(i as u64 * 2),
            );
            for u in a.collab_take_updates() {
                let d = iron_sheets_app_core::collab::decode_update(&u).expect("decode");
                let t = Instant::now();
                std::hint::black_box(yrs::updates::encoder::Encode::encode_v1(&d));
                relay += t.elapsed();
            }
        }
        println!(
            "hub relay {} KB: re-encoding a guest's 1-char update {:?}",
            text.len() / 1024,
            relay / 500
        );
    }
}
