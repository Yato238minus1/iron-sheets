use crate::common::*;
use egui::accesskit::Role;
use egui::{Event, Key};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets::command::Command;
use iron_sheets::settings::Section;
use iron_sheets::state::AppState;
use iron_sheets_app_core::update::{self, ASSET, Fetch, Phase, Progress, SUMS};

const NAME: &str = match ASSET {
    Some(a) => a,
    None => "unsupported",
};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn until(h: &mut H, what: &str, done: impl Fn(&mut H) -> bool) {
    let t = Instant::now();
    while !done(h) {
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "timed out waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(20));
        h.step();
    }
    settle(h);
}

fn stub(online: Arc<AtomicBool>) -> Fetch {
    Arc::new(move |url: &str, _: Progress| {
        if !online.load(Ordering::SeqCst) {
            return Err("offline".into());
        }
        if url == update::api_url() {
            return Ok(format!(
                r#"{{"tag_name":"v99.1.0","html_url":"https://example.invalid/r",
                    "assets":[{{"name":"{NAME}","browser_download_url":"https://example.invalid/{NAME}"}},
                              {{"name":"{SUMS}","browser_download_url":"https://example.invalid/{SUMS}"}}]}}"#
            )
            .into_bytes());
        }
        Err(format!("unexpected {url}"))
    })
}

fn check_from_palette(h: &mut H) {
    st(h).commands.push(Command::CommandPalette);
    settle(h);
    h.event(Event::Text("Check for updates".into()));
    settle(h);
    h.key_press(Key::Enter);
}

#[test]
fn palette_check_shows_the_update_notice_and_a_failure_offers_retry() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let online = Arc::new(AtomicBool::new(false));
    let exe = fx.dir.path().join("bin").join("iron-sheets");
    std::fs::create_dir_all(exe.parent().expect("bin")).expect("mkdir");
    std::fs::write(&exe, b"old").expect("exe");
    st(&mut h).update.set_fetch(stub(online.clone()));
    st(&mut h).update.set_exe(exe);
    check_from_palette(&mut h);
    until(&mut h, "failed state", |h| {
        matches!(st(h).update.phase, Phase::Failed(_))
    });
    assert!(h.query_by_label("Update failed: offline").is_some());
    shot(&mut h, "update_failed");
    online.store(true, Ordering::SeqCst);
    h.get_by_label("Retry").click();
    until(&mut h, "update available", |h| {
        st(h).update.phase == Phase::Available
    });
    assert!(h.query_by_label("Update available: 99.1.0").is_some());
    for action in ["Download & install", "Release notes", "Later"] {
        assert!(h.query_by_label(action).is_some(), "{action} shown");
    }
    shot(&mut h, "update_available");
    h.get_by_label("Later").click();
    settle(&mut h);
    assert!(h.query_by_label_contains("Update available").is_none());
}

#[test]
fn settings_offer_the_automatic_updates_choice() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    st(&mut h).settings.open = true;
    st(&mut h).settings.section = Section::General;
    st(&mut h).settings.jump = Some("Updates");
    settle(&mut h);
    h.query_all_by_role(Role::ComboBox)
        .find(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|l| l.contains("Automatic updates"))
        })
        .expect("automatic updates selector")
        .click();
    settle(&mut h);
    shot(&mut h, "update_settings");
    h.get_by_label("Download and install automatically").click();
    settle(&mut h);
    assert_eq!(
        st(&mut h).config.update_mode,
        iron_sheets_core::config::UpdateMode::Auto
    );
}
