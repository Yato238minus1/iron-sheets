use crate::common::*;
use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::core::i18n;
use iron_sheets::dialogs::Dialog;
use iron_sheets::state::AppState;
use iron_sheets_core::workspace::Workspace;

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn press(h: &mut H, m: Modifiers, k: Key) {
    h.key_press_modifiers(m, k);
    settle(h);
}

#[test]
fn ctrl_r_lists_the_workspaces_and_enter_switches() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    settle(&mut h);
    for n in ["Journal", "Research", "Teaching"] {
        st(&mut h).store.save(&Workspace::new(n)).expect("save");
    }
    st(&mut h).invalidate_workspace_list();
    press(&mut h, Modifiers::COMMAND, Key::R);
    assert!(st(&mut h).palette.open);
    h.get_by_label("Research");
    shot(&mut h, "workspace_switch_list");
    h.event(egui::Event::Text("teach".into()));
    settle(&mut h);
    press(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(st(&mut h).workspace.name, "Teaching");
    press(&mut h, Modifiers::COMMAND, Key::R);
    press(&mut h, Modifiers::NONE, Key::Escape);
    assert!(!st(&mut h).palette.open);
    assert_eq!(st(&mut h).workspace.name, "Teaching");
}

#[test]
fn a_second_window_on_one_workspace_says_so() {
    let fx = Fx::new();
    let mut one = harness(fx.opts(vec![fx.notes()]));
    settle(&mut one);
    let mut two = harness(fx.opts(vec![fx.notes()]));
    settle(&mut two);
    assert!(one.query_by_label("test (second window)").is_none());
    two.get_by_label("test (second window)");
    shot(&mut two, "workspace_second_window");
}

#[test]
fn the_question_about_unused_untitled_notes_names_them_in_both_languages() {
    i18n::isolate_thread();
    for (lang, trash, keep) in [
        ("en", "Move to trash", "Keep"),
        ("de", "In den Papierkorb verschieben", "Behalten"),
    ] {
        let fx = Fx::new();
        let dir = fx.dirs().untitled_dir();
        std::fs::create_dir_all(&dir).expect("mkdir");
        let file = dir.join("Untitled-3.md");
        std::fs::write(&file, "# Shopping list\n- milk").expect("write");
        std::fs::write(dir.join("Untitled-4.md"), "Call the bank").expect("write");
        let launch = || {
            let mut o = fx.opts(vec![fx.notes()]);
            o.config.language = lang.into();
            o.config.untitled_keep = 1;
            let mut h = harness(o);
            let t0 = std::time::Instant::now();
            while !st(&mut h).instance.idle_checked() {
                assert!(t0.elapsed().as_secs() < 10, "the check ends");
                h.step();
            }
            h.step();
            h
        };
        let store = iron_sheets_core::workspace::WorkspaceStore::new(&fx.dirs());
        let mut other = Workspace::new("Shopping");
        for f in ["Untitled-3.md", "Untitled-4.md"] {
            other
                .session
                .tabs
                .push(iron_sheets_core::workspace::TabState {
                    path: dir.join(f),
                    ..Default::default()
                });
        }
        store.save(&other).expect("save");
        let mut h = launch();
        assert!(st(&mut h).dialogs.current.is_none(), "counted from now on");
        drop(h);
        let mut h = launch();
        settle(&mut h);
        assert!(matches!(
            st(&mut h).dialogs.current,
            Some(Dialog::Confirm { .. })
        ));
        h.get_by_label_contains("Shopping list");
        h.get_by_label(trash);
        shot(&mut h, &format!("untitled_unused_{lang}"));
        h.get_by_label(keep).click();
        settle(&mut h);
        assert!(st(&mut h).dialogs.current.is_none() && file.exists());
        st(&mut h).commands.push(Command::OpenSettings);
        settle(&mut h);
        shot(&mut h, &format!("untitled_unused_settings_{lang}"));
    }
}

#[test]
fn questions_about_untitled_notes_that_are_in_danger() {
    i18n::isolate_thread();
    for lang in ["en", "de"] {
        let fx = Fx::new();
        let dir = fx.dirs().untitled_dir();
        std::fs::create_dir_all(&dir).expect("mkdir");
        std::fs::write(dir.join("Untitled-3.md"), "Lost in a crash").expect("write");
        let mut o = fx.opts(vec![fx.notes()]);
        o.config.language = lang.into();
        o.config.restore_session = false;
        let mut h = harness(o);
        let t0 = std::time::Instant::now();
        while st(&mut h).dialogs.current.is_none() {
            assert!(t0.elapsed().as_secs() < 10, "asked");
            h.step();
        }
        settle(&mut h);
        h.get_by_label_contains("Lost in a crash");
        shot(&mut h, &format!("untitled_lost_{lang}"));
        st(&mut h).dialogs.current = None;
        st(&mut h).commands.push(Command::StartUntitled {
            text: "Ideas for the garden".into(),
        });
        settle(&mut h);
        st(&mut h).commands.push(Command::Quit);
        settle(&mut h);
        h.get_by_label_contains("Ideas for the garden");
        shot(&mut h, &format!("untitled_quit_{lang}"));
        st(&mut h).dialogs.current = None;
        st(&mut h).commands.push(Command::SaveAll);
        st(&mut h)
            .store
            .save(&Workspace::new("other"))
            .expect("save");
        st(&mut h)
            .commands
            .push(Command::SwitchWorkspace("other".into()));
        settle(&mut h);
        st(&mut h).commands.push(Command::Quit);
        settle(&mut h);
        h.get_by_label_contains("Ideas for the garden");
        shot(&mut h, &format!("untitled_parked_{lang}"));
        assert!(!st(&mut h).quit_ok);
    }
}

#[test]
fn a_workspace_that_cannot_be_read_says_so() {
    i18n::isolate_thread();
    for lang in ["en", "de"] {
        let fx = Fx::new();
        let store = iron_sheets_core::workspace::WorkspaceStore::new(&fx.dirs());
        store.save(&Workspace::new("test")).expect("save");
        std::fs::write(store.file("test"), "{ half").expect("write");
        let mut o = fx.opts(vec![fx.notes()]);
        o.config.language = lang.into();
        let mut h = harness(o);
        settle(&mut h);
        h.get_by_label(["Try again", "Erneut versuchen"][usize::from(lang == "de")]);
        shot(&mut h, &format!("workspace_unread_{lang}"));
        assert!(st(&mut h).instance.unread);
        assert_eq!(
            std::fs::read_to_string(store.file("test")).expect("read"),
            "{ half"
        );
    }
}
