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
    st(h).collab.sessions.first()?.peers.first()?.sel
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

fn until_all(hs: &mut [&mut H], what: &str, done: impl Fn(&mut [&mut H]) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done(hs) {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        for h in hs.iter_mut() {
            h.step();
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    for h in hs.iter_mut() {
        settle(h);
    }
}

fn names(h: &mut H) -> Vec<String> {
    let mut n: Vec<String> = st(h)
        .collab
        .sessions
        .first()
        .map(|s| s.peers.iter().map(|p| p.name.clone()).collect())
        .unwrap_or_default();
    n.sort();
    n
}

fn type_at(h: &mut H, at: usize, s: &str) {
    let st = st(h);
    let p = st.collab.sessions[0].path.clone();
    let d = st.docs.get_mut(&p).expect("doc");
    perform(
        d,
        &Selections::caret(at),
        &EditAction::Insert(s.into()),
        true,
    )
    .expect("typed");
}

#[test]
fn two_guests_edit_together_and_one_leaves_cleanly() {
    let net = Arc::new(Memory::default());
    let (fh, fa, fb) = (Fx::new(), Fx::new(), Fx::new());
    let mut h = harness(fh.opts(vec![fh.notes()]));
    let mut a = harness(fa.opts(vec![fa.notes()]));
    let mut b = harness(fb.opts(vec![fb.notes()]));
    for (x, name) in [(&mut h, "Hana"), (&mut a, "Ann"), (&mut b, "Ben")] {
        st(x).collab.transport = Some(net.clone());
        st(x).config.collab_name = name.into();
    }
    st(&mut h).commands.push(Command::OpenPath {
        path: fh.notes().join("Ideas.md"),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    st(&mut h).commands.push(Command::Collab(Op::Share));
    until(&mut h, &mut a, "the ticket", |h, _| {
        conn(h) == Some(Conn::Waiting)
    });
    let ticket = st(&mut h).collab.sessions[0]
        .ticket
        .clone()
        .expect("ticket");
    for g in [&mut a, &mut b] {
        st(g)
            .commands
            .push(Command::Collab(Op::Join(ticket.clone())));
    }
    until_all(&mut [&mut h, &mut a, &mut b], "both guests in", |hs| {
        let t = text(hs[0], 0);
        hs.iter_mut()
            .all(|x| conn(x) == Some(Conn::Connected) && text(x, 0) == t)
    });
    type_at(&mut a, 0, "ann ");
    type_at(&mut h, 0, "hana ");
    until_all(&mut [&mut h, &mut a, &mut b], "edits everywhere", |hs| {
        let t = text(hs[0], 0);
        t.contains("ann ") && t.contains("hana ") && hs.iter_mut().all(|x| text(x, 0) == t)
    });
    until_all(&mut [&mut h, &mut a, &mut b], "everyone's presence", |hs| {
        names(hs[0]) == ["Ann", "Ben"]
            && names(hs[1]) == ["Ben", "Hana"]
            && names(hs[2]) == ["Ann", "Hana"]
    });
    assert!(h.query_by_label("Ann").is_some() && h.query_by_label("Ben").is_some());
    assert!(h.query_by_label_contains("Hosting").is_some());
    assert!(
        h.query_by_label("3 people").is_some(),
        "status bar counts everyone"
    );
    shot(&mut h, "collab_host_two_guests");
    st(&mut a).collab.panel = false;
    settle(&mut a);
    shot(&mut a, "collab_guest_shared_tab");

    let bp = st(&mut b).collab.sessions[0].path.clone();
    let dir = bp.parent().expect("shared folder").to_path_buf();
    assert!(st(&mut b).workspace.roots.contains(&dir), "Shared with me");
    assert!(st(&mut b).tabs.find(&bp).is_some());
    let id = st(&mut b).collab.sessions[0].id;
    st(&mut b).commands.push(Command::Collab(Op::Stop(id)));
    settle(&mut b);
    let bs = st(&mut b);
    assert!(!bp.exists() && !dir.exists(), "the copy is deleted");
    assert!(
        !bs.workspace.roots.contains(&dir),
        "the shared folder left the workspace"
    );
    assert!(bs.tabs.find(&bp).is_none(), "its tab is closed");
    assert!(bs.collab.sessions.is_empty());
    shot(&mut b, "collab_guest_left_clean");
    drop(b);

    until_all(&mut [&mut h, &mut a], "the leaver gone", |hs| {
        names(hs[0]) == ["Ann"] && names(hs[1]) == ["Hana"]
    });
    type_at(&mut a, 0, "still ");
    until_all(
        &mut [&mut h, &mut a],
        "the other guest keeps editing",
        |hs| {
            let t = text(hs[0], 0);
            t.starts_with("still ") && text(hs[1], 0) == t
        },
    );
    assert_eq!(conn(&mut a), Some(Conn::Connected));
    shot(&mut h, "collab_host_one_left");
}

#[test]
fn collaboration_menu_shares_the_note_and_opens_the_window() {
    let net = Arc::new(Memory::default());
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.set_size(egui::vec2(1100.0, 760.0));
    st(&mut h).collab.transport = Some(net);
    st(&mut h).commands.push(Command::OpenPath {
        path: fx.notes().join("Ideas.md"),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    h.get_by_label("Collaboration").click();
    settle(&mut h);
    for item in [
        "Share note",
        "Share this note's folder",
        "Share folder...",
        "Join shared note...",
        "Copy ticket",
        "Stop sharing or leave this note",
        "Live collaboration window",
    ] {
        assert!(h.query_by_label(item).is_some(), "menu item {item}");
    }
    assert!(
        h.query_by_label("File").is_some(),
        "its own menu next to File"
    );
    shot(&mut h, "collab_menu");
    h.get_by_label("Share note").click();
    let end = Instant::now() + Duration::from_secs(20);
    while conn(&mut h) != Some(Conn::Waiting) {
        assert!(Instant::now() < end, "listening");
        h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    settle(&mut h);
    assert!(st(&mut h).collab.panel, "the window opens with the share");
    for label in [
        "You",
        "Share",
        "Active shares",
        "Join a share",
        "Copy ticket",
        "Stop sharing",
    ] {
        assert!(h.query_by_label(label).is_some(), "window shows {label}");
    }
    assert!(
        h.query_by_label_contains("Hosting: you share this note")
            .is_some()
    );
    shot(&mut h, "collab_window_host");

    st(&mut h).collab.panel = false;
    settle(&mut h);
    h.get_by_label("Collaboration").click();
    settle(&mut h);
    h.get_by_label("Copy ticket").click();
    let ticket = st(&mut h).collab.sessions[0].ticket.clone();
    let mut copied = false;
    for _ in 0..6 {
        h.step();
        copied |=
            h.output().platform_output.commands.iter().any(
                |c| matches!(c, egui::OutputCommand::CopyText(t) if Some(t) == ticket.as_ref()),
            );
    }
    assert!(copied, "the ticket is on the clipboard");
    settle(&mut h);

    h.get_by_label("Collaboration").click();
    settle(&mut h);
    h.get_by_label("Stop sharing or leave this note").click();
    settle(&mut h);
    assert!(st(&mut h).collab.sessions.is_empty());
    h.get_by_label("Collaboration").click();
    settle(&mut h);
    h.get_by_label("Live collaboration window").click();
    settle(&mut h);
    assert!(h.query_by_label_contains("Nothing is shared").is_some());
    shot(&mut h, "collab_window_empty");
}

fn find_color(h: &mut H, c: [u8; 3]) -> Option<egui::Pos2> {
    let img = {
        let _g = GPU_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        h.render().expect("render")
    };
    let ppp = h.ctx.pixels_per_point();
    img.enumerate_pixels()
        .find(|(_, _, p)| p.0[..3] == c)
        .map(|(x, y, _)| egui::pos2(x as f32 / ppp, y as f32 / ppp))
}

#[test]
fn a_shared_folder_arrives_with_its_paths_and_remote_carets_wear_their_owners_colour() {
    let net = Arc::new(Memory::default());
    let (fh, fg) = (Fx::new(), Fx::new());
    std::fs::write(
        fh.notes().join("Projects").join("main.typ"),
        "= Typst\n\nhello\n",
    )
    .expect("write");
    let mut h = harness(fh.opts(vec![fh.notes()]));
    let mut g = harness(fg.opts(vec![fg.notes()]));
    h.set_size(egui::vec2(1100.0, 760.0));
    g.set_size(egui::vec2(1100.0, 760.0));
    for (x, name, color) in [(&mut h, "Hana", "#ff00aa"), (&mut g, "Gus", "#00b4ff")] {
        st(x).collab.transport = Some(net.clone());
        st(x).config.collab_name = name.into();
        st(x).config.collab_color = color.into();
    }
    let dir = fh.notes().join("Projects");
    st(&mut h).commands.push(Command::OpenPath {
        path: dir.join("main.typ"),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    st(&mut h)
        .commands
        .push(Command::Collab(Op::ShareFolder(dir.clone())));
    until(&mut h, &mut g, "the ticket", |h, _| {
        conn(h) == Some(Conn::Waiting)
    });
    let ticket = st(&mut h).collab.sessions[0]
        .ticket
        .clone()
        .expect("ticket");
    st(&mut g).commands.push(Command::Collab(Op::Join(ticket)));
    until(&mut h, &mut g, "the folder", |_, g| {
        conn(g) == Some(Conn::Connected) && st(g).collab.sessions[0].items.len() == 5
    });
    let root = st(&mut g).collab.sessions[0].path.clone();
    let typ = root.join("main.typ");
    assert!(typ.is_file() && root.join("Plan.md").is_file() && root.join("Tasks.md").is_file());
    assert!(
        root.join("Archive").join("Old.md").is_file(),
        "subfolders too"
    );
    assert!(!root.join("main.typ.md").exists(), "the extension is kept");
    st(&mut g).commands.push(Command::OpenPath {
        path: typ,
        new_tab: false,
        line: None,
    });
    let hp = dir.join("main.typ");
    let hs = st(&mut h);
    let v = hs.docs.get(&hp).expect("doc").version;
    let t = hs.tabs.active_tab_mut().expect("tab");
    t.set_sel(Selections::caret(10));
    t.sel_version = v;
    until(
        &mut h,
        &mut g,
        "the host's caret in the typst file",
        |_, g| {
            st(g).collab.sessions[0]
                .peers
                .first()
                .is_some_and(|p| p.sel == Some((10, 10)) && p.color == [0xff, 0x00, 0xaa])
        },
    );
    until(&mut h, &mut g, "the guest seen by the host", |h, _| {
        st(h).collab.sessions[0]
            .peers
            .first()
            .is_some_and(|p| p.name == "Gus" && p.color == [0x00, 0xb4, 0xff])
    });
    st(&mut g).collab.panel = true;
    settle(&mut g);
    assert!(
        g.query_by_label_contains("Joined: a copy of someone else's folder")
            .is_some()
    );
    assert!(
        g.query_by_label_contains("main.typ, line 3").is_some(),
        "where the host is"
    );
    shot(&mut g, "collab_window_guest_folder");
    st(&mut g).collab.panel = false;
    settle(&mut g);
    let at = find_color(&mut g, [0xff, 0x00, 0xaa]).expect("the remote caret in the host's colour");
    g.event(egui::Event::PointerMoved(at + egui::vec2(1.0, 4.0)));
    settle(&mut g);
    shot(&mut g, "collab_remote_caret_flag");
    let flagged = find_color(&mut g, [0xff, 0x00, 0xaa]).expect("still there");
    assert!(flagged.y < at.y, "the name flag sits above the caret");

    st(&mut g).config.collab_caret_anim = false;
    settle(&mut g);
    assert!(
        !wants_immediate_repaint(&g),
        "no animation for other people's carets: idle"
    );
    let id = st(&mut g).collab.sessions[0].id;
    st(&mut g).commands.push(Command::Collab(Op::Stop(id)));
    settle(&mut g);
    assert!(!root.exists(), "leaving removes the copied folder");
}
