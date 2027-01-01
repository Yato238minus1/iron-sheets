use crate::common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets::command::Command;
use iron_sheets::state::{AppState, SidebarView};
use iron_sheets_app_core::git::{GitAvailability, GitModule};
use std::path::Path;
use std::process::Command as SysCommand;
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn has_git() -> bool {
    SysCommand::new("git")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = SysCommand::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .expect("spawn git");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn init_repo(dir: &Path) {
    git(dir, &["init", "-b", "main"]);
    git(dir, &["config", "user.email", "test@example.com"]);
    git(dir, &["config", "user.name", "Iron Sheets Test"]);
    git(dir, &["config", "core.autocrlf", "false"]);
}

fn wait(h: &mut H, secs: u64, mut f: impl FnMut(&mut H) -> bool) -> bool {
    let t0 = Instant::now();
    loop {
        h.step();
        if f(h) {
            return true;
        }
        if t0.elapsed() > Duration::from_secs(secs) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn availability(h: &mut H) -> GitAvailability {
    GitModule::of(st(h)).map_or(GitAvailability::Unavailable, |g| g.snapshot().availability)
}

fn open_git_panel(h: &mut H) {
    st(h)
        .commands
        .push(Command::SetSidebarView(SidebarView::Git));
    settle(h);
}

#[test]
fn git_panel_without_a_repo_offers_initialize_and_switches_to_changes() {
    if !has_git() {
        return;
    }
    let fx = Fx::new();
    let notes = fx.notes();
    let mut h = harness(fx.opts(vec![notes.clone()]));
    assert!(
        wait(&mut h, 10, |h| !GitModule::of(st(h))
            .is_some_and(iron_sheets_app_core::git::GitModule::scanning)),
        "first scan done"
    );
    assert_eq!(availability(&mut h), GitAvailability::NotARepo);
    assert!(
        h.query_by_label("Git").is_some(),
        "the Git tab shows without a repository"
    );
    shot(&mut h, "git_tab_without_repo");
    h.get_by_label("Git").click();
    settle(&mut h);
    assert!(
        wait(&mut h, 30, |h| !GitModule::of(st(h))
            .is_some_and(iron_sheets_app_core::git::GitModule::scanning)),
        "scan done"
    );
    settle(&mut h);
    assert!(
        h.query_by_label_contains("not Git repositories").is_some(),
        "headline"
    );
    shot(&mut h, "git_panel_no_repo");

    h.get_by_label("Initialize repository in notes").focus();
    h.key_press(egui::Key::Enter);
    assert!(
        wait(&mut h, 10, |h| availability(h) == GitAvailability::Ready),
        "snapshot turns Ready"
    );
    settle(&mut h);
    assert!(notes.join(".git").is_dir());
    assert!(
        h.query_by_label("Initialize repository in notes").is_none(),
        "the panel switched to the changes view"
    );
    assert!(h.query_by_label("Commit message").is_some());
    shot(&mut h, "git_panel_after_init");
}

#[test]
fn a_git_file_that_appears_and_is_broken_is_explained() {
    if !has_git() {
        return;
    }
    let fx = Fx::new();
    let notes = fx.notes();
    let mut h = harness(fx.opts(vec![notes.clone()]));
    assert!(wait(&mut h, 10, |h| !GitModule::of(st(h))
        .is_some_and(iron_sheets_app_core::git::GitModule::scanning)));
    std::fs::write(notes.join(".git"), "not a gitdir").unwrap();
    open_git_panel(&mut h);
    wait_background_idle(&mut h);
    assert!(
        wait(&mut h, 30, |h| {
            let last = GitModule::of(st(h)).and_then(|g| g.last_outcome().cloned());
            if let Some(o) = last.filter(|o| o.op == "Init") {
                return o.result.is_err();
            }
            if let Some(b) = h.query_by_label("Initialize repository in notes") {
                b.click();
            }
            h.query_by_label_contains("Git cannot read notes").is_some()
        }),
        "init failed"
    );
    assert!(
        wait(&mut h, 30, |h| {
            h.query_by_label_contains("Git cannot read notes").is_some()
        }),
        "the reason"
    );
    settle(&mut h);
    shot(&mut h, "git_panel_init_failed");
}

#[test]
fn git_ahead_behind_in_status_bar_and_panel() {
    if !has_git() {
        return;
    }
    let fx = Fx::new();
    let notes = fx.notes();
    init_repo(&notes);
    git(&notes, &["add", "Welcome.md"]);
    git(&notes, &["commit", "-m", "first"]);
    let bare = fx.dir.path().join("remote.git");
    std::fs::create_dir_all(&bare).unwrap();
    git(&bare, &["init", "--bare", "-b", "main"]);
    git(&notes, &["remote", "add", "origin", bare.to_str().unwrap()]);
    git(&notes, &["push", "-u", "origin", "main"]);
    git(&notes, &["commit", "--allow-empty", "-m", "local"]);

    let mut h = harness(fx.opts(vec![notes]));
    assert!(
        wait(&mut h, 10, |h| GitModule::of(st(h)).is_some_and(|g| g
            .snapshot()
            .repos
            .first()
            .is_some_and(|r| r.ahead == 1))),
        "ahead 1 from the status"
    );
    settle(&mut h);
    assert!(
        h.query_by_label("ahead 1").is_some(),
        "status bar shows the ahead count"
    );
    open_git_panel(&mut h);
    assert!(
        h.query_all_by_label("ahead 1").count() >= 2,
        "panel header too"
    );
    shot(&mut h, "git_panel_ahead");
}

#[test]
fn git_discard_asks_backs_up_and_undo_restores() {
    if !has_git() {
        return;
    }
    let fx = Fx::new();
    let notes = fx.notes();
    init_repo(&notes);
    git(&notes, &["add", "Welcome.md", "Ideas.md"]);
    git(&notes, &["commit", "-m", "first"]);
    let orig = std::fs::read_to_string(notes.join("Ideas.md")).unwrap();
    std::fs::write(notes.join("Ideas.md"), "# Ideas\n\nMy unsaved thoughts.\n").unwrap();
    std::fs::write(notes.join("Scratch.md"), "scratch\n").unwrap();

    let mut h = harness(fx.opts(vec![notes.clone()]));
    assert!(wait(&mut h, 10, |h| GitModule::of(st(h)).is_some_and(
        |g| g
            .snapshot()
            .repos
            .first()
            .is_some_and(|r| r.changes.len() >= 2)
    )));
    open_git_panel(&mut h);

    h.get_by_label("Discard Ideas.md").click();
    settle(&mut h);
    assert!(
        h.query_by_label_contains("Discard the changes in Ideas.md")
            .is_some(),
        "confirm text names the file"
    );
    shot(&mut h, "git_discard_confirm");
    h.get_by_label("Cancel").click();
    settle(&mut h);
    assert_eq!(
        std::fs::read_to_string(notes.join("Ideas.md")).unwrap(),
        "# Ideas\n\nMy unsaved thoughts.\n"
    );

    h.get_by_label("Discard Ideas.md").click();
    settle(&mut h);
    h.get_by_label("Discard").click();
    assert!(
        wait(&mut h, 10, |_| std::fs::read_to_string(
            notes.join("Ideas.md")
        )
        .is_ok_and(|t| t == orig)),
        "restored to HEAD"
    );
    assert!(wait(&mut h, 30, |h| st(h).notice.is_some()), "toast");
    settle(&mut h);
    let toast = st(&mut h)
        .notice
        .as_ref()
        .map(|n| (n.text.clone(), n.action.as_ref().map(|a| a.0)));
    let (text, action) = toast.expect("toast");
    assert!(
        text.contains("Backup: ") && action == Some("Undo"),
        "{text}"
    );
    let backup = Path::new(text.split("Backup: ").nth(1).unwrap_or_default()).to_path_buf();
    assert!(
        backup.is_file() && !backup.starts_with(&notes),
        "backup outside the repo: {}",
        backup.display()
    );
    shot(&mut h, "git_discard_toast");
    st(&mut h).commands.push(Command::Module {
        id: "git.undo_discard",
        path: notes.clone(),
        arg: String::new(),
    });
    assert!(
        wait(&mut h, 10, |_| std::fs::read_to_string(
            notes.join("Ideas.md")
        )
        .is_ok_and(|t| t.contains("unsaved thoughts"))),
        "undo restored the edit"
    );

    assert!(
        wait(&mut h, 10, |h| GitModule::of(st(h)).is_some_and(|g| g
            .snapshot()
            .repos
            .first()
            .is_some_and(|r| r
                .changes
                .iter()
                .any(|c| c.rel == "Ideas.md")))),
        "status after the undo"
    );
    settle(&mut h);
    h.get_by_label("Discard Scratch.md").click();
    settle(&mut h);
    assert!(
        h.query_by_label_contains("Delete the untracked file Scratch.md")
            .is_some()
    );
    h.get_by_label("Discard").click();
    assert!(
        wait(&mut h, 10, |_| !notes.join("Scratch.md").exists()),
        "untracked file deleted"
    );
    let _ = std::fs::remove_dir_all(backup.ancestors().nth(2).unwrap_or(&backup));
}

fn branch_now(notes: &Path) -> String {
    git(notes, &["branch", "--show-current"])
}

fn branch_names(h: &mut H, root: &Path) -> Vec<String> {
    match GitModule::of(st(h)).and_then(|g| g.branches(root)) {
        Some(Ok(l)) => l.iter().map(|b| b.name.clone()).collect(),
        _ => Vec::new(),
    }
}

fn picker_open(h: &mut H) -> bool {
    st(h).ui.git_dialogs.is_open()
}

fn notice(h: &mut H) -> Option<(String, Option<&'static str>)> {
    st(h)
        .notice
        .as_ref()
        .map(|n| (n.text.clone(), n.action.as_ref().map(|a| a.0)))
}

#[test]
fn git_refused_switch_offers_stash_and_switch_and_it_switches() {
    if !has_git() {
        return;
    }
    let fx = Fx::new();
    let notes = fx.notes();
    init_repo(&notes);
    git(&notes, &["add", "Welcome.md", "Ideas.md"]);
    git(&notes, &["commit", "-m", "first"]);
    git(&notes, &["switch", "-c", "feat-a"]);
    std::fs::write(notes.join("Ideas.md"), "# Ideas\n\non feat-a\n").unwrap();
    git(&notes, &["commit", "-am", "work on feat-a"]);
    git(&notes, &["switch", "main"]);
    std::fs::write(notes.join("Ideas.md"), "# Ideas\n\nlocal edit\n").unwrap();

    let mut h = harness(fx.opts(vec![notes.clone()]));
    assert!(wait(&mut h, 10, |h| availability(h) == GitAvailability::Ready));
    settle(&mut h);
    h.get_by_label("Switch Git branch").click();
    assert!(
        wait(&mut h, 10, |h| branch_names(h, &notes).len() == 2
            && picker_open(h)),
        "list loaded"
    );
    settle(&mut h);
    h.get_by_label("Branch").type_text("feat-a");
    settle(&mut h);
    h.key_press(egui::Key::Enter);
    assert!(
        wait(&mut h, 10, |h| notice(h).is_some()),
        "the refusal offers a way on"
    );
    settle(&mut h);
    assert_eq!(branch_now(&notes), "main");
    shot(&mut h, "git_stash_switch_offer");

    h.get_by_label("Stash and switch").click();
    assert!(
        wait(&mut h, 10, |_| branch_now(&notes) == "feat-a"),
        "switched"
    );
    assert!(wait(&mut h, 10, |h| last_op(h)
        == Some(("Stash and switch", true))));
    settle(&mut h);
    let stashes = git(&notes, &["stash", "list"]);
    assert!(
        stashes.lines().count() == 1 && stashes.contains("feat-a"),
        "{stashes}"
    );
    assert_eq!(
        std::fs::read_to_string(notes.join("Ideas.md")).unwrap(),
        "# Ideas\n\non feat-a\n"
    );
    assert!(notice(&mut h).is_none(), "the toast closed on the click");
    shot(&mut h, "git_stash_switch");
}

#[test]
fn git_unstaging_a_rename_from_the_panel_unstages_both_paths() {
    if !has_git() {
        return;
    }
    let fx = Fx::new();
    let notes = fx.notes();
    init_repo(&notes);
    git(&notes, &["add", "."]);
    git(&notes, &["commit", "-m", "first"]);
    git(&notes, &["mv", "Ideas.md", "Plans.md"]);
    let mut h = harness(fx.opts(vec![notes.clone()]));
    assert!(wait(&mut h, 10, |h| availability(h) == GitAvailability::Ready));
    open_git_panel(&mut h);
    assert!(h.query_by_label("Plans.md R staged").is_some());
    shot(&mut h, "git_rename_staged");
    h.get_by_label("Unstage Plans.md").click();
    assert!(
        wait(&mut h, 10, |_| git(
            &notes,
            &["diff", "--cached", "--name-only"]
        )
        .is_empty()),
        "nothing staged"
    );
    assert!(wait(&mut h, 10, |h| h
        .query_by_label("Ideas.md D not staged")
        .is_some()
        && h.query_by_label("Plans.md ? not staged").is_some()));
    settle(&mut h);
    shot(&mut h, "git_rename_unstaged");
}

#[test]
fn git_panel_finds_a_repo_inside_a_nested_repos_untracked_folder() {
    if !has_git() {
        return;
    }
    let fx = Fx::new();
    let notes = fx.notes();
    let proj = notes.join("proj");
    let inner = proj.join("drafts/inner");
    for dir in [&proj, &inner] {
        std::fs::create_dir_all(dir).unwrap();
        init_repo(dir);
    }
    std::fs::write(proj.join("p.md"), "p\n").unwrap();
    git(&proj, &["add", "p.md"]);
    git(&proj, &["commit", "-m", "first"]);
    std::fs::write(inner.join("draft.md"), "d\n").unwrap();
    let mut h = harness(fx.opts(vec![notes]));
    assert!(
        wait(&mut h, 10, |h| GitModule::of(st(h)).is_some_and(|g| g
            .snapshot()
            .repos
            .len()
            == 2)),
        "the repo inside proj's untracked drafts/ is found"
    );
    open_git_panel(&mut h);
    for label in [
        "Repository notes/proj",
        "Repository notes/proj/drafts/inner",
    ] {
        assert!(h.query_by_label(label).is_some(), "{label}");
    }
    assert!(h.query_by_label("draft.md ? not staged").is_some());
    shot(&mut h, "git_nested");
}

#[test]
fn git_branch_picker_switches_creates_deletes_and_shows_git_refusal() {
    if !has_git() {
        return;
    }
    let fx = Fx::new();
    let notes = fx.notes();
    init_repo(&notes);
    git(&notes, &["add", "Welcome.md", "Ideas.md"]);
    git(&notes, &["commit", "-m", "first"]);
    git(&notes, &["switch", "-c", "feat-a"]);
    std::fs::write(notes.join("Ideas.md"), "# Ideas\n\non feat-a\n").unwrap();
    git(&notes, &["commit", "-am", "work on feat-a"]);
    git(&notes, &["switch", "-c", "merged-b"]);
    git(&notes, &["switch", "main"]);

    let mut h = harness(fx.opts(vec![notes.clone()]));
    assert!(wait(&mut h, 10, |h| availability(h) == GitAvailability::Ready));
    settle(&mut h);

    h.get_by_label("Switch Git branch").click();
    assert!(
        wait(&mut h, 10, |h| branch_names(h, &notes).len() == 3
            && picker_open(h)),
        "list loaded"
    );
    settle(&mut h);
    shot(&mut h, "git_branch_picker");
    h.get_by_label("Branch").type_text("feat");
    settle(&mut h);
    assert!(
        h.query_by_label("Create branch feat").is_some(),
        "a partial name can still become a new branch"
    );
    shot(&mut h, "git_branch_picker_filtered");

    std::fs::write(notes.join("Ideas.md"), "# Ideas\n\nlocal edit\n").unwrap();
    h.key_press(egui::Key::Enter);
    assert!(
        wait(&mut h, 10, |h| {
            GitModule::of(st(h))
                .and_then(|g| g.last_outcome().cloned())
                .is_some_and(|o| o.op == "Switch branch" && o.result.is_err())
        }),
        "refused"
    );
    settle(&mut h);
    assert!(!picker_open(&mut h), "the picker closed");
    let offer = notice(&mut h);
    assert!(
        offer
            .as_ref()
            .is_some_and(|(t, a)| t.contains("would overwrite") && *a == Some("Stash and switch")),
        "{offer:?}"
    );
    assert_eq!(branch_now(&notes), "main");
    shot(&mut h, "git_branch_switch_refused");
    st(&mut h).notice = None;
    git(&notes, &["checkout", "--", "Ideas.md"]);

    st(&mut h).commands.push(Command::Module {
        id: "git.branches",
        path: notes.clone(),
        arg: String::new(),
    });
    settle(&mut h);
    h.get_by_label("Branch").type_text("feat-a");
    settle(&mut h);
    h.key_press(egui::Key::Enter);
    assert!(
        wait(&mut h, 10, |_| branch_now(&notes) == "feat-a"),
        "switched"
    );
    assert!(wait(&mut h, 10, |h| GitModule::of(st(h)).is_some_and(
        |g| g
            .snapshot()
            .repos
            .first()
            .is_some_and(|r| r.branch == "feat-a")
    )));
    assert!(
        std::fs::read_to_string(notes.join("Ideas.md"))
            .unwrap()
            .contains("on feat-a")
    );

    st(&mut h).commands.push(Command::Module {
        id: "git.branches",
        path: notes.clone(),
        arg: String::new(),
    });
    settle(&mut h);
    h.get_by_label("Branch").type_text("topic");
    settle(&mut h);
    h.key_press(egui::Key::Enter);
    assert!(
        wait(&mut h, 10, |_| branch_now(&notes) == "topic"),
        "created and switched"
    );

    st(&mut h).commands.push(Command::Module {
        id: "git.branches",
        path: notes.clone(),
        arg: String::new(),
    });
    settle(&mut h);
    h.get_by_label("Branch").type_text("merged-b");
    settle(&mut h);
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::Delete);
    settle(&mut h);
    assert!(
        h.query_by_label_contains("Delete the branch merged-b")
            .is_some()
    );
    shot(&mut h, "git_branch_delete_confirm");
    h.get_by_label("Delete").click();
    assert!(
        wait(&mut h, 10, |h| !branch_names(h, &notes)
            .contains(&"merged-b".to_string())),
        "deleted"
    );
    assert!(picker_open(&mut h));
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert!(!picker_open(&mut h));
}

#[test]
fn git_remotes_dialog_adds_validates_fetches_renames_and_removes() {
    if !has_git() {
        return;
    }
    let fx = Fx::new();
    let notes = fx.notes();
    init_repo(&notes);
    git(&notes, &["add", "Welcome.md"]);
    git(&notes, &["commit", "-m", "first"]);
    let bare = fx.dir.path().join("remote.git");
    std::fs::create_dir_all(&bare).unwrap();
    git(&bare, &["init", "--bare", "-b", "main"]);

    let mut h = harness(fx.opts(vec![notes.clone()]));
    assert!(wait(&mut h, 10, |h| availability(h) == GitAvailability::Ready));
    open_git_panel(&mut h);
    assert!(
        h.query_by_label("More Git actions").is_some(),
        "the toolbar overflows at 260 px"
    );
    h.get_by_label("More Git actions").click();
    settle(&mut h);
    h.get_by_label("Remotes...").click();
    assert!(wait(&mut h, 10, |h| picker_open(h)
        && GitModule::of(st(h))
            .and_then(|g| g.remote_list(&notes))
            .is_some()));
    settle(&mut h);
    assert!(
        h.query_by_label("No remotes yet. Add one below.").is_some(),
        "designed empty state"
    );
    shot(&mut h, "git_remotes_empty");

    h.get_by_label("Remote name").type_text("origin");
    h.get_by_label("Remote URL").click();
    h.get_by_label("Remote URL")
        .type_text("ext::sh -c touch pwned");
    settle(&mut h);
    shot(&mut h, "git_remotes_invalid_url");
    assert!(h.query_by_label("This URL would run a command").is_some());
    assert!(
        h.get_by_label("Add remote").accesskit_node().is_disabled(),
        "Add is disabled"
    );
    h.get_by_label("Remote URL").click();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_label("Remote URL")
        .type_text(bare.to_str().unwrap());
    settle(&mut h);
    h.get_by_label("Add remote").click();
    assert!(
        wait(
            &mut h,
            10,
            |h| matches!(GitModule::of(st(h)).and_then(|g| g.remote_list(&notes)), Some(Ok(l)) if l.len() == 1)
        ),
        "added"
    );
    settle(&mut h);
    assert_eq!(git(&notes, &["remote"]), "origin");
    shot(&mut h, "git_remotes_listed");

    h.get_by_label("Fetch origin").click();
    assert!(
        wait(&mut h, 10, |h| GitModule::of(st(h))
            .and_then(|g| g.last_outcome().cloned())
            .is_some_and(|o| o.op == "Fetch" && o.result.is_ok())),
        "fetched"
    );
    settle(&mut h);
    assert!(
        h.query_all_by_label("Fetched").count() >= 1,
        "dialog line and status bar say so"
    );
    std::fs::remove_dir_all(&bare).unwrap();
    h.get_by_label("Fetch origin").click();
    assert!(
        wait(&mut h, 10, |h| GitModule::of(st(h))
            .and_then(|g| g.last_outcome().cloned())
            .is_some_and(|o| o.op == "Fetch" && o.result.is_err())),
        "failed fetch"
    );
    settle(&mut h);
    shot(&mut h, "git_remotes_fetch_failed");
    let id = egui::Id::NULL.with("iron_sheets_git_remotes");
    let dialog = h.ctx.memory(|m| m.area_rect(id)).expect("dialog");
    let inside = h
        .query_all_by_label_contains("run `git fetch` in a terminal")
        .any(|n| dialog.contains_rect(n.rect()));
    assert!(inside, "the dialog grows with its last line");

    h.get_by_label("Rename remote origin").click();
    settle(&mut h);
    h.get_by_label("New remote name").click();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_label("New remote name").type_text("upstream");
    settle(&mut h);
    h.get_by_label("Rename to this name").click();
    assert!(
        wait(
            &mut h,
            10,
            |h| matches!(GitModule::of(st(h)).and_then(|g| g.remote_list(&notes)), Some(Ok(l)) if l.iter().any(|r| r.name == "upstream"))
        ),
        "renamed"
    );
    settle(&mut h);
    h.get_by_label("Remove remote upstream").click();
    settle(&mut h);
    assert!(
        h.query_by_label_contains("Remove the remote upstream")
            .is_some()
    );
    h.get_by_label("Remove").click();
    assert!(
        wait(
            &mut h,
            10,
            |h| matches!(GitModule::of(st(h)).and_then(|g| g.remote_list(&notes)), Some(Ok(l)) if l.is_empty())
        ),
        "removed"
    );
    settle(&mut h);
    assert!(git(&notes, &["remote"]).is_empty());
    assert!(h.query_by_label("No remotes yet. Add one below.").is_some());
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert!(!picker_open(&mut h));
}

#[test]
fn git_panel_lists_repos_found_below_the_workspace_folder_with_their_own_status() {
    if !has_git() {
        return;
    }
    let fx = Fx::new();
    let notes = fx.notes();
    for (sub, file) in [("repos/foo", "foo.md"), ("bar", "bar.md")] {
        let dir = notes.join(sub);
        std::fs::create_dir_all(&dir).unwrap();
        init_repo(&dir);
        std::fs::write(dir.join(file), "one\ntwo\nthree\n").unwrap();
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-m", "first"]);
        std::fs::write(dir.join(file), "one\nTWO\nthree\n").unwrap();
    }
    let mut h = harness(fx.opts(vec![notes.clone()]));
    assert!(
        wait(&mut h, 10, |h| GitModule::of(st(h)).is_some_and(|g| g
            .snapshot()
            .repos
            .len()
            == 2)),
        "both repos found after the first frame"
    );
    assert_eq!(availability(&mut h), GitAvailability::Ready);
    open_git_panel(&mut h);
    for label in ["Repository notes/repos/foo", "Repository notes/bar"] {
        assert!(h.query_by_label(label).is_some(), "{label}");
    }
    assert!(
        h.query_by_label("foo.md M not staged").is_some()
            && h.query_by_label("bar.md M not staged").is_some(),
        "files of both repos are listed"
    );
    shot(&mut h, "git_panel_nested_repos");

    h.get_by_label("Repository notes/bar").click();
    settle(&mut h);
    shot(&mut h, "git_panel_nested_repo_picked");
    assert!(h.query_by_label_contains("Commit (0)").is_some());

    let note = notes.join("repos").join("foo").join("foo.md");
    st(&mut h).commands.push(Command::OpenPath {
        path: note.clone(),
        new_tab: true,
        line: None,
    });
    settle(&mut h);
    assert!(
        wait(&mut h, 10, |h| {
            let s = st(h);
            let (Some(g), Some(doc)) = (GitModule::of(s), s.docs.get(&note)) else {
                return false;
            };
            let (marks, _) = g.diff_marks(
                &note,
                doc.version,
                doc.text.len(),
                doc.is_dirty(),
                doc.last_edit,
                || doc.text.clone(),
            );
            marks.len() == 1
        }),
        "gutter marks come from the nested repo"
    );
    settle(&mut h);
    shot(&mut h, "git_nested_repo_gutter");
}

fn stash_count(h: &mut H, root: &Path) -> Option<usize> {
    GitModule::of(st(h))
        .and_then(|g| g.stash_list(root))
        .and_then(std::result::Result::ok)
        .map(|l| l.len())
}

fn open_stashes(h: &mut H, root: &Path, count: usize) {
    let want: Vec<String> = git(root, &["stash", "list", "--format=%H"])
        .lines()
        .map(str::to_string)
        .collect();
    assert_eq!(want.len(), count);
    st(h).commands.push(Command::Module {
        id: "git.stashes",
        path: root.to_path_buf(),
        arg: String::new(),
    });
    let fresh = |h: &mut H| {
        GitModule::of(st(h))
            .and_then(|g| g.stash_list(root))
            .and_then(std::result::Result::ok)
            .is_some_and(|l| {
                l.iter()
                    .map(|s| s.oid.as_str())
                    .eq(want.iter().map(String::as_str))
            })
    };
    assert!(
        wait(h, 10, |h| fresh(h) && picker_open(h)),
        "stash list loaded"
    );
    settle(h);
}

fn last_op(h: &mut H) -> Option<(&'static str, bool)> {
    GitModule::of(st(h)).and_then(|g| g.last_outcome().map(|o| (o.op, o.result.is_ok())))
}

#[test]
fn git_stash_picker_saves_applies_pops_drops_and_reports_a_conflict() {
    if !has_git() {
        return;
    }
    let fx = Fx::new();
    let notes = fx.notes();
    init_repo(&notes);
    git(&notes, &["add", "Welcome.md", "Ideas.md"]);
    git(&notes, &["commit", "-m", "first"]);
    let base = std::fs::read_to_string(notes.join("Ideas.md")).unwrap();
    std::fs::write(notes.join("Ideas.md"), "# Ideas\n\nwork in progress\n").unwrap();
    std::fs::write(notes.join("Scratch.md"), "scratch\n").unwrap();

    let mut h = harness(fx.opts(vec![notes.clone()]));
    assert!(wait(&mut h, 10, |h| GitModule::of(st(h)).is_some_and(
        |g| g
            .snapshot()
            .repos
            .first()
            .is_some_and(|r| r.changes.len() >= 2)
    )));
    open_git_panel(&mut h);

    h.get_by_label("More Git actions").click();
    settle(&mut h);
    shot(&mut h, "git_panel_more_menu");
    h.get_by_label("Stash...").click();
    assert!(
        wait(&mut h, 10, |h| stash_count(h, &notes) == Some(0)
            && picker_open(h)),
        "empty list loaded"
    );
    settle(&mut h);
    assert!(h.query_by_label_contains("No stashes yet").is_some());
    shot(&mut h, "git_stash_picker_empty");
    h.get_by_label("Stash").type_text("my wip");
    h.get_by_label("Include untracked files").click();
    settle(&mut h);
    assert!(
        h.query_by_label("Stash the current changes as my wip")
            .is_some()
    );
    h.key_press(egui::Key::Enter);
    assert!(
        wait(&mut h, 10, |_| std::fs::read_to_string(
            notes.join("Ideas.md")
        )
        .is_ok_and(|t| t == base)
            && !notes.join("Scratch.md").exists()),
        "stashed with the untracked file"
    );
    settle(&mut h);
    assert!(!picker_open(&mut h), "Enter closed the picker");
    assert!(git(&notes, &["stash", "list"]).contains("my wip"));

    open_stashes(&mut h, &notes, 1);
    shot(&mut h, "git_stash_picker");
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert!(!picker_open(&mut h));
    assert_eq!(git(&notes, &["stash", "list"]).lines().count(), 1);

    open_stashes(&mut h, &notes, 1);
    h.key_press(egui::Key::Enter);
    assert!(
        wait(&mut h, 10, |_| notes.join("Scratch.md").exists()),
        "applied"
    );
    assert_eq!(
        git(&notes, &["stash", "list"]).lines().count(),
        1,
        "apply keeps the stash"
    );
    git(&notes, &["stash", "drop"]);
    git(&notes, &["checkout", "--", "Ideas.md"]);
    std::fs::remove_file(notes.join("Scratch.md")).unwrap();
    std::fs::write(notes.join("Ideas.md"), "# Ideas\n\nsecond wip\n").unwrap();
    assert!(wait(&mut h, 10, |h| GitModule::of(st(h)).is_some_and(
        |g| g
            .snapshot()
            .repos
            .first()
            .is_some_and(|r| r.changes.iter().any(|c| c.rel == "Ideas.md"))
    )));
    st(&mut h).commands.push(Command::Module {
        id: "git.stash_save",
        path: notes.clone(),
        arg: "\0second".into(),
    });
    assert!(wait(&mut h, 10, |_| git(&notes, &["stash", "list"])
        .contains("second")));

    std::fs::write(notes.join("Ideas.md"), "# Ideas\n\nmeanwhile on main\n").unwrap();
    git(&notes, &["commit", "-am", "meanwhile"]);
    open_stashes(&mut h, &notes, 1);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Enter);
    assert!(
        wait(&mut h, 10, |h| last_op(h) == Some(("Pop stash", false))),
        "pop reported as failed"
    );
    settle(&mut h);
    assert!(!picker_open(&mut h));
    assert_eq!(
        git(&notes, &["stash", "list"]).lines().count(),
        1,
        "the stash is kept after a conflict"
    );
    assert!(
        h.query_all_by_label_contains("The stash is kept").count() >= 1,
        "error line in the panel"
    );
    shot(&mut h, "git_stash_pop_conflict");
    git(&notes, &["reset", "--hard", "-q"]);

    assert!(wait(&mut h, 10, |h| GitModule::of(st(h)).is_some_and(
        |g| g
            .snapshot()
            .repos
            .first()
            .is_some_and(|r| !r.changes.iter().any(|c| c.rel == "Ideas.md"))
    )));
    open_stashes(&mut h, &notes, 1);
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::Delete);
    settle(&mut h);
    assert!(h.query_by_label_contains("Drop stash@{0}").is_some());
    shot(&mut h, "git_stash_drop_confirm");
    h.get_by_label("Cancel").click();
    settle(&mut h);
    assert_eq!(git(&notes, &["stash", "list"]).lines().count(), 1);
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::Delete);
    settle(&mut h);
    h.get_by_label("Drop").click();
    assert!(
        wait(&mut h, 10, |h| stash_count(h, &notes) == Some(0)),
        "dropped, list refreshed"
    );
    assert!(git(&notes, &["stash", "list"]).is_empty());
}

#[test]
fn git_amend_box_loads_the_last_message_warns_when_pushed_and_rewrites_the_commit() {
    if !has_git() {
        return;
    }
    let fx = Fx::new();
    let notes = fx.notes();
    init_repo(&notes);
    git(&notes, &["add", "Welcome.md", "Ideas.md"]);
    git(&notes, &["commit", "-m", "first note"]);
    let bare = fx.home().join("remote.git");
    std::fs::create_dir_all(&bare).unwrap();
    git(&bare, &["init", "--bare", "-b", "main"]);
    git(&notes, &["remote", "add", "origin", bare.to_str().unwrap()]);
    git(&notes, &["push", "-u", "origin", "main"]);
    let count = git(&notes, &["rev-list", "--count", "HEAD"]);
    std::fs::write(notes.join("Ideas.md"), "# Ideas\n\nmore\n").unwrap();

    let mut h = harness(fx.opts(vec![notes.clone()]));
    assert!(wait(&mut h, 10, |h| GitModule::of(st(h)).is_some_and(
        |g| g
            .snapshot()
            .repos
            .first()
            .is_some_and(|r| r.upstream.is_some() && !r.changes.is_empty())
    )));
    open_git_panel(&mut h);
    shot(&mut h, "git_panel_amend_off");
    h.get_by_label("Amend last commit").click();
    assert!(
        wait(&mut h, 10, |h| h
            .get_by_label("Commit message")
            .value()
            .as_deref()
            == Some("first note")),
        "HEAD's message is in the box"
    );
    settle(&mut h);
    assert!(
        h.query_by_label_contains("already on origin/main")
            .is_some(),
        "warned, not refused"
    );
    assert!(
        h.query_by_label("Amend").is_some(),
        "the button says what it does"
    );
    shot(&mut h, "git_panel_amend_pushed_warning");

    h.get_by_label("Amend last commit").click();
    settle(&mut h);
    assert_eq!(
        h.get_by_label("Commit message").value().unwrap_or_default(),
        ""
    );
    assert!(
        h.query_by_label_contains("already on origin/main")
            .is_none()
    );
    h.get_by_label("Amend last commit").click();
    assert!(wait(&mut h, 10, |h| h
        .get_by_label("Commit message")
        .value()
        .as_deref()
        == Some("first note")));

    let msg = h.get_by_label("Commit message");
    msg.click();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_label("Commit message").type_text("reworded note");
    settle(&mut h);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Enter);
    assert!(
        wait(&mut h, 10, |_| git(&notes, &["log", "-1", "--format=%s"])
            == "reworded note"),
        "amended"
    );
    assert_eq!(git(&notes, &["rev-list", "--count", "HEAD"]), count);
    assert!(wait(&mut h, 10, |h| h
        .query_by_label("Amend last commit")
        .is_some()));
    settle(&mut h);
    assert_eq!(
        h.get_by_label("Commit message").value().unwrap_or_default(),
        "",
        "the box is cleared and unticked"
    );
    shot(&mut h, "git_panel_after_amend");
}

#[test]
fn git_file_history_lists_commits_and_opens_a_version_read_only() {
    if !has_git() {
        return;
    }
    let fx = Fx::new();
    let notes = fx.notes();
    init_repo(&notes);
    git(&notes, &["add", "Welcome.md", "Ideas.md"]);
    git(&notes, &["commit", "-m", "add ideas"]);
    for (i, w) in ["alpha", "beta", "gamma"].iter().enumerate() {
        std::fs::write(notes.join("Ideas.md"), format!("# Ideas\n\nversion {w}\n")).unwrap();
        git(&notes, &["commit", "-am", &format!("edit {i}: {w}")]);
    }
    let note = notes.join("Ideas.md");
    let mut h = harness(fx.opts(vec![notes]));
    assert!(wait(&mut h, 10, |h| availability(h) == GitAvailability::Ready));
    settle(&mut h);

    st(&mut h).commands.push(Command::Module {
        id: "git.history",
        path: note.clone(),
        arg: String::new(),
    });
    assert!(
        wait(&mut h, 10, |h| GitModule::of(st(h))
            .and_then(|g| g.file_history(&note))
            .is_some_and(|l| l.is_ok_and(|l| l.len() == 4))
            && picker_open(h)),
        "history loaded"
    );
    settle(&mut h);
    assert!(
        h.query_by_label_contains("edit 2: gamma").is_some()
            && h.query_by_label_contains("add ideas").is_some()
    );
    shot(&mut h, "git_history_list");

    h.key_press(egui::Key::ArrowDown);
    h.key_press(egui::Key::ArrowDown);
    h.key_press(egui::Key::Enter);
    assert!(
        wait(&mut h, 10, |h| h.query_by_label("version alpha").is_some()),
        "the old version shows"
    );
    settle(&mut h);
    assert!(h.query_by_label_contains("Read-only").is_some());
    shot(&mut h, "git_history_version");
    assert_eq!(
        std::fs::read_to_string(&note).unwrap(),
        "# Ideas\n\nversion gamma\n",
        "nothing was written to disk"
    );
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert!(
        picker_open(&mut h) && h.query_by_label_contains("edit 2: gamma").is_some(),
        "back at the list"
    );
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert!(!picker_open(&mut h));
    assert!(
        st(&mut h).tabs.active_path().is_none_or(|p| p != note),
        "no tab was opened for the old version"
    );
}

#[test]
fn git_file_history_shows_a_failed_state_for_a_note_outside_a_repo() {
    if !has_git() {
        return;
    }
    let fx = Fx::new();
    let notes = fx.notes();
    init_repo(&notes);
    git(&notes, &["add", "Welcome.md"]);
    git(&notes, &["commit", "-m", "one"]);
    let mut h = harness(fx.opts(vec![notes.clone()]));
    assert!(wait(&mut h, 10, |h| availability(h) == GitAvailability::Ready));
    let fresh = notes.join("Ideas.md");
    st(&mut h).commands.push(Command::Module {
        id: "git.history",
        path: fresh,
        arg: String::new(),
    });
    assert!(wait(&mut h, 10, |h| picker_open(h)
        && h.query_by_label_contains("No commits touch this file yet")
            .is_some()));
    shot(&mut h, "git_history_empty");
}

#[test]
fn the_end_key_shows_the_last_of_many_changes() {
    if !has_git() {
        return;
    }
    let fx = Fx::new();
    let notes = fx.notes();
    init_repo(&notes);
    for n in 0..200 {
        std::fs::write(notes.join(format!("zz{n:03}.md")), "").unwrap();
    }
    let mut h = harness(fx.opts(vec![notes]));
    assert!(wait(&mut h, 10, |h| availability(h) == GitAvailability::Ready));
    open_git_panel(&mut h);
    st(&mut h).focus_sidebar = true;
    settle(&mut h);
    assert!(
        h.query_by_label_contains("zz199.md").is_none(),
        "a long list"
    );
    h.key_press(egui::Key::End);
    settle(&mut h);
    let mut last = h.query_all_by_label_contains("zz199.md");
    let screen = h.ctx.content_rect();
    assert!(last.any(|n| screen.contains_rect(n.rect())));
}

fn open_changes(fx: &Fx, notes: &Path, at_least: usize) -> H {
    let mut h = harness(fx.opts(vec![notes.to_path_buf()]));
    assert!(wait(&mut h, 10, |h| GitModule::of(st(h)).is_some_and(
        |g| g
            .snapshot()
            .repos
            .first()
            .is_some_and(|r| r.changes.len() >= at_least)
    )));
    open_git_panel(&mut h);
    h
}

#[test]
fn git_discard_of_a_deleted_file_says_it_brings_the_file_back() {
    if !has_git() {
        return;
    }
    let fx = Fx::new();
    let notes = fx.notes();
    init_repo(&notes);
    git(&notes, &["add", "Welcome.md", "Ideas.md"]);
    git(&notes, &["commit", "-m", "first"]);
    std::fs::remove_file(notes.join("Ideas.md")).unwrap();
    let mut h = open_changes(&fx, &notes, 1);

    h.get_by_label("Discard Ideas.md").click();
    settle(&mut h);
    shot(&mut h, "git_discard_deleted_confirm");
    assert!(
        h.query_by_label_contains("Bring back the deleted file Ideas.md")
            .is_some()
    );
    assert!(h.query_by_label_contains("A copy is kept").is_none());
    h.get_by_label("Bring back").click();
    assert!(wait(&mut h, 10, |_| notes.join("Ideas.md").is_file()));
}

#[test]
fn git_discard_of_an_untracked_folder_backs_it_up_and_undo_restores_it() {
    if !has_git() {
        return;
    }
    let fx = Fx::new();
    let notes = fx.notes();
    init_repo(&notes);
    std::fs::write(notes.join(".gitignore"), "*.tmp\n").unwrap();
    git(&notes, &["add", ".gitignore", "Welcome.md"]);
    git(&notes, &["commit", "-m", "first"]);
    std::fs::create_dir_all(notes.join("drafts/sub")).unwrap();
    std::fs::write(notes.join("drafts/a.md"), "a\n").unwrap();
    std::fs::write(notes.join("drafts/sub/b.md"), "b\n").unwrap();
    std::fs::write(notes.join("drafts/keep.tmp"), "ignored\n").unwrap();
    std::fs::create_dir_all(notes.join("vendor")).unwrap();
    std::fs::write(notes.join("vendor/v.md"), "v\n").unwrap();
    std::fs::create_dir_all(notes.join("vendor/inner")).unwrap();
    init_repo(&notes.join("vendor/inner"));
    std::fs::write(notes.join("vendor/inner/i.md"), "i\n").unwrap();
    let mut h = open_changes(&fx, &notes, 2);

    h.get_by_label("Discard drafts/").click();
    settle(&mut h);
    shot(&mut h, "git_discard_folder_confirm");
    assert!(
        h.query_by_label_contains("Delete the untracked folder drafts?")
            .is_some()
    );
    h.get_by_label("Discard").click();
    assert!(
        wait(&mut h, 10, |_| !notes.join("drafts/a.md").exists()
            && !notes.join("drafts/sub").exists()),
        "untracked files deleted"
    );
    assert!(
        notes.join("drafts/keep.tmp").is_file(),
        "ignored files stay"
    );
    assert!(wait(&mut h, 30, |h| st(h).notice.is_some()), "toast");
    let text = st(&mut h).notice.as_ref().map(|n| n.text.clone()).unwrap();
    let backup = Path::new(text.split("Backup: ").nth(1).unwrap_or_default()).to_path_buf();
    assert!(
        backup.join("sub/b.md").is_file() && !backup.starts_with(&notes),
        "{text}"
    );
    st(&mut h).commands.push(Command::Module {
        id: "git.undo_discard",
        path: notes.clone(),
        arg: String::new(),
    });
    assert!(
        wait(&mut h, 10, |_| std::fs::read_to_string(
            notes.join("drafts/sub/b.md")
        )
        .is_ok_and(|t| t == "b\n")
            && notes.join("drafts/a.md").is_file()),
        "undo restored every file"
    );
    let _ = std::fs::remove_dir_all(backup.ancestors().nth(2).unwrap_or(&backup));

    assert!(wait(&mut h, 10, |h| h
        .query_by_label("Discard vendor/")
        .is_some()));
    h.get_by_label("Discard vendor/").click();
    settle(&mut h);
    h.get_by_label("Discard").click();
    assert!(wait(&mut h, 30, |h| h
        .query_all_by_label_contains("another Git repository")
        .next()
        .is_some()));
    shot(&mut h, "git_discard_folder_refused");
    assert!(notes.join("vendor/v.md").is_file() && notes.join("vendor/inner/i.md").is_file());
}

#[test]
fn git_file_history_in_a_repo_without_commits_is_empty_not_an_error() {
    if !has_git() {
        return;
    }
    let fx = Fx::new();
    let notes = fx.notes();
    init_repo(&notes);
    let mut h = harness(fx.opts(vec![notes.clone()]));
    assert!(wait(&mut h, 10, |h| availability(h) == GitAvailability::Ready));
    let note = notes.join("Ideas.md");
    st(&mut h).commands.push(Command::Module {
        id: "git.history",
        path: note.clone(),
        arg: String::new(),
    });
    assert!(wait(&mut h, 10, |h| GitModule::of(st(h))
        .and_then(|g| g.file_history(&note))
        .is_some()));
    settle(&mut h);
    shot(&mut h, "git_history_unborn");
    assert!(
        h.query_by_label_contains("No commits touch this file yet")
            .is_some()
    );
}

#[test]
fn a_clicked_repository_stays_chosen_until_another_note_is_shown() {
    if !has_git() {
        return;
    }
    let fx = Fx::new();
    let notes = fx.notes();
    for (sub, file) in [("foo", "foo.md"), ("bar", "bar.md")] {
        let dir = notes.join(sub);
        std::fs::create_dir_all(&dir).unwrap();
        init_repo(&dir);
        std::fs::write(dir.join(file), "one\n").unwrap();
    }
    git(&notes.join("bar"), &["add", "."]);
    let mut h = harness(fx.opts(vec![notes.clone()]));
    let both = |h: &mut H| GitModule::of(st(h)).is_some_and(|g| g.snapshot().repos.len() == 2);
    assert!(wait(&mut h, 10, both));
    open_git_panel(&mut h);
    for (open, click, commit) in [
        ("foo/foo.md", "bar", "Commit (1)"),
        ("bar/bar.md", "foo", "Commit (0)"),
    ] {
        st(&mut h).commands.push(Command::OpenPath {
            path: notes.join(open),
            new_tab: true,
            line: None,
        });
        settle(&mut h);
        h.get_by_label(&format!("Repository notes/{click}")).click();
        settle(&mut h);
        assert!(h.query_by_label_contains(commit).is_some(), "{click}");
    }
}

#[test]
fn a_repository_git_cannot_read_says_why_instead_of_offering_a_new_one() {
    if !has_git() {
        return;
    }
    let fx = Fx::new();
    let notes = fx.notes();
    std::fs::write(notes.join(".git"), "gitdir: nowhere\n").unwrap();
    let mut h = harness(fx.opts(vec![notes]));
    open_git_panel(&mut h);
    assert!(
        wait(&mut h, 20, |h| h
            .query_by_label_contains("Git cannot read notes: gitfile")
            .is_some()),
        "the reason"
    );
    settle(&mut h);
    assert!(h.query_by_label_contains("Initialize").is_none());
    shot(&mut h, "git_panel_unreadable");
}

#[test]
fn a_file_staged_with_space_far_down_is_followed_to_its_new_place() {
    if !has_git() {
        return;
    }
    let fx = Fx::new();
    let notes = fx.notes();
    init_repo(&notes);
    for i in 100..300 {
        std::fs::write(notes.join(format!("zz{i}.md")), "x\n").unwrap();
    }
    let mut h = harness(fx.opts(vec![notes]));
    assert!(wait(&mut h, 10, |h| availability(h) == GitAvailability::Ready));
    open_git_panel(&mut h);
    h.key_press(egui::Key::End);
    settle(&mut h);
    assert!(h.query_by_label_contains("zz299.md ? not staged").is_some());
    h.key_press(egui::Key::Space);
    assert!(
        wait(&mut h, 10, |h| h
            .query_by_label("zz299.md A staged")
            .is_some()),
        "the staged row is on screen"
    );
}
