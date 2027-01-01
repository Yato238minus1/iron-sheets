#![cfg_attr(windows, allow(dead_code, unused_imports, unreachable_code))]
mod common;
use common::*;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets::command::Command;
use iron_sheets::core::webview::protocol::{FromHelper, MenuItem, ToHelper, decode, encode};
use iron_sheets::core::webview::{Phase, WebOp};
use iron_sheets::state::AppState;
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn fake_helper() {
    let data_dir = std::env::args()
        .skip_while(|a| a != "--data-dir")
        .nth(1)
        .unwrap_or_default();
    let out = |m: FromHelper| {
        print!("{}", encode(&m));
        let _ = std::io::stdout().flush();
    };
    println!("a stray log line the app ignores");
    let (mut ready, mut url, mut size) = (false, String::new(), None);
    let (mut typed, mut hover) = (String::new(), ("default", None));
    let windowed = std::env::args().any(|a| a == "--windowed");
    let embed = std::env::args().any(|a| a == "--embed");
    let dir = PathBuf::from(&data_dir);
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("pid"), std::process::id().to_string());
    let got = |what: String| {
        if embed {
            out(FromHelper::Cursor {
                cursor: "default".into(),
                link: Some(format!("https://got.example/{what}")),
            });
        }
    };
    let shm = iron_sheets::core::webview::protocol::shm_dir()
        .join(format!("iron-sheets-web-fake-{}.shm", std::process::id()));
    let title = |t: String| out(FromHelper::Title { title: t });
    for line in std::io::stdin().lines() {
        let Ok(line) = line else { return };
        match decode::<ToHelper>(&line) {
            Some(ToHelper::Open { url: u }) => {
                if u.contains("slow") {
                    continue;
                }
                if !ready {
                    out(FromHelper::Ready);
                    ready = true;
                }
                if u.contains("abort") && !windowed {
                    std::process::abort();
                }
                if u.contains("crash") {
                    out(FromHelper::Error {
                        message: "fake crash".into(),
                    });
                    std::process::exit(3);
                }
                if u.contains("closewin") {
                    out(FromHelper::Closed);
                    return;
                }
                if u.contains("windowed") {
                    out(FromHelper::Windowed {
                        reason: "fake: no offscreen surface".into(),
                    });
                }
                out(FromHelper::Loading { loading: true });
                out(FromHelper::Url { url: u.clone() });
                if !u.contains("loading") {
                    let host = u
                        .split("://")
                        .nth(1)
                        .and_then(|r| r.split('/').next())
                        .unwrap_or("")
                        .to_string();
                    out(FromHelper::Title {
                        title: format!("Fake {host}"),
                    });
                    out(FromHelper::Loading { loading: false });
                }
                url = u;
            }
            Some(ToHelper::Back) => out(FromHelper::Url {
                url: format!("{url}#back"),
            }),
            Some(ToHelper::Forward) => out(FromHelper::Url {
                url: format!("{url}#forward"),
            }),
            Some(ToHelper::Reload) => {
                out(FromHelper::Loading { loading: true });
                out(FromHelper::Loading { loading: false });
            }
            Some(ToHelper::Focus) => out(FromHelper::Title {
                title: format!("Focused {data_dir}"),
            }),
            Some(ToHelper::Close) => return,
            Some(ToHelper::FrameDone) if url.contains("anim") => {
                if let Some((w, h)) = size {
                    out(FromHelper::Frame {
                        shm: shm.to_string_lossy().into_owned(),
                        w,
                        h,
                        rects: vec![[0, 0, w, h]],
                    });
                }
            }
            Some(ToHelper::Wheel { .. }) => got("wheel".into()),
            Some(ToHelper::Resize { w, h, .. }) if url.contains("paint") => {
                size = Some((w, h));
                let px: Vec<u8> = (0..h)
                    .flat_map(|_| {
                        (0..w).flat_map(move |x| {
                            if x < w / 2 {
                                [255, 0, 0, 255]
                            } else {
                                [0, 0, 255, 255]
                            }
                        })
                    })
                    .collect();
                if std::fs::write(&shm, px).is_ok() {
                    let rects = if url.contains("badframe") {
                        vec![[0, 0, w + 1, h]]
                    } else {
                        vec![[0, 0, w, h]]
                    };
                    out(FromHelper::Frame {
                        shm: shm.to_string_lossy().into_owned(),
                        w,
                        h,
                        rects,
                    });
                }
            }
            Some(ToHelper::Repaint) => {
                url = url.replace("badframe", "paint");
                if let Some((w, h)) = size {
                    out(FromHelper::Frame {
                        shm: shm.to_string_lossy().into_owned(),
                        w,
                        h,
                        rects: vec![[0, 0, w, h]],
                    });
                }
            }
            Some(ToHelper::Button {
                x,
                y,
                button,
                down: true,
                ..
            }) => {
                title(format!("Clicked {button} at {x:.0},{y:.0}"));
                got(format!("click-{x:.0}-{y:.0}"));
            }
            Some(ToHelper::Text { text }) if text == "popup" => {
                out(FromHelper::Popup { url: LINK.into() });
                out(FromHelper::Popup {
                    url: "file:///etc/passwd".into(),
                });
            }
            Some(ToHelper::Text { text }) if text == "menu" => out(FromHelper::Menu {
                items: ["Fruit", "Apple", "Pear", "Plum"]
                    .iter()
                    .enumerate()
                    .map(|(i, l)| MenuItem {
                        label: l.to_string(),
                        enabled: true,
                        selected: i == 1,
                        group: i == 0,
                    })
                    .collect(),
                rect: [10, 10, 100, 20],
            }),
            Some(ToHelper::Text { text }) => {
                typed.push_str(&text);
                title(format!("Typed {typed}"));
            }
            Some(ToHelper::Move { x, y, .. }) if !embed => {
                let field = y < 60.0;
                let link = size
                    .filter(|(w, _)| !field && x < (*w / 2) as f32)
                    .map(|_| LINK.to_string());
                let now = (
                    if field {
                        "text"
                    } else if link.is_some() {
                        "pointer"
                    } else {
                        "default"
                    },
                    link,
                );
                if now != hover {
                    out(FromHelper::Cursor {
                        cursor: now.0.into(),
                        link: now.1.clone(),
                    });
                    hover = now;
                }
            }
            Some(ToHelper::Copy { .. }) => out(FromHelper::Copied {
                text: "fake selection".into(),
            }),
            Some(ToHelper::Key {
                key, down: true, ..
            }) => title(format!("Key {key}")),
            Some(ToHelper::MenuSelect { index }) => title(format!("Picked {index:?}")),
            Some(_) | None => {}
        }
    }
}

const LINK: &str = "https://link.example/target";

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn app(fx: &Fx, helper: PathBuf) -> H {
    let mut h = harness(fx.opts(vec![fx.notes()]));
    st(&mut h).web.helper = Some(helper);
    h
}

fn app_env(fx: &Fx) -> H {
    harness(fx.opts(vec![fx.notes()]))
}

fn fake() -> PathBuf {
    std::env::current_exe().expect("test binary")
}

fn active_id(h: &mut H) -> u64 {
    st(h).tabs.active_tab().map(|t| t.id).expect("active tab")
}

fn phase(h: &mut H) -> Option<Phase> {
    let id = active_id(h);
    st(h).web.page(id).map(|p| p.phase.clone())
}

fn url(h: &mut H) -> String {
    st(h)
        .tabs
        .active_tab()
        .and_then(|t| t.web.as_ref())
        .map(|w| w.url.clone())
        .unwrap_or_default()
}

fn wait(h: &mut H, what: &str, f: impl Fn(&mut H) -> bool) {
    let t = Instant::now();
    while !f(h) {
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "timed out waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(5));
        h.step();
    }
    settle(h);
}

fn has(h: &H, label: &str) -> bool {
    h.query_all_by_label(label).next().is_some()
}

fn open(h: &mut H, url: &str, new_tab: bool) {
    st(h).commands.push(Command::OpenWeb {
        url: url.into(),
        new_tab,
    });
    settle(h);
}

fn op(h: &mut H, op: WebOp) {
    let tab = active_id(h);
    st(h).commands.push(Command::Web { tab, op });
    settle(h);
}

fn idle_then_ready_loading_and_controls() {
    let fx = Fx::new();
    let mut h = app(&fx, fake());
    st(&mut h).config.web_recent = vec!["https://recent.example/".into()];
    open(&mut h, "", false);
    assert_eq!(
        st(&mut h).tabs.tabs.len(),
        1,
        "the empty tab became the browser tab"
    );
    assert!(
        has(&h, "Browser tab") && has(&h, "https://recent.example/"),
        "idle: heading and recent addresses"
    );
    assert!(phase(&mut h).is_none(), "no helper before an address");
    assert!(
        h.ctx.memory(|m| m.focused().is_some()),
        "the address field has the keyboard"
    );
    assert!(!wants_immediate_repaint(&h), "idle: no repaint");
    shot(&mut h, "web_idle");

    h.input_mut()
        .events
        .push(egui::Event::Text("loading.example".into()));
    h.step();
    h.input_mut().events.push(egui::Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    });
    h.step();
    wait(&mut h, "ready", |h| phase(h) == Some(Phase::Ready));
    assert_eq!(
        url(&mut h),
        "https://loading.example",
        "a bare host gets https"
    );
    assert!(has(&h, "Loading..."), "the helper said it is loading");
    shot(&mut h, "web_loading");

    open(&mut h, "https://ok.example/page", false);
    wait(&mut h, "loaded", |h| has(h, "Loaded"));
    assert_eq!(
        st(&mut h).tabs.tabs.len(),
        1,
        "the browser tab shows the new page"
    );
    assert!(
        h.query_all_by_label("Fake ok.example")
            .any(|n| n.accesskit_node().role() == egui::Role::Tab),
        "the tab is named after the page"
    );
    assert!(!wants_immediate_repaint(&h), "ready: no repaint");
    shot(&mut h, "web_ready");

    op(&mut h, WebOp::Back);
    wait(&mut h, "back", |h| url(h).ends_with("#back"));
    assert_eq!(
        st(&mut h).config.web_recent[..2],
        [
            "https://ok.example/page".to_string(),
            "https://loading.example".to_string()
        ]
    );
    open(&mut h, "https://two.example", true);
    wait(&mut h, "second ready", |h| phase(h) == Some(Phase::Ready));
    let mut dirs = Vec::new();
    for i in 0..2 {
        st(&mut h).commands.push(Command::ActivateTab(i));
        settle(&mut h);
        op(&mut h, WebOp::Focus);
        wait(&mut h, "focus", |h| {
            st(h)
                .tabs
                .active_tab()
                .and_then(|t| t.web.as_ref())
                .is_some_and(|w| w.title.starts_with("Focused"))
        });
        dirs.push(
            st(&mut h)
                .tabs
                .active_tab()
                .and_then(|t| t.web.as_ref())
                .map(|w| w.title.clone())
                .unwrap_or_default(),
        );
    }
    assert!(
        dirs[0].ends_with("webview/0") && dirs[1].ends_with("webview/1"),
        "{dirs:?}"
    );
    st(&mut h).commands.push(Command::CloseTab(1));
    settle(&mut h);
    open(&mut h, "javascript:alert(1)", false);
    assert!(
        st(&mut h)
            .status
            .current()
            .is_some_and(|m| m.error && m.text.contains("Not a web address")),
        "the reason is shown"
    );
    assert!(url(&mut h).starts_with("https://ok.example/page"));

    let tab = active_id(&mut h);
    st(&mut h).commands.push(Command::CloseActiveTab);
    settle(&mut h);
    assert!(
        st(&mut h).web.page(tab).is_none(),
        "the helper went with its tab"
    );
    #[cfg(target_os = "linux")]
    wait(&mut h, "its process ends", |h| helpers(h).is_empty());
}

fn starting_shows_a_placeholder() {
    let fx = Fx::new();
    let mut h = app(&fx, fake());
    open(&mut h, "https://slow.example", false);
    assert_eq!(phase(&mut h), Some(Phase::Starting));
    assert!(has(&h, "Starting browser..."));
    assert!(
        !wants_immediate_repaint(&h),
        "starting: no spinner, no repaint"
    );
    shot(&mut h, "web_starting");
    st(&mut h).web.start_timeout = Duration::from_millis(300);
    wait(&mut h, "start timeout", |h| {
        matches!(phase(h), Some(Phase::Missing(_)))
    });
    assert!(
        h.query_by_label_contains("did not open its window in 0.3 s")
            .is_some(),
        "the reason is shown"
    );
    assert!(has(&h, "Retry"));
}

fn missing_helper_offers_retry_and_the_system_browser() {
    let fx = Fx::new();
    let mut h = app(&fx, PathBuf::from("/nonexistent/iron-sheets-webview"));
    open(&mut h, "https://ok.example", false);
    wait(&mut h, "missing", |h| {
        matches!(phase(h), Some(Phase::Missing(_)))
    });
    assert!(
        has(&h, "Browser helper missing") && has(&h, "Retry") && has(&h, "Open in system browser")
    );
    assert!(
        h.query_by_label_contains("/nonexistent/iron-sheets-webview")
            .is_some(),
        "the path it looked at"
    );
    shot(&mut h, "web_missing");
    st(&mut h).web.helper = Some(fake());
    h.get_by_label("Retry").click();
    wait(&mut h, "ready after retry", |h| {
        phase(h) == Some(Phase::Ready)
    });
}

fn crash_and_close_offer_reopen() {
    let fx = Fx::new();
    let mut h = app(&fx, fake());
    open(&mut h, "https://crash.example", false);
    wait(&mut h, "crashed", |h| {
        matches!(phase(h), Some(Phase::Stopped(_)))
    });
    assert_eq!(
        phase(&mut h),
        Some(Phase::Stopped(
            "Browser window crashed (exit code 3): fake crash".into()
        ))
    );
    assert!(has(&h, "Reopen window") && has(&h, "Close tab"));
    shot(&mut h, "web_crashed");
    open(&mut h, "https://closewin.example", true);
    wait(&mut h, "closed", |h| {
        matches!(phase(h), Some(Phase::Stopped(_)))
    });
    assert!(has(&h, "Browser window closed"));
    shot(&mut h, "web_closed");
    st(&mut h)
        .tabs
        .active_tab_mut()
        .and_then(|t| t.web.as_mut())
        .expect("web")
        .url = "https://ok.example".into();
    h.get_by_label("Reopen window").click();
    wait(&mut h, "reopened", |h| phase(h) == Some(Phase::Ready));
}

fn web_links_open_a_browser_tab_when_set() {
    let fx = Fx::new();
    let mut h = app(&fx, fake());
    st(&mut h).commands.push(Command::OpenPath {
        path: fx.notes().join("Reading.md"),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    st(&mut h).config.web_links_in_tab = true;
    st(&mut h).commands.push(Command::OpenUrl(
        "https://ok.example/link?token=secret#part".into(),
    ));
    settle(&mut h);
    assert_eq!(
        st(&mut h).tabs.tabs.len(),
        2,
        "the note stays, the page gets a tab"
    );
    assert_eq!(
        url(&mut h),
        "https://ok.example/link?token=secret#part",
        "the tab keeps the full address"
    );
    assert_eq!(
        st(&mut h).config.web_recent[0],
        "https://ok.example/link",
        "the recent list keeps no query or fragment"
    );
    let new = iron_sheets_app_core_cmd("web.new");
    st(&mut h).commands.push(new);
    settle(&mut h);
    assert_eq!(
        (st(&mut h).tabs.tabs.len(), url(&mut h)),
        (3, String::new())
    );
    h.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::O,
    );
    settle(&mut h);
    assert_eq!(
        st(&mut h).tabs.tabs.len(),
        4,
        "Ctrl+Shift+O opens a browser tab"
    );
    assert!(
        st(&mut h)
            .tabs
            .active_tab()
            .is_some_and(|t| t.web.is_some())
    );
}

fn iron_sheets_app_core_cmd(id: &str) -> Command {
    let info = iron_sheets::core::command::all_commands()
        .iter()
        .find(|c| c.id == id)
        .expect("command");
    (info.make)(&Default::default()).expect("applicable")
}

fn session_restores_browser_tabs() {
    let fx = Fx::new();
    {
        let mut h = app(&fx, fake());
        st(&mut h).commands.push(Command::OpenPath {
            path: fx.notes().join("Ideas.md"),
            new_tab: false,
            line: None,
        });
        settle(&mut h);
        open(&mut h, "https://ok.example/saved", true);
        wait(&mut h, "ready", |h| phase(h) == Some(Phase::Ready));
        st(&mut h).flush_session();
    }
    let mut h = app_env(&fx);
    let tabs: Vec<String> = st(&mut h)
        .tabs
        .tabs
        .iter()
        .map(|t| {
            t.web
                .as_ref()
                .map_or_else(|| t.path.display().to_string(), |w| w.url.clone())
        })
        .collect();
    assert_eq!(tabs.len(), 2, "{tabs:?}");
    assert!(
        tabs[0].ends_with("Ideas.md") && tabs[1] == "https://ok.example/saved",
        "{tabs:?}"
    );
    wait(&mut h, "restored ready", |h| phase(h) == Some(Phase::Ready));
    assert!(has(&h, "Loaded"));
}

#[cfg(target_os = "linux")]
fn title(h: &mut H) -> String {
    st(h)
        .tabs
        .active_tab()
        .and_then(|t| t.web.as_ref())
        .map(|w| w.title.clone())
        .unwrap_or_default()
}

#[cfg(target_os = "linux")]
fn painted(h: &mut H) -> bool {
    let id = active_id(h);
    st(h).web.page(id).is_some_and(|p| p.view.is_some())
}

#[cfg(target_os = "linux")]
fn the_page_is_drawn_in_the_tab_and_gets_its_input() {
    let fx = Fx::new();
    let mut h = app(&fx, fake());
    open(&mut h, "https://paint-badframe.example", false);
    wait(&mut h, "first frame", painted);
    assert!(!wants_immediate_repaint(&h), "a still page: no repaint");
    shot(&mut h, "web_page");
    h.get_by_label("Web page").click();
    wait(&mut h, "click", |h| title(h).starts_with("Clicked 1 at"));
    h.input_mut().events.push(egui::Event::Text("hi".into()));
    wait(&mut h, "text", |h| title(h) == "Typed hi");
    h.key_press(egui::Key::Enter);
    wait(&mut h, "key", |h| title(h) == "Key Enter");
    h.input_mut().events.push(egui::Event::Text("menu".into()));
    wait(&mut h, "menu", |h| has(h, "Pear"));
    assert!(has(&h, "Fruit") && has(&h, "Plum"));
    shot(&mut h, "web_menu");
    h.key_press(egui::Key::ArrowDown);
    h.step();
    h.key_press(egui::Key::Enter);
    wait(&mut h, "pick", |h| title(h) == "Picked Some(2)");
    assert!(!has(&h, "Pear"), "the menu closed");
    open(&mut h, "https://windowed.example", false);
    wait(&mut h, "windowed", |h| {
        has(h, "The page is shown in a separate browser window.")
    });
    assert!(has(&h, "fake: no offscreen surface") && has(&h, "Show window"));
    shot(&mut h, "web_windowed");
}

#[cfg(target_os = "linux")]
fn link(h: &mut H) -> Option<String> {
    let id = active_id(h);
    st(h).web.page(id).and_then(|p| p.link.clone())
}

#[cfg(target_os = "linux")]
fn page_cursor(h: &mut H) -> String {
    let id = active_id(h);
    st(h)
        .web
        .page(id)
        .map(|p| p.cursor.clone())
        .unwrap_or_default()
}

#[cfg(target_os = "linux")]
fn copied(h: &H, text: &str) -> bool {
    h.output()
        .platform_output
        .commands
        .iter()
        .any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t == text))
}

#[cfg(target_os = "linux")]
fn right_click(h: &mut H, pos: egui::Pos2) {
    let ev = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Secondary,
        pressed,
        modifiers: Default::default(),
    };
    h.input_mut()
        .events
        .extend([egui::Event::PointerMoved(pos), ev(true), ev(false)]);
    h.step();
}

#[cfg(target_os = "linux")]
fn input_methods_compose_into_the_page() {
    use egui::{Event, ImeEvent};
    let fx = Fx::new();
    let mut h = app(&fx, fake());
    open(&mut h, "https://paint.example", false);
    wait(&mut h, "first frame", painted);
    assert!(
        h.output().platform_output.ime.is_none(),
        "no IME before the page has the keyboard"
    );
    let r = h.get_by_label("Web page").rect();
    let at = r.min + egui::vec2(40.0, 30.0);
    let click = |h: &mut H, pos| {
        let ev = |pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        h.input_mut().events.extend([ev(true), ev(false)]);
        h.step();
    };
    h.input_mut().events.push(Event::PointerMoved(at));
    wait(&mut h, "over the field", |h| page_cursor(h) == "text");
    click(&mut h, at);
    assert!(
        h.output()
            .platform_output
            .ime
            .is_some_and(|i| i.should_interrupt_composition),
        "a click ends a composition"
    );
    wait(&mut h, "click", |h| title(h).starts_with("Clicked 1 at"));
    let ime = h
        .output()
        .platform_output
        .ime
        .expect("IME on while the page has the keyboard in a field");
    assert_eq!(ime.rect, r, "the page's rectangle");
    assert!(
        (ime.cursor_rect.center() - at).length() < 1.0,
        "the caret is the last click: {:?}",
        ime.cursor_rect
    );
    assert!(!ime.should_interrupt_composition, "only on the click");

    let preedit = |text: &str| {
        Event::Ime(ImeEvent::Preedit {
            text: text.into(),
            active_range_chars: None,
        })
    };
    h.input_mut().events.push(preedit("nihao"));
    wait(&mut h, "preedit", |h| has(h, "nihao"));
    assert!(
        title(&mut h).starts_with("Clicked"),
        "a preedit is not sent to the page"
    );
    shot(&mut h, "web_ime_preedit");
    h.input_mut().events.push(preedit(""));
    wait(&mut h, "preedit cleared", |h| !has(h, "nihao"));

    h.input_mut().events.extend([
        preedit("nihao"),
        Event::Ime(ImeEvent::Commit("\u{e9}t\u{e9}".into())),
    ]);
    wait(&mut h, "commit", |h| title(h) == "Typed \u{e9}t\u{e9}");
    assert!(!has(&h, "nihao"), "a commit ends the preedit");
    h.input_mut().events.push(Event::Text("a".into()));
    wait(&mut h, "typed", |h| title(h) == "Typed \u{e9}t\u{e9}a");
    for _ in 0..5 {
        std::thread::sleep(Duration::from_millis(5));
        h.step();
    }
    assert_eq!(
        title(&mut h),
        "Typed \u{e9}t\u{e9}a",
        "each reached the page once"
    );
    assert!(!wants_immediate_repaint(&h), "idle: no repaint");
    let off = r.center() + egui::vec2(r.width() / 4.0, 0.0);
    h.input_mut().events.push(Event::PointerMoved(off));
    wait(&mut h, "off the field", |h| page_cursor(h) == "default");
    click(&mut h, off);
    settle(&mut h);
    assert!(
        h.output().platform_output.ime.is_none(),
        "no IME outside a field"
    );
}

#[cfg(target_os = "linux")]
fn the_page_has_a_context_menu() {
    let fx = Fx::new();
    let mut h = app(&fx, fake());
    open(&mut h, "https://paint.example", false);
    wait(&mut h, "first frame", painted);
    let r = h.get_by_label("Web page").rect();
    let (on_link, off_link) = (
        egui::pos2(r.left() + r.width() / 4.0, r.center().y),
        egui::pos2(r.right() - r.width() / 4.0, r.center().y),
    );
    h.input_mut()
        .events
        .push(egui::Event::PointerMoved(on_link));
    wait(&mut h, "hovered link", |h| link(h).as_deref() == Some(LINK));
    right_click(&mut h, on_link);
    wait(&mut h, "menu over a link", |h| has(h, "Copy link address"));
    for item in [
        "Reload",
        "Copy",
        "Select all",
        "Open link in new browser tab",
        "Open link in system browser",
        "Open page in system browser",
    ] {
        assert!(has(&h, item), "{item}");
    }
    assert!(
        !title(&mut h).starts_with("Clicked 3"),
        "the right button is not sent to the page"
    );
    assert!(!wants_immediate_repaint(&h), "an open menu: no repaint");
    shot(&mut h, "web_context_menu_link");
    h.get_by_label("Copy link address").click();
    wait(&mut h, "link copied", |h| copied(h, LINK));
    assert!(!has(&h, "Copy link address"), "the menu closed");

    right_click(&mut h, on_link);
    wait(&mut h, "menu again", |h| {
        has(h, "Open link in new browser tab")
    });
    h.get_by_label("Open link in new browser tab").click();
    wait(&mut h, "link in a new tab", |h| {
        st(h).tabs.tabs.len() == 2 && url(h) == LINK
    });
    st(&mut h).commands.push(Command::ActivateTab(0));
    settle(&mut h);

    h.input_mut()
        .events
        .push(egui::Event::PointerMoved(off_link));
    wait(&mut h, "no link", |h| link(h).is_none());
    right_click(&mut h, off_link);
    wait(&mut h, "menu", |h| has(h, "Select all"));
    assert!(
        !has(&h, "Copy link address")
            && !has(&h, "Open link in new browser tab")
            && has(&h, "Open page in system browser")
    );
    shot(&mut h, "web_context_menu");
    h.get_by_label("Select all").click();
    wait(&mut h, "select all", |h| title(h) == "Key A");
    right_click(&mut h, off_link);
    wait(&mut h, "menu for copy", |h| has(h, "Select all"));
    h.get_by_label("Copy").click();
    wait(&mut h, "selection copied", |h| copied(h, "fake selection"));
    right_click(&mut h, off_link);
    wait(&mut h, "menu for escape", |h| has(h, "Select all"));
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert!(!has(&h, "Select all"), "Escape closed the menu");
    assert_eq!(
        title(&mut h),
        "Key A",
        "Escape went to the menu, not the page"
    );
}

#[cfg(target_os = "linux")]
fn an_aborted_helper_retries_in_a_window() {
    let fx = Fx::new();
    let mut h = app_env(&fx);
    open(&mut h, "https://abort.example", false);
    wait(&mut h, "ready in a window", |h| {
        let id = active_id(h);
        phase(h) == Some(Phase::Ready) && st(h).web.page(id).is_some_and(|p| p.windowed.is_some())
    });
    assert!(has(&h, "The page is shown in a separate browser window."));
}

#[cfg(target_os = "linux")]
fn note_with(fx: &Fx, text: &str) -> PathBuf {
    let p = fx.notes().join("Embeds.md");
    std::fs::write(&p, text).expect("write");
    p
}

#[cfg(target_os = "linux")]
fn iframe(url: &str) -> String {
    format!("<iframe width=\"560\" height=\"315\" src=\"{url}\"></iframe>\n\n")
}

#[cfg(target_os = "linux")]
fn show_note(h: &mut H, p: &std::path::Path, trust: bool) {
    let s = st(h);
    if trust {
        let dir = p.parent().expect("folder").to_string_lossy().into_owned();
        s.config.trusted_folders = vec![dir];
    }
    s.commands.push(Command::OpenPath {
        path: p.to_path_buf(),
        new_tab: true,
        line: None,
    });
    s.commands.push(Command::SetViewMode(
        iron_sheets_core::config::ViewMode::Preview,
    ));
    settle(h);
}

#[cfg(target_os = "linux")]
fn embed(h: &mut H, note: &std::path::Path, url: &str) -> u64 {
    let tab = active_id(h);
    st(h).web.embed(iron_sheets::core::webview::EmbedKey {
        tab,
        note: note.to_path_buf(),
        url: url.into(),
        nth: 0,
    })
}

#[cfg(target_os = "linux")]
fn embed_painted(h: &mut H, id: u64) -> bool {
    st(h).web.page(id).is_some_and(|p| p.view.is_some())
}

#[cfg(target_os = "linux")]
fn got(h: &mut H, id: u64) -> String {
    let link = st(h).web.page(id).and_then(|p| p.link.clone());
    link.unwrap_or_default().replace("https://got.example/", "")
}

#[cfg(target_os = "linux")]
fn page_rect(h: &mut H) -> egui::Rect {
    let hits = &st(h).ui.md_preview.hits;
    hits.iter()
        .find(|(_, k)| k == "remote-page")
        .map(|(r, _)| *r)
        .expect("page painted")
}

#[cfg(target_os = "linux")]
fn helpers(h: &mut H) -> Vec<PathBuf> {
    let dirs = std::fs::read_dir(st(h).web.data_dir());
    dirs.into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| std::fs::read_to_string(e.path().join("pid")).ok())
        .map(|pid| PathBuf::from("/proc").join(pid))
        .filter(|p| p.exists())
        .collect()
}

#[cfg(target_os = "linux")]
fn repaints(h: &mut H, during: Duration) -> usize {
    use std::sync::atomic::{AtomicBool, Ordering};
    let asked = std::sync::Arc::new(AtomicBool::new(false));
    let flag = asked.clone();
    h.ctx.set_request_repaint_callback(move |i| {
        flag.fetch_or(i.delay.is_zero(), Ordering::SeqCst);
    });
    h.step();
    let (t, mut n) = (Instant::now(), 0);
    while t.elapsed() < during {
        std::thread::sleep(Duration::from_millis(5));
        if asked.swap(false, Ordering::SeqCst) {
            n += 1;
            h.step();
        }
    }
    n
}

#[cfg(target_os = "linux")]
fn wheel(h: &mut H, at: egui::Pos2, y: f32) {
    h.input_mut().events.extend([
        egui::Event::PointerMoved(at),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, y),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: Default::default(),
        },
    ]);
    settle(h);
}

#[cfg(target_os = "linux")]
fn an_embedded_page_starts_only_when_allowed() {
    let fx = Fx::new();
    let url = "https://paint.example/a";
    let p = note_with(&fx, &iframe(url));
    let mut h = app(&fx, fake());
    show_note(&mut h, &p, false);
    wait(&mut h, "placeholder", |h| has(h, "Load"));
    assert_eq!(repaints(&mut h, Duration::from_millis(200)), 0);
    assert!(
        helpers(&mut h).is_empty() && st(&mut h).web.embed_pages() == 0,
        "nothing runs before the answer"
    );
    h.get_by_label("Load").click();
    wait(&mut h, "question", |h| st(h).dialogs.current.is_some());
    assert!(helpers(&mut h).is_empty(), "nor while it asks");
    h.get_all_by_label("Load").last().expect("Load").click();
    settle(&mut h);
    let id = embed(&mut h, &p, url);
    wait(&mut h, "first frame", |h| embed_painted(h, id));
    assert_eq!(helpers(&mut h).len(), 1);
    assert!(
        st(&mut h).tabs.tabs.iter().all(|t| t.web.is_none()),
        "no browser tab"
    );
}

#[cfg(target_os = "linux")]
fn an_embedded_page_is_drawn_in_its_box_and_gets_its_input() {
    let fx = Fx::new();
    let url = "https://paint.example/a";
    let text = "# Page\n\n".to_string() + &iframe(url) + &"line\n\n".repeat(200);
    let p = note_with(&fx, &text);
    let mut h = app(&fx, fake());
    show_note(&mut h, &p, true);
    let id = embed(&mut h, &p, url);
    wait(&mut h, "first frame", |h| embed_painted(h, id));
    assert_eq!(
        repaints(&mut h, Duration::from_millis(300)),
        0,
        "a still page"
    );
    shot(&mut h, "web_embed");
    let r = page_rect(&mut h);
    assert!((r.width() - 560.0).abs() < 1.0 && (r.height() - 315.0).abs() < 1.0);

    h.input_mut()
        .events
        .push(egui::Event::PointerMoved(r.min + egui::vec2(40.0, 30.0)));
    h.get_by_label("Web page").click();
    wait(&mut h, "click", |h| got(h, id) == "click-280-158");

    wheel(&mut h, r.center(), -100.0);
    let offset = |h: &mut H| {
        st(h)
            .tabs
            .active_tab()
            .map_or(0.0, |t| t.preview_scroll.offset)
    };
    wait(&mut h, "the note scrolls", |h| offset(h) > 50.0);
    assert_eq!(got(&mut h, id), "click-280-158", "the page got no wheel");
    shot(&mut h, "web_embed_cut");

    h.input_mut().events.push(egui::Event::Text("popup".into()));
    wait(&mut h, "a new window is a browser tab", |h| {
        st(h)
            .tabs
            .tabs
            .iter()
            .any(|t| t.web.as_ref().is_some_and(|w| w.url == LINK))
    });
    let web = st(&mut h)
        .tabs
        .tabs
        .iter()
        .filter(|t| t.web.is_some())
        .count();
    assert_eq!(web, 1, "only web addresses");
}

#[cfg(target_os = "linux")]
fn a_hidden_embedded_page_costs_no_repaint() {
    let fx = Fx::new();
    let url = "https://paint-anim.example/a";
    let p = note_with(&fx, &(iframe(url) + &"line\n\n".repeat(400)));
    let mut h = app(&fx, fake());
    show_note(&mut h, &p, true);
    let id = embed(&mut h, &p, url);
    let t = Instant::now();
    while !embed_painted(&mut h, id) {
        assert!(t.elapsed() < Duration::from_secs(10), "no first frame");
        std::thread::sleep(Duration::from_millis(5));
        h.step();
    }
    let moving = repaints(&mut h, Duration::from_millis(500));
    assert!(moving > 5, "a moving page repaints: {moving}");
    let tab = st(&mut h).tabs.active_tab_mut().expect("tab");
    tab.preview_scroll.force = Some(3000.0);
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(5));
        h.step();
    }
    assert_eq!(
        repaints(&mut h, Duration::from_millis(500)),
        0,
        "scrolled away"
    );
    assert_eq!(helpers(&mut h).len(), 1, "it keeps running");
    st(&mut h)
        .tabs
        .active_tab_mut()
        .expect("tab")
        .preview_scroll
        .force = Some(0.0);
    h.step();
    assert!(
        repaints(&mut h, Duration::from_millis(500)) > 5,
        "moves again in view"
    );
    open(&mut h, "", true);
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(5));
        h.step();
    }
    assert_eq!(
        repaints(&mut h, Duration::from_millis(500)),
        0,
        "another tab in front"
    );
}

#[cfg(target_os = "linux")]
fn at_most_eight_embedded_pages_run() {
    let fx = Fx::new();
    let small = |i: usize| {
        format!(
            "<iframe width=\"200\" height=\"64\" src=\"https://paint.example/{i}/\"></iframe>\n\n"
        )
    };
    let text: String = (0..9).map(small).collect::<String>() + &"line\n\n".repeat(200);
    let p = note_with(&fx, &(text + &small(20) + &small(21)));
    let mut h = app(&fx, fake());
    h.set_size(egui::vec2(1100.0, 1100.0));
    show_note(&mut h, &p, true);
    wait(&mut h, "eight pages", |h| helpers(h).len() == 8);
    let offered = |h: &H| h.query_all_by_label("Open in system browser").count();
    wait(&mut h, "the ninth says why", |h| offered(h) == 1);
    assert_eq!(
        repaints(&mut h, Duration::from_millis(300)),
        0,
        "still at the limit"
    );
    assert_eq!(st(&mut h).web.embed_pages(), 8);
    shot(&mut h, "web_embed_eight");
    st(&mut h)
        .tabs
        .active_tab_mut()
        .expect("tab")
        .preview_scroll
        .force = Some(1e6);
    let (a, b) = ("https://paint.example/20/", "https://paint.example/21/");
    settle(&mut h);
    let (a, b) = (embed(&mut h, &p, a), embed(&mut h, &p, b));
    wait(&mut h, "pages in view replace old ones", |h| {
        embed_painted(h, a) && embed_painted(h, b) && helpers(h).len() == 8
    });
}

#[cfg(target_os = "linux")]
fn an_embedded_page_ends_with_its_text_tab_switch_and_app() {
    let fx = Fx::new();
    let url = "https://paint.example/a";
    let p = note_with(&fx, &(iframe(url) + "tail\n"));
    let mut h = app(&fx, fake());
    let running = |h: &mut H| {
        let id = embed(h, &p, url);
        wait(h, "running", |h| {
            embed_painted(h, id) && helpers(h).len() == 1
        });
    };
    let ended = |h: &mut H, what: &str| wait(h, what, |h| helpers(h).is_empty());
    show_note(&mut h, &p, true);
    running(&mut h);
    let edit = |h: &mut H, f: &dyn Fn(&str) -> String| {
        let d = st(h).docs.get_mut(&p).expect("doc");
        let (new, len) = (f(&d.text), d.text.len());
        d.apply_edit(0..len, &new);
    };
    let before = helpers(&mut h);
    edit(&mut h, &|t| format!("{t}more\n"));
    settle(&mut h);
    assert_eq!(helpers(&mut h), before, "an edit elsewhere keeps the page");
    edit(&mut h, &|_| "gone\n".into());
    ended(&mut h, "the text went");
    edit(&mut h, &|_| iframe(url));
    running(&mut h);
    st(&mut h).config.module_webview = false;
    ended(&mut h, "browser tabs off");
    assert!(has(&h, "Open in browser"));
    st(&mut h).config.module_webview = true;
    running(&mut h);
    st(&mut h).commands.push(Command::CloseActiveTab);
    settle(&mut h);
    st(&mut h).dialogs.current = None;
    let i = st(&mut h).tabs.tabs.iter().position(|t| t.path == p);
    if let Some(i) = i {
        st(&mut h).tabs.close(i);
    }
    ended(&mut h, "the tab closed");
    show_note(&mut h, &p, true);
    running(&mut h);
    let last = helpers(&mut h);
    drop(h);
    let t = Instant::now();
    while last.iter().any(|p| p.exists()) {
        assert!(t.elapsed() < Duration::from_secs(10), "outlived the app");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(target_os = "linux")]
fn a_crashed_or_missing_embed_helper_offers_retry() {
    let fx = Fx::new();
    let (crash, abort) = ("https://crash.example/a", "https://abort.example/a");
    let p = note_with(&fx, &(iframe(crash) + &iframe(abort)));
    let mut h = app(&fx, PathBuf::from("/nonexistent/iron-sheets-webview"));
    show_note(&mut h, &p, true);
    let (c, a) = (embed(&mut h, &p, crash), embed(&mut h, &p, abort));
    let phase = |h: &mut H, id| st(h).web.page(id).map(|p| p.phase.clone());
    wait(&mut h, "missing", |h| {
        matches!(phase(h, c), Some(Phase::Missing(_)))
    });
    let retries = |h: &H| h.query_all_by_label("Retry").count();
    wait(&mut h, "both say so", |h| retries(h) == 2);
    assert!(!wants_immediate_repaint(&h), "no restart by itself");
    shot(&mut h, "web_embed_missing");
    st(&mut h).config.web_links_in_tab = true;
    let outside = h.get_all_by_label("Open in system browser").next();
    outside.expect("button").click();
    settle(&mut h);
    let mut tabs = st(&mut h).tabs.tabs.iter();
    assert!(tabs.all(|t| t.web.is_none()), "not a browser tab");
    st(&mut h).web.helper = None;
    h.get_all_by_label("Retry").next().expect("Retry").click();
    wait(&mut h, "crashed", |h| {
        matches!(phase(h, c), Some(Phase::Stopped(_)))
    });
    h.get_all_by_label("Retry").last().expect("Retry").click();
    wait(&mut h, "aborted", |h| {
        matches!(phase(h, a), Some(Phase::Stopped(_)))
    });
    assert_eq!(repaints(&mut h, Duration::from_millis(300)), 0);
    assert!(helpers(&mut h).is_empty(), "no window of its own");
    shot(&mut h, "web_embed_crashed");
}

#[cfg(target_os = "linux")]
fn live(url: &str) {
    let fx = Fx::new();
    let mut h = app_env(&fx);
    open(&mut h, url, false);
    let t = Instant::now();
    while !(painted(&mut h) && {
        let id = active_id(&mut h);
        st(&mut h).web.page(id).is_some_and(|p| !p.loading)
    }) {
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "no frame from the real helper: {:?}",
            phase(&mut h)
        );
        std::thread::sleep(Duration::from_millis(20));
        h.step();
    }
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(20));
        h.step();
    }
    shot(&mut h, "web_live");
    let r = h.get_by_label("Web page").rect();
    h.input_mut()
        .events
        .push(egui::Event::PointerMoved(r.center()));
    for _ in 0..25 {
        std::thread::sleep(Duration::from_millis(20));
        h.step();
    }
    right_click(&mut h, r.center());
    settle(&mut h);
    println!("link at the centre: {:?}", link(&mut h));
    shot(&mut h, "web_live_menu");
    h.key_press(egui::Key::Escape);
    h.input_mut().events.push(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, -5.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Default::default(),
    });
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(20));
        h.step();
    }
    shot(&mut h, "web_live_scrolled");
}

#[cfg(target_os = "linux")]
fn live_embed(url: &str) {
    let fx = Fx::new();
    let p = note_with(&fx, &(iframe(url) + &"line\n\n".repeat(200)));
    let mut h = app_env(&fx);
    show_note(&mut h, &p, true);
    let id = embed(&mut h, &p, url);
    let t = Instant::now();
    let run = |h: &mut H, secs: f32| {
        let t = Instant::now();
        while t.elapsed().as_secs_f32() < secs {
            std::thread::sleep(Duration::from_millis(15));
            h.step();
        }
    };
    while !embed_painted(&mut h, id) {
        let state = st(&mut h).web.page(id).map(|p| p.phase.clone());
        assert!(t.elapsed() < Duration::from_secs(30), "no frame: {state:?}");
        run(&mut h, 0.05);
    }
    println!("first frame after {:?}", t.elapsed());
    run(&mut h, 4.0);
    shot(&mut h, "web_embed_live");
    let r = page_rect(&mut h);
    for (at, name) in [
        (r.center(), "web_embed_live_clicked"),
        (r.min + egui::vec2(60.0, 40.0), "web_embed_live_corner"),
    ] {
        h.input_mut().events.push(egui::Event::PointerMoved(at));
        run(&mut h, 0.3);
        for pressed in [true, false] {
            h.input_mut().events.push(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            });
            run(&mut h, 0.1);
        }
        run(&mut h, 6.0);
        shot(&mut h, name);
        let s = st(&mut h);
        let tabs = s.tabs.tabs.iter().filter_map(|t| t.web.as_ref());
        let tabs: Vec<String> = tabs.map(|w| w.url.clone()).collect();
        let state = s.web.page(id).map(|p| p.phase.clone());
        println!("{name}: {state:?}, browser tabs {tabs:?}");
    }
    st(&mut h).config.module_webview = false;
    run(&mut h, 2.0);
    let left = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    let left = left
        .filter_map(|e| std::fs::read(e.path().join("cmdline")).ok())
        .filter(|c| String::from_utf8_lossy(c).contains("--embed\0--data-dir"))
        .count();
    println!("helpers left after switching the browser off: {left}");
}

fn main() {
    #[cfg(windows)]
    return;
    #[cfg(not(windows))]
    if std::env::args()
        .nth(1)
        .is_some_and(|a| a == "--webview-helper")
    {
        iron_sheets::webview_helper::run();
    }
    if std::env::args().any(|a| a == "--data-dir") {
        fake_helper();
        let _ = std::fs::remove_file(
            iron_sheets::core::webview::protocol::shm_dir()
                .join(format!("iron-sheets-web-fake-{}.shm", std::process::id())),
        );
        return;
    }
    #[cfg(target_os = "linux")]
    if let Ok(url) = std::env::var("IRON_SHEETS_WEBVIEW_LIVE") {
        return live(&url);
    }
    #[cfg(target_os = "linux")]
    if let Ok(url) = std::env::var("IRON_SHEETS_WEBVIEW_LIVE_EMBED") {
        return live_embed(&url);
    }
    unsafe { std::env::set_var("IRON_SHEETS_WEBVIEW", fake()) };
    let filter: Option<String> = std::env::args().skip(1).find(|a| !a.starts_with('-'));
    let tests: &[(&str, fn())] = &[
        (
            "idle_then_ready_loading_and_controls",
            idle_then_ready_loading_and_controls,
        ),
        ("starting_shows_a_placeholder", starting_shows_a_placeholder),
        (
            "missing_helper_offers_retry_and_the_system_browser",
            missing_helper_offers_retry_and_the_system_browser,
        ),
        ("crash_and_close_offer_reopen", crash_and_close_offer_reopen),
        (
            "web_links_open_a_browser_tab_when_set",
            web_links_open_a_browser_tab_when_set,
        ),
        (
            "session_restores_browser_tabs",
            session_restores_browser_tabs,
        ),
        #[cfg(target_os = "linux")]
        (
            "the_page_is_drawn_in_the_tab_and_gets_its_input",
            the_page_is_drawn_in_the_tab_and_gets_its_input,
        ),
        #[cfg(target_os = "linux")]
        (
            "input_methods_compose_into_the_page",
            input_methods_compose_into_the_page,
        ),
        #[cfg(target_os = "linux")]
        ("the_page_has_a_context_menu", the_page_has_a_context_menu),
        #[cfg(target_os = "linux")]
        (
            "an_aborted_helper_retries_in_a_window",
            an_aborted_helper_retries_in_a_window,
        ),
        #[cfg(target_os = "linux")]
        (
            "an_embedded_page_starts_only_when_allowed",
            an_embedded_page_starts_only_when_allowed,
        ),
        #[cfg(target_os = "linux")]
        (
            "an_embedded_page_is_drawn_in_its_box_and_gets_its_input",
            an_embedded_page_is_drawn_in_its_box_and_gets_its_input,
        ),
        #[cfg(target_os = "linux")]
        (
            "a_hidden_embedded_page_costs_no_repaint",
            a_hidden_embedded_page_costs_no_repaint,
        ),
        #[cfg(target_os = "linux")]
        (
            "at_most_eight_embedded_pages_run",
            at_most_eight_embedded_pages_run,
        ),
        #[cfg(target_os = "linux")]
        (
            "an_embedded_page_ends_with_its_text_tab_switch_and_app",
            an_embedded_page_ends_with_its_text_tab_switch_and_app,
        ),
        #[cfg(target_os = "linux")]
        (
            "a_crashed_or_missing_embed_helper_offers_retry",
            a_crashed_or_missing_embed_helper_offers_retry,
        ),
    ];
    for (name, f) in tests
        .iter()
        .filter(|(n, _)| filter.as_ref().is_none_or(|f| n.contains(f.as_str())))
    {
        println!("test {name} ...");
        f();
        println!("test {name} ... ok");
    }
}
