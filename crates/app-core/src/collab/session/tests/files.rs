use super::*;

struct P;

impl crate::platform::Platform for P {
    fn waker(&self) -> Arc<dyn crate::platform::Waker> {
        Arc::new(crate::test_support::NoopWaker)
    }
    fn set_title(&mut self, _: &str) {}
    fn clipboard_set(&mut self, _: &str) {}
    fn close_window(&mut self) {}
}

type Side = (tempfile::TempDir, AppState);

fn joined() -> (Side, Side, PathBuf, PathBuf, String) {
    let net = Memory::default();
    let ((hd, mut h), dir, ticket) = host_folder(Arc::new(net.clone()), &[("Project/a.md", "a\n")]);
    let (gd, mut g) = state_with(&[]);
    g.collab.transport = Some(Arc::new(net));
    run(&mut g, Op::Join(ticket.clone()));
    assert_eq!(g.collab.join_error, None);
    let root = g.collab.sessions[0].path.clone();
    assert!(pump(&mut h, &mut g, 10, |_, g| rels(g) == ["a.md"]));
    ((hd, h), (gd, g), dir, root, ticket)
}

fn send(h: &AppState, rel: &str, b: &[u8]) {
    h.collab.sessions[0].send(Frame::File(rel.into(), b.to_vec()));
}

#[test]
fn a_host_that_floods_a_guest_with_files_ends_the_session() {
    let ((_hd, mut h), (_gd, mut g), _, root, _) = joined();
    let big = [b"GIF89a".to_vec(), vec![0; wire::MAX_BLOB - 6]].concat();
    for i in 0..12 {
        send(&h, &format!("{i}.gif"), &big);
        let s = &h.collab.sessions[0];
        let (link, end) = (s.remotes[0].link, Instant::now() + Duration::from_secs(10));
        while s.link.as_ref().is_some_and(|l| l.queued(link) > 0) {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    std::thread::sleep(Duration::from_millis(200));
    poll(&mut g);
    assert!(matches!(conn(&g), Conn::Failed(_)), "{:?}", conn(&g));
    assert!(root.join("a.md").exists());
    poll(&mut h);
}

#[test]
fn a_file_the_guest_changed_is_neither_overwritten_nor_deleted() {
    let ((_hd, mut h), (_gd, mut g), _, root, _) = joined();
    send(&h, "p.png", PNG);
    send(&h, "q.png", PNG);
    let read = |p: &str| std::fs::read(root.join(p)).unwrap_or_default();
    assert!(pump(&mut h, &mut g, 10, |_, g| g.collab.sessions[0]
        .blobs()
        == 2));
    std::fs::write(root.join("p.png"), "my drawing").expect("write");
    let newer = [PNG, b" newer"].concat();
    send(&h, "p.png", &newer);
    send(&h, "q.png", &newer);
    assert!(pump(&mut h, &mut g, 10, |_, _| read("q.png") == newer));
    assert_eq!(read("p.png"), b"my drawing");
    assert!(pump(&mut h, &mut g, 5, |_, g| said(g).contains("p.png")));

    let id = g.collab.sessions[0].id;
    run(&mut g, Op::Stop(id));
    assert!(pump(&mut h, &mut g, 5, |_, _| !root.join("q.png").exists()));
    assert!(!root.join("a.md").exists());
    std::thread::sleep(Duration::from_millis(100));
    poll(&mut g);
    assert_eq!(read("p.png"), b"my drawing");
    assert!(
        !g.commands
            .iter()
            .any(|c| matches!(c, Command::RemoveRoot(_)))
    );
}

#[test]
fn refused_files_leave_no_folders_behind() {
    let ((_hd, mut h), (_gd, mut g), _, root, _) = joined();
    let long = "好".repeat(80) + ".png";
    send(&h, &format!("deep/er/{long}"), PNG);
    std::fs::write(root.join("mine.png"), "x").expect("write");
    send(&h, "mine.png/x.png", PNG);
    let taken = vec![(
        7,
        "one/two/".to_string() + &"n".repeat(100) + "." + &"é".repeat(76),
    )];
    h.collab.sessions[0].send(Frame::Files(taken));
    send(&h, "ok.png", PNG);
    assert!(pump(&mut h, &mut g, 10, |_, g| g.collab.sessions[0]
        .blobs()
        == 1));
    let mut left: Vec<String> = std::fs::read_dir(&root)
        .expect("dir")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(left, ["a.md", "mine.png", "ok.png"]);
}

#[test]
fn a_hidden_share_says_so_and_offers_to_add_the_folder() {
    let ((_hd, _h), (_gd, mut g), _, _, ticket) = joined();
    let id = g.collab.sessions[0].id;
    run(&mut g, Op::Stop(id));
    g.commands.clear();
    g.config.collab_hidden_roots = vec!["Project".into()];
    run(&mut g, Op::Join(ticket));
    assert_eq!(roots_added(&mut g), 0);
    let root = g.collab.sessions[0].path.clone();
    let n = g.notice.as_ref().expect("a notice");
    assert!(n.text.contains("removed"), "{}", n.text);
    assert!(matches!(&n.action, Some((_, Command::AddRoot(p))) if *p == root));
}

#[cfg(unix)]
#[test]
fn a_host_sends_no_link_or_pipe_that_took_the_place_of_an_image() {
    let ((_hd, mut h), (_gd, mut g), dir, _, _) = joined();
    let secret = h.vault_path("secret.png");
    std::fs::write(&secret, [PNG, b" secret"].concat()).expect("write");
    let outside = h.vault_path("outside");
    std::fs::create_dir(&outside).expect("dir");
    std::fs::write(outside.join("in.png"), PNG).expect("write");
    let s = &mut h.collab.sessions[0];
    std::fs::create_dir(dir.join("sub")).expect("dir");
    for rel in ["link.png", "sub/in.png", "pipe.png", "last.png"] {
        std::fs::write(dir.join(rel), PNG).expect("write");
        s.blob_changed(&dir.join(rel));
    }
    std::fs::remove_file(dir.join("link.png")).expect("rm");
    std::os::unix::fs::symlink(&secret, dir.join("link.png")).expect("link");
    std::fs::remove_dir_all(dir.join("sub")).expect("rm");
    std::os::unix::fs::symlink(&outside, dir.join("sub")).expect("link");
    std::fs::remove_file(dir.join("pipe.png")).expect("rm");
    let made = std::process::Command::new("mkfifo")
        .arg(dir.join("pipe.png"))
        .status();
    assert!(made.is_ok_and(|s| s.success()));
    assert!(
        pump(&mut h, &mut g, 5, |_, g| g.collab.sessions[0].blobs() > 0
            && g.collab.sessions[0]
                .blobs
                .list
                .iter()
                .any(|b| b.rel == "last.png")),
        "the pipe holds up nothing"
    );
    assert_eq!(g.collab.sessions[0].blobs(), 1);
}

#[test]
fn leaving_and_joining_again_wait_for_no_file() {
    let ((_hd, mut h), (_gd, mut g), _, root, ticket) = joined();
    send(&h, "p.png", PNG);
    assert!(pump(&mut h, &mut g, 10, |_, g| g.collab.sessions[0]
        .blobs()
        == 1));
    let (go, slow) = crossbeam_channel::bounded::<()>(0);
    let busy = std::thread::spawn(move || {
        let _ = slow.recv();
        blobs::Taken::default()
    });
    g.collab.sessions[0].blobs.stopped.push(busy);
    let id = g.collab.sessions[0].id;
    run(&mut g, Op::Stop(id));
    run(&mut g, Op::Join(ticket));
    assert_eq!(g.collab.join_error, None);
    let again = g.collab.sessions[0].path.clone();
    assert_ne!(again, root);
    assert!(pump(&mut h, &mut g, 10, |_, g| rels(g) == ["a.md"]));
    send(&h, "p.png", PNG);
    assert!(pump(&mut h, &mut g, 10, |_, g| g.collab.sessions[0]
        .blobs()
        == 1));
    assert!(root.join("p.png").exists(), "the clean-up still waits");
    drop(go);
    assert!(pump(&mut h, &mut g, 10, |_, _| !root.exists()));
    assert!(again.join("p.png").exists() && again.join("a.md").exists());
}

#[test]
fn an_image_waits_when_the_queue_filled_up_while_it_was_read() {
    let net = Memory::throttled(8 << 20);
    let ((_hd, mut h), dir, ticket) =
        host_folder(Arc::new(net.clone()), &[("Project/a.md", "a\n")]);
    let (_gd, mut g) = state_with(&[]);
    g.collab.transport = Some(Arc::new(net));
    run(&mut g, Op::Join(ticket));
    assert!(pump(&mut h, &mut g, 10, |_, g| rels(g) == ["a.md"]));
    let big = [b"GIF89a".to_vec(), vec![0; wire::MAX_BLOB - 6]].concat();
    std::fs::write(dir.join("b.gif"), &big).expect("write");
    let s = &mut h.collab.sessions[0];
    let link = s.remotes[0].link;
    s.blob_changed(&dir.join("b.gif"));
    let end = Instant::now() + Duration::from_secs(10);
    while s.blobs.list.is_empty() || !s.remotes[0].blobs.is_empty() {
        assert!(s.send_blobs() && Instant::now() < end);
    }
    std::thread::sleep(Duration::from_millis(300));
    for _ in 0..4 {
        s.send(Frame::Update(
            0,
            0,
            vec![0; crate::collab::MAX_UPDATE_BYTES - 512],
        ));
    }
    s.send_blobs();
    assert!(
        s.link.as_ref().is_some_and(|l| l.queued(link) > 0),
        "still connected"
    );
    assert_eq!(s.remotes[0].blobs, [0], "and it is sent later");
}

#[test]
fn the_next_file_waits_until_the_guest_stored_the_last_one() {
    let ((_hd, mut h), (_gd, mut g), dir, _, _) = joined();
    for n in ["a.png", "b.png"] {
        std::fs::write(dir.join(n), PNG).expect("write");
        fs_changed(&mut h, &dir.join(n));
    }
    let end = Instant::now() + Duration::from_millis(500);
    while Instant::now() < end {
        poll(&mut h);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(h.collab.sessions[0].remotes[0].blobs.len(), 1);
    assert!(pump(&mut h, &mut g, 10, |_, g| g.collab.sessions[0]
        .blobs()
        == 2));
}

#[test]
fn two_shares_that_end_at_once_take_only_their_own_folders_out_of_the_list() {
    let (_d, mut st) = state_with(&[]);
    let mine = st.workspace.roots.clone();
    let shared = ["A", "B"].map(|n| st.dirs.shared_dir().join(n));
    st.workspace.roots = shared.iter().chain(&mine).cloned().collect();
    for dir in &shared {
        st.collab.leaving.push(Leaving {
            clean: std::thread::spawn(blobs::Cleaned::default),
            name: "A".into(),
            path: dir.clone(),
            dirs: Vec::new(),
            roots: vec![GuestRoot {
                workspace: st.workspace.name.clone(),
                dir: dir.clone(),
                share: "A".into(),
                shown: true,
            }],
        });
    }
    while !st.collab.leaving.iter().all(|l| l.clean.is_finished()) {
        std::thread::sleep(Duration::from_millis(1));
    }
    poll(&mut st);
    for c in std::mem::take(&mut st.commands) {
        assert!(crate::command::execute(&mut st, &mut P, c).is_none());
    }
    assert_eq!(st.workspace.roots, mine);
}

#[test]
fn a_guest_that_cannot_store_says_so_and_the_host_goes_on() {
    let ((_hd, mut h), (_gd, mut g), dir, _, _) = joined();
    g.collab.sessions[0].blobs.no_thread = true;
    for n in ["a.png", "b.png"] {
        std::fs::write(dir.join(n), PNG).expect("write");
        fs_changed(&mut h, &dir.join(n));
    }
    assert!(pump(&mut h, &mut g, 10, |_, g| g.collab.sessions[0]
        .skipped
        == 2));
    assert!(said(&g).contains("no thread"), "{}", said(&g));
    let r = &h.collab.sessions[0].remotes[0];
    assert!(r.blobs.is_empty());
}
