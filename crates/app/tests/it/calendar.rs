use crate::common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::state::{AppState, SidebarView};
use iron_sheets_app_core::calendar::Ymd;

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn wait_open(h: &mut H, p: &std::path::Path) {
    let t0 = std::time::Instant::now();
    while !st(h).tabs.is_open(p) && t0.elapsed() < std::time::Duration::from_secs(10) {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    settle(h);
}

fn open_nov_2026(fx: &Fx) -> H {
    let notes = fx.notes();
    std::fs::create_dir_all(notes.join("Daily")).unwrap();
    for d in ["2026-11-03", "2026-11-10", "2026-11-18"] {
        std::fs::write(
            notes.join("Daily").join(format!("{d}.md")),
            format!("# {d}\n"),
        )
        .unwrap();
    }
    let mut h = harness(fx.opts(vec![notes]));
    st(&mut h)
        .commands
        .push(Command::SetSidebarView(SidebarView::Calendar));
    st(&mut h).ui.calendar.select(Ymd {
        y: 2026,
        m: 11,
        d: 18,
    });
    settle(&mut h);
    wait_background_idle(&mut h);
    settle(&mut h);
    h
}

#[test]
fn month_grid_marks_days_with_a_daily_note() {
    let fx = Fx::new();
    let mut h = open_nov_2026(&fx);
    for d in [3, 10, 18] {
        assert!(
            h.query_by_label(&format!("{d} November 2026, has a note"))
                .is_some(),
            "day {d} marked"
        );
    }
    assert!(
        h.query_by_label("4 November 2026").is_some()
            && h.query_by_label("4 November 2026, has a note").is_none()
    );
    assert!(h.query_by_label("November 2026").is_some());
    shot(&mut h, "calendar_month");
}

#[test]
fn clicking_a_day_creates_and_opens_its_note() {
    let fx = Fx::new();
    let mut h = open_nov_2026(&fx);
    h.get_by_label("24 November 2026").click();
    let p = fx.notes().join("Daily").join("2026-11-24.md");
    wait_open(&mut h, &p);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "# 2026-11-24\n");
    assert_eq!(st(&mut h).tabs.active_path(), Some(p.as_path()));
    assert!(
        st(&mut h)
            .indexer
            .wait_idle(std::time::Duration::from_secs(10))
    );
    settle(&mut h);
    assert!(h.query_by_label("24 November 2026, has a note").is_some());
    shot(&mut h, "calendar_create");
}

#[test]
fn keyboard_moves_the_selection_and_enter_opens() {
    let fx = Fx::new();
    let mut h = open_nov_2026(&fx);
    st(&mut h).focus_sidebar = true;
    settle(&mut h);
    h.key_press(egui::Key::ArrowRight);
    h.key_press(egui::Key::ArrowDown);
    settle(&mut h);
    assert_eq!(
        st(&mut h).ui.calendar.sel,
        Ymd {
            y: 2026,
            m: 11,
            d: 26
        }
    );
    h.key_press(egui::Key::PageDown);
    settle(&mut h);
    assert_eq!(
        st(&mut h).ui.calendar.sel,
        Ymd {
            y: 2026,
            m: 12,
            d: 26
        }
    );
    h.key_press(egui::Key::Enter);
    let p = fx.notes().join("Daily").join("2026-12-26.md");
    wait_open(&mut h, &p);
    assert!(p.is_file());
}

#[test]
fn today_command_creates_todays_note_and_the_toggle_hides_the_tab() {
    let fx = Fx::new();
    let mut h = open_nov_2026(&fx);
    st(&mut h).commands.push(Command::OpenDaily(None));
    let t = iron_sheets_app_core::calendar::Ymd::today();
    let p = fx
        .notes()
        .join("Daily")
        .join(format!("{:04}-{:02}-{:02}.md", t.y, t.m, t.d));
    wait_open(&mut h, &p);
    assert!(p.is_file());
    st(&mut h).config.module_calendar = false;
    st(&mut h).settings_gen += 1;
    iron_sheets_app_core::settings_model::apply(st(&mut h), true);
    settle(&mut h);
    assert_eq!(st(&mut h).sidebar_view, SidebarView::Files);
    assert!(h.query_by_label("Calendar").is_none());
}

#[test]
fn the_calendar_language_names_months_and_starts_weeks_apart_from_the_app_language() {
    let fx = Fx::new();
    let mut h = open_nov_2026(&fx);
    st(&mut h).config.calendar_language = "de".into();
    st(&mut h).ui.calendar.select(Ymd {
        y: 2026,
        m: 3,
        d: 4,
    });
    settle(&mut h);
    assert!(h.query_by_label("März 2026").is_some(), "German month name");
    assert!(
        h.query_by_label("4 March 2026").is_some(),
        "a day's screen reader label stays in one language, the app's"
    );
    assert!(
        h.query_by_label("Previous month (Page Up)").is_some(),
        "the app stays English"
    );
    let _ = shot(&mut h, "calendar_language_de");
    st(&mut h).config.calendar_language = "en".into();
    settle(&mut h);
    assert!(h.query_by_label("March 2026").is_some());
}

#[test]
fn choose_folder_opens_the_calendar_settings() {
    let fx = Fx::new();
    let mut h = open_nov_2026(&fx);
    h.get_by_label("Choose folder...").click();
    settle(&mut h);
    let s = &st(&mut h).settings;
    assert!(s.open);
    assert_eq!(
        s.section,
        iron_sheets_app_core::settings_model::Section::Extensions
    );
    assert_eq!(s.current, Some("Calendar"));
}
