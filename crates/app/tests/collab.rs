mod common;
use common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets::command::Command;
use iron_sheets::core::collab::net::Memory;
use iron_sheets::core::collab::session::{Conn, Op};
use iron_sheets::core::editor::action::{EditAction, perform};
use iron_sheets::core::editor::selection::{Sel, Selections};
use iron_sheets::state::{AppState, SidebarView};
use std::sync::Arc;
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn hide_panel(h: &mut H) {
    st(h).sidebar_view = SidebarView::Files;
}

fn panel_open(h: &mut H) -> bool {
    st(h).sidebar_view == SidebarView::Collab && st(h).config.sidebar_visible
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
    hide_panel(&mut g);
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
        conn(g) == Some(Conn::Ended)
    });
    assert!(
        g.query_by_label("Always do this").is_some(),
        "asked what to do with the copy"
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
    hide_panel(&mut a);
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
        "Live collaboration panel",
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
    assert!(panel_open(&mut h), "the panel opens with the share");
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

    hide_panel(&mut h);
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
    h.get_by_label("Live collaboration panel").click();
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
        .find(|(_, y, p)| p.0[..3] == c && *y as f32 / ppp > 50.0)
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
    st(&mut g).commands.push(Command::Collab(Op::OpenPanel));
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
    st(&mut g).config.sidebar_visible = false;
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

fn has_color_in(h: &mut H, c: [u8; 3], area: egui::Rect) -> bool {
    let img = {
        let _g = GPU_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        h.render().expect("render")
    };
    let ppp = h.ctx.pixels_per_point();
    img.enumerate_pixels().any(|(x, y, p)| {
        p.0[..3].iter().zip(c).all(|(a, b)| a.abs_diff(b) <= 60)
            && area.contains(egui::pos2(x as f32 / ppp, y as f32 / ppp))
    })
}

fn right_click(h: &mut H, pos: egui::Pos2) {
    h.event(egui::Event::PointerMoved(pos));
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    settle(h);
}

const GUS: [u8; 3] = [0x00, 0xb4, 0xff];

#[test]
fn a_password_share_joined_by_link_shows_dots_preview_carets_follows_and_asks_at_the_end() {
    let net = Arc::new(Memory::default());
    let (fh, fg) = (Fx::new(), Fx::new());
    let long: String = (1..=300)
        .map(|i| format!("Line {i} of a long shared note\n\n"))
        .collect();
    let lp = fh.notes().join("Long.md");
    std::fs::write(&lp, &long).expect("write");
    let mut h = harness(fh.opts(vec![fh.notes()]));
    let mut g = harness(fg.opts(vec![fg.notes()]));
    for (x, name, color) in [(&mut h, "Hana", "#ff00aa"), (&mut g, "Gus", "#00b4ff")] {
        x.set_size(egui::vec2(1100.0, 760.0));
        st(x).collab.transport = Some(net.clone());
        st(x).config.collab_name = name.into();
        st(x).config.collab_color = color.into();
        st(x).config.collab_caret_anim = false;
    }
    st(&mut h).commands.push(Command::OpenPath {
        path: lp,
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    st(&mut h).collab.password = "s3cret-pass".into();
    st(&mut h).commands.push(Command::Collab(Op::Share));
    until(&mut h, &mut g, "the ticket", |h, _| {
        conn(h) == Some(Conn::Waiting)
    });
    assert!(panel_open(&mut h), "the panel opens with the share");
    assert!(h.query_by_label_contains("Password protected").is_some());
    shot(&mut h, "collab_panel_password_host");
    let ticket = st(&mut h).collab.sessions[0]
        .ticket
        .clone()
        .expect("ticket");

    st(&mut g).commands.push(Command::Collab(Op::OpenPanel));
    settle(&mut g);
    g.event(egui::Event::Paste(format!(
        "iron-sheets://join?ticket={ticket}"
    )));
    settle(&mut g);
    assert_eq!(st(&mut g).collab.join_text, ticket, "the link became the ticket");
    assert!(g.query_by_label("Password").is_some(), "a password field for this ticket");
    shot(&mut g, "collab_join_link_password");
    st(&mut g).collab.join_password = "s3cret-pass".into();
    st(&mut g).commands.push(Command::Collab(Op::Join(ticket)));
    until(&mut h, &mut g, "joined with the password", |h, g| {
        conn(g) == Some(Conn::Connected) && text(g, 0) == text(h, 0)
    });

    for x in [&mut h, &mut g] {
        let xs = st(x);
        let p = xs.collab.sessions[0].path.clone();
        let v = xs.docs.get(&p).expect("doc").version;
        let t = xs.tabs.active_tab_mut().expect("tab");
        t.set_sel(Selections::caret(40));
        t.sel_version = v;
    }
    until(&mut h, &mut g, "both see each other in the note", |h, g| {
        let seen = |x: &mut H| {
            st(x).collab.sessions[0]
                .peers
                .first()
                .is_some_and(|p| p.item == Some(0) && p.sel == Some((40, 40)))
        };
        seen(h) && seen(g)
    });
    hide_panel(&mut h);
    settle(&mut h);
    let sidebar_w = st(&mut h).config.sidebar_width;
    assert!(
        has_color_in(&mut h, GUS, egui::Rect::from_min_max(egui::pos2(0.0, 40.0), egui::pos2(sidebar_w, 760.0))),
        "Gus's dot next to Long.md in the file tree"
    );
    assert!(
        has_color_in(&mut h, GUS, egui::Rect::from_min_max(egui::pos2(sidebar_w, 0.0), egui::pos2(1100.0, 45.0))),
        "and on the tab title"
    );
    shot(&mut h, "collab_presence_dots");

    st(&mut h).commands.push(Command::SetViewMode(
        iron_sheets_core::config::ViewMode::Split,
    ));
    settle(&mut h);
    let mid = sidebar_w + (1100.0 - sidebar_w) / 2.0 + 20.0;
    shot(&mut h, "collab_preview_peer_caret");
    assert!(
        has_color_in(&mut h, GUS, egui::Rect::from_min_max(egui::pos2(mid, 45.0), egui::pos2(1100.0, 740.0))),
        "Gus's caret in the preview"
    );
    st(&mut h).config.collab_preview_carets = false;
    settle(&mut h);
    assert!(
        !has_color_in(&mut h, GUS, egui::Rect::from_min_max(egui::pos2(mid, 45.0), egui::pos2(1100.0, 740.0))),
        "off in Settings"
    );

    let (sid, pid) = {
        let s = &st(&mut g).collab.sessions[0];
        (s.id, s.peers[0].id)
    };
    st(&mut g).commands.push(Command::Collab(Op::Follow(sid, pid)));
    st(&mut h).tabs.active_tab_mut().expect("tab").editor_scroll.force = Some(3000.0);
    until(&mut h, &mut g, "the guest scrolled with the host", |_, g| {
        st(g)
            .tabs
            .active_tab()
            .is_some_and(|t| t.editor_scroll.offset > 1500.0 || t.preview_scroll.offset > 1500.0)
    });
    assert!(st(&mut g).collab.follow.is_some());
    assert!(g.query_by_label("Following Hana").is_some(), "the status bar says so");
    shot(&mut g, "collab_following");
    g.key_press(egui::Key::Escape);
    settle(&mut g);
    assert!(st(&mut g).collab.follow.is_none(), "Esc stops following");

    let copy = st(&mut g).collab.sessions[0].path.clone();
    let id = st(&mut h).collab.sessions[0].id;
    st(&mut h).commands.push(Command::Collab(Op::Stop(id)));
    until(&mut h, &mut g, "the end", |_, g| conn(g) == Some(Conn::Ended));
    hide_panel(&mut g);
    settle(&mut g);
    assert!(g.query_by_label("Always do this").is_some());
    shot(&mut g, "collab_end_popup");
    g.get_by_label("Always do this").click();
    settle(&mut g);
    g.get_by_label("Keep copy").click();
    settle(&mut g);
    assert!(st(&mut g).collab.sessions.is_empty() && copy.exists());
    assert_eq!(st(&mut g).config.collab_on_end, "keep", "remembered");
    assert!(g.query_by_label("Always do this").is_none());
}

#[test]
fn tree_and_tab_menus_share_and_stop_and_the_panel_is_a_dock_view() {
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
    let row = h
        .get_by_role_and_label(egui::Role::TreeItem, "Ideas.md")
        .rect()
        .center();
    right_click(&mut h, row);
    assert!(h.query_by_label("Stop sharing").is_none());
    shot(&mut h, "collab_tree_menu_share");
    h.get_by_label("Share...").click();
    let end = Instant::now() + Duration::from_secs(20);
    while conn(&mut h) != Some(Conn::Waiting) {
        assert!(Instant::now() < end, "listening");
        h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    settle(&mut h);
    assert!(panel_open(&mut h));
    hide_panel(&mut h);
    settle(&mut h);
    let row = h
        .get_by_role_and_label(egui::Role::TreeItem, "Ideas.md")
        .rect()
        .center();
    right_click(&mut h, row);
    assert!(h.query_by_label("Share...").is_none());
    h.get_by_label("Stop sharing").click();
    settle(&mut h);
    assert!(st(&mut h).collab.sessions.is_empty());

    let tab = h
        .query_all_by_role(egui::Role::Tab)
        .find(|n| n.accesskit_node().label().is_some_and(|l| l.starts_with("Ideas")))
        .expect("tab")
        .rect()
        .center();
    right_click(&mut h, tab);
    shot(&mut h, "collab_tab_menu_share");
    h.get_by_label("Share this note").click();
    let end = Instant::now() + Duration::from_secs(20);
    while conn(&mut h) != Some(Conn::Waiting) {
        assert!(Instant::now() < end, "listening");
        h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    hide_panel(&mut h);
    settle(&mut h);
    right_click(&mut h, tab);
    assert!(h.query_by_label("Share this note").is_none());
    h.get_by_label("Stop sharing").click();
    settle(&mut h);
    assert!(st(&mut h).collab.sessions.is_empty());

    hide_panel(&mut h);
    settle(&mut h);
    st(&mut h).commands.push(Command::Collab(Op::OpenPanel));
    settle(&mut h);
    assert!(panel_open(&mut h), "brought to front when already open");
    assert!(h.query_by_label_contains("Nothing is shared").is_some());
    shot(&mut h, "collab_panel_docked");
}

fn host_and_guest(fh: &Fx, fg: &Fx, note: &str) -> (H, H) {
    let net = Arc::new(Memory::default());
    let mut h = harness(fh.opts(vec![fh.notes()]));
    let mut g = harness(fg.opts(vec![fg.notes()]));
    for (x, name) in [(&mut h, "Hana"), (&mut g, "Gus")] {
        st(x).collab.transport = Some(net.clone());
        st(x).config.collab_name = name.into();
    }
    st(&mut h).commands.push(Command::OpenPath {
        path: fh.notes().join(note),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    st(&mut h).commands.push(Command::Collab(Op::Share));
    until(&mut h, &mut g, "the ticket", |h, _| conn(h) == Some(Conn::Waiting));
    let ticket = st(&mut h).collab.sessions[0].ticket.clone().expect("ticket");
    st(&mut g).commands.push(Command::Collab(Op::Join(ticket)));
    until(&mut h, &mut g, "connected", |h, g| {
        conn(h) == Some(Conn::Connected)
            && conn(g) == Some(Conn::Connected)
            && text(g, 0) == text(h, 0)
            && !names(h).is_empty()
            && !names(g).is_empty()
    });
    (h, g)
}

fn type_into(h: &mut H, id: egui::Id, s: &str) {
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.step();
    h.event(egui::Event::Text(s.into()));
    h.step();
}

fn chat_texts(h: &mut H) -> Vec<String> {
    st(h).collab.sessions[0]
        .chat
        .iter()
        .map(|m| m.note.text.clone())
        .collect()
}

#[test]
fn chat_in_the_panel_with_enter_shift_enter_and_an_unread_badge() {
    let (fh, fg) = (Fx::new(), Fx::new());
    let (mut h, mut g) = host_and_guest(&fh, &fg, "Ideas.md");
    hide_panel(&mut h);
    st(&mut g).commands.push(Command::Collab(Op::OpenPanel));
    settle(&mut g);
    assert!(g.query_by_label_contains("No messages yet").is_some(), "the empty state says chat is not saved");
    let sid = st(&mut g).collab.sessions[0].id;
    let input = egui::Id::NULL.with(("collab_chat_input", sid));
    type_into(&mut g, input, "first line");
    g.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Enter);
    g.event(egui::Event::Text("second line".into()));
    g.step();
    g.key_press(egui::Key::Enter);
    until(&mut h, &mut g, "the host's echo", |_, g| !chat_texts(g).is_empty());
    assert_eq!(chat_texts(&mut g), ["first line\nsecond line"], "Shift+Enter is a new line, Enter sends");
    assert!(
        st(&mut g).collab.chat_input.get(&sid).is_none_or(|t| t.is_empty()),
        "the field is emptied"
    );
    until(&mut h, &mut g, "the message at the host", |h, _| chat_texts(h).len() == 1);
    assert_eq!(st(&mut h).collab.unread(), 1);
    shot(&mut h, "collab_chat_unread_badge");
    for i in 0..30 {
        let hid = st(&mut h).collab.sessions[0].id;
        st(&mut h)
            .commands
            .push(Command::Collab(Op::Chat(hid, format!("reply {i}: a longer message that wraps in the narrow sidebar panel"))));
    }
    settle(&mut h);
    st(&mut h).commands.push(Command::Collab(Op::OpenPanel));
    settle(&mut h);
    assert_eq!(st(&mut h).collab.unread(), 0, "read once the panel shows");
    until(&mut h, &mut g, "the replies at the guest", |_, g| chat_texts(g).len() == 31);
    settle(&mut g);
    assert!(g.query_by_label_contains("reply 29").is_some(), "sticks to the newest");
    assert!(g.query_by_label_contains("reply 0:").is_none(), "older rows are not laid out");
    shot(&mut g, "collab_chat");
    shot(&mut h, "collab_chat_host");
}

fn select(h: &mut H, a: usize, b: usize) {
    let s = st(h);
    let p = s.collab.sessions[0].path.clone();
    let v = s.docs.get(&p).expect("doc").version;
    let t = s.tabs.active_tab_mut().expect("tab");
    t.set_sel(Selections::new(vec![Sel::new(a, b)], 0));
    t.sel_version = v;
}

#[test]
fn comments_show_in_editor_live_and_preview_with_replies_and_resolve() {
    let (fh, fg) = (Fx::new(), Fx::new());
    let (mut h, mut g) = host_and_guest(&fh, &fg, "Ideas.md");
    let doc = text(&mut h, 0);
    let at = doc.find("Welcome").expect("word");
    select(&mut h, at, at + "Welcome".len());
    st(&mut h).commands.push(Command::Collab(Op::StartComment));
    settle(&mut h);
    assert!(st(&mut h).collab.draft.is_some());
    assert!(h.query_by_label_contains("disappears when the share ends").is_some());
    shot(&mut h, "collab_comment_draft");
    h.event(egui::Event::Text("Is this the right word?".into()));
    h.step();
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    assert!(st(&mut h).collab.draft.is_none(), "Enter posts");
    until(&mut h, &mut g, "the comment at the guest", |_, g| {
        st(g).collab.sessions[0].comments.first().is_some_and(|c| c.range.is_some())
    });
    let c = st(&mut g).collab.sessions[0].comments[0].clone();
    let (a, b) = c.range.expect("range");
    assert_eq!(&text(&mut g, 0)[a..b], "Welcome");
    hide_panel(&mut g);
    st(&mut g).config.show_line_numbers = true;
    settle(&mut g);
    shot(&mut g, "collab_comment_source");
    st(&mut g).tabs.active_tab_mut().expect("tab").view = iron_sheets_core::config::ViewMode::Live;
    settle(&mut g);
    shot(&mut g, "collab_comment_live");
    st(&mut g).tabs.active_tab_mut().expect("tab").view = iron_sheets_core::config::ViewMode::Preview;
    settle(&mut g);
    let hit = st(&mut g)
        .ui
        .md_preview
        .hits
        .iter()
        .find(|(_, k)| k == "preview-comment")
        .map(|(r, _)| *r);
    assert!(hit.is_some(), "a margin marker in the preview");
    shot(&mut g, "collab_comment_preview");

    let sid = st(&mut g).collab.sessions[0].id;
    st(&mut g).commands.push(Command::Collab(Op::ShowComment(sid, c.id)));
    settle(&mut g);
    assert!(panel_open(&mut g));
    type_into(&mut g, egui::Id::NULL.with("collab_reply_input"), "Yes, keep it");
    g.key_press(egui::Key::Enter);
    settle(&mut g);
    until(&mut h, &mut g, "the reply at the host", |h, _| {
        st(h).collab.sessions[0].comments[0].thread.len() == 2
    });
    st(&mut h).commands.push(Command::Collab(Op::OpenPanel));
    settle(&mut h);
    assert!(h.query_by_label_contains("Yes, keep it").is_some());
    shot(&mut h, "collab_comment_thread");
    h.get_by_label("Resolve").click();
    settle(&mut h);
    until(&mut h, &mut g, "resolved everywhere", |h, g| {
        st(h).collab.sessions[0].comments.is_empty() && st(g).collab.sessions[0].comments.is_empty()
    });
}

fn one_page_pdf(text: &str) -> Vec<u8> {
    let stream = format!("BT /F1 24 Tf 60 700 Td ({text}) Tj ET");
    let objs = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>".into(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
        format!("<< /Length {} >>\nstream\n{stream}\nendstream", stream.len()),
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for off in offsets {
        out.extend(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend(
        format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1)
            .as_bytes(),
    );
    out
}

fn open_pdf_selected(h: &mut H, path: &std::path::Path) {
    st(h).commands.push(Command::OpenPdf {
        path: path.to_path_buf(),
        page: Some(1),
        selection: Some((0, 11)),
        new_tab: false,
    });
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        h.step();
        let s = st(h);
        let id = s.tabs.active_tab().map(|t| t.id).unwrap_or(0);
        if s.ui.pdf_preview.tab_selection(id).is_some_and(|x| !x.is_empty()) {
            break;
        }
        assert!(Instant::now() < end, "the PDF and its selection");
        std::thread::sleep(Duration::from_millis(5));
    }
    settle(h);
}

#[test]
fn pdf_highlights_and_comments_reach_everyone_with_the_same_pdf() {
    let (fh, fg) = (Fx::new(), Fx::new());
    let pdf = one_page_pdf("Shared paper about sheets");
    std::fs::write(fh.notes().join("Paper.pdf"), &pdf).expect("pdf");
    std::fs::write(fg.notes().join("My copy.pdf"), &pdf).expect("pdf");
    let (mut h, mut g) = host_and_guest(&fh, &fg, "Ideas.md");
    let hp = fh.notes().join("Paper.pdf");
    let gp = fg.notes().join("My copy.pdf");
    open_pdf_selected(&mut h, &hp);
    open_pdf_selected(&mut g, &gp);
    hide_panel(&mut g);
    let end = Instant::now() + Duration::from_secs(10);
    while !st(&mut h).collab.pdf_keys.values().any(|k| matches!(k, iron_sheets::core::collab::session::PdfKey::Ready(_))) {
        assert!(Instant::now() < end, "hashed");
        h.step();
    }
    let (id, path) = {
        let s = st(&mut h);
        let t = s.tabs.active_tab().expect("tab");
        (t.id, t.path.clone())
    };
    let s = st(&mut h);
    let sel = s.ui.pdf_preview.tab_selection(id).expect("selection");
    let rects = iron_sheets::collab::pdf_rects(sel, |p| s.ui.pdf_preview.page_text(&path, p));
    assert!(!rects.is_empty());
    s.commands.push(Command::Collab(Op::CommentPdf(path, rects, true)));
    settle(&mut h);
    assert_eq!(st(&mut h).collab.sessions[0].comments.len(), 1, "a highlight without a share would be an error");
    st(&mut g).commands.push(Command::Collab(Op::StartComment));
    settle(&mut g);
    let d = st(&mut g).collab.draft.as_mut().expect("a draft from the PDF selection");
    d.text = "Typo in the title".into();
    st(&mut g).commands.push(Command::Collab(Op::PostComment));
    settle(&mut g);
    until(&mut h, &mut g, "both marks on both sides", |h, g| {
        st(h).collab.sessions[0].comments.len() == 2 && st(g).collab.sessions[0].comments.len() == 2
    });
    hide_panel(&mut g);
    settle(&mut g);
    shot(&mut g, "collab_pdf_marks_guest");
    shot(&mut h, "collab_pdf_marks_host");
}
