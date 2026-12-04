mod common;
use common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::core::collab::net::Memory;
use iron_sheets::core::collab::session::{Conn, Op};
use iron_sheets::core::editor::action::{EditAction, perform};
use iron_sheets::core::editor::selection::{Sel, Selections};
use iron_sheets::state::AppState;
use std::sync::Arc;
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn conn(h: &mut H) -> Option<Conn> {
    st(h).collab.sessions.first().map(|s| s.conn.clone())
}

fn until(a: &mut H, b: &mut H, what: &str, done: impl Fn(&mut H, &mut H) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done(a, b) {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        a.step();
        b.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    settle(a);
    settle(b);
}

fn peer_sel(h: &mut H) -> Option<(usize, usize)> {
    st(h).collab.sessions.first()?.remote.as_ref()?.sel
}

fn text(h: &mut H, i: usize) -> String {
    let s = st(h);
    let p = s.collab.sessions[i].path.clone();
    s.docs.get(&p).map(|d| d.text.clone()).unwrap_or_default()
}

#[test]
fn share_join_edit_and_the_host_leaving() {
    let net = Arc::new(Memory::default());
    let (fh, fg) = (Fx::new(), Fx::new());
    let mut h = harness(fh.opts(vec![fh.notes()]));
    let mut g = harness(fg.opts(vec![fg.notes()]));
    st(&mut h).collab.transport = Some(net.clone());
    st(&mut g).collab.transport = Some(net);
    let plan = fh.notes().join("Ideas.md");
    st(&mut h).commands.push(Command::OpenPath {
        path: plan,
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    st(&mut h).commands.push(Command::Collab(Op::Share));
    until(&mut h, &mut g, "the ticket", |h, _| {
        conn(h) == Some(Conn::Waiting)
    });
    shot(&mut h, "collab_host_waiting");
    let ticket = st(&mut h).collab.sessions[0]
        .ticket
        .clone()
        .expect("ticket");

    st(&mut g).commands.push(Command::Collab(Op::OpenPanel));
    settle(&mut g);
    st(&mut g).collab.join_text = ticket.clone();
    st(&mut g).commands.push(Command::Collab(Op::Join(ticket)));
    until(&mut h, &mut g, "connected", |h, g| {
        conn(h) == Some(Conn::Connected)
            && conn(g) == Some(Conn::Connected)
            && text(g, 0) == text(h, 0)
    });
    assert!(text(&mut g, 0).starts_with("# Ideas"));
    let gs = st(&mut g);
    assert_eq!(
        gs.tabs.active_path(),
        Some(gs.collab.sessions[0].path.as_path()),
        "the joined copy is the active tab"
    );
    shot(&mut g, "collab_guest_connected");
    shot(&mut h, "collab_host_connected");
    assert!(
        !wants_immediate_repaint(&h) && !wants_immediate_repaint(&g),
        "connected and idle: no repaint loop"
    );

    let p = st(&mut h).collab.sessions[0].path.clone();
    let hs = st(&mut h);
    let v = hs.docs.get(&p).expect("doc").version;
    let t = hs.tabs.active_tab_mut().expect("tab");
    t.set_sel(Selections::new(vec![Sel::new(15, 22)], 0));
    t.sel_version = v;
    until(&mut h, &mut g, "the host's selection", |_, g| {
        peer_sel(g) == Some((15, 22))
    });
    assert!(g.query_by_label("2 people").is_some(), "who is in the note");
    shot(&mut g, "collab_presence_panel");
    st(&mut g).collab.panel = false;
    settle(&mut g);
    shot(&mut g, "collab_presence");
    assert!(
        !wants_immediate_repaint(&h) && !wants_immediate_repaint(&g),
        "presence sent: idle again"
    );

    let d = st(&mut h).docs.get_mut(&p).expect("doc");
    perform(
        d,
        &Selections::caret(0),
        &EditAction::Insert("from host ".into()),
        true,
    )
    .expect("typed");
    until(&mut h, &mut g, "the host's edit", |_, g| {
        text(g, 0).starts_with("from host # Ideas")
    });
    until(&mut h, &mut g, "the selection to follow", |_, g| {
        peer_sel(g) == Some((25, 32))
    });
    assert_eq!(&text(&mut g, 0)[25..32], "Welcome");
    st(&mut g).config.show_line_numbers = true;
    settle(&mut g);
    shot(&mut g, "collab_presence_moved");

    let id = st(&mut h).collab.sessions[0].id;
    st(&mut h).commands.push(Command::Collab(Op::Stop(id)));
    until(&mut h, &mut g, "the host leaving", |_, g| {
        matches!(conn(g), Some(Conn::PeerLeft(_)))
    });
    assert!(
        st(&mut g)
            .notice
            .as_ref()
            .is_some_and(|n| n.action.as_ref().is_some_and(|(l, _)| *l == "Retry")),
        "a toast with Retry"
    );
    shot(&mut g, "collab_guest_host_left");
}
