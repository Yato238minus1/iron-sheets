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
            }) => title(format!("Clicked {button} at {x:.0},{y:.0}")),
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
            Some(ToHelper::Move { x, y, .. }) => {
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
