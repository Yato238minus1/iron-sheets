use super::*;
use crate::collab::net::{Events, Iroh, Link, Memory, NetEvent, Transport};
use crate::editor::action::{EditAction, perform};
use crate::editor::selection::Selections;
use crate::test_support::state_with;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

mod files;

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
fn a_join_link_only_asks_and_never_reuses_another_tickets_password() {
    let ((_hd, mut h), (_gd, mut g), _hp, ticket) = host_and_guest(Arc::new(Memory::default()));
    g.collab.join_text = "iron-sheets-share-3-other".into();
    g.collab.join_password = "stale-password".into();
    run(&mut g, Op::JoinLink(ticket.clone()));
    assert!(
        g.collab.sessions.is_empty(),
        "a link does not join by itself"
    );
    assert_eq!(g.collab.join_text, ticket);
    assert!(g.collab.join_confirm && g.collab.join_password.is_empty());
    g.collab.join_password = "typed".into();
    run(&mut g, Op::JoinLink(ticket.clone()));
    assert_eq!(g.collab.join_password, "typed", "the same ticket keeps it");
    g.collab.join_password.clear();
    run(&mut g, Op::Join(ticket));
    assert!(pump(&mut h, &mut g, 10, |h, g| conn(h) == Conn::Connected
        && conn(g) == Conn::Connected));
}

#[test]
fn share_join_edit_both_ways_reconnect_and_leave() {
    let ((_hd, mut h), (_gd, mut g), hp, ticket) = host_and_guest(Arc::new(Memory::default()));
    run(&mut g, Op::Join(ticket.clone()));
    assert_eq!(g.collab.join_error, None);
    let gp = g.collab.sessions[0].path.clone();
    assert_eq!(
        gp,
        g.dirs.config.join("shared").join("Plan").join("Plan.md"),
        "a new file in a folder named after the share"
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
    assert!(
        pump(&mut h, &mut g, 10, |_, g| conn(g) == Conn::Ended),
        "told that the host stopped, not that it left: {:?}",
        conn(&g)
    );
    assert_eq!(g.collab.ask_end, [id], "asked what to do with the copy");
    assert!(!g.docs.get(&gp).expect("doc").is_shared());
    assert!(text(&g, &gp).starts_with("offline H") && gp.exists());
}

#[test]
fn switching_collaboration_off_ends_own_shares_and_keeps_every_text() {
    let ((_hd, mut h), (_gd, mut g), hp, ticket) = host_and_guest(Arc::new(Memory::default()));
    run(&mut g, Op::Join(ticket.clone()));
    let gp = g.collab.sessions[0].path.clone();
    assert!(pump(&mut h, &mut g, 10, |h, g| conn(h) == Conn::Connected
        && text(g, &gp) == text(h, &hp)));
    type_in(&mut g, &gp, 0, "mine ");
    assert!(pump(&mut h, &mut g, 10, |h, g| text(h, &hp) == text(g, &gp)));

    g.config.module_collab = false;
    poll(&mut g);
    assert!(g.collab.sessions.is_empty() && g.collab.transport.is_none());
    assert!(text(&g, &gp).starts_with("mine # Plan") && gp.exists());
    assert!(!g.docs.get(&gp).expect("doc").is_shared());

    h.config.module_collab = false;
    poll(&mut h);
    assert!(h.collab.sessions.is_empty() && h.collab.transport.is_none());
    let d = h.docs.get(&hp).expect("doc");
    assert!(!d.is_shared() && d.text.starts_with("mine # Plan"));

    run(&mut h, Op::Share);
    run(&mut g, Op::Join(ticket));
    for st in [&mut h, &mut g] {
        poll(st);
        assert!(st.collab.sessions.is_empty() && st.collab.transport.is_none());
    }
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
        matches!(&g.commands[..], [.., Command::AddRoot(d), Command::OpenPath { .. }] if *d == g.dirs.config.join("shared").join("Plan")),
        "a root named after the share"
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
        Some((super::my_name(&g.config), None)),
        "no name set: Guest with a short id, never the OS user name"
    );
    assert!(super::my_name(&g.config).starts_with("Guest"));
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
    assert!(
        g.collab.sessions[0]
            .peers
            .iter()
            .any(|p| p.host && p.name == "Hostess"),
        "the guest knows who shares"
    );
    assert!(h.collab.sessions[0].peers.iter().all(|p| !p.host));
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
    assert!(pump(&mut h, &mut g, 10, |_, g| conn(g) == Conn::Ended));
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
            color: [9, 9, 9],
            item: None,
            top: None,
            sel: None,
            host: true,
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
            proof: [0; 32],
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
    assert!(
        h.collab.sessions[0].peers.iter().all(|p| !p.host),
        "a guest cannot claim to be the host"
    );
    a.send(
        0,
        &Frame::Presence(wire::Presence {
            id: 99,
            name: "spoof".into(),
            color: [9, 9, 9],
            item: None,
            top: None,
            sel: None,
            host: false,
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
            proof: [0; 32],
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
            color: [9, 9, 9],
            item: None,
            top: None,
            sel: None,
            host: false,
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
        wire::random().expect("key"),
        None,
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
    a.send(0, &Frame::Sv(0, vec![0]));
    let (b, brx) = raw_peer(&net, &t.addr);
    b.send(
        0,
        &Frame::Hello {
            version: wire::VERSION,
            note: t.note,
            token: [0; 16],
            proof: [0; 32],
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
            proof: [0; 32],
        },
    );
    for _ in 0..3 {
        c.send(0, &Frame::Sv(0, vec![0]));
    }
    assert!(pump(&mut h, &mut g, 5, |h, _| conn(h) == Conn::Connected));
    assert!(!pump(&mut h, &mut g, 1, |_, _| false));
    let updates = crx
        .try_iter()
        .filter(|e| matches!(e, NetEvent::Frame(_, Incoming::Update(..))))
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

    let dir = b.dirs.config.join("shared").join("Plan");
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
    assert!(b.workspace.roots.contains(&dir));
    assert!(
        matches!(&b.commands[..], [Command::CloseTabByPath { path, discard: true }, Command::CloseTabByPath { .. }, Command::RemoveRoot(j)] if *path == bp && *j == dir),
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

fn host_folder(
    net: Arc<dyn Transport>,
    files: &[(&str, &str)],
) -> ((tempfile::TempDir, AppState), PathBuf, String) {
    let (hd, mut h) = state_with(files);
    h.collab.transport = Some(net);
    let dir = h.vault_path("Project");
    run(&mut h, Op::ShareFolder(dir.clone()));
    let mut idle = state_with(&[]).1;
    assert!(
        pump(&mut h, &mut idle, 20, |h, _| conn(h) == Conn::Waiting),
        "host listening"
    );
    let ticket = h.collab.sessions[0].ticket.clone().expect("ticket");
    ((hd, h), dir, ticket)
}

fn said(st: &AppState) -> String {
    st.status
        .msgs
        .iter()
        .map(|m| m.text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

fn rels(st: &AppState) -> Vec<String> {
    let mut r: Vec<String> = st.collab.sessions[0]
        .items
        .iter()
        .map(|i| i.rel.clone())
        .collect();
    r.sort();
    r
}

#[test]
fn a_shared_folder_arrives_as_a_folder_with_paths_and_extensions_and_grows() {
    let net: Arc<dyn Transport> = Arc::new(Memory::default());
    let ((_hd, mut h), dir, ticket) = host_folder(
        net.clone(),
        &[
            ("Project/Plan.md", "# Plan\n"),
            ("Project/sub/main.typ", "= Title\n"),
            ("Project/sub/deep/notes.txt", "plain\n"),
            ("Project/.git/config", "secret\n"),
            ("Project/pic.png", "not text"),
            ("Outside.md", "not shared\n"),
        ],
    );
    let hs = &h.collab.sessions[0];
    assert!(hs.host && hs.folder && hs.path == dir);
    assert_eq!(
        rels(&h),
        ["Plan.md", "sub/deep/notes.txt", "sub/main.typ"],
        "recursive, no hidden folders, no images"
    );
    assert!(Ticket::parse(&ticket).is_ok_and(|t| t.folder && t.name == "Project"));
    let (_gd, mut g) = state_with(&[]);
    g.collab.transport = Some(net.clone());
    run(&mut g, Op::Join(ticket));
    assert_eq!(g.collab.join_error, None);
    let root = g.collab.sessions[0].path.clone();
    assert_eq!(root, g.dirs.config.join("shared").join("Project"));
    assert!(root.is_dir());
    assert!(
        pump(&mut h, &mut g, 10, |_, g| conn(g) == Conn::Connected
            && rels(g).len() == 3
            && text(g, &root.join("sub").join("main.typ")) == "= Title\n"),
        "{:?}",
        said(&g)
    );
    assert_eq!(rels(&g), rels(&h));
    let typ = root.join("sub").join("main.typ");
    let txt = root.join("sub").join("deep").join("notes.txt");
    assert_eq!(text(&g, &txt), "plain\n", "a .txt stays a .txt");
    assert!(!root.join("sub").join("main.typ.md").exists());

    let hp = dir.join("Plan.md");
    type_in(&mut h, &hp, 0, "H");
    type_in(&mut g, &typ, 0, "G");
    assert!(pump(&mut h, &mut g, 10, |h, g| {
        text(g, &root.join("Plan.md")) == "H# Plan\n"
            && text(h, &dir.join("sub").join("main.typ")) == "G= Title\n"
    }));

    let later = dir.join("sub").join("later.md");
    std::fs::write(&later, "made later\n").expect("write");
    fs_changed(&mut h, &later);
    fs_changed(&mut h, &later);
    let moved = h.vault_path("moved");
    std::fs::create_dir_all(moved.join("in")).expect("mkdir");
    std::fs::write(moved.join("in").join("m.md"), "moved in\n").expect("write");
    std::fs::write(moved.join("p.png"), PNG).expect("write");
    std::fs::rename(&moved, dir.join("moved")).expect("rename");
    fs_changed(&mut h, &dir.join("moved"));
    fs_changed(&mut h, &dir.join("moved"));
    let gm = root.join("moved").join("in").join("m.md");
    assert!(pump(&mut h, &mut g, 10, |_, g| text(g, &gm)
        == "moved in\n"
        && root.join("moved").join("p.png").exists()));
    std::fs::write(dir.join("missed.md"), "missed\n").expect("write");
    fs_rescan(&mut h);
    let gx = root.join("missed.md");
    assert!(pump(&mut h, &mut g, 10, |_, g| text(g, &gx) == "missed\n"));
    let hidden = dir.join(".obsidian").join("x.md");
    std::fs::create_dir_all(hidden.parent().expect("parent")).expect("mkdir");
    std::fs::write(&hidden, "no").expect("write");
    fs_changed(&mut h, &hidden);
    let outside = h.vault_path("Outside.md");
    fs_changed(&mut h, &outside);
    assert_eq!(h.collab.sessions[0].items.len(), 6, "only the new notes");
    let gl = root.join("sub").join("later.md");
    assert!(pump(&mut h, &mut g, 10, |_, g| text(g, &gl) == "made later\n"));
    type_in(&mut g, &gl, 0, "edited ");
    assert!(pump(&mut h, &mut g, 10, |h, _| text(h, &later)
        == "edited made later\n"));

    let id = g.collab.sessions[0].id;
    run(&mut g, Op::Stop(id));
    assert!(
        pump(&mut h, &mut g, 10, |_, _| !root.exists()),
        "the copied folder is gone after leaving"
    );
    assert!(g.docs.get(&gl).is_none());
    assert!(pump(&mut h, &mut g, 10, |h, _| conn(h) == Conn::Waiting));
    let hid = h.collab.sessions[0].id;
    run(&mut h, Op::Stop(hid));
    assert!(h.docs.iter().all(|d| !d.is_shared()));
    assert!(
        h.docs
            .get(&dir.join("sub").join("deep").join("notes.txt"))
            .is_none(),
        "unchanged notes opened only for sharing are released"
    );
    assert!(
        h.docs.get(&later).is_some_and(crate::docs::Doc::is_dirty),
        "edited ones wait for their save"
    );
}

#[test]
fn guests_never_write_outside_their_folder() {
    let net = Memory::default();
    let ((_hd, mut h), _dir, ticket) =
        host_folder(Arc::new(net.clone()), &[("Project/a.md", "a\n")]);
    let (_gd, mut g) = state_with(&[]);
    g.collab.transport = Some(Arc::new(net));
    run(&mut g, Op::Join(ticket));
    let root = g.collab.sessions[0].path.clone();
    assert!(pump(&mut h, &mut g, 10, |_, g| rels(g) == ["a.md"]));
    h.collab.sessions[0].send(Frame::Files(vec![
        (50, "../escape.md".into()),
        (51, "sub/../../x.md".into()),
        (52, "C:/win.md".into()),
        (53, "ok/run.sh".into()),
        (0, "a.md".into()),
    ]));
    assert!(pump(&mut h, &mut g, 10, |_, g| rels(g).len() == 2));
    assert_eq!(rels(&g), ["a.md", "ok/run.sh"]);
    assert!(
        root.join("ok").join("run.sh.txt").is_file(),
        "never executable"
    );
    assert!(!root.parent().expect("p").join("escape.md").exists());
    assert!(said(&g).contains("bad path"));
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";

fn roots_added(st: &mut AppState) -> usize {
    let dirs: Vec<PathBuf> = st
        .commands
        .drain(..)
        .filter_map(|c| match c {
            Command::AddRoot(d) => Some(d),
            _ => None,
        })
        .collect();
    for d in &dirs {
        st.workspace.add_root(d);
    }
    dirs.len()
}

#[test]
fn a_removed_share_root_stays_away_until_the_user_brings_it_back() {
    let ((_hd, mut h), (_gd, mut g), _, ticket) = host_and_guest(Arc::new(Memory::default()));
    let mut join = |g: &mut AppState| {
        run(g, Op::Join(ticket.clone()));
        assert_eq!(g.collab.join_error, None);
        let added = roots_added(g);
        assert!(pump(&mut h, g, 10, |_, g| conn(g) == Conn::Connected));
        (added, g.collab.sessions[0].id)
    };
    let (added, id) = join(&mut g);
    assert_eq!(added, 1);
    run(&mut g, Op::Stop(id));
    assert!(matches!(g.commands.last(), Some(Command::RemoveRoot(_))));
    let i = g.workspace.roots.len() - 1;
    g.workspace.remove_root(i);
    g.commands.clear();
    let (added, id) = join(&mut g);
    assert_eq!(added, 1, "leaving is not a removal by the user");

    let i = g.workspace.roots.len() - 1;
    let dir = g.workspace.roots[i].clone();
    g.workspace.remove_root(i);
    poll(&mut g);
    assert_eq!(g.config.collab_hidden_roots, ["Plan"]);
    run(&mut g, Op::Stop(id));
    let (added, _) = join(&mut g);
    assert_eq!(added, 0, "remembered");
    assert_eq!(g.config.collab_hidden_roots, ["Plan"]);

    g.workspace.add_root(&dir);
    poll(&mut g);
    assert!(
        g.config.collab_hidden_roots.is_empty(),
        "the user added it again"
    );
}

#[test]
fn images_and_pdfs_of_a_shared_folder_arrive_and_follow_changes() {
    let net: Arc<dyn Transport> = Arc::new(Memory::default());
    let ((_hd, mut h), dir, ticket) =
        host_folder(net.clone(), &[("Project/a.md", "![](img/p.png)\n")]);
    std::fs::create_dir(dir.join("img")).expect("mkdir");
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\"><rect width=\"4\" height=\"4\"/></svg>";
    let (png, pdf) = (dir.join("img").join("p.png"), dir.join("doc.PDF"));
    std::fs::write(&png, PNG).expect("write");
    std::fs::write(&pdf, "%PDF-1.7 x").expect("write");
    std::fs::write(dir.join("d.svg"), svg).expect("write");
    std::fs::write(dir.join("run.exe"), b"MZ\0\xff").expect("write");
    let id = h.collab.sessions[0].id;
    run(&mut h, Op::Stop(id));
    run(&mut h, Op::ShareFolder(dir.clone()));
    let _ = ticket;
    let (_gd, mut g) = state_with(&[]);
    g.collab.transport = Some(net);
    assert!(pump(&mut h, &mut g, 10, |h, _| conn(h) == Conn::Waiting));
    let ticket = h.collab.sessions[0].ticket.clone().expect("ticket");
    run(&mut g, Op::Join(ticket));
    let root = g.collab.sessions[0].path.clone();
    let read = |p: &str| std::fs::read(root.join(p)).unwrap_or_default();
    assert!(
        pump(&mut h, &mut g, 10, |_, g| g.collab.sessions[0].blobs() == 3),
        "{}",
        said(&g)
    );
    assert_eq!(read("img/p.png"), PNG);
    assert_eq!(read("doc.PDF"), b"%PDF-1.7 x");
    assert_eq!(read("d.svg"), svg.as_bytes());
    assert_eq!(rels(&g), ["a.md"], "no text notes made of them");
    assert_eq!(g.collab.sessions[0].skipped, 0, "{}", said(&g));

    let changed = [PNG, b" changed"].concat();
    std::fs::write(&png, &changed).expect("write");
    fs_changed(&mut h, &png);
    let new = dir.join("img").join("new.png");
    std::fs::write(&new, PNG).expect("write");
    fs_changed(&mut h, &new);
    assert!(pump(&mut h, &mut g, 10, |_, _| read("img/p.png")
        == changed
        && read("img/new.png") == PNG));

    let id = g.collab.sessions[0].id;
    run(&mut g, Op::Stop(id));
    assert!(
        pump(&mut h, &mut g, 10, |_, _| !root.exists()),
        "nothing is left after leaving"
    );
}

#[test]
fn hostile_images_are_refused_and_never_leave_the_folder() {
    let net = Memory::default();
    let ((_hd, mut h), _dir, ticket) =
        host_folder(Arc::new(net.clone()), &[("Project/a.md", "a\n")]);
    let (_gd, mut g) = state_with(&[]);
    g.collab.transport = Some(Arc::new(net));
    run(&mut g, Op::Join(ticket));
    let root = g.collab.sessions[0].path.clone();
    assert!(pump(&mut h, &mut g, 10, |_, g| rels(g) == ["a.md"]));
    std::fs::write(root.join("mine.png"), "the guest's own").expect("write");
    let bad: &[(&str, &[u8])] = &[
        ("../up.png", PNG),
        ("x/../../up.png", PNG),
        ("/abs.png", PNG),
        ("C:/win.png", PNG),
        ("..\\up.png", PNG),
        ("CON.png", PNG),
        (".hidden.png", PNG),
        ("trail.png.", PNG),
        ("run.exe", b"MZ"),
        ("run.png.exe", PNG),
        ("a.md", b"text"),
        ("fake.png", b"MZ\x90"),
        ("fake.pdf", b"<html>"),
        ("fake.jpg", PNG),
        ("fake.svg", PNG),
        ("mine.png", PNG),
        ("rtl\u{202e}gnp.png", PNG),
        (
            "script.svg",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>x</script></svg>",
        ),
    ];
    for (rel, b) in bad {
        h.collab.sessions[0].send(Frame::File((*rel).into(), b.to_vec()));
    }
    h.collab.sessions[0].send(Frame::File("ok.png".into(), PNG.to_vec()));
    assert!(pump(&mut h, &mut g, 10, |_, g| g.collab.sessions[0]
        .blobs()
        == 1));
    assert_eq!(g.collab.sessions[0].skipped, bad.len());
    let mut left: Vec<String> = std::fs::read_dir(&root)
        .expect("dir")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(left, ["a.md", "mine.png", "ok.png"]);
    assert_eq!(
        std::fs::read(root.join("mine.png")).expect("read"),
        b"the guest's own"
    );
    let up = root.parent().expect("shared");
    assert_eq!(std::fs::read_dir(up).expect("dir").count(), 1);
    assert!(pump(&mut h, &mut g, 10, |_, g| text(g, &root.join("a.md"))
        == "a\n"));
}

#[test]
fn a_guest_cannot_send_files_to_the_host() {
    let net = Memory::default();
    let ((_hd, mut h), dir, ticket) =
        host_folder(Arc::new(net.clone()), &[("Project/a.md", "a\n")]);
    let (_gd, mut g) = state_with(&[]);
    g.collab.transport = Some(Arc::new(net));
    run(&mut g, Op::Join(ticket));
    let root = g.collab.sessions[0].path.clone();
    assert!(pump(&mut h, &mut g, 10, |_, g| text(g, &root.join("a.md"))
        == "a\n"));
    g.collab.sessions[0].send(Frame::File("evil.png".into(), PNG.to_vec()));
    type_in(&mut g, &root.join("a.md"), 0, "after ");
    assert!(pump(&mut h, &mut g, 10, |h, _| text(h, &dir.join("a.md"))
        == "after a\n"));
    assert!(!dir.join("evil.png").exists());
    assert_eq!(h.collab.sessions[0].blobs(), 0);
}

#[test]
fn a_typ_note_keeps_its_extension_and_closing_its_tab_keeps_sharing() {
    let (hd, mut h) = state_with(&[("main.typ", "= Hi\n")]);
    let net: Arc<dyn Transport> = Arc::new(Memory::default());
    h.collab.transport = Some(net.clone());
    crate::test_support::activate_tab(&mut h, "main.typ");
    let hp = h.vault_path("main.typ");
    run(&mut h, Op::Share);
    let (_gd, mut g) = state_with(&[]);
    g.collab.transport = Some(net);
    assert!(pump(&mut h, &mut g, 10, |h, _| conn(h) == Conn::Waiting));
    run(
        &mut g,
        Op::Join(h.collab.sessions[0].ticket.clone().expect("ticket")),
    );
    let gp = g.collab.sessions[0].path.clone();
    assert_eq!(gp.file_name().and_then(|n| n.to_str()), Some("main.typ"));
    assert!(pump(&mut h, &mut g, 10, |_, g| text(g, &gp) == "= Hi\n"));
    h.docs.close_if_unused(&hp, |_| false);
    assert!(h.docs.get(&hp).is_some_and(crate::docs::Doc::is_shared));
    type_in(&mut h, &hp, 0, "x");
    assert!(pump(&mut h, &mut g, 10, |_, g| text(g, &gp) == "x= Hi\n"));
    drop(hd);
}

#[test]
fn caret_colour_and_file_travel_with_presence_and_menu_ops_find_the_session() {
    let ((_hd, mut h), (_gd, mut g), hp, ticket) = host_and_guest(Arc::new(Memory::default()));
    h.config.collab_color = "#123456".into();
    put_caret(&mut h, &hp, 3);
    run(&mut g, Op::Join(ticket));
    assert!(pump(&mut h, &mut g, 10, |_, g| g.collab.sessions[0]
        .peers
        .first()
        .is_some_and(|p| p.color == [0x12, 0x34, 0x56]
            && p.item == Some(0)
            && p.sel == Some((3, 3)))));
    assert!(pump(&mut h, &mut g, 10, |h, g| h.collab.sessions[0]
        .peers
        .first()
        .is_some_and(
            |p| p.color == auto_color(&g.config) && p.item.is_none()
        )));
    assert_eq!(my_color(&h.config), [0x12, 0x34, 0x56]);
    let seed = g.config.collab_seed;
    assert!(
        seed != 0 && !ensure_seed(&mut g.config),
        "made once, kept in the config"
    );
    assert_eq!(g.config.collab_seed, seed);
    h.config.collab_color = "#abcdef".into();
    assert!(pump(&mut h, &mut g, 10, |_, g| g.collab.sessions[0]
        .peers
        .first()
        .is_some_and(|p| p.color == [0xab, 0xcd, 0xef])));
    run(&mut h, Op::StopActive);
    assert!(h.collab.sessions.is_empty() && !h.docs.get(&hp).expect("doc").is_shared());
    run(&mut h, Op::StopActive);
    assert!(said(&h).contains("not shared"));
}

#[test]
#[ignore = "timing; run with --ignored --nocapture"]
fn sharing_a_folder_of_500_notes_timing() {
    let files: Vec<(String, String)> = (0..500)
        .map(|i| {
            (
                format!("Project/d{}/note {i}.md", i % 20),
                format!("# Note {i}\n\n{}\n", "word ".repeat(400)),
            )
        })
        .collect();
    let refs: Vec<(&str, &str)> = files
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let (_hd, mut h) = state_with(&refs);
    h.collab.transport = Some(Arc::new(Memory::default()));
    let dir = h.vault_path("Project");
    let t0 = Instant::now();
    run(&mut h, Op::ShareFolder(dir));
    let share = t0.elapsed();
    assert_eq!(h.collab.sessions[0].items.len(), 500);
    let later = h.vault_path("Project/d0/new.md");
    std::fs::write(&later, "new\n").expect("write");
    let t0 = Instant::now();
    fs_changed(&mut h, &later);
    let added = t0.elapsed();
    let other = h.vault_path("Project/d0/note 0.md");
    let t0 = Instant::now();
    for _ in 0..1000 {
        fs_changed(&mut h, &other);
    }
    let known = t0.elapsed() / 1000;
    println!(
        "share folder: 500 notes of 2 KB in {share:?}; a new note added in {added:?}; an event for a shared note {known:?}"
    );
}

#[test]
fn a_folder_bigger_than_the_send_queue_is_answered_in_paced_steps() {
    let note = "x".repeat(4 * 1024 * 1024);
    let files: Vec<(String, &str)> = (0..10)
        .map(|i| (format!("Project/n{i}.md"), note.as_str()))
        .collect();
    let refs: Vec<(&str, &str)> = files.iter().map(|(a, b)| (a.as_str(), *b)).collect();
    let net: Arc<dyn Transport> = Arc::new(Memory::throttled(50 * 1024 * 1024));
    let ((_hd, mut h), _dir, ticket) = host_folder(net.clone(), &refs);
    assert!(10 * note.len() > crate::collab::net::MAX_QUEUED);
    let (_gd, mut g) = state_with(&[]);
    g.collab.transport = Some(net);
    run(&mut g, Op::Join(ticket));
    let root = g.collab.sessions[0].path.clone();
    assert!(
        pump(&mut h, &mut g, 60, |_, g| conn(g) == Conn::Connected
            && rels(g).len() == 10
            && (0..10).all(|i| text(g, &root.join(format!("n{i}.md")))
                .len()
                == note.len())),
        "{:?} {:?}",
        conn(&g),
        said(&g)
    );
    assert_eq!(conn(&h), Conn::Connected, "the guest was never dropped");
}

#[test]
fn the_memory_transport_drops_a_peer_past_the_queue_cap_like_iroh() {
    let net = Memory::throttled(1024 * 1024);
    let (tx, rx) = crossbeam_channel::unbounded();
    let ev = || Events {
        tx: tx.clone(),
        waker: Arc::new(crate::test_support::NoopWaker),
    };
    let auth = wire::Auth {
        note: [1; 16],
        token: [2; 16],
        password: None,
    };
    let host = net.listen([5; 32], auth.clone(), ev());
    let (gtx, grx) = crossbeam_channel::unbounded();
    let guest = net.dial(
        &[5; 32],
        [6; 32],
        None,
        Events {
            tx: gtx,
            waker: Arc::new(crate::test_support::NoopWaker),
        },
    );
    guest.send(
        0,
        &Frame::Hello {
            version: wire::VERSION,
            note: auth.note,
            token: auth.token,
            proof: [0; 32],
        },
    );
    let end = Instant::now() + Duration::from_secs(5);
    while !rx
        .try_iter()
        .any(|e| matches!(e, NetEvent::Connected(1, _)))
    {
        assert!(Instant::now() < end, "connected");
        std::thread::sleep(Duration::from_millis(2));
    }
    let big = Frame::Update(0, 0, vec![0; crate::collab::MAX_UPDATE_BYTES]);
    for _ in 0..5 {
        host.send(1, &big);
    }
    assert_eq!(host.queued(1), 0, "dropped once past the cap");
    host.send(1, &Frame::Left(1));
    assert_eq!(host.queued(1), 0, "and stays gone");
    drop(grx);
}

fn share_path(st: &mut AppState, rel: &str) -> String {
    let p = st.vault_path(rel);
    run(st, Op::ShareFile(p));
    let i = st.collab.sessions.len() - 1;
    let mut idle = state_with(&[]).1;
    assert!(pump(st, &mut idle, 20, |h, _| h.collab.sessions[i].conn
        == Conn::Waiting));
    st.collab.sessions[i].ticket.clone().expect("ticket")
}

#[test]
fn closing_one_note_of_a_shared_folder_ends_only_that_note() {
    let net: Arc<dyn Transport> = Arc::new(Memory::default());
    let ((_hd, mut h), dir, ticket) = host_folder(
        net.clone(),
        &[("Project/a.md", "a\n"), ("Project/b.md", "b\n")],
    );
    let (_gd, mut g) = joined(&net, &ticket, "G");
    let root = g.collab.sessions[0].path.clone();
    assert!(pump(&mut h, &mut g, 10, |_, g| conn(g) == Conn::Connected
        && rels(g) == ["a.md", "b.md"]
        && text(g, &root.join("b.md")) == "b\n"));
    h.docs.remove(&dir.join("a.md"));
    assert!(
        pump(&mut h, &mut g, 10, |_, g| rels(g) == ["b.md"]),
        "{:?} {:?}",
        rels(&g),
        said(&g)
    );
    assert_eq!((conn(&h), conn(&g)), (Conn::Connected, Conn::Connected));
    assert_eq!(rels(&h), ["b.md"]);
    assert!(said(&h).contains("no longer shared"));
    assert!(said(&g).contains("stopped sharing a.md"), "{}", said(&g));
    assert!(!g.docs.get(&root.join("a.md")).expect("doc").is_shared());
    type_in(&mut h, &dir.join("b.md"), 0, "still ");
    assert!(pump(&mut h, &mut g, 10, |_, g| text(g, &root.join("b.md"))
        == "still b\n"));
    let gb = root.join("b.md");
    g.docs.remove(&gb);
    poll(&mut g);
    assert_eq!(
        (conn(&g), rels(&g).len()),
        (Conn::Failed("b.md: the note was closed".into()), 1),
        "the last note ending ends the share"
    );
}

#[test]
fn stopping_one_of_several_shared_notes_ends_only_that_one() {
    several_notes_one_ends(Arc::new(Memory::default()));
}

#[test]
fn over_iroh_stopping_one_of_several_shared_notes_ends_only_that_one() {
    several_notes_one_ends(Arc::new(Iroh::new(true).expect("runtime")));
}

fn several_notes_one_ends(net: Arc<dyn Transport>) {
    let (_hd, mut h) = state_with(&[("A.md", "a\n"), ("B.md", "b\n")]);
    h.collab.transport = Some(net.clone());
    let (ta, tb) = (share_path(&mut h, "A.md"), share_path(&mut h, "B.md"));
    let (_gd, mut g) = joined(&net, &ta, "G");
    run(&mut g, Op::Join(tb));
    let all = |st: &AppState, c: Conn| st.collab.sessions.iter().all(|s| s.conn == c);
    assert!(pump(&mut h, &mut g, 10, |h, g| g.collab.sessions.len()
        == 2
        && all(g, Conn::Connected)
        && all(h, Conn::Connected)));
    let ga = g.collab.sessions[0].id;
    let a = h.collab.sessions[0].id;
    run(&mut h, Op::Stop(a));
    assert!(pump(&mut h, &mut g, 10, |_, g| g.collab.sessions[0].conn
        == Conn::Ended));
    assert!(
        !pump(&mut h, &mut g, 1, |_, g| g.collab.sessions[1].conn
            != Conn::Connected),
        "B goes on"
    );
    assert_eq!(g.collab.ask_end, [ga], "asked about A only");
    assert!(g.notice.as_ref().is_none_or(|n| !n.text.contains("B.md")));
    let gpb = g.collab.sessions[1].path.clone();
    let hb = h.vault_path("B.md");
    type_in(&mut h, &hb, 0, "x");
    assert!(pump(&mut h, &mut g, 10, |_, g| text(g, &gpb) == "xb\n"));
}

#[test]
fn a_stopped_share_keeps_or_deletes_the_copy_as_the_setting_says() {
    for choice in ["keep", "delete", ""] {
        let ((_hd, mut h), (_gd, mut g), _hp, ticket) = host_and_guest(Arc::new(Memory::default()));
        g.config.collab_on_end = choice.into();
        run(&mut g, Op::Join(ticket));
        let gp = g.collab.sessions[0].path.clone();
        assert!(pump(&mut h, &mut g, 10, |_, g| conn(g) == Conn::Connected));
        let hid = h.collab.sessions[0].id;
        run(&mut h, Op::Stop(hid));
        assert!(
            pump(&mut h, &mut g, 10, |_, g| g.collab.sessions.is_empty()
                || conn(g) == Conn::Ended),
            "{choice}"
        );
        match choice {
            "keep" => {
                assert!(g.collab.sessions.is_empty() && gp.exists());
                assert!(!g.docs.get(&gp).expect("doc").is_shared());
            }
            "delete" => assert!(g.collab.sessions.is_empty() && !gp.exists()),
            _ => {
                let id = g.collab.sessions[0].id;
                assert_eq!(g.collab.ask_end, [id]);
                run(&mut g, Op::Keep(id));
                assert!(g.collab.sessions.is_empty() && g.collab.ask_end.is_empty() && gp.exists());
            }
        }
    }
}

fn join_with(g: &mut AppState, ticket: &str, password: &str) {
    g.collab.join_password = password.into();
    run(g, Op::Join(ticket.into()));
}

#[test]
fn a_password_protected_share_takes_the_right_password_only_and_limits_guesses() {
    let net: Arc<dyn Transport> = Arc::new(Memory::default());
    let (_hd, mut h) = state_with(&[("Plan.md", "secret plan\n")]);
    h.collab.transport = Some(net.clone());
    h.collab.password = " open sesame ".into();
    let ticket = share_path(&mut h, "Plan.md");
    assert!(h.collab.password.is_empty(), "used once");
    assert_eq!(
        h.collab.sessions[0].password.as_deref(),
        Some("open sesame")
    );
    assert!(Ticket::parse(&ticket).is_ok_and(|t| t.password));
    let link = wire::join_link(&ticket);

    let (_gd, mut g) = state_with(&[]);
    g.collab.transport = Some(net.clone());
    run(&mut g, Op::Join(link.clone()));
    assert!(g.collab.sessions.is_empty());
    assert!(
        g.collab
            .join_error
            .as_deref()
            .is_some_and(|e| e.contains("needs a password"))
    );
    assert_eq!(
        g.collab.join_text, ticket,
        "the link becomes the bare ticket"
    );

    join_with(&mut g, &link, "open sesam");
    let copy = g.collab.sessions[0].path.clone();
    assert!(
        pump(&mut h, &mut g, 10, |_, g| g.collab.sessions.is_empty()),
        "{:?}",
        g.collab.sessions.first().map(|s| s.conn.clone())
    );
    assert!(
        g.collab
            .join_error
            .as_deref()
            .is_some_and(|e| e.contains("wrong password"))
    );
    assert_eq!(g.collab.join_text, ticket, "ready to try again");
    assert!(!copy.exists(), "the empty copy is gone");
    assert_eq!(conn(&h), Conn::Waiting);
    assert!(text(&g, &copy).is_empty());

    join_with(&mut g, &ticket, "open sesame");
    let copy = g.collab.sessions[0].path.clone();
    assert!(pump(&mut h, &mut g, 10, |h, g| conn(g) == Conn::Connected
        && conn(h) == Conn::Connected
        && text(g, &copy) == "secret plan\n"));

    let (_xd, mut x) = state_with(&[]);
    x.collab.transport = Some(net);
    for _ in 0..3 {
        join_with(&mut x, &ticket, "guess");
        assert!(pump(&mut h, &mut x, 10, |_, x| x
            .collab
            .sessions
            .is_empty()));
    }
    join_with(&mut x, &ticket, "open sesame");
    assert!(pump(&mut h, &mut x, 10, |_, x| x
        .collab
        .sessions
        .is_empty()));
    assert!(
        x.collab
            .join_error
            .as_deref()
            .is_some_and(|e| e.contains("too many")),
        "three wrong passwords in a minute since the last guest got in: {:?}",
        x.collab.join_error
    );
    assert_eq!(conn(&g), Conn::Connected, "the admitted guest stays");
}

#[test]
fn iroh_on_loopback_binds_the_password_to_the_session() {
    let net: Arc<dyn Transport> = Arc::new(Iroh::new(true).expect("runtime"));
    let (_hd, mut h) = state_with(&[("Plan.md", "loop\n")]);
    h.collab.transport = Some(net.clone());
    h.collab.password = "pw-long-enough".into();
    let ticket = share_path(&mut h, "Plan.md");
    let (_gd, mut g) = state_with(&[]);
    g.collab.transport = Some(net);
    join_with(&mut g, &ticket, "nope");
    assert!(pump(&mut h, &mut g, 20, |_, g| g
        .collab
        .sessions
        .is_empty()));
    assert!(
        g.collab
            .join_error
            .as_deref()
            .is_some_and(|e| e.contains("wrong password")),
        "{:?}",
        g.collab.join_error
    );
    let t0 = Instant::now();
    join_with(&mut g, &ticket, "pw-long-enough");
    let copy = g.collab.sessions[0].path.clone();
    assert!(
        pump(&mut h, &mut g, 20, |_, g| conn(g) == Conn::Connected
            && text(g, &copy) == "loop\n"),
        "{:?}",
        conn(&g)
    );
    println!(
        "iroh loopback with a password: joined in {:?}",
        t0.elapsed()
    );
    let hid = h.collab.sessions[0].id;
    run(&mut h, Op::Stop(hid));
    assert!(
        pump(&mut h, &mut g, 20, |_, g| conn(g) == Conn::Ended),
        "the end reaches the guest before the connection closes: {:?}",
        conn(&g)
    );
}

#[test]
fn refusals_from_other_versions_say_what_to_do() {
    assert!(refusal(wire::NOT_A_HELLO).contains("older version"));
    assert!(refusal(wire::OLD_PEER).contains("newer version"));
    assert_eq!(refusal("x"), "x");
}

fn scroll_map() -> crate::scrollsync::ScrollMap {
    crate::scrollsync::ScrollMap::from_points(vec![(0.0, 0.0), (100.0, 2000.0)])
}

#[test]
fn following_a_peer_opens_their_note_scrolls_with_them_and_stops_when_you_scroll() {
    let ((_hd, mut h), (_gd, mut g), _hp, ticket) = host_and_guest(Arc::new(Memory::default()));
    h.config.collab_name = "Hana".into();
    let ht = h.tabs.active_tab_mut().expect("tab");
    (ht.editor_scroll.map, ht.editor_scroll.shown) = (scroll_map(), 200.0);
    run(&mut g, Op::Join(ticket));
    let gp = g.collab.sessions[0].path.clone();
    assert!(pump(&mut h, &mut g, 10, |_, g| g.collab.sessions[0]
        .peers
        .first()
        .is_some_and(|p| p.top == Some(10))));
    let (sid, pid) = (g.collab.sessions[0].id, g.collab.sessions[0].peers[0].id);
    g.commands.clear();
    run(&mut g, Op::Follow(sid, pid));
    poll(&mut g);
    assert!(
        matches!(&g.commands[..], [Command::OpenPath { path, new_tab: false, .. }] if *path == gp),
        "{:?}",
        g.commands
    );
    let i = g
        .tabs
        .push_tab(gp, iron_sheets_core::config::ViewMode::Source, true);
    g.tabs.active = Some(i);
    let pane = &mut g.tabs.tabs[i].editor_scroll;
    (pane.map, pane.viewport_h, pane.content_h) = (scroll_map(), 400.0, 2400.0);
    poll(&mut g);
    assert_eq!(
        g.tabs.tabs[i].editor_scroll.force,
        Some(200.0),
        "scrolled to line 10"
    );
    let pane = &mut g.tabs.tabs[i].editor_scroll;
    (pane.shown, pane.force) = (200.0, None);
    poll(&mut g);
    assert_eq!(
        g.tabs.tabs[i].editor_scroll.force, None,
        "on target: nothing to do"
    );
    g.tabs.tabs[i].editor_scroll.shown = 0.0;
    poll(&mut g);
    assert_eq!(
        g.tabs.tabs[i].editor_scroll.force,
        Some(200.0),
        "a layout change that moved the view is undone"
    );
    let pane = &mut g.tabs.tabs[i].editor_scroll;
    (pane.shown, pane.force) = (200.0, None);
    h.tabs.active_tab_mut().expect("tab").editor_scroll.shown = 1000.0;
    assert!(pump(&mut h, &mut g, 10, |_, g| g.tabs.tabs[i]
        .editor_scroll
        .force
        == Some(1000.0)));
    assert!(g.collab.follow.is_some());
    g.tabs.tabs[i].editor_scroll.touched = true;
    poll(&mut g);
    assert!(g.collab.follow.is_none(), "your own scroll stops following");
    assert!(said(&g).contains("Stopped following Hana"));
    run(&mut g, Op::Follow(sid, pid));
    run(&mut g, Op::Unfollow);
    assert!(g.collab.follow.is_none());
    run(&mut g, Op::Follow(sid, pid));
    let hid = h.collab.sessions[0].id;
    run(&mut h, Op::Stop(hid));
    assert!(pump(&mut h, &mut g, 10, |_, g| g.collab.follow.is_none()));
}

fn pane(shown: f32) -> crate::scrollsync::PaneScroll {
    crate::scrollsync::PaneScroll {
        map: scroll_map(),
        viewport_h: 400.0,
        content_h: 2000.0,
        shown,
        ..Default::default()
    }
}

#[test]
fn following_shows_the_peers_top_line_and_keeps_their_caret_in_view() {
    assert_eq!(follow_offset(&pane(0.0), Some(10), None), Some(200.0));
    assert_eq!(
        follow_offset(&pane(0.0), Some(10), Some(15)),
        Some(200.0),
        "a caret already in view does not move it"
    );
    let y = follow_offset(&pane(0.0), Some(10), Some(60)).expect("laid out");
    assert!(
        y <= 1200.0 && 1220.0 <= y + 400.0,
        "the caret line is shown: {y}"
    );
    let y = follow_offset(&pane(0.0), Some(10), Some(2)).expect("laid out");
    assert!(y <= 40.0 && 60.0 <= y + 400.0, "above the view too: {y}");
    assert_eq!(
        follow_offset(&pane(300.0), None, Some(20)),
        Some(300.0),
        "no top line: stays while the caret is visible"
    );
    assert_eq!(
        follow_offset(&pane(0.0), Some(99), None),
        Some(1600.0),
        "clamped to the end"
    );
    let mut empty = pane(0.0);
    empty.map = Default::default();
    assert_eq!(
        follow_offset(&empty, Some(10), None),
        None,
        "not laid out yet"
    );
    assert_eq!(
        shown_panes(iron_sheets_core::config::ViewMode::Preview),
        [false, true]
    );
    assert_eq!(
        shown_panes(iron_sheets_core::config::ViewMode::Live),
        [true, false]
    );
}

#[test]
fn a_refused_reconnect_keeps_the_copy_and_its_offline_edits() {
    let net: Arc<dyn Transport> = Arc::new(Memory::default());
    let (_hd, mut h) = state_with(&[("Plan.md", "plan\n")]);
    h.collab.transport = Some(net.clone());
    h.collab.password = "long enough pw".into();
    let ticket = share_path(&mut h, "Plan.md");
    let (_gd, mut g) = state_with(&[]);
    g.collab.transport = Some(net);
    join_with(&mut g, &ticket, "long enough pw");
    let copy = g.collab.sessions[0].path.clone();
    assert!(pump(&mut h, &mut g, 10, |_, g| conn(g) == Conn::Connected
        && text(g, &copy) == "plan\n"));
    let hid = h.collab.sessions[0].id;
    run(&mut h, Op::Retry(hid));
    assert!(pump(&mut h, &mut g, 10, |_, g| matches!(
        conn(g),
        Conn::PeerLeft(_)
    )));
    type_in(&mut g, &copy, 0, "offline ");
    g.collab.sessions[0].password = Some("wrong guess".into());
    g.commands.clear();
    let gid = g.collab.sessions[0].id;
    run(&mut g, Op::Retry(gid));
    assert!(
        pump(
            &mut h,
            &mut g,
            10,
            |_, g| matches!(conn(g), Conn::Failed(ref w) if w.contains("wrong password"))
        ),
        "{:?}",
        g.collab.sessions.first().map(|s| s.conn.clone())
    );
    poll(&mut g);
    assert_eq!(g.collab.sessions.len(), 1, "the session stays, with Retry");
    assert!(copy.exists() && text(&g, &copy) == "offline plan\n");
    assert!(
        !g.commands
            .iter()
            .any(|c| matches!(c, Command::CloseTabByPath { .. })),
        "{:?}",
        g.commands
    );
}

#[test]
fn a_short_password_is_refused_before_sharing() {
    let (_hd, mut h) = state_with(&[("Plan.md", "plan\n")]);
    h.collab.transport = Some(Arc::new(Memory::default()));
    h.collab.password = "short".into();
    let p = h.vault_path("Plan.md");
    run(&mut h, Op::ShareFile(p));
    assert!(h.collab.sessions.is_empty());
    assert!(said(&h).contains("at least 8"), "{}", said(&h));
    assert_eq!(h.collab.password, "short", "kept to lengthen");
    assert!(
        !h.docs
            .get(&h.vault_path("Plan.md"))
            .is_some_and(crate::docs::Doc::is_shared)
    );
}

#[test]
fn following_gives_up_when_the_note_never_opens() {
    let ((_hd, mut h), (_gd, mut g), _hp, ticket) = host_and_guest(Arc::new(Memory::default()));
    h.config.collab_name = "Hana".into();
    run(&mut g, Op::Join(ticket));
    assert!(pump(&mut h, &mut g, 10, |_, g| g.collab.sessions[0]
        .peers
        .first()
        .is_some_and(|p| p.item == Some(0))));
    let (sid, pid) = (g.collab.sessions[0].id, g.collab.sessions[0].peers[0].id);
    g.tabs.active = None;
    run(&mut g, Op::Follow(sid, pid));
    poll(&mut g);
    assert!(
        g.collab
            .follow
            .as_ref()
            .is_some_and(|f| f.opened_at.is_some())
    );
    assert!(poll(&mut g).is_some(), "polled again to check");
    if let Some(f) = g.collab.follow.as_mut() {
        f.opened_at = Some(Instant::now() - FOLLOW_OPEN_WAIT - Duration::from_millis(1));
    }
    poll(&mut g);
    assert!(g.collab.follow.is_none());
    assert!(said(&g).contains("could not open"), "{}", said(&g));
}

fn chat_of(st: &AppState) -> Vec<(String, String, bool)> {
    st.collab.sessions[0]
        .chat
        .iter()
        .map(|m| (m.note.name.clone(), m.note.text.clone(), m.mine))
        .collect()
}

#[test]
fn chat_reaches_everyone_through_the_host_and_counts_unread() {
    let net: Arc<dyn Transport> = Arc::new(Memory::default());
    let ((_hd, mut h), (_gd, _unused), _hp, ticket) = host_and_guest(net.clone());
    h.config.collab_name = "Host".into();
    let (_ad, mut a) = joined(&net, &ticket, "Ann");
    let sid = a.collab.sessions[0].id;
    run(&mut a, Op::Chat(sid, "too early".into()));
    assert!(
        chat_of(&a).is_empty(),
        "nothing is sent before the host answers"
    );
    assert!(said(&a).contains("not connected"), "{}", said(&a));
    let (_bd, mut b) = joined(&net, &ticket, "Ben");
    assert!(pump_all(&mut [&mut h, &mut a, &mut b], 10, |s| s
        .iter()
        .all(
            |x| conn(x) == Conn::Connected && x.collab.sessions[0].peers.len() == 2
        )));
    run(&mut a, Op::Chat(sid, "  hello\nall \u{7} ".into()));
    run(&mut a, Op::Chat(sid, "   ".into()));
    run(&mut a, Op::Chat(sid, "x".repeat(wire::MAX_TEXT + 1)));
    assert!(said(&a).contains("too long"), "{}", said(&a));
    assert!(
        chat_of(&a).is_empty(),
        "a guest shows its message once the host took it"
    );
    assert!(pump_all(&mut [&mut h, &mut a, &mut b], 10, |s| chat_of(
        s[1]
    )
    .len()
        == 1));
    assert_eq!(chat_of(&a), [("Ann".into(), "hello\nall".into(), true)]);
    assert_eq!(a.collab.unread(), 0, "own messages are read");
    assert!(pump_all(&mut [&mut h, &mut a, &mut b], 10, |s| chat_of(
        s[0]
    )
    .len()
        == 1
        && chat_of(s[2]).len() == 1));
    assert_eq!(chat_of(&b), [("Ann".into(), "hello\nall".into(), false)]);
    assert_eq!((h.collab.unread(), b.collab.unread()), (1, 1));
    let hid = h.collab.sessions[0].id;
    run(&mut h, Op::Chat(hid, "hi Ann".into()));
    assert!(pump_all(&mut [&mut h, &mut a, &mut b], 10, |s| chat_of(
        s[1]
    )
    .len()
        == 2
        && chat_of(s[2]).len() == 2));
    assert_eq!(chat_of(&a)[1], ("Host".into(), "hi Ann".into(), false));
    let m = &a.collab.sessions[0].chat[1];
    assert_eq!(m.note.color, my_color(&h.config));
    h.collab.mark_read();
    assert_eq!(h.collab.unread(), 0);
    for i in 0..MAX_CHAT + 5 {
        run(&mut h, Op::Chat(hid, format!("m{i}")));
    }
    assert_eq!(
        h.collab.sessions[0].chat.len(),
        MAX_CHAT,
        "only the newest are kept"
    );
    assert_eq!(
        h.collab.sessions[0]
            .chat
            .back()
            .map(|m| m.note.text.as_str()),
        Some(format!("m{}", MAX_CHAT + 4).as_str())
    );
}

fn hello(t: &Ticket) -> Frame {
    Frame::Hello {
        version: wire::VERSION,
        note: t.note,
        token: t.token,
        proof: [0; 32],
    }
}

fn presence_of(id: u64) -> Frame {
    Frame::Presence(wire::Presence {
        id,
        name: "raw".into(),
        color: [1, 1, 1],
        item: None,
        top: None,
        sel: None,
        host: false,
    })
}

fn wire_note(from: u64, text: &str) -> wire::Note {
    wire::Note {
        from,
        name: "raw".into(),
        color: [1, 1, 1],
        at: 0,
        text: text.into(),
    }
}

#[test]
fn chat_and_comments_from_a_guest_are_rate_limited_checked_and_capped() {
    let net = Memory::default();
    let ((_hd, mut h), (_gd, mut g), _hp, ticket) = host_and_guest(Arc::new(net.clone()));
    let t = Ticket::parse(&ticket).expect("ticket");
    let (x, _xrx) = raw_peer(&net, &t.addr);
    x.send(0, &hello(&t));
    x.send(0, &presence_of(7));
    assert!(pump(&mut h, &mut g, 5, |h, _| remote(h).is_some()));
    x.send(0, &Frame::Chat(wire_note(8, "spoofed sender")));
    for i in 0..3 * TALK_PER_SEC {
        x.send(0, &Frame::Chat(wire_note(7, &format!("flood {i}"))));
    }
    assert!(!pump(&mut h, &mut g, 1, |h, _| chat_of(h).len() > TALK_PER_SEC));
    let got = chat_of(&h);
    assert_eq!(got.len(), TALK_PER_SEC, "{got:?}");
    assert!(got.iter().all(|m| m.1.starts_with("flood")));
    std::thread::sleep(Duration::from_millis(1100));
    let mut d = crate::docs::Doc::scratch("abc");
    d.share().expect("share");
    let pos = || d.collab_sticky(0).expect("pos");
    let new = |id: u64, item: u32| {
        Frame::Comment(wire::CommentOp::New(
            id,
            wire::Anchor::Text(item, pos(), pos()),
            wire_note(7, "c"),
        ))
    };
    x.send(0, &new(1, 99));
    x.send(0, &new(2, 0));
    x.send(0, &new(2, 0));
    x.send(
        0,
        &Frame::Comment(wire::CommentOp::Reply(55, wire_note(7, "to nothing"))),
    );
    x.send(
        0,
        &Frame::Comment(wire::CommentOp::Reply(2, wire_note(9, "not me"))),
    );
    assert!(pump(&mut h, &mut g, 5, |h, _| !h.collab.sessions[0]
        .comments
        .is_empty()));
    assert!(!pump(&mut h, &mut g, 1, |h, _| h.collab.sessions[0]
        .comments
        .len()
        > 1));
    let c = &h.collab.sessions[0].comments;
    assert_eq!(
        (c.len(), c[0].id, c[0].thread.len()),
        (1, 2, 1),
        "unknown note, duplicate id, reply to nothing and a stranger's reply are dropped"
    );
    let hp = h.collab.sessions[0].items[0].path.clone();
    for _ in 1..MAX_COMMENTS {
        select(&mut h, &hp, 0, 1);
        run(&mut h, Op::StartComment);
        run(&mut h, Op::PostComment);
    }
    assert_eq!(h.collab.sessions[0].comments.len(), MAX_COMMENTS);
    select(&mut h, &hp, 0, 1);
    run(&mut h, Op::StartComment);
    run(&mut h, Op::PostComment);
    assert!(said(&h).contains("too many comments"), "{}", said(&h));
    x.send(0, &new(3, 0));
    assert!(!pump(&mut h, &mut g, 1, |h, _| h.collab.sessions[0]
        .comments
        .len()
        > MAX_COMMENTS));
}

fn select(st: &mut AppState, p: &std::path::Path, a: usize, b: usize) {
    let v = st.docs.get(p).expect("doc").version;
    let t = st.tabs.active_tab_mut().expect("tab");
    t.set_sel(Selections::new(
        vec![crate::editor::selection::Sel::new(a, b)],
        0,
    ));
    t.sel_version = v;
}

fn ranges(st: &AppState) -> Vec<(String, Option<String>, usize)> {
    let s = &st.collab.sessions[0];
    s.comments
        .iter()
        .map(|c| {
            let quote = c.range.and_then(|(a, b)| {
                let it = match &c.anchor {
                    wire::Anchor::Text(i, ..) => s.items.iter().find(|it| it.id == *i)?,
                    wire::Anchor::Pdf(..) => return None,
                };
                st.docs.get(&it.path)?.text.get(a..b).map(str::to_string)
            });
            (c.thread[0].text.clone(), quote, c.thread.len())
        })
        .collect()
}

#[test]
fn a_comment_follows_edits_and_its_replies_and_resolve_reach_everyone() {
    let net: Arc<dyn Transport> = Arc::new(Memory::default());
    let ((_hd, mut h), (_gd, _unused), hp, ticket) = host_and_guest(net.clone());
    let (_ad, mut a) = joined(&net, &ticket, "Ann");
    assert!(pump(&mut h, &mut a, 10, |h, a| conn(a) == Conn::Connected
        && text(a, &a.collab.sessions[0].path) == text(h, &hp)));
    run(&mut h, Op::StartComment);
    assert!(h.collab.draft.is_none());
    assert!(said(&h).contains("Select"), "{}", said(&h));
    select(&mut h, &hp, 7, 12);
    run(&mut h, Op::StartComment);
    let draft = h.collab.draft.as_mut().expect("draft");
    assert_eq!(draft.quote, "first");
    draft.text = "why first?".into();
    run(&mut h, Op::PostComment);
    assert!(h.collab.draft.is_none());
    poll(&mut h);
    assert_eq!(ranges(&h), [("why first?".into(), Some("first".into()), 1)]);
    assert!(pump(&mut h, &mut a, 10, |_, a| !a.collab.sessions[0]
        .comments
        .is_empty()));
    assert_eq!(ranges(&a), [("why first?".into(), Some("first".into()), 1)]);

    type_in(&mut h, &hp, 0, "HOST ");
    let ap = a.collab.sessions[0].path.clone();
    type_in(&mut a, &ap, 0, "ann ");
    assert!(
        pump(&mut h, &mut a, 10, |h, a| own(h) == own(a)
            && ranges(h)[0].1.as_deref() == Some("first")
            && ranges(a)[0].1.as_deref() == Some("first")),
        "the range follows both people's edits: {:?} {:?}",
        ranges(&h),
        ranges(&a)
    );

    let (sid, cid) = (a.collab.sessions[0].id, a.collab.sessions[0].comments[0].id);
    run(&mut a, Op::Reply(sid, cid, "because".into()));
    assert!(pump(&mut h, &mut a, 10, |h, _| ranges(h)[0].2 == 2));
    assert_eq!(h.collab.sessions[0].comments[0].thread[1].name, "Ann");

    let (_bd, mut b) = joined(&net, &ticket, "Ben");
    assert!(
        pump_all(&mut [&mut h, &mut a, &mut b], 10, |s| ranges(s[2])
            .first()
            .map(|r| r.2)
            == Some(2)),
        "a late guest gets the open comments"
    );
    let bid = b.collab.sessions[0].id;
    run(&mut b, Op::ShowComment(bid, cid));
    assert_eq!(b.collab.focus, Some(cid));

    let hid = h.collab.sessions[0].id;
    let bid = b.collab.sessions[0].id;
    run(&mut b, Op::Resolve(bid, cid));
    assert!(said(&b).contains("author or the host"), "{}", said(&b));
    run(&mut h, Op::Resolve(hid, cid));
    assert!(h.collab.sessions[0].comments.is_empty());
    assert!(pump_all(&mut [&mut h, &mut a, &mut b], 10, |s| s
        .iter()
        .all(|x| x.collab.sessions[0].comments.is_empty())));

    select(&mut h, &hp, 0, 4);
    run(&mut h, Op::StartComment);
    if let Some(d) = h.collab.draft.as_mut() {
        d.text = "gone at the end".into();
    }
    run(&mut h, Op::PostComment);
    assert!(pump(&mut h, &mut a, 10, |_, a| a.collab.sessions[0]
        .comments
        .len()
        == 1));
    run(&mut h, Op::Stop(hid));
    assert!(pump(&mut h, &mut a, 10, |_, a| conn(a) == Conn::Ended));
    assert!(
        a.collab.sessions[0].comments.is_empty(),
        "comments live only while the share is active"
    );
}

const PDF: &[u8] = b"%PDF-1.4 not really a pdf, only bytes to hash";

fn key_of(st: &mut AppState, p: &std::path::Path) -> [u8; 32] {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let w = st.waker.clone();
        if let Some(k) = pdf_key(&mut st.collab, p, &w) {
            return k;
        }
        assert!(Instant::now() < end, "hashed in the background");
        poll(st);
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn pdf_highlights_and_comments_match_the_same_file_on_both_sides() {
    let net: Arc<dyn Transport> = Arc::new(Memory::default());
    let ((_hd, mut h), dir, ticket) = host_folder(net.clone(), &[("Project/a.md", "a\n")]);
    let hpdf = dir.join("paper.pdf");
    std::fs::write(&hpdf, PDF).expect("pdf");
    let (gd, mut g) = joined(&net, &ticket, "Ann");
    assert!(pump(&mut h, &mut g, 10, |_, g| conn(g) == Conn::Connected));
    assert_eq!(rels(&g), ["a.md"]);
    let gpdf = gd.path().join("mine.pdf");
    std::fs::write(&gpdf, PDF).expect("pdf");
    let other = gd.path().join("other.pdf");
    std::fs::write(&other, b"%PDF other").expect("pdf");
    let k = key_of(&mut h, &hpdf);
    assert_eq!(key_of(&mut g, &gpdf), k);
    assert_ne!(key_of(&mut g, &other), k);
    assert_eq!(pdf_session(&h.collab, &hpdf), Some(h.collab.sessions[0].id));
    assert_eq!(
        pdf_session(&g.collab, &gpdf),
        Some(g.collab.sessions[0].id),
        "the only active share"
    );
    let rects = vec![(1, [10.0, 20.0, 110.0, 32.0])];
    run(&mut h, Op::CommentPdf(hpdf.clone(), rects.clone(), true));
    run(&mut g, Op::CommentPdf(gpdf.clone(), rects, false));
    g.collab.draft.as_mut().expect("draft").text = "see page 2".into();
    run(&mut g, Op::PostComment);
    assert!(pump(&mut h, &mut g, 10, |h, g| pdf_comments(&h.collab, &k)
        .count()
        == 2
        && pdf_comments(&g.collab, &k).count() == 2));
    let mut texts: Vec<String> = pdf_comments(&g.collab, &k)
        .map(|(_, c)| c.thread[0].text.clone())
        .collect();
    texts.sort();
    assert_eq!(texts, ["", "see page 2"], "a highlight has no text");
    let ko = key_of(&mut g, &other);
    assert!(pdf_comments(&g.collab, &ko).next().is_none());
}

#[test]
fn iroh_on_loopback_carries_chat_and_comments() {
    let net: Arc<dyn Transport> = Arc::new(Iroh::new(true).expect("runtime"));
    let ((_hd, mut h), (_gd, mut g), hp, ticket) = host_and_guest(net);
    run(&mut g, Op::Join(ticket));
    let t0 = Instant::now();
    assert!(pump(&mut h, &mut g, 20, |h, g| conn(g) == Conn::Connected
        && text(g, &g.collab.sessions[0].path) == text(h, &hp)));
    let gid = g.collab.sessions[0].id;
    run(&mut g, Op::Chat(gid, "over QUIC".into()));
    select(&mut h, &hp, 0, 6);
    run(&mut h, Op::StartComment);
    h.collab.draft.as_mut().expect("draft").text = "title".into();
    run(&mut h, Op::PostComment);
    assert!(pump(&mut h, &mut g, 20, |h, g| chat_of(h).len() == 1
        && ranges(g).first().and_then(|r| r.1.clone()).as_deref()
            == Some("# Plan")));
    println!(
        "iroh loopback: join, one chat message and one comment in {:?}",
        t0.elapsed()
    );
}

#[test]
#[ignore = "timing; run with --ignored --nocapture"]
fn placing_100_comments_on_a_1_mb_note_timing() {
    let big = "word ".repeat(200_000);
    let (_hd, mut h) = state_with(&[("Plan.md", big.as_str())]);
    h.collab.transport = Some(Arc::new(Memory::default()));
    crate::test_support::activate_tab(&mut h, "Plan.md");
    let p = h.vault_path("Plan.md");
    h.docs.open(&p).expect("open");
    run(&mut h, Op::Share);
    for i in 0..MAX_COMMENTS {
        select(&mut h, &p, i * 9000, i * 9000 + 4);
        run(&mut h, Op::StartComment);
        run(&mut h, Op::PostComment);
    }
    poll(&mut h);
    type_in(&mut h, &p, 0, "x");
    let t0 = Instant::now();
    h.collab.sessions[0].place_comments(&mut h.docs);
    let mapped = t0.elapsed();
    for c in &mut h.collab.sessions[0].comments {
        c.range = None;
    }
    type_in(&mut h, &p, 0, "y");
    let t0 = Instant::now();
    while h.collab.sessions[0].place_comments(&mut h.docs) {}
    let resolved = t0.elapsed();
    assert!(
        h.collab.sessions[0]
            .comments
            .iter()
            .all(|c| c.range.is_some())
    );
    println!(
        "100 comments on a 1 MB note: mapped through an edit {mapped:?}, placed from their CRDT positions (arrival) {resolved:?}"
    );
}

#[test]
fn a_guest_cannot_speak_as_another_and_names_come_from_its_presence() {
    let net = Memory::default();
    let ((_hd, mut h), (_gd, mut g), _hp, ticket) = host_and_guest(Arc::new(net.clone()));
    let t = Ticket::parse(&ticket).expect("ticket");
    let (x, xrx) = raw_peer(&net, &t.addr);
    x.send(0, &hello(&t));
    x.send(0, &presence_of(7));
    assert!(pump(&mut h, &mut g, 5, |h, _| remote(h).is_some()));
    let (y, _yrx) = raw_peer(&net, &t.addr);
    y.send(0, &hello(&t));
    y.send(0, &presence_of(7));
    y.send(0, &Frame::Chat(wire_note(7, "I am x")));
    let host_id = h.collab.me;
    y.send(0, &Frame::Chat(wire_note(host_id, "I am the host")));
    let mut fake = wire_note(7, "labelled");
    (fake.name, fake.color) = ("Hostess".into(), [9, 9, 9]);
    x.send(0, &Frame::Chat(fake));
    assert!(pump(&mut h, &mut g, 5, |h, _| !chat_of(h).is_empty()));
    assert!(!pump(&mut h, &mut g, 1, |h, _| chat_of(h).len() > 1));
    assert_eq!(
        chat_of(&h),
        [("raw".into(), "labelled".into(), false)],
        "the id another connection holds is refused; the name is the presence's"
    );
    assert_eq!(h.collab.sessions[0].chat[0].note.color, [1, 1, 1]);
    let echoed = xrx.try_iter().any(|e| {
        matches!(e, NetEvent::Frame(_, Incoming::Chat(n)) if n.name == "raw" && n.text == "labelled")
    });
    assert!(
        echoed,
        "relayed with the corrected name, back to the sender too"
    );
}

#[test]
fn a_guest_over_the_rate_is_told_and_sends_nothing() {
    let net: Arc<dyn Transport> = Arc::new(Memory::default());
    let ((_hd, mut h), (_gd, _unused), _hp, ticket) = host_and_guest(net.clone());
    let (_ad, mut a) = joined(&net, &ticket, "Ann");
    assert!(pump(&mut h, &mut a, 10, |_, a| conn(a) == Conn::Connected));
    let sid = a.collab.sessions[0].id;
    for i in 0..TALK_PER_SEC + 3 {
        run(&mut a, Op::Chat(sid, format!("m{i}")));
    }
    assert!(said(&a).contains("Slow down"), "{}", said(&a));
    assert!(pump(&mut h, &mut a, 10, |h, a| chat_of(h).len()
        == TALK_PER_SEC
        && chat_of(a).len() == TALK_PER_SEC));
    assert!(
        !pump(&mut h, &mut a, 1, |h, _| chat_of(h).len() > TALK_PER_SEC),
        "the guest and the host agree"
    );
}

#[test]
fn placing_comments_from_their_positions_is_spread_over_polls() {
    let big = "word ".repeat(200_000);
    let (_hd, mut h) = state_with(&[("Plan.md", big.as_str())]);
    h.collab.transport = Some(Arc::new(Memory::default()));
    crate::test_support::activate_tab(&mut h, "Plan.md");
    let p = h.vault_path("Plan.md");
    h.docs.open(&p).expect("open");
    run(&mut h, Op::Share);
    for i in 0..40 {
        select(&mut h, &p, i * 20000 + 5, i * 20000 + 9);
        run(&mut h, Op::StartComment);
        run(&mut h, Op::PostComment);
    }
    let placed = |h: &AppState| {
        h.collab.sessions[0]
            .comments
            .iter()
            .filter(|c| c.range.is_some())
            .count()
    };
    let t0 = Instant::now();
    let more = h.collab.sessions[0].place_comments(&mut h.docs);
    let one = t0.elapsed();
    let first = placed(&h);
    assert!(
        more && (1..40).contains(&first),
        "one poll places a few: {first} in {one:?}"
    );
    let mut polls = 1;
    while h.collab.sessions[0].place_comments(&mut h.docs) {
        polls += 1;
        assert!(polls < 1000);
    }
    assert_eq!(placed(&h), 40);
    assert!(
        h.collab.sessions[0]
            .comments
            .iter()
            .all(|c| c.line == Some(0))
    );
    println!("first poll placed {first} of 40 in {one:?}; all placed after {polls} polls");
}

#[test]
#[ignore = "timing; run with --ignored --nocapture"]
fn comment_lines_at_the_end_of_a_5_mb_note_timing() {
    let big = "a line of words\n".repeat(5 * 1024 * 1024 / 16 - 16);
    let (_hd, mut h) = state_with(&[("Plan.md", big.as_str())]);
    h.collab.transport = Some(Arc::new(Memory::default()));
    crate::test_support::activate_tab(&mut h, "Plan.md");
    let p = h.vault_path("Plan.md");
    h.docs.open(&p).expect("open");
    run(&mut h, Op::Share);
    let end = big.len();
    for i in 0..MAX_COMMENTS {
        let a = end - 16 * (i + 1);
        select(&mut h, &p, a, a + 4);
        run(&mut h, Op::StartComment);
        run(&mut h, Op::PostComment);
    }
    while h.collab.sessions[0].place_comments(&mut h.docs) {}
    let text = &h.docs.get(&p).expect("doc").text;
    let t0 = Instant::now();
    let before: usize = h.collab.sessions[0]
        .comments
        .iter()
        .filter_map(|c| Some(text.get(..c.range?.0)?.matches('\n').count()))
        .sum();
    let scan = t0.elapsed();
    type_in(&mut h, &p, 0, "x\n");
    let t0 = Instant::now();
    h.collab.sessions[0].place_comments(&mut h.docs);
    let placed = t0.elapsed();
    let t0 = Instant::now();
    let after: usize = h.collab.sessions[0]
        .comments
        .iter()
        .filter_map(|c| c.line)
        .sum();
    let read = t0.elapsed();
    assert_eq!(after, before + MAX_COMMENTS);
    println!(
        "100 comments at the end of a 5 MB note, line numbers per frame: prefix scan (before) {scan:?}, stored line (after) {read:?}; once per edit: map + line index {placed:?}"
    );
}

fn host_quits(net_h: Arc<dyn Transport>, net_g: Arc<dyn Transport>) {
    let ((_hd, mut h), (_gd, mut g), _hp, ticket) = host_and_guest(net_h);
    g.collab.transport = Some(net_g);
    run(&mut g, Op::Join(ticket));
    let copy = g.collab.sessions[0].path.clone();
    assert!(pump(&mut h, &mut g, 20, |_, g| conn(g) == Conn::Connected
        && text(g, &copy).starts_with("# Plan")));
    let t0 = Instant::now();
    shutdown(&mut h, EXIT_BUDGET);
    let took = t0.elapsed();
    assert!(
        took < EXIT_BUDGET + Duration::from_millis(100),
        "exit waited {took:?}"
    );
    assert!(h.collab.sessions.is_empty());
    drop(h);
    let t0 = Instant::now();
    let end = t0 + Duration::from_secs(10);
    while conn(&g) != Conn::Ended && Instant::now() < end {
        poll(&mut g);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(
        conn(&g),
        Conn::Ended,
        "the same as Stop sharing, not a lost connection"
    );
    assert!(
        said(&g).contains("the host stopped sharing"),
        "{}",
        said(&g)
    );
    println!(
        "host quit: exit took {took:?}, the guest knew after {:?}",
        t0.elapsed()
    );
}

#[test]
fn a_host_quitting_the_app_ends_the_share_for_guests() {
    let net: Arc<dyn Transport> = Arc::new(Memory::default());
    host_quits(net.clone(), net);
}

#[test]
fn a_host_quitting_over_iroh_ends_the_share_within_the_exit_budget() {
    host_quits(
        Arc::new(Iroh::new(true).expect("runtime")),
        Arc::new(Iroh::new(true).expect("runtime")),
    );
}

fn last_remote_step(st: &AppState, p: &std::path::Path) -> Option<(usize, u64)> {
    let d = st.docs.get(p)?;
    let h = d.history()?;
    (0..h.undo_groups())
        .rev()
        .find_map(|k| match h.undo_step(k)?.origin {
            crate::editor::transaction::Origin::Remote(id) => Some((k, id)),
            _ => None,
        })
}

#[test]
fn the_host_undoes_a_guests_change_the_guest_is_told_and_takes_it_back() {
    let net = Memory::default();
    let ((_hd, mut h), (_gd, mut g), hp, ticket) = host_and_guest(Arc::new(net.clone()));
    g.config.collab_name = "Bob".into();
    run(&mut g, Op::Join(ticket.clone()));
    let gp = g.collab.sessions[0].path.clone();
    assert!(pump(&mut h, &mut g, 10, |h, g| conn(g) == Conn::Connected
        && !h.collab.sessions[0].peers.is_empty()
        && text(g, &gp) == text(h, &hp)));
    type_in(&mut g, &gp, 0, "Bob says ");
    assert!(pump(&mut h, &mut g, 10, |h, _| text(h, &hp)
        .starts_with("Bob says ")));
    let (k, bob) = last_remote_step(&h, &hp).expect("Bob's step");
    assert_eq!(bob, g.collab.me, "the host knows who made the step");
    assert_eq!(
        h.docs.get(&hp).and_then(|d| d.history()?.peer_name(bob)),
        Some("Bob")
    );
    let v = h.docs.get(&hp).expect("doc").version;
    crate::change_history::selective_undo(&mut h.core_mut(), &hp, k, v, false);
    let plain = "# Plan\nfirst line\n";
    let told = |g: &AppState| {
        g.notice
            .as_ref()
            .is_some_and(|n| n.text.contains("undid your change"))
    };
    let end = Instant::now() + Duration::from_secs(10);
    while !(text(&g, &gp) == plain && told(&g)) {
        assert!(Instant::now() < end, "the guest is told");
        crate::change_history::poll(&mut h);
        poll(&mut h);
        poll(&mut g);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(text(&h, &hp), plain);
    let Some((label, cmd)) = g.notice.as_ref().and_then(|n| n.action.clone()) else {
        panic!("Take back")
    };
    assert_eq!(label, "Take back");
    assert!(execute(&mut g, cmd).is_none());
    let end = Instant::now() + Duration::from_secs(10);
    while !text(&h, &hp).starts_with("Bob says ") {
        assert!(Instant::now() < end, "taken back for everyone");
        crate::change_history::poll(&mut g);
        poll(&mut h);
        poll(&mut g);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(text(&g, &gp), text(&h, &hp));

    let t = Ticket::parse(&ticket).expect("ticket");
    let (x, _xrx) = raw_peer(&net, &t.addr);
    x.send(0, &hello(&t));
    x.send(0, &presence_of(7));
    let mut forged = crate::docs::Doc::scratch("");
    forged.share().expect("share");
    forged.apply_edit(0..0, "evil ");
    for update in forged.collab_take_updates() {
        x.send(
            0,
            &Frame::Reverted(wire::Reverted {
                item: 0,
                by: h.collab.me,
                targets: vec![g.collab.me],
                what: "forged".into(),
                update,
            }),
        );
    }
    assert!(!pump(&mut h, &mut g, 1, |h, g| text(h, &hp)
        .contains("evil")
        || text(g, &gp).contains("evil")
        || g.notice.as_ref().is_some_and(|n| n.text.contains("forged"))));
}

#[test]
fn notes_added_after_a_peer_arrived_still_know_its_name() {
    let net: Arc<dyn Transport> = Arc::new(Memory::default());
    let ((_hd, mut h), dir, ticket) = host_folder(net.clone(), &[("Project/a.md", "a\n")]);
    h.config.collab_name = "Hana".into();
    let (_gd, mut g) = state_with(&[]);
    g.collab.transport = Some(net);
    g.config.collab_name = "Bob".into();
    run(&mut g, Op::Join(ticket));
    let root = g.collab.sessions[0].path.clone();
    assert!(pump(&mut h, &mut g, 10, |h, g| conn(g) == Conn::Connected
        && !h.collab.sessions[0].peers.is_empty()
        && !g.collab.sessions[0].peers.is_empty()));
    let later = dir.join("later.md");
    std::fs::write(&later, "made later\n").expect("write");
    fs_changed(&mut h, &later);
    fs_changed(&mut h, &later);
    let gl = root.join("later.md");
    assert!(pump(&mut h, &mut g, 10, |_, g| text(g, &gl) == "made later\n"));
    type_in(&mut g, &gl, 0, "B");
    type_in(&mut h, &later, 0, "H");
    let (bob, hana) = (g.collab.me, h.collab.me);
    let named = |st: &AppState, p: &std::path::Path, id: u64, who: &str| {
        st.docs
            .get(p)
            .and_then(|d| d.history()?.peer_name(id).map(|n| n == who))
            .unwrap_or(false)
    };
    assert!(pump(&mut h, &mut g, 10, |h, g| named(
        h, &later, bob, "Bob"
    ) && named(
        g, &gl, hana, "Hana"
    )));
}

#[test]
fn a_left_guests_id_stays_reserved_for_that_guest() {
    let net = Memory::default();
    let ((_hd, mut h), (_gd, mut g), hp, ticket) = host_and_guest(Arc::new(net.clone()));
    g.config.collab_name = "Bob".into();
    run(&mut g, Op::Join(ticket.clone()));
    let bob = g.collab.me;
    let named = |h: &AppState, who: &str| {
        h.collab.sessions[0]
            .peers
            .iter()
            .any(|p| p.id == bob && p.name == who)
    };
    assert!(pump(&mut h, &mut g, 10, |h, _| named(h, "Bob")));
    let in_history = |h: &AppState| {
        let known = h.docs.get(&hp).and_then(|d| d.history()?.peer_name(bob));
        known == Some("Bob")
    };
    assert!(
        in_history(&h),
        "a guest who leaves at once is known by name"
    );
    let id = g.collab.sessions[0].id;
    run(&mut g, Op::Stop(id));
    assert!(pump(&mut h, &mut g, 10, |h, _| h.collab.sessions[0]
        .peers
        .is_empty()));
    let t = Ticket::parse(&ticket).expect("ticket");
    let (x, _xrx) = raw_peer(&net, &t.addr);
    x.send(0, &hello(&t));
    x.send(0, &presence_of(bob));
    assert!(
        !pump(&mut h, &mut g, 1, |h, _| named(h, "raw")),
        "another connection cannot take Bob's id"
    );
    assert!(in_history(&h));
    run(&mut g, Op::Join(ticket));
    assert!(
        pump(&mut h, &mut g, 10, |h, _| named(h, "Bob")),
        "Bob himself comes back under his id"
    );
}

#[test]
fn an_unnamed_peer_is_guest_with_a_short_id_from_its_seed() {
    let mut c = iron_sheets_core::config::AppConfig::default();
    assert_eq!(super::my_name(&c), "Guest");
    c.collab_seed = 0xABCD_1234;
    assert_eq!(super::my_name(&c), "Guest 1234");
    c.collab_name = "Ada".into();
    assert_eq!(super::my_name(&c), "Ada");
}

#[test]
fn a_guest_who_comes_and_goes_between_two_frames_is_known_by_name() {
    let net = Memory::default();
    let ((_hd, mut h), (_gd, _g), hp, ticket) = host_and_guest(Arc::new(net.clone()));
    let t = Ticket::parse(&ticket).expect("ticket");
    let (x, _xrx) = raw_peer(&net, &t.addr);
    x.send(0, &hello(&t));
    x.send(0, &presence_of(77));
    std::thread::sleep(Duration::from_millis(100));
    drop(x);
    std::thread::sleep(Duration::from_millis(100));
    poll(&mut h);
    let doc = h.docs.get(&hp).expect("doc");
    assert_eq!(doc.history().and_then(|d| d.peer_name(77)), Some("raw"));
}
