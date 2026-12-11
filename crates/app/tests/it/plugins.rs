use crate::common::*;
use egui::{Event, Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::core::modules::{Module, PLUGINS};
use iron_sheets::core::plugins::{PluginHost, PluginState};
use iron_sheets::state::AppState;
use std::path::Path;
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

const TOAST: &str = r#"{"toast":"hi from the command"}"#;

fn module(body: &str) -> Vec<u8> {
    let wat = format!(
        r#"(module
  (import "iron" "args" (func $args (param i32)))
  (import "iron" "reply" (func $reply (param i32 i32)))
  (memory (export "memory") 1)
  (data (i32.const 0) "{}")
  (data (i32.const 512) "{{}}")
  (func (export "iron_call") (param $len i32) (result i32) {body}))"#,
        TOAST.replace('"', "\\\"")
    );
    wat::parse_str(wat).expect("fixture compiles")
}

fn hello() -> Vec<u8> {
    module(&format!(
        r#"(call $args (i32.const 1024))
    (if (i32.eq (i32.load8_u (i32.const 1033)) (i32.const 99))
      (then (call $reply (i32.const 0) (i32.const {})))
      (else (call $reply (i32.const 512) (i32.const 2))))
    (i32.const 0)"#,
        TOAST.len()
    ))
}

fn spin() -> Vec<u8> {
    module("(loop $l (br $l)) (i32.const 0)")
}

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn wait(h: &mut H, what: &str, f: impl Fn(&mut AppState) -> bool) {
    let t = Instant::now();
    loop {
        h.step();
        if f(st(h)) {
            return;
        }
        if t.elapsed() > Duration::from_secs(30) {
            let logs: Vec<String> = st(h)
                .modules
                .get::<PluginHost>(PLUGINS)
                .and_then(|p| p.plugins())
                .into_iter()
                .flatten()
                .flat_map(|p| p.log.iter().cloned())
                .collect();
            panic!("timeout waiting for {what}; plugin logs: {logs:?}");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn notice(s: &AppState) -> String {
    s.notice
        .as_ref()
        .map_or_else(String::new, |n| n.text.clone())
}

fn run_from_palette(h: &mut H, query: &str) {
    h.key_press_modifiers(Modifiers::COMMAND, Key::P);
    settle(h);
    h.event(Event::Text(query.into()));
    settle(h);
    h.key_press(Key::Enter);
    settle(h);
}

fn write_wasm(dir: &Path, wasm: &[u8]) {
    std::fs::write(dir.join("plugin.wasm"), wasm).expect("write wasm");
}

#[test]
fn approve_run_fail_and_retry_a_plugin() {
    let fx = Fx::new();
    let dir = iron_sheets_core::plugins::plugins_dir(&fx.dirs()).join("hello");
    std::fs::create_dir_all(&dir).expect("plugin dir");
    std::fs::write(
        dir.join("plugin.toml"),
        "id = \"hello\"\nname = \"Hello\"\nversion = \"0.1.0\"\napi = 1\n[[commands]]\nid = \"greet\"\ntitle = \"Hello: greet\"\n",
    )
    .expect("manifest");
    write_wasm(&dir, &hello());
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.set_size(vec2(1100.0, 720.0));
    wait(&mut h, "review toast", |s| notice(s) == "1 new plugin");
    h.get_by_label("Review").click();
    settle(&mut h);
    assert!(st(&mut h).settings.open);
    h.get_by_label_contains("not approved");
    shot(&mut h, "plugins_review");

    h.get_by_label("Enable").click();
    wait(&mut h, "command listed", |s| {
        s.modules
            .get::<PluginHost>(PLUGINS)
            .is_some_and(|p| p.commands().len() == 1)
    });
    assert!(st(&mut h).config.plugins["hello"].enabled);
    st(&mut h).settings.open = false;
    settle(&mut h);
    run_from_palette(&mut h, "greet");
    wait(&mut h, "command toast", |s| {
        notice(s) == "Hello: hi from the command"
    });
    shot(&mut h, "plugins_command");

    write_wasm(&dir, &spin());
    st(&mut h).commands.push(Command::Plugin {
        id: "@reload".into(),
        arg: String::new(),
    });
    settle(&mut h);
    run_from_palette(&mut h, "greet");
    wait(&mut h, "failure toast", |s| {
        notice(s).starts_with("Plugin Hello stopped: out of fuel")
    });
    assert_eq!(
        st(&mut h)
            .notice
            .as_ref()
            .and_then(|n| n.action.as_ref())
            .map(|a| a.0),
        Some("Retry")
    );
    assert!(
        st(&mut h)
            .modules
            .get::<PluginHost>(PLUGINS)
            .is_some_and(|p| p.commands().is_empty()),
        "a failed plugin's commands are gone"
    );
    shot(&mut h, "plugins_failed");

    write_wasm(&dir, &hello());
    h.get_by_label("Retry").click();
    wait(&mut h, "command back", |s| {
        s.modules
            .get::<PluginHost>(PLUGINS)
            .is_some_and(|p| p.commands().len() == 1)
    });
    run_from_palette(&mut h, "greet");
    wait(&mut h, "toast after retry", |s| {
        notice(s) == "Hello: hi from the command"
    });
    st(&mut h).commands.push(Command::OpenSettings);
    settle(&mut h);
    let host = st(&mut h).modules.get::<PluginHost>(PLUGINS).expect("host");
    let p = &host.plugins().expect("listed")[0];
    assert!(matches!(
        host.state(p),
        PluginState::Enabled | PluginState::Slow(_)
    ));
    shot(&mut h, "plugins_retry");
}

fn host(h: &mut H) -> &mut PluginHost {
    st(h)
        .modules
        .get_mut::<PluginHost>(PLUGINS)
        .expect("plugin host")
}

fn open_note(h: &mut H, p: &Path) {
    st(h).commands.push(Command::OpenPath {
        path: p.to_path_buf(),
        new_tab: false,
        line: None,
    });
    settle(h);
}

const DECO_NOTE: &str = "First paragraph of the note.\n\nSecond paragraph, plain words.\n\nThird paragraph stays as it is.\n";

#[test]
fn plugin_decorations_render_and_an_edit_asks_only_its_paragraph_again() {
    let fx = Fx::new();
    let p = fx.notes().join("Deco.md");
    std::fs::write(&p, DECO_NOTE).expect("note");
    plugins::install(&fx.dirs(), "deco", plugins::DECORATE, &plugins::decorate());
    let mut o = fx.opts(vec![fx.notes()]);
    plugins::grant(&mut o.config, "deco", true, false);
    let mut h = harness(o);
    h.set_size(vec2(900.0, 500.0));
    open_note(&mut h, &p);
    wait(&mut h, "decorations", |s| {
        let host = s.modules.get::<PluginHost>(PLUGINS).expect("host");
        host.cached() >= 3 && host.in_flight() == 0
    });
    settle(&mut h);
    let png = shot(&mut h, "plugins_decorations");
    let img = image::open(png).expect("png").to_rgba8();
    let red = img.pixels().filter(|p| p.0 == [224, 64, 64, 255]).count();
    assert!(
        red >= 12,
        "a squiggle under the first 4 bytes of each paragraph: {red} red pixels"
    );
    let before = host(&mut h).cached();
    let at = DECO_NOTE.find("plain").expect("word");
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.pending_cursor = Some(at..at);
    }
    settle(&mut h);
    h.event(Event::Text("x".into()));
    wait(&mut h, "the edited paragraph answered", |s| {
        let host = s.modules.get::<PluginHost>(PLUGINS).expect("host");
        host.in_flight() == 0 && host.cached() > before
    });
    settle(&mut h);
    assert!(
        st(&mut h)
            .docs
            .get(&p)
            .expect("doc")
            .text
            .contains("xplain")
    );
    assert_eq!(
        host(&mut h).cached(),
        before + 1,
        "only the edited paragraph was asked again"
    );
}

fn write_reply(version: u64) -> String {
    format!(
        r#"{{"toast":"edited","edits":[{{"path":"Write.md","version":{version},"range":[0,5],"text":"HELLO"}},{{"path":"Write.md","version":{version},"range":[6,11],"text":"WORLD"}}],"create":{{"dir":"","name":"Made by plugin.md","text":"made"}}}}"#
    )
}

fn logged(s: &AppState, id: &str, start: &str) -> bool {
    s.modules.get::<PluginHost>(PLUGINS).is_some_and(|h| {
        h.plugins()
            .into_iter()
            .flatten()
            .any(|p| p.id() == id && p.log.iter().any(|l| l.starts_with(start)))
    })
}

#[test]
fn plugin_writes_need_the_permission_are_one_undo_step_and_never_stale() {
    let fx = Fx::new();
    let p = fx.notes().join("Write.md");
    let original = "hello world, from a note\n";
    std::fs::write(&p, original).expect("note");
    let cmd = |name: &str| format!("[[commands]]\nid = \"go\"\ntitle = \"{name}: go\"\n");
    let rw = format!(
        "[permissions]\nread = true\nwrite = true\n{}",
        cmd("Writer")
    );
    let ro = format!("[permissions]\nread = true\n{}", cmd("Reader"));
    plugins::install(&fx.dirs(), "writer", &rw, &plugins::on_command("{}"));
    plugins::install(&fx.dirs(), "reader", &ro, &plugins::on_command("{}"));
    let mut o = fx.opts(vec![fx.notes()]);
    plugins::grant(&mut o.config, "writer", true, true);
    plugins::grant(&mut o.config, "reader", true, false);
    let other = fx.notes().join("Other.md");
    std::fs::write(&other, "another note\n").expect("note");
    let mut h = harness(o);
    h.set_size(vec2(1100.0, 720.0));
    open_note(&mut h, &p);
    let v = st(&mut h).docs.get(&p).expect("doc").version;
    st(&mut h).commands.push(Command::OpenPath {
        path: other,
        new_tab: true,
        line: None,
    });
    settle(&mut h);
    let dir = iron_sheets_core::plugins::plugins_dir(&fx.dirs());
    for id in ["writer", "reader"] {
        write_wasm(&dir.join(id), &plugins::on_command(&write_reply(v)));
    }
    st(&mut h).commands.push(Command::Plugin {
        id: "@reload".into(),
        arg: String::new(),
    });
    wait(&mut h, "commands listed", |s| {
        s.modules
            .get::<PluginHost>(PLUGINS)
            .is_some_and(|p| p.commands().len() == 2)
    });

    run_from_palette(&mut h, "Reader: go");
    wait(&mut h, "denied log line", |s| {
        logged(s, "reader", "create denied")
    });
    assert!(logged(
        st(&mut h),
        "reader",
        "edits denied: the plugin has no write permission"
    ));
    assert_eq!(st(&mut h).docs.get(&p).expect("doc").text, original);

    run_from_palette(&mut h, "Writer: go");
    wait(&mut h, "the edit", |s| {
        s.docs
            .get(&p)
            .is_some_and(|d| d.text.starts_with("HELLO WORLD"))
    });
    let made = fx.notes().join("Made by plugin.md");
    wait(&mut h, "the new note open", |s| {
        s.tabs.active_path() == Some(made.as_path())
    });
    assert_eq!(std::fs::read_to_string(&made).expect("created"), "made");
    open_note(&mut h, &p);
    shot(&mut h, "plugins_write");

    open_note(&mut h, &made);
    run_from_palette(&mut h, "Writer: go");
    wait(&mut h, "stale edit dropped", |s| {
        logged(s, "writer", "edit dropped: the note changed")
    });
    wait(&mut h, "second note", |_| {
        fx.notes().join("Made by plugin 1.md").exists()
    });
    let doc = st(&mut h).docs.get_mut(&p).expect("doc");
    assert_eq!(
        doc.text, "HELLO WORLD, from a note\n",
        "the stale edit changed nothing"
    );
    doc.undo();
    assert_eq!(doc.text, original, "the plugin's edits were one undo step");
}

fn show_plugins_view(h: &mut H) {
    st(h).commands.push(Command::SetSidebarView(
        iron_sheets::state::SidebarView::Plugins,
    ));
    settle(h);
}

fn panel_json(title: &str, rows: impl Iterator<Item = String>) -> String {
    format!(
        r#"{{"panel":{{"title":"{title}","rows":[{}]}}}}"#,
        rows.collect::<Vec<_>>().join(",")
    )
}

fn wheel(dy: f32) -> Event {
    Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, dy),
        modifiers: Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
    }
}

fn frame_ms(h: &mut H, frames: usize, dy: f32) -> f64 {
    let t = Instant::now();
    for _ in 0..frames {
        if dy != 0.0 {
            h.event(wheel(dy));
        }
        h.step();
    }
    t.elapsed().as_secs_f64() * 1000.0 / frames as f64
}

#[test]
fn plugin_panels_list_ten_thousand_rows_and_run_their_actions() {
    let fx = Fx::new();
    for i in 1..=3 {
        std::fs::write(fx.notes().join(format!("n{i}.md")), format!("note {i}\n")).expect("note");
    }
    let manifest = "[permissions]\nread = true\n[events]\npanel = true\n[[commands]]\nid = \"go\"\ntitle = \"go\"\n";
    let a = panel_json(
        "Notes",
        std::iter::once(r#"{"text":"Run go","cmd":"go"}"#.to_string())
            .chain((1..5000).map(|i| format!(r#"{{"text":"Note {i}","path":"n{i}.md"}}"#))),
    );
    let b = panel_json(
        "Plain",
        (0..5000).map(|i| format!(r#"{{"text":"B row {i}"}}"#)),
    );
    plugins::install(
        &fx.dirs(),
        "pa",
        manifest,
        &plugins::by_event(r#"{"toast":"ran go"}"#, &a),
    );
    plugins::install(&fx.dirs(), "pb", manifest, &plugins::by_event("{}", &b));
    let mut o = fx.opts(vec![fx.notes()]);
    plugins::grant(&mut o.config, "pa", true, false);
    plugins::grant(&mut o.config, "pb", true, false);
    let mut h = harness(o);
    h.set_size(vec2(1100.0, 720.0));
    h.event(Event::PointerMoved(egui::pos2(120.0, 300.0)));
    let files_ms = frame_ms(&mut h, 30, -400.0);
    show_plugins_view(&mut h);
    wait(&mut h, "both panels", |s| {
        let host = s.modules.get::<PluginHost>(PLUGINS).expect("host");
        host.panel_view().len() == 10_002
    });
    settle(&mut h);
    h.get_by_label("pa · Notes");
    shot(&mut h, "plugins_panel");

    h.get_by_label("Note 2").click();
    let n2 = fx.notes().join("n2.md");
    wait(&mut h, "note opened from the panel", |s| {
        s.tabs.active_path() == Some(n2.as_path())
    });
    st(&mut h).notice = None;
    h.get_by_label("Run go").click();
    wait(&mut h, "command toast", |s| notice(s) == "pa: ran go");

    h.event(Event::PointerMoved(egui::pos2(120.0, 300.0)));
    let still_ms = frame_ms(&mut h, 30, 0.0);
    let scroll_ms = frame_ms(&mut h, 60, -400.0);
    println!(
        "plugin panel, 10 002 lines: {scroll_ms:.2} ms per scrolled frame, {still_ms:.2} ms still (files view scrolled: {files_ms:.2} ms)"
    );
    assert!(scroll_ms < 16.0, "virtualized: {scroll_ms:.2} ms per frame");
    for _ in 0..10 {
        h.event(wheel(-1_000_000.0));
        h.step();
    }
    settle(&mut h);
    h.get_by_label("B row 4999");
}

#[test]
#[ignore = "builds a wasm plugin: needs the wasm32-unknown-unknown target or rust-src"]
fn sample_wordcount_plugin_counts_decorates_and_lists_todos() {
    let wasm_path = build_plugin("sample-wordcount");
    let fx = Fx::new();
    let installed =
        iron_sheets_core::plugins::install_plugin(&wasm_path, &fx.dirs()).expect("install wasm");
    assert_eq!(installed.id, "sample-wordcount");
    assert_eq!(installed.wasm, "sample_wordcount.wasm");
    let note = fx.notes().join("Todo.md");
    std::fs::write(&note, "one two TODO three\n\nplain words here\n").expect("note");
    std::fs::write(fx.notes().join("Done.md"), "nothing open\n").expect("note");
    let mut o = fx.opts(vec![fx.notes()]);
    plugins::grant(&mut o.config, "sample-wordcount", true, false);
    let mut h = harness(o);
    wait(&mut h, "sample-wordcount listed", |s| {
        s.modules
            .get::<PluginHost>(PLUGINS)
            .is_some_and(|p| !p.commands().is_empty())
    });
    open_note(&mut h, &note);
    run_from_palette(&mut h, "count words");
    wait(&mut h, "word count toast", |s| {
        notice(s) == "Word count: 7 words (saved text)"
    });
    wait(&mut h, "TODO decorated", |s| {
        s.modules
            .get::<PluginHost>(PLUGINS)
            .is_some_and(|p| p.cached() >= 2 && p.in_flight() == 0)
    });
    show_plugins_view(&mut h);
    wait(&mut h, "TODO panel", |s| {
        s.modules
            .get::<PluginHost>(PLUGINS)
            .is_some_and(|p| p.panel_view().len() == 2)
    });
    settle(&mut h);
    h.get_by_label("Word count · Notes with TODO");
    h.get_by_label("Todo (1)");
    shot(&mut h, "plugins_sample_wordcount");
}

#[test]
fn plugin_panel_empty_and_failed_states() {
    let fx = Fx::new();
    let mut o = fx.opts(vec![fx.notes()]);
    plugins::grant(&mut o.config, "bad", false, false);
    let mut h = harness(o);
    h.set_size(vec2(1100.0, 720.0));
    show_plugins_view(&mut h);
    h.get_by_label("No plugin panels");
    shot(&mut h, "plugins_panel_empty");
    h.get_by_label("Settings > Plugins").click();
    settle(&mut h);
    assert!(
        st(&mut h).settings.open,
        "the link opens Settings > Plugins"
    );
    st(&mut h).settings.open = false;
    settle(&mut h);

    plugins::install(&fx.dirs(), "bad", "[events]\npanel = true\n", &spin());
    st(&mut h).commands.push(Command::Plugin {
        id: "@reload".into(),
        arg: String::new(),
    });
    wait(&mut h, "the failure", |s| {
        notice(s).starts_with("Plugin bad stopped: out of fuel")
    });
    st(&mut h).notice = None;
    settle(&mut h);
    h.get_by_label_contains("out of fuel");
    shot(&mut h, "plugins_panel_failed");
    let ok = panel_json(
        "Fine",
        std::iter::once(r#"{"text":"back again"}"#.to_string()),
    );
    write_wasm(
        &iron_sheets_core::plugins::plugins_dir(&fx.dirs()).join("bad"),
        &plugins::by_event("{}", &ok),
    );
    h.get_by_label("Retry").click();
    wait(&mut h, "the panel after Retry", |s| {
        s.modules.get::<PluginHost>(PLUGINS).is_some_and(|p| {
            matches!(
                p.panel_view().line(1),
                Some(iron_sheets::core::plugins::PanelLine::Row(..))
            )
        })
    });
    settle(&mut h);
    h.get_by_label("back again");
}

#[derive(Debug)]
struct TestDroppedFile(std::path::PathBuf);

impl egui::DroppedFile for TestDroppedFile {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

fn leb_u32(mut n: u32) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let mut b = (n & 0x7f) as u8;
        n >>= 7;
        if n != 0 {
            b |= 0x80;
        }
        out.push(b);
        if n == 0 {
            return out;
        }
    }
}

fn wasm_with_manifest(wasm: &[u8], manifest: &str) -> Vec<u8> {
    let mut sec = leb_u32(iron_sheets_core::plugins::MANIFEST_SECTION.len() as u32);
    sec.extend_from_slice(iron_sheets_core::plugins::MANIFEST_SECTION.as_bytes());
    sec.extend_from_slice(manifest.as_bytes());
    let mut out = wasm.to_vec();
    out.push(0);
    out.extend(leb_u32(sec.len() as u32));
    out.extend_from_slice(&sec);
    out
}

#[test]
fn settings_install_button_and_drag_drop_install() {
    let fx = Fx::new();
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.module_plugins = true;
    let mut h = harness(o);
    h.set_size(vec2(1100.0, 720.0));
    st(&mut h).settings.open = true;
    st(&mut h).settings.section = iron_sheets::settings::Section::Plugins;
    settle(&mut h);
    h.get_by_label("Install plugin…");
    shot(&mut h, "plugins_settings_install");

    let drop_dir = fx.dir.path().join("drop");
    std::fs::create_dir_all(&drop_dir).expect("drop dir");
    let wasm_path = drop_dir.join("hello_build.wasm");
    let manifest = "id = \"hello\"\nname = \"Hello\"\nversion = \"0.1.0\"\napi = 1\nwasm = \"hello_build.wasm\"\n[[commands]]\nid = \"greet\"\ntitle = \"Hello: greet\"\n";
    std::fs::write(&wasm_path, wasm_with_manifest(&hello(), manifest)).expect("write drop wasm");

    h.input_mut()
        .dropped_files
        .push(std::sync::Arc::new(TestDroppedFile(wasm_path)));
    settle(&mut h);
    assert!(
        st(&mut h)
            .status
            .current()
            .is_some_and(|m| !m.error && m.text == "Installed plugin Hello"),
        "statusbar shows install confirmation"
    );
    wait(&mut h, "dropped plugin listed", |s| {
        s.modules
            .get::<PluginHost>(PLUGINS)
            .is_some_and(|p| p.plugins().is_some_and(|list| list.len() == 1))
    });
    settle(&mut h);
    h.get_by_label_contains("not approved");

    let bad_path = drop_dir.join("broken.wasm");
    std::fs::write(&bad_path, b"not-a-wasm").expect("write bad wasm");
    h.input_mut()
        .dropped_files
        .push(std::sync::Arc::new(TestDroppedFile(bad_path)));
    settle(&mut h);
    assert!(
        st(&mut h)
            .status
            .current()
            .is_some_and(|m| m.error && m.text.starts_with("Cannot install plugin:")),
        "statusbar shows install error"
    );
}

fn build_plugin(name: &str) -> std::path::PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../plugins")
        .join(name);
    let target = dir.join("target");
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let sysroot = std::process::Command::new(rustc)
        .args(["--print", "sysroot"])
        .output()
        .expect("rustc runs");
    let sysroot = String::from_utf8_lossy(&sysroot.stdout).trim().to_string();
    let has_target = Path::new(&sysroot)
        .join("lib/rustlib/wasm32-unknown-unknown")
        .is_dir();
    let mut cmd = std::process::Command::new(env!("CARGO"));
    cmd.args(["build", "--release", "--target", "wasm32-unknown-unknown", "--manifest-path"])
        .arg(dir.join("Cargo.toml"))
        .arg("--target-dir")
        .arg(&target);
    if !has_target {
        cmd.env("RUSTC_BOOTSTRAP", "1")
            .arg("-Zbuild-std=std,panic_abort");
    }
    assert!(cmd.status().expect("cargo runs").success(), "{name} builds for wasm32");
    target
        .join("wasm32-unknown-unknown/release")
        .join(format!("{}.wasm", name.replace('-', "_")))
}

fn click_at(h: &mut H, pos: egui::Pos2) {
    h.hover_at(pos);
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    settle(h);
}

fn pane_seq(s: &mut AppState, plugin: &str) -> u64 {
    match s.modules.get::<PluginHost>(PLUGINS).map(|p| p.pane(plugin, "board")) {
        Some(iron_sheets::core::plugins::PaneState::Ready(m)) => m.seq,
        _ => 0,
    }
}

fn grid_reply(title: &str) -> String {
    let cells: Vec<String> = (0..64)
        .map(|i| {
            let bg = if (i / 8 + i % 8) % 2 == 0 { "#f0d9b5" } else { "#b58863" };
            let text = match i {
                4 => "♚",
                60 => "♔",
                52 => "♙",
                _ => "",
            };
            let mark = if i == 44 { r#","mark":"dot""# } else { "" };
            format!(r##"{{"text":"{text}","fg":"#000000","bg":"{bg}"{mark}}}"##)
        })
        .collect();
    format!(
        r#"{{"pane":{{"id":"board","title":"{title}","cols":8,"cells":[{}],"rows":[{{"text":"New game"}},{{"text":"Flip board"}}]}}}}"#,
        cells.join(",")
    )
}

#[test]
fn a_plugin_pane_shows_a_grid_in_a_dock_tab_and_sends_cell_clicks() {
    let fx = Fx::new();
    let grid = grid_reply("Grid from a fixture");
    plugins::install(
        &fx.dirs(),
        "grid",
        "[[panes]]\nid = \"board\"\ntitle = \"Board pane\"\n",
        &plugins::by_event(&grid, &grid),
    );
    let mut o = fx.opts(vec![fx.notes()]);
    plugins::grant(&mut o.config, "grid", false, false);
    let mut h = harness(o);
    h.set_size(vec2(1100.0, 720.0));
    wait(&mut h, "pane command listed", |s| {
        s.modules
            .get::<PluginHost>(PLUGINS)
            .is_some_and(|p| p.commands().iter().any(|c| &*c.id == "grid/@pane/board"))
    });
    run_from_palette(&mut h, "Board pane");
    wait(&mut h, "grid model", |s| pane_seq(s, "grid") > 0);
    settle(&mut h);
    assert_eq!(
        st(&mut h).tabs.active_tab().and_then(|t| t.pane.as_deref()),
        Some("grid/board")
    );
    h.get_by_label("Board pane");
    let rect = h.get_by_role(egui::accesskit::Role::Grid).rect();
    assert!((rect.width() - rect.height()).abs() < 1.0, "square cells: {rect:?}");
    shot(&mut h, "plugin_pane_grid");
    let seq = pane_seq(st(&mut h), "grid");
    let cell = rect.width() / 8.0;
    click_at(&mut h, rect.min + vec2(4.5 * cell, 6.5 * cell));
    wait(&mut h, "the click answered with a new grid", |s| {
        pane_seq(s, "grid") > seq
    });
    let seq = pane_seq(st(&mut h), "grid");
    h.get_by_label("Flip board").click();
    wait(&mut h, "the row answered", |s| pane_seq(s, "grid") > seq);
    let t = Instant::now();
    let n = 60;
    for _ in 0..n {
        h.step();
    }
    let per = t.elapsed() / n;
    eprintln!("frame with an 8x8 grid pane: {per:?}");
    let note = fx.notes().join("Welcome.md");
    open_note(&mut h, &note);
    let t = Instant::now();
    for _ in 0..n {
        h.step();
    }
    eprintln!("frame with a note: {:?}", t.elapsed() / n);
}

#[test]
fn a_pane_of_a_plugin_that_is_not_enabled_says_so() {
    let fx = Fx::new();
    let grid = grid_reply("never");
    plugins::install(
        &fx.dirs(),
        "grid",
        "[[panes]]\nid = \"board\"\ntitle = \"Board pane\"\n",
        &plugins::by_event(&grid, &grid),
    );
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.set_size(vec2(900.0, 600.0));
    wait(&mut h, "plugins listed", |s| {
        s.modules
            .get::<PluginHost>(PLUGINS)
            .is_some_and(|p| p.plugins().is_some())
    });
    let i = st(&mut h)
        .tabs
        .push_tab(std::path::PathBuf::new(), iron_sheets_core::config::ViewMode::Source, false);
    st(&mut h).tabs.tabs[i].pane = Some("grid/board".into());
    st(&mut h).tabs.active = Some(i);
    settle(&mut h);
    h.get_by_label("Plugin grid is not enabled");
    shot(&mut h, "plugin_pane_not_enabled");
}

const GAME: &str = "# Game\n\n```chess\n[Event \"Casual game\"]\n[White \"White\"]\n[Black \"Black\"]\n[Result \"*\"]\n\n*\n```\n";

#[test]
#[ignore = "builds a wasm plugin: needs the wasm32-unknown-unknown target or rust-src"]
fn sample_chess_plays_moves_by_clicking_and_writes_the_pgn() {
    let wasm_path = build_plugin("sample-chess");
    let fx = Fx::new();
    let installed =
        iron_sheets_core::plugins::install_plugin(&wasm_path, &fx.dirs()).expect("install wasm");
    assert_eq!(installed.id, "sample-chess");
    let note = fx.notes().join("Game.md");
    std::fs::write(&note, GAME).expect("note");
    let mut o = fx.opts(vec![fx.notes()]);
    plugins::grant(&mut o.config, "sample-chess", true, true);
    let mut h = harness(o);
    h.set_size(vec2(1100.0, 760.0));
    wait(&mut h, "chess listed", |s| {
        s.modules
            .get::<PluginHost>(PLUGINS)
            .is_some_and(|p| p.commands().iter().any(|c| &*c.id == "sample-chess/@pane/board"))
    });
    open_note(&mut h, &note);
    st(&mut h).commands.push(Command::Plugin {
        id: "sample-chess/@pane/board".into(),
        arg: String::new(),
    });
    wait(&mut h, "the board", |s| {
        matches!(
            s.modules.get::<PluginHost>(PLUGINS).map(|p| p.pane("sample-chess", "board")),
            Some(iron_sheets::core::plugins::PaneState::Ready(m)) if m.title == "White to move"
        )
    });
    settle(&mut h);
    let text = |s: &mut AppState| s.docs.get(&note).map(|d| d.text.clone()).unwrap_or_default();
    let play = |h: &mut H, moves: &[(&str, &str)], want: &str| {
        for (from, to) in moves {
            for sq in [from, to] {
                let rect = h.get_by_role(egui::accesskit::Role::Grid).rect();
                let cell = rect.width() / 8.0;
                let b = sq.as_bytes();
                let (c, r) = ((b[0] - b'a') as f32, (b'8' - b[1]) as f32);
                let seq = pane_seq(st(h), "sample-chess");
                click_at(h, rect.min + vec2((c + 0.5) * cell, (r + 0.5) * cell));
                wait(h, "the board answered", |s| pane_seq(s, "sample-chess") > seq);
            }
        }
        wait(h, want, |s| text(s).contains(want));
    };
    play(&mut h, &[("e2", "e4")], "1. e4 *");
    assert!(st(&mut h).docs.get(&note).is_some_and(|d| d.is_dirty()), "the move is an unsaved edit");
    play(&mut h, &[("e7", "e5"), ("g1", "f3")], "1. e4 e5 2. Nf3 *");
    let rect = h.get_by_role(egui::accesskit::Role::Grid).rect();
    let cell = rect.width() / 8.0;
    click_at(&mut h, rect.min + vec2(1.5 * cell, 0.5 * cell));
    wait(&mut h, "a selected knight", |s| {
        matches!(
            s.modules.get::<PluginHost>(PLUGINS).map(|p| p.pane("sample-chess", "board")),
            Some(iron_sheets::core::plugins::PaneState::Ready(m))
                if m.title == "Black to move" && m.cells.iter().filter(|c| c.mark.is_some()).count() == 2
        )
    });
    settle(&mut h);
    shot(&mut h, "plugins_chess_board");
    let doc = st(&mut h).docs.get(&note).map(|d| d.text.clone()).unwrap_or_default();
    assert!(
        doc.contains("[Result \"*\"]\n\n1. e4 e5 2. Nf3 *\n```"),
        "{doc}"
    );
    let v = st(&mut h).docs.get(&note).map_or(0, |d| d.version);
    let bad = doc.replace("2. Nf3 *", "2. Nf3 Ke7?? Qxe5 *").replace("Ke7??", "Kd5");
    st(&mut h).commands.push(Command::Apply(
        note.clone(),
        iron_sheets::core::editor::transaction::Transaction {
            edits: vec![iron_sheets::core::editor::transaction::Edit {
                range: 0..doc.len(),
                insert: bad,
            }],
            select: None,
            origin: iron_sheets::core::editor::transaction::Origin::Command,
        },
    ));
    wait(&mut h, "the illegal edit is shown as an error", |s| {
        s.docs.get(&note).is_some_and(|d| d.version > v)
            && matches!(
                s.modules.get::<PluginHost>(PLUGINS).map(|p| p.pane("sample-chess", "board")),
                Some(iron_sheets::core::plugins::PaneState::Ready(m)) if m.title.starts_with("Illegal move in the note: 2... Kd5")
            )
    });
    settle(&mut h);
    shot(&mut h, "plugins_chess_illegal_edit");
}

#[test]
fn plugin_galaxy_pane_renders_stars_black_hole_and_solar_systems() {
    let fx = Fx::new();
    let p_a = fx.notes().join("Core.md");
    let p_b = fx.notes().join("Orbit.md");
    let p_c = fx.notes().join("Moon.md");
    std::fs::write(&p_a, "# Core\n\nLinks to [[Orbit]] and [[Moon]].\n").expect("write");
    std::fs::write(&p_b, "# Orbit\n\nLinks back to [[Core]].\n").expect("write");
    std::fs::write(&p_c, "# Moon\n\nLinks to [[Core]] and [[Orbit]].\n").expect("write");

    const REPLY: &str = r#"{"pane":{"id":"galaxy","title":"Galaxy Graph","galaxy":{"solar_systems":false,"glow":1.0,"show_labels":true,"paused":true}}}"#;
    let wasm = plugins::by_event(REPLY, REPLY);
    plugins::install(
        &fx.dirs(),
        "gal",
        "[permissions]\nread = true\nvisual = true\n[[panes]]\nid = \"galaxy\"\ntitle = \"Galaxy Graph\"\n",
        &wasm,
    );
    let mut o = fx.opts(vec![fx.notes()]);
    plugins::grant_with_visual(&mut o.config, "gal", true, false, true);
    let mut h = harness(o);
    h.set_size(vec2(1100.0, 720.0));
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(10));
    wait(&mut h, "galaxy pane command", |s| {
        s.modules
            .get::<PluginHost>(PLUGINS)
            .is_some_and(|p| p.commands().iter().any(|c| &*c.id == "gal/@pane/galaxy"))
    });
    st(&mut h).commands.push(Command::Plugin {
        id: "gal/@pane/galaxy".into(),
        arg: String::new(),
    });
    wait(&mut h, "galaxy pane ready", |s| {
        matches!(
            s.modules
                .get::<PluginHost>(PLUGINS)
                .map(|p| p.pane("gal", "galaxy")),
            Some(iron_sheets::core::plugins::PaneState::Ready(m)) if m.galaxy.is_some()
        ) && s.ui.plugin_visual.galaxy.builder.latest.is_some()
            && !s.ui.plugin_visual.galaxy.builder.in_flight
    });
    settle(&mut h);
    shot(&mut h, "plugin_galaxy_pane");
    let g = st(&mut h)
        .ui
        .plugin_visual
        .galaxy
        .builder
        .latest
        .as_ref()
        .expect("galaxy graph");
    assert!(g.nodes.len() >= 3, "nodes={}", g.nodes.len());
    assert!(!g.edges.is_empty(), "edges={}", g.edges.len());
}

#[test]
fn plugin_typewriter_font_ligatures() {
    let fx = Fx::new();
    let note = fx.notes().join("Draft.md");
    std::fs::write(
        &note,
        "# Signal Draft\n\nAbove lines fade softly into ambient dark space.\nAnother line approaching the beam -> ready.\nActive thought: a -> b, x <=> y, p != q, n <= m, z => ok.\n\nBelow line trails off: `inline_code -> literal`.\n",
    )
    .expect("write");

    const REPLY: &str = r#"{"effects":{"focus_spotlight":{"enabled":true,"column_width":640,"font":"typewriter","ligatures":true,"sparkles":true,"exit_cmd":"tw/exit"}}}"#;
    let wasm = plugins::by_event(REPLY, REPLY);
    plugins::install(
        &fx.dirs(),
        "tw",
        "[permissions]\nread = true\nvisual = true\n[[commands]]\nid = \"exit\"\ntitle = \"Exit Spotlight\"\n",
        &wasm,
    );
    let mut o = fx.opts(vec![fx.notes()]);
    plugins::grant_with_visual(&mut o.config, "tw", true, false, true);
    let mut h = harness(o);
    h.set_size(vec2(1020.0, 680.0));
    open_note(&mut h, &note);
    wait(&mut h, "spotlight command ready", |s| {
        s.modules
            .get::<PluginHost>(PLUGINS)
            .is_some_and(|p| p.commands().iter().any(|c| &*c.id == "tw/exit"))
    });
    st(&mut h).commands.push(Command::Plugin {
        id: "tw/exit".into(),
        arg: String::new(),
    });
    wait(&mut h, "spotlight effect active", |s| {
        s.modules
            .get::<PluginHost>(PLUGINS)
            .is_some_and(|p| p.visual_effects(false).focus_spotlight.enabled)
    });
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.view = iron_sheets_core::config::ViewMode::Source;
        t.cursor = Some(165..165);
    }
    settle(&mut h);
    shot(&mut h, "plugin_typewriter_font_ligatures");
    let fam = &st(&mut h).ui.theme.editor.typewriter_lig_family;
    assert_eq!(
        fam.as_ref(),
        Some(&egui::FontFamily::Name("typewriter-lig".into()))
    );
}

#[test]
fn plugin_crt_boot_and_screen_overlays() {
    let fx = Fx::new();
    let note = fx.notes().join("Crt.md");
    std::fs::write(
        &note,
        "# CRT Diagnostics\n\nPhosphor scanline and aperture grille overlay verification.\n",
    )
    .expect("write");

    const REPLY: &str = r##"{"effects":{"crt_boot":{"trigger_seq":1,"duration_ms":1400,"tint":"#7300ff"},"crt_screen":{"enabled":true,"scanlines":0.5,"vignette":0.45,"curvature":0.3,"flicker":0.0,"chromatic":0.25,"tint":"#7300ff"}}}"##;
    let wasm = plugins::by_event(REPLY, REPLY);
    plugins::install(
        &fx.dirs(),
        "crt",
        "[permissions]\nread = true\nvisual = true\n[[commands]]\nid = \"boot\"\ntitle = \"Boot CRT\"\n",
        &wasm,
    );
    let mut o = fx.opts(vec![fx.notes()]);
    plugins::grant_with_visual(&mut o.config, "crt", true, false, true);
    let mut h = harness(o);
    h.set_size(vec2(1000.0, 660.0));
    open_note(&mut h, &note);
    wait(&mut h, "crt command ready", |s| {
        s.modules
            .get::<PluginHost>(PLUGINS)
            .is_some_and(|p| p.commands().iter().any(|c| &*c.id == "crt/boot"))
    });
    st(&mut h).commands.push(Command::Plugin {
        id: "crt/boot".into(),
        arg: String::new(),
    });
    wait(&mut h, "crt effects active", |s| {
        s.modules
            .get::<PluginHost>(PLUGINS)
            .is_some_and(|p| p.visual_effects(false).crt_screen.enabled)
    });

    st(&mut h).ui.plugin_visual.crt.forced_boot_t = Some(0.28);
    h.step();
    shot(&mut h, "plugin_crt_boot_beam");

    st(&mut h).ui.plugin_visual.crt.forced_boot_t = Some(0.62);
    h.step();
    shot(&mut h, "plugin_crt_boot_bloom");

    st(&mut h).ui.plugin_visual.crt.forced_boot_t = None;
    let _ = st(&mut h)
        .ui
        .plugin_visual
        .crt
        .step_boot(None, 9999.0, true);
    settle(&mut h);
    shot(&mut h, "plugin_crt_screen_overlay");
    assert!(!st(&mut h).ui.plugin_visual.crt.is_boot_active());
}

#[test]
fn plugin_codeblock_holo_and_color_glow() {
    let fx = Fx::new();
    let note = fx.notes().join("Neon.md");
    std::fs::write(
        &note,
        "# Neon Synth\n\nCheck [[Links]], **strong accents**, `inline_code`, and $x^2 + y^2$.\n\n```rust\nfn pulse(x: f32) -> f32 {\n    let glow = x * 1.5;\n    glow.sin()\n}\n```\n\nAnother [[Reference]] with \"strings\" and numbers `42`.\n",
    )
    .expect("write");

    const REPLY: &str = r#"{"effects":{"code_blocks":{"enabled":true,"style":"holo","flicker":false,"hover_scan":true,"border_glow":true,"lang_badge":true,"copy_button":true},"color_glow":{"enabled":true,"intensity":1.2,"include_ui":true}}}"#;
    let wasm = plugins::by_event(REPLY, REPLY);
    plugins::install(
        &fx.dirs(),
        "neon",
        "[permissions]\nread = true\nvisual = true\n[[commands]]\nid = \"on\"\ntitle = \"Neon On\"\n",
        &wasm,
    );
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.animations = true;
    plugins::grant_with_visual(&mut o.config, "neon", true, false, true);
    let mut h = harness(o);
    h.set_size(vec2(1060.0, 680.0));
    open_note(&mut h, &note);
    wait(&mut h, "neon command ready", |s| {
        s.modules
            .get::<PluginHost>(PLUGINS)
            .is_some_and(|p| p.commands().iter().any(|c| &*c.id == "neon/on"))
    });
    st(&mut h).commands.push(Command::Plugin {
        id: "neon/on".into(),
        arg: String::new(),
    });
    wait(&mut h, "codeblock and color glow active", |s| {
        s.modules.get::<PluginHost>(PLUGINS).is_some_and(|p| {
            let fx = p.visual_effects(false);
            fx.code_blocks.enabled && fx.color_glow.enabled
        })
    });
    settle(&mut h);
    shot(&mut h, "plugin_color_glow_editor_preview");

    h.input_mut()
        .events
        .push(Event::PointerMoved(egui::pos2(760.0, 260.0)));
    h.step();
    h.step();
    shot(&mut h, "plugin_codeblock_holo_hover");
    assert!(st(&mut h).ui.theme.editor.color_glow.is_some());
    assert!(st(&mut h).ui.theme.preview.color_glow.is_some());
}
