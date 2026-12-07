use super::*;
use crate::collab::net::{Events, Iroh, Link, Memory, NetEvent, Transport};
use crate::editor::action::{EditAction, perform};
use crate::editor::selection::Selections;
use crate::test_support::state_with;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

struct Counting(AtomicUsize);
impl crate::platform::Waker for Counting {
    fn wake(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

fn run<U>(st: &mut AppState<U>, op: Op) {
    assert!(execute(st, Command::Collab(op)).is_none());
}

fn pump(
    a: &mut AppState,
    b: &mut AppState,
    secs: u64,
    done: impl Fn(&AppState, &AppState) -> bool,
) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        poll(a);
        poll(b);
        if done(a, b) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    false
}

fn text(st: &AppState, p: &std::path::Path) -> String {
    st.docs.get(p).map(|d| d.text.clone()).unwrap_or_default()
}

fn conn(st: &AppState) -> Conn {
    st.collab.sessions[0].conn.clone()
}

fn type_in(st: &mut AppState, p: &std::path::Path, at: usize, s: &str) {
    let d = st.docs.get_mut(p).expect("doc");
    perform(
        d,
        &Selections::caret(at),
        &EditAction::Insert(s.into()),
        true,
    )
    .expect("typed");
}

fn host_and_guest(
    net: Arc<dyn Transport>,
) -> (
    (tempfile::TempDir, AppState),
    (tempfile::TempDir, AppState),
    PathBuf,
    String,
) {
    let (hd, mut h) = state_with(&[("Plan.md", "# Plan\nfirst line\n")]);
    let (gd, mut g) = state_with(&[]);
    h.collab.transport = Some(net.clone());
    g.collab.transport = Some(net);
    crate::test_support::activate_tab(&mut h, "Plan.md");
    let p = h.vault_path("Plan.md");
    h.docs.open(&p).expect("open");
    run(&mut h, Op::Share);
    assert!(
        pump(&mut h, &mut g, 20, |h, _| conn(h) == Conn::Waiting),
        "host listening"
    );
    let ticket = h.collab.sessions[0].ticket.clone().expect("ticket");
    ((hd, h), (gd, g), p, ticket)
}

#[test]
fn share_join_edit_both_ways_reconnect_and_leave() {
    let ((_hd, mut h), (_gd, mut g), hp, ticket) = host_and_guest(Arc::new(Memory::default()));
    run(&mut g, Op::Join(ticket.clone()));
    assert_eq!(g.collab.join_error, None);
    let gp = g.collab.sessions[0].path.clone();
    assert_eq!(
        gp,
        g.dirs.config.join("shared").join("Plan.md"),
        "a new file in the shared folder"
    );
    assert!(
        matches!(g.commands.last(), Some(Command::OpenPath { path, .. }) if *path == gp),
        "opened in a tab"
    );
    assert!(pump(&mut h, &mut g, 10, |h, g| conn(h) == Conn::Connected
        && conn(g) == Conn::Connected
        && text(g, &gp) == text(h, &hp)));
    assert_eq!(text(&g, &gp), "# Plan\nfirst line\n");

    type_in(&mut h, &hp, 0, "H");
    let end = text(&g, &gp).len();
    type_in(&mut g, &gp, end, "guest\n");
    assert!(pump(&mut h, &mut g, 10, |h, g| text(h, &hp)
        == "H# Plan\nfirst line\nguest\n"
        && text(g, &gp) == text(h, &hp)));

    std::fs::write(&gp, "someone else").expect("write");
    assert!(!g.docs.changed_on_disk(&gp));

    let id = g.collab.sessions[0].id;
    run(&mut g, Op::Retry(id));
    type_in(&mut g, &gp, 0, "offline ");
    assert!(pump(&mut h, &mut g, 10, |h, g| conn(g) == Conn::Connected
        && text(h, &hp).starts_with("offline H")
        && text(g, &gp) == text(h, &hp)));

    let hid = h.collab.sessions[0].id;
    run(&mut h, Op::Retry(hid));
    assert!(pump(&mut h, &mut g, 10, |h, g| matches!(
        conn(g),
        Conn::PeerLeft(_)
    ) && h.collab.sessions[0]
        .ticket
        .as_deref()
        == Some(ticket.as_str())));
    run(&mut g, Op::Retry(id));
    assert!(pump(&mut h, &mut g, 10, |h, g| conn(g) == Conn::Connected
        && conn(h) == Conn::Connected));

    let (_g2d, mut g2) = state_with(&[]);
    g2.collab.transport = h.collab.transport.clone();
    run(&mut g2, Op::Join(ticket.clone()));
    assert!(pump(&mut h, &mut g2, 10, |_, g2| conn(g2) == Conn::Connected));
    assert!(
        !pump(&mut h, &mut g, 1, |_, g| conn(g) != Conn::Connected),
        "a second guest does not push the first one out"
    );
    drop(g2);

    let hid = h.collab.sessions[0].id;
    run(&mut h, Op::Stop(hid));
    assert!(!h.docs.get(&hp).expect("doc").is_shared() && h.collab.sessions.is_empty());
    assert!(pump(&mut h, &mut g, 10, |_, g| matches!(
        conn(g),
        Conn::PeerLeft(_)
    )));
    run(&mut g, Op::Retry(id));
    assert!(pump(&mut h, &mut g, 10, |_, g| matches!(
        conn(g),
        Conn::Failed(_)
    )));
    assert!(text(&g, &gp).starts_with("offline H"));
}

fn remote(st: &AppState) -> Option<(String, Option<(usize, usize)>)> {
    st.collab.sessions[0]
        .peers
        .first()
        .map(|r| (r.name.clone(), r.sel))
}

fn put_caret(st: &mut AppState, p: &std::path::Path, at: usize) {
    let v = st.docs.get(p).expect("doc").version;
    let t = st.tabs.active_tab_mut().expect("tab");
    t.set_sel(Selections::caret(at));
    t.sel_version = v;
}

#[test]
fn presence_shows_the_peers_caret_and_follows_edits() {
    let ((_hd, mut h), (_gd, mut g), hp, ticket) = host_and_guest(Arc::new(Memory::default()));
    h.config.collab_name = "Host\u{7}".into();
    put_caret(&mut h, &hp, 7);
    run(&mut g, Op::Join(ticket));
    assert!(
        matches!(&g.commands[..], [.., Command::AddRoot(d), Command::OpenPath { .. }] if *d == g.dirs.config.join("shared")),
        "Shared with me"
    );
    let gp = g.collab.sessions[0].path.clone();
    assert!(
        pump(&mut h, &mut g, 10, |_, g| remote(g)
            == Some(("Host".into(), Some((7, 7))))),
        "{:?}",
        remote(&g)
    );
    assert!(
        pump(&mut h, &mut g, 10, |h, _| remote(h).is_some()),
        "the guest's presence too (no tab yet: no selection)"
    );
    assert_eq!(
        remote(&h),
        Some(("Guest".into(), None)),
        "no name set: Guest, never the OS user name"
    );
    assert_ne!(h.collab.me, g.collab.me);
    let before = g.collab.sessions[0].peers.first().map(|r| r.version);
    let sent = h.collab.sessions[0].sent.as_ref().map(|s| s.at);
    type_in(&mut g, &gp, 0, "ZZ");
    poll(&mut g);
    assert_eq!(remote(&g).and_then(|r| r.1), Some((9, 9)));
    assert_ne!(
        g.collab.sessions[0].peers.first().map(|r| r.version),
        before
    );
    assert!(pump(&mut h, &mut g, 10, |h, g| text(h, &hp) == text(g, &gp)));
    assert!(
        !pump(&mut h, &mut g, 1, |h, _| h.collab.sessions[0]
            .sent
            .as_ref()
            .map(|s| s.at)
            != sent),
        "no presence for a peer's edit"
    );
    h.config.collab_name = "Hostess".into();
    assert!(pump(&mut h, &mut g, 10, |_, g| remote(g)
        .is_some_and(|r| r.0 == "Hostess")));
    put_caret(&mut h, &hp, 9);
    h.tabs
        .active_tab_mut()
        .expect("tab")
        .set_sel(Selections::new(
            vec![crate::editor::selection::Sel::new(9, 14)],
            0,
        ));
    assert!(pump(&mut h, &mut g, 10, |_, g| remote(g).and_then(|r| r.1)
        == Some((9, 14))));
    let hid = h.collab.sessions[0].id;
    run(&mut h, Op::Stop(hid));
    assert!(pump(&mut h, &mut g, 10, |_, g| matches!(
        conn(g),
        Conn::PeerLeft(_)
    )));
    assert_eq!(remote(&g), None);
}

#[test]
fn presence_is_taken_from_the_sessions_peer_only_and_coalesced() {
    let net = Memory::default();
    let ((_hd, mut h), (_gd, mut g), _hp, ticket) = host_and_guest(Arc::new(net.clone()));
    let t = Ticket::parse(&ticket).expect("ticket");
    let presence = |name: &str| {
        Frame::Presence(wire::Presence {
            id: 7,
            name: name.into(),
            sel: None,
        })
    };
    let (x, _xrx) = raw_peer(&net, &t.addr);
    x.send(0, &presence("stranger"));
    assert!(!pump(&mut h, &mut g, 1, |h, _| remote(h).is_some()));
    let (a, _arx) = raw_peer(&net, &t.addr);
    a.send(
        0,
        &Frame::Hello {
            version: wire::VERSION,
            note: t.note,
            token: t.token,
        },
    );
    a.send(0, &presence("1"));
    assert!(pump(&mut h, &mut g, 5, |h, _| remote(h)
        .is_some_and(|r| r.0 == "1")));
    h.collab.sessions[0].taken = Some(Instant::now() + Duration::from_secs(3600));
    a.send(0, &presence("2"));
    a.send(0, &presence("3"));
    assert!(pump(&mut h, &mut g, 5, |h, _| h.collab.sessions[0]
        .inbox
        .iter()
        .any(|p| p.name == "3")));
    assert!(poll(&mut h).is_some_and(|d| d > Duration::ZERO));
    assert_eq!(remote(&h).map(|r| r.0).as_deref(), Some("1"));
    h.collab.sessions[0].taken = None;
    poll(&mut h);
    assert_eq!(remote(&h).map(|r| r.0).as_deref(), Some("3"));
    a.send(
        0,
        &Frame::Presence(wire::Presence {
            id: 99,
            name: "spoof".into(),
            sel: None,
        }),
    );
    assert!(
        !pump(&mut h, &mut g, 1, |h, _| h.collab.sessions[0]
            .peers
            .iter()
            .any(|p| p.id == 99)),
        "one presence id per connection"
    );
    let (b, _brx) = raw_peer(&net, &t.addr);
    b.send(
        0,
        &Frame::Hello {
            version: wire::VERSION,
            note: t.note,
            token: t.token,
        },
    );
    assert!(
        !pump(&mut h, &mut g, 1, |h, _| remote(h).is_none()),
        "a second guest keeps the first one's presence"
    );
    drop(a);
    assert!(
        pump(&mut h, &mut g, 5, |h, _| remote(h).is_none()),
        "forgotten with its connection"
    );
    b.send(
        0,
        &Frame::Presence(wire::Presence {
            id: 8,
            name: "new".into(),
            sel: None,
        }),
    );
    assert!(pump(&mut h, &mut g, 5, |h, _| remote(h)
        .is_some_and(|r| r.0 == "new")));
}

#[test]
fn bad_tickets_and_wrong_tokens_are_refused_with_a_reason() {
    let ((_hd, mut h), (_gd, mut g), _hp, ticket) = host_and_guest(Arc::new(Memory::default()));
    run(&mut g, Op::Join("not a ticket".into()));
    assert!(
        g.collab
            .join_error
            .as_deref()
            .is_some_and(|e| e.contains("not an iron sheets"))
    );
    assert!(g.collab.sessions.is_empty());
    let mut t = Ticket::parse(&ticket).expect("ticket");
    t.token[0] ^= 1;
    run(&mut g, Op::Join(t.encode()));
    assert!(pump(
        &mut h,
        &mut g,
        10,
        |_, g| matches!(conn(g), Conn::Failed(ref w) if w.contains("refused"))
    ));
    assert_eq!(
        conn(&h),
        Conn::Waiting,
        "the host keeps waiting for the right guest"
    );
}

#[test]
fn a_closed_note_ends_its_session_with_a_reason() {
    let ((_hd, mut h), (_gd, mut g), hp, _ticket) = host_and_guest(Arc::new(Memory::default()));
    h.docs.remove(&hp);
    assert!(pump(
        &mut h,
        &mut g,
        5,
        |h, _| matches!(conn(h), Conn::Failed(ref w) if w.contains("closed"))
    ));
    assert!(
        h.notice.as_ref().is_some_and(|n| n.text.contains("closed")),
        "a toast with Retry"
    );
}

#[test]
fn iroh_on_loopback_syncs_and_is_quiet_when_idle() {
    let net: Arc<dyn Transport> = Arc::new(Iroh::new(true).expect("runtime"));
    let (hw, gw) = (
        Arc::new(Counting(AtomicUsize::new(0))),
        Arc::new(Counting(AtomicUsize::new(0))),
    );
    let (hd, mut h) = state_with(&[("Plan.md", "loopback ü\n")]);
    let (_gd, mut g) = state_with(&[]);
    (h.waker, g.waker) = (hw.clone(), gw.clone());
    h.collab.transport = Some(net.clone());
    g.collab.transport = Some(net);
    crate::test_support::activate_tab(&mut h, "Plan.md");
    let hp = h.vault_path("Plan.md");
    h.docs.open(&hp).expect("open");
    let t0 = Instant::now();
    run(&mut h, Op::Share);
    assert!(
        pump(&mut h, &mut g, 20, |h, _| conn(h) == Conn::Waiting),
        "listening: {:?}",
        conn(&h)
    );
    let listen = t0.elapsed();
    let ticket = h.collab.sessions[0].ticket.clone().expect("ticket");
    let t0 = Instant::now();
    run(&mut g, Op::Join(ticket));
    let gp = g.collab.sessions[0].path.clone();
    assert!(
        pump(&mut h, &mut g, 20, |h, g| conn(g) == Conn::Connected
            && text(g, &gp) == text(h, &hp)),
        "joined: {:?}",
        conn(&g)
    );
    let join = t0.elapsed();
    let t0 = Instant::now();
    type_in(&mut g, &gp, 0, "x");
    assert!(pump(&mut h, &mut g, 10, |h, _| text(h, &hp) == "xloopback ü\n"));
    let edit = t0.elapsed();
    std::thread::sleep(Duration::from_millis(300));
    poll(&mut h);
    poll(&mut g);
    let (w0, v0) = (hw.0.load(Ordering::Relaxed), gw.0.load(Ordering::Relaxed));
    std::thread::sleep(Duration::from_secs(3));
    let idle = (
        hw.0.load(Ordering::Relaxed) - w0,
        gw.0.load(Ordering::Relaxed) - v0,
    );
    println!(
        "iroh loopback: listen {listen:?}, join until synced {join:?}, one edit to the host {edit:?}, wake-ups in 3 s idle {idle:?}"
    );
    assert_eq!(idle, (0, 0), "no repaint while connected and idle");
    drop(hd);
}

fn raw_peer(net: &Memory, addr: &[u8]) -> (Box<dyn Link>, crossbeam_channel::Receiver<NetEvent>) {
    let (tx, rx) = crossbeam_channel::unbounded();
    let link = net.dial(
        addr,
        Events {
            tx,
            waker: Arc::new(crate::test_support::NoopWaker),
        },
    );
    (link, rx)
}

#[test]
fn only_ticket_holders_reach_the_session_and_a_state_vector_is_answered_once() {
    let net = Memory::default();
    let ((_hd, mut h), (_gd, mut g), _hp, ticket) = host_and_guest(Arc::new(net.clone()));
    let t = Ticket::parse(&ticket).expect("ticket");
    let refused = |rx: &crossbeam_channel::Receiver<NetEvent>| {
        rx.try_iter().find_map(|e| match e {
            NetEvent::Frame(_, Incoming::Refused(w)) => Some(w),
            _ => None,
        })
    };

    let (a, arx) = raw_peer(&net, &t.addr);
    a.send(0, &Frame::Sv(vec![0]));
    let (b, brx) = raw_peer(&net, &t.addr);
    b.send(
        0,
        &Frame::Hello {
            version: wire::VERSION,
            note: t.note,
            token: [0; 16],
        },
    );
    assert!(
        !pump(&mut h, &mut g, 1, |h, _| conn(h) != Conn::Waiting),
        "still waiting"
    );
    assert_eq!(refused(&arx).as_deref(), Some("expected a hello"));
    assert!(refused(&brx).is_some_and(|w| w.contains("not for this note")));

    let (c, crx) = raw_peer(&net, &t.addr);
    c.send(
        0,
        &Frame::Hello {
            version: wire::VERSION,
            note: t.note,
            token: t.token,
        },
    );
    for _ in 0..3 {
        c.send(0, &Frame::Sv(vec![0]));
    }
    assert!(pump(&mut h, &mut g, 5, |h, _| conn(h) == Conn::Connected));
    assert!(!pump(&mut h, &mut g, 1, |_, _| false));
    let updates = crx
        .try_iter()
        .filter(|e| matches!(e, NetEvent::Frame(_, Incoming::Update(_))))
        .count();
    assert_eq!(updates, 1);
}

fn pump_all(sts: &mut [&mut AppState], secs: u64, done: impl Fn(&[&mut AppState]) -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        for s in sts.iter_mut() {
            poll(s);
        }
        if done(sts) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    false
}

fn joined(net: &Arc<dyn Transport>, ticket: &str, name: &str) -> (tempfile::TempDir, AppState) {
    let (d, mut g) = state_with(&[]);
    g.collab.transport = Some(net.clone());
    g.config.collab_name = name.into();
    run(&mut g, Op::Join(ticket.into()));
    assert_eq!(g.collab.join_error, None);
    (d, g)
}

fn own(st: &AppState) -> String {
    text(st, &st.collab.sessions[0].path)
}

fn names(st: &AppState) -> Vec<String> {
    let mut n: Vec<String> = st.collab.sessions[0]
        .peers
        .iter()
        .map(|p| p.name.clone())
        .collect();
    n.sort();
    n
}

#[test]
fn guests_converge_through_the_host_and_one_leaving_spares_the_others() {
    let net: Arc<dyn Transport> = Arc::new(Memory::default());
    let ((_hd, mut h), (_gd, _unused), hp, ticket) = host_and_guest(net.clone());
    h.config.collab_name = "Host".into();
    let (_ad, mut a) = joined(&net, &ticket, "Ann");
    let (_bd, mut b) = joined(&net, &ticket, "Ben");
    let all_equal = |s: &[&mut AppState]| s.iter().all(|x| own(x) == own(s[0]));
    assert!(pump_all(&mut [&mut h, &mut a, &mut b], 10, |s| s
        .iter()
        .all(|x| conn(x) == Conn::Connected)
        && all_equal(s)));

    let ap = a.collab.sessions[0].path.clone();
    let bp = b.collab.sessions[0].path.clone();
    type_in(&mut a, &ap, 0, "A");
    let end = text(&b, &bp).len();
    type_in(&mut b, &bp, end, "B");
    type_in(&mut h, &hp, 1, "H");
    assert!(
        pump_all(&mut [&mut h, &mut a, &mut b], 10, |s| all_equal(s)
            && ["A", "B", "H"].iter().all(|c| own(s[0]).contains(c))),
        "{:?} {:?} {:?}",
        own(&h),
        own(&a),
        own(&b)
    );
    assert!(
        pump_all(&mut [&mut h, &mut a, &mut b], 10, |s| names(s[0])
            == ["Ann", "Ben"]
            && names(s[1]) == ["Ben", "Host"]
            && names(s[2]) == ["Ann", "Host"]),
        "everyone sees everyone: {:?} {:?} {:?}",
        names(&h),
        names(&a),
        names(&b)
    );

    let dir = b.dirs.config.join("shared");
    assert!(
        matches!(&b.commands[..], [.., Command::AddRoot(d), _] if *d == dir),
        "the shared folder was added by this join"
    );
    b.workspace.add_root(&dir);
    for _ in 0..2 {
        b.tabs
            .push_tab(bp.clone(), iron_sheets_core::config::ViewMode::Source, true);
    }
    b.commands.clear();
    type_in(&mut b, &bp, 0, "bye ");
    poll(&mut b);
    let bid = b.collab.sessions[0].id;
    run(&mut b, Op::Stop(bid));
    assert!(
        !bp.exists() && !dir.exists(),
        "the copy and the empty folder are gone"
    );
    assert!(b.docs.get(&bp).is_none());
    let i = b
        .workspace
        .roots
        .iter()
        .position(|r| *r == dir)
        .expect("root");
    assert!(
        matches!(&b.commands[..], [Command::CloseTabByPath { path, discard: true }, Command::CloseTabByPath { .. }, Command::RemoveRoot(j)] if *path == bp && *j == i),
        "{:?}",
        b.commands
    );
    drop(b);

    assert!(
        pump_all(&mut [&mut h, &mut a], 10, |s| names(s[0]) == ["Ann"]
            && names(s[1]) == ["Host"]),
        "the leaver's presence is gone: {:?} {:?}",
        names(&h),
        names(&a)
    );
    assert_eq!(conn(&a), Conn::Connected);
    assert!(
        pump_all(&mut [&mut h, &mut a], 10, |s| own(s[1]).starts_with("bye ")
            && all_equal(s)),
        "the leaver's last edit was relayed: {:?}",
        own(&a)
    );
    type_in(&mut a, &ap, 0, "still ");
    assert!(pump_all(&mut [&mut h, &mut a], 10, |s| own(s[0])
        .starts_with("still ")
        && all_equal(s)));

    let (_cd, mut c) = joined(&net, &ticket, "Cid");
    assert!(
        pump_all(&mut [&mut h, &mut a, &mut c], 10, |s| conn(s[2])
            == Conn::Connected
            && all_equal(s)
            && names(s[2]) == ["Ann", "Host"]),
        "a late guest gets the whole note and who is there: {:?} {:?}",
        own(&c),
        names(&c)
    );
}

#[test]
fn leaving_keeps_files_the_user_put_in_the_shared_folder() {
    let ((_hd, mut h), (_gd, mut g), _hp, ticket) = host_and_guest(Arc::new(Memory::default()));
    run(&mut g, Op::Join(ticket));
    let gp = g.collab.sessions[0].path.clone();
    let dir = gp.parent().expect("dir").to_path_buf();
    let mine = dir.join("mine.md");
    std::fs::write(&mine, "keep").expect("write");
    assert!(pump(&mut h, &mut g, 10, |_, g| conn(g) == Conn::Connected));
    let id = g.collab.sessions[0].id;
    run(&mut g, Op::Stop(id));
    assert!(!gp.exists() && mine.exists());
    assert!(
        !g.commands
            .iter()
            .any(|c| matches!(c, Command::RemoveRoot(_)))
    );
    assert!(
        pump(&mut h, &mut g, 10, |h, _| conn(h) == Conn::Waiting),
        "the host sees the guest go"
    );
    assert!(h.collab.sessions[0].peers.is_empty());
}
