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
    wait_until(&mut h, "review button", |h| {
        h.query_by_label("Review").is_some()
    });
    wait_background_idle(&mut h);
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

const SURFACE_NOTE: &str = "# A longer title\n\nFirst paragraph of the note.\n\nSecond paragraph, plain words.\n\nThird paragraph stays as it is.\n";

#[test]
fn one_old_abi_decoration_shows_in_source_live_and_preview() {
    use iron_sheets::core::plugins::Surface;
    use iron_sheets_core::config::ViewMode;
    let fx = Fx::new();
    let p = fx.notes().join("Surfaces.md");
    std::fs::write(&p, SURFACE_NOTE).expect("note");
    let manifest = format!("{}viewport = true\n", plugins::DECORATE);
    plugins::install(&fx.dirs(), "deco", &manifest, &plugins::decorate());
    let mut o = fx.opts(vec![fx.notes()]);
    plugins::grant(&mut o.config, "deco", true, false);
    let mut h = harness(o);
    h.set_size(vec2(900.0, 500.0));
    open_note(&mut h, &p);
    for (mode, surface, name) in [
        (ViewMode::Source, Surface::Source, "plugins_surface_source"),
        (ViewMode::Live, Surface::Live, "plugins_surface_live"),
        (
            ViewMode::Preview,
            Surface::Preview,
            "plugins_surface_preview",
        ),
    ] {
        st(&mut h).commands.push(Command::SetViewMode(mode));
        settle(&mut h);
        wait(&mut h, "decorations", |s| {
            let host = s.modules.get::<PluginHost>(PLUGINS).expect("host");
            host.cached() >= 4 && host.in_flight() == 0
        });
        wait(&mut h, "the snapshot of this surface", |s| {
            let host = s.modules.get::<PluginHost>(PLUGINS).expect("host");
            host.last_editor_snap()
                .is_some_and(|e| e.surface == surface)
        });
        settle(&mut h);
        let snap = host(&mut h).last_editor_snap().cloned().expect("snapshot");
        assert_eq!(snap.surfaces.len(), 1, "{mode:?}: {:?}", snap.surfaces);
        assert_eq!(snap.surfaces[0].surface, surface);
        assert_eq!(
            snap.visible_headings.first().map(|v| v.text.as_str()),
            Some("A longer title"),
            "{mode:?}"
        );
        assert_eq!(snap.visible_lines, [0, 6], "{mode:?}");
        let png = shot(&mut h, name);
        let img = image::open(png).expect("png").to_rgba8();
        let red = img
            .pixels()
            .filter(|p| p.0[0] > 180 && p.0[1] < 120 && p.0[2] < 120)
            .count();
        assert!(
            red >= 12,
            "{mode:?}: squiggles under the paragraphs: {red} red pixels"
        );
    }
}

const ONLY_SPAN: &str = r##","decos":[{"range":[0,5],"fg":"#ff0000ff","surfaces":["preview"],"tooltip":"Plugin tip"}]}"##;

const ONLY_MANIFEST: &str = "[permissions]\nread = true\nvisual = true\n[events]\ndecorate = true\ncontext_menu = true\n[[context_menu]]\nid = \"say\"\ntitle = \"Say surface\"\ncmd = \"say\"\ntarget = \"preview\"\n";

fn right_click(h: &mut H, pos: egui::Pos2) {
    h.event(Event::PointerMoved(pos));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    settle(h);
}

fn red_text(png: std::path::PathBuf) -> usize {
    image::open(png)
        .expect("png")
        .to_rgba8()
        .pixels()
        .filter(|p| p.0[0] > 200 && p.0[1] < 70 && p.0[2] < 70)
        .count()
}

#[test]
fn a_preview_only_span_recolours_shows_a_tooltip_and_a_preview_menu_item() {
    use iron_sheets_core::config::ViewMode;
    let fx = Fx::new();
    let p = fx.notes().join("Only.md");
    std::fs::write(
        &p,
        "Hello paragraph number one.\n\nAnother paragraph in colour.\n",
    )
    .expect("note");
    plugins::install(
        &fx.dirs(),
        "only",
        ONLY_MANIFEST,
        &plugins::decorate_with(ONLY_SPAN),
    );
    let mut o = fx.opts(vec![fx.notes()]);
    plugins::grant(&mut o.config, "only", true, false);
    if let Some(g) = o.config.plugins.get_mut("only") {
        g.visual = true;
    }
    let mut h = harness(o);
    h.set_size(vec2(900.0, 500.0));
    open_note(&mut h, &p);
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Source));
    let decorated = |s: &mut AppState| {
        let host = s.modules.get::<PluginHost>(PLUGINS).expect("host");
        host.cached() >= 2 && host.in_flight() == 0
    };
    wait(&mut h, "decorations", decorated);
    settle(&mut h);
    let source = red_text(shot(&mut h, "plugins_only_source"));
    assert!(
        source < 5,
        "a preview-only span is not shown in Source: {source}"
    );
    right_click(&mut h, egui::pos2(400.0, 116.0));
    assert!(
        h.query_by_label_contains("Cut").is_some() && h.query_by_label("Say surface").is_none(),
        "the editor menu is open and has no preview-only item"
    );
    h.key_press(Key::Escape);
    settle(&mut h);
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Preview));
    settle(&mut h);
    wait(&mut h, "decorations", decorated);
    settle(&mut h);
    let preview = red_text(shot(&mut h, "plugins_only_preview"));
    assert!(
        preview >= 30,
        "the span's text is red in the preview: {preview}"
    );
    let computed = st(&mut h).ui.md_preview.plugin_deco_computes();
    for _ in 0..10 {
        h.step();
    }
    assert_eq!(
        st(&mut h).ui.md_preview.plugin_deco_computes(),
        computed,
        "decorations are cached per block, not mapped per frame"
    );
    let (_, r) = st(&mut h).ui.md_preview.block_rects[0];
    let hover = r.left_top() + vec2(14.0, 10.0);
    h.event(Event::PointerMoved(hover));
    let t = Instant::now();
    while h.query_by_label("Plugin tip").is_none() {
        assert!(t.elapsed() < Duration::from_secs(10), "tooltip shows");
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
    shot(&mut h, "plugins_only_tooltip");
    right_click(&mut h, hover);
    h.get_by_label("Say surface").click();
    settle(&mut h);
    let host = host(&mut h);
    let info = host
        .plugins()
        .and_then(|ps| ps.iter().find(|p| p.id() == "only"))
        .expect("plugin listed");
    assert!(
        !matches!(host.state(info), PluginState::Failed(_)),
        "the menu click ran without failing the plugin: {:?}",
        info.log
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
    if let Some(g) = o.config.plugins.get_mut("sample-wordcount") {
        g.visual = true;
    }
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
    wait(&mut h, "plugins folder read", |s| {
        s.modules
            .get::<PluginHost>(PLUGINS)
            .is_some_and(|p| p.plugins().is_some())
    });
    settle(&mut h);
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
    wait(&mut h, "install told", |s| {
        s.status
            .current()
            .is_some_and(|m| !m.error && m.text == "Installed plugin Hello")
    });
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
    wait(&mut h, "install error told", |s| {
        s.status
            .current()
            .is_some_and(|m| m.error && m.text.starts_with("Cannot install plugin:"))
    });
}

#[test]
fn installing_over_a_plugin_asks_and_can_remember_the_answer() {
    let fx = Fx::new();
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.module_plugins = true;
    let mut h = harness(o);
    h.set_size(vec2(1100.0, 720.0));
    st(&mut h).settings.open = true;
    st(&mut h).settings.section = iron_sheets::settings::Section::Plugins;
    settle(&mut h);
    let dir = iron_sheets_core::plugins::plugins_dir(&fx.dirs()).join("hello");
    let src = fx.dir.path().join("hello_build.wasm");
    let drop = |h: &mut H, version: &str| {
        let manifest =
            format!("id = \"hello\"\nname = \"Hello\"\nversion = \"{version}\"\napi = 1\n");
        std::fs::write(&src, wasm_with_manifest(&hello(), &manifest)).expect("write source");
        let file = std::sync::Arc::new(TestDroppedFile(src.clone()));
        h.input_mut().dropped_files.push(file);
    };
    let installed = |version: &str| {
        std::fs::read_to_string(dir.join("plugin.toml"))
            .is_ok_and(|t| t.contains(&format!("\"{version}\"")))
    };
    drop(&mut h, "0.1.0");
    wait(&mut h, "a new plugin needs no question", |_| {
        installed("0.1.0")
    });
    std::fs::write(dir.join("kv.json"), "{}").expect("saved data");

    drop(&mut h, "0.2.0");
    wait(&mut h, "asked", |s| s.dialogs.current.is_some());
    settle(&mut h);
    h.get_by_label_contains("Hello 0.1.0 is already installed. Replace it with Hello 0.2.0?");
    shot(&mut h, "plugins_install_over");
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert!(st(&mut h).dialogs.current.is_none());
    assert!(installed("0.1.0"), "Cancel changes nothing");

    drop(&mut h, "0.2.0");
    wait(&mut h, "asked again", |s| s.dialogs.current.is_some());
    settle(&mut h);
    h.get_by_label("Always use this option").click();
    settle(&mut h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Replace")
        .click();
    wait(&mut h, "replaced", |_| installed("0.2.0"));
    assert!(dir.join("kv.json").is_file(), "saved data stays");
    assert!(!st(&mut h).config.confirm_plugin_replace);

    drop(&mut h, "0.3.0");
    wait(&mut h, "replaced without a question", |s| {
        assert!(s.dialogs.current.is_none());
        installed("0.3.0")
    });
}

#[test]
fn a_replace_that_ends_with_settings_closed_is_told_and_reloads() {
    let fx = Fx::new();
    let dir = iron_sheets_core::plugins::plugins_dir(&fx.dirs()).join("hello");
    std::fs::create_dir_all(&dir).expect("plugin dir");
    std::fs::write(
        dir.join("plugin.toml"),
        "id = \"hello\"\nname = \"Hello\"\napi = 1\n",
    )
    .expect("manifest");
    write_wasm(&dir, &hello());
    let src = fx.dir.path().join("hi.wasm");
    let manifest = "id = \"hi\"\nname = \"Hi\"\napi = 1\n";
    std::fs::write(&src, wasm_with_manifest(&hello(), manifest)).expect("write source");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.module_plugins = true;
    let on = iron_sheets_core::config::PluginGrant {
        enabled: true,
        ..Default::default()
    };
    o.config.plugins.insert("hello".into(), on);
    let mut h = harness(o);
    let listed = |s: &AppState, id: &str| {
        let host = s.modules.get::<PluginHost>(PLUGINS).expect("host");
        host.plugins()
            .is_some_and(|l| l.len() == 1 && l[0].id() == id)
    };
    wait(&mut h, "old one listed", |s| listed(s, "hello"));
    let dirs = st(&mut h).dirs.clone();
    let ctx = h.ctx.clone();
    iron_sheets::settings::start_plugin_job(&ctx, &dirs, src, Some("hello".into()));
    assert!(!st(&mut h).settings.open);
    wait(&mut h, "new one listed", |s| listed(s, "hi"));
    assert!(!dir.exists());
    let s = st(&mut h);
    assert!(!s.config.plugins.contains_key("hello"));
    assert!(
        s.status
            .current()
            .is_some_and(|m| !m.error && m.text == "Replaced plugin hello with Hi")
    );
}

#[test]
fn a_plugin_is_uninstalled_after_a_question_and_its_approval_is_gone() {
    let fx = Fx::new();
    let root = iron_sheets_core::plugins::plugins_dir(&fx.dirs());
    for (id, toml) in [
        ("broken", "id = 1".to_string()),
        (
            "hello",
            "id = \"hello\"\nname = \"Hello\"\napi = 1\n[[commands]]\nid = \"greet\"\ntitle = \"Hello: greet\"\n".into(),
        ),
        ("other", "id = \"other\"\nname = \"Other\"\napi = 1\n".into()),
    ] {
        let dir = root.join(id);
        std::fs::create_dir_all(&dir).expect("plugin dir");
        std::fs::write(dir.join("plugin.toml"), toml).expect("manifest");
        write_wasm(&dir, &hello());
    }
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.module_plugins = true;
    let on = iron_sheets_core::config::PluginGrant {
        enabled: true,
        ..Default::default()
    };
    o.config.plugins.insert("hello".into(), on);
    let mut h = harness(o);
    h.set_size(vec2(1100.0, 720.0));
    let ids = |s: &AppState| -> Vec<String> {
        let host = s.modules.get::<PluginHost>(PLUGINS).expect("host");
        host.plugins()
            .unwrap_or_default()
            .iter()
            .map(iron_sheets_app_core::plugins::PluginInfo::id)
            .collect()
    };
    wait(&mut h, "plugins listed", |s| ids(s).len() == 3);
    st(&mut h).settings.open = true;
    st(&mut h).settings.section = iron_sheets::settings::Section::Plugins;
    settle(&mut h);
    let ask = |h: &mut H, row: usize| {
        h.get_all_by_label("Uninstall…")
            .nth(row)
            .expect("button")
            .click();
        settle(h);
    };

    ask(&mut h, 1);
    h.get_by_label_contains("Uninstall Hello?");
    shot(&mut h, "plugins_uninstall");
    h.key_press(Key::Escape);
    settle(&mut h);
    assert!(h.query_by_label_contains("Uninstall Hello?").is_none());
    assert!(root.join("hello").is_dir() && ids(st(&mut h)).len() == 3);
    ask(&mut h, 1);
    h.key_press(Key::Enter);
    settle(&mut h);
    assert!(root.join("hello").is_dir(), "Enter runs Cancel");

    ask(&mut h, 1);
    h.get_by_label("Uninstall").click();
    wait(&mut h, "uninstalled", |s| {
        notice(s) == "Uninstalled plugin Hello; its folder is in the trash"
    });
    assert!(!root.join("hello").exists());
    assert_eq!(ids(st(&mut h)), ["broken", "other"]);
    let s = st(&mut h);
    assert!(!s.config.plugins.contains_key("hello"), "asks again later");
    let host = s.modules.get::<PluginHost>(PLUGINS).expect("host");
    assert!(host.commands().is_empty());

    settle(&mut h);
    ask(&mut h, 0);
    h.get_by_label("Uninstall").click();
    wait(&mut h, "broken one gone", |s| ids(s) == ["other"]);
    wait(&mut h, "its folder too", |s| notice(s).contains("broken"));
    assert!(!root.join("broken").exists() && root.join("other").is_dir());

    ask(&mut h, 0);
    std::fs::remove_dir_all(root.join("other")).expect("remove");
    h.get_by_label("Uninstall").click();
    wait(&mut h, "failure told", |s| {
        notice(s).starts_with("Cannot uninstall plugin Other:")
    });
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
    cmd.args([
        "build",
        "--release",
        "--target",
        "wasm32-unknown-unknown",
        "--manifest-path",
    ])
    .arg(dir.join("Cargo.toml"))
    .arg("--target-dir")
    .arg(&target);
    if !has_target {
        cmd.env("RUSTC_BOOTSTRAP", "1")
            .arg("-Zbuild-std=std,panic_abort");
    }
    assert!(
        cmd.status().expect("cargo runs").success(),
        "{name} builds for wasm32"
    );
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
    match s
        .modules
        .get::<PluginHost>(PLUGINS)
        .map(|p| p.pane(plugin, "board"))
    {
        Some(iron_sheets::core::plugins::PaneState::Ready(m)) => m.seq,
        _ => 0,
    }
}

fn grid_reply(title: &str) -> String {
    let cells: Vec<String> = (0..64)
        .map(|i| {
            let bg = if (i / 8 + i % 8) % 2 == 0 {
                "#f0d9b5"
            } else {
                "#b58863"
            };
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
    assert!(
        (rect.width() - rect.height()).abs() < 1.0,
        "square cells: {rect:?}"
    );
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
    let i = st(&mut h).tabs.push_tab(
        std::path::PathBuf::new(),
        iron_sheets_core::config::ViewMode::Source,
        false,
    );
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
        s.modules.get::<PluginHost>(PLUGINS).is_some_and(|p| {
            p.commands()
                .iter()
                .any(|c| &*c.id == "sample-chess/@pane/board")
        })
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
    let text = |s: &mut AppState| {
        s.docs
            .get(&note)
            .map(|d| d.text.clone())
            .unwrap_or_default()
    };
    let play = |h: &mut H, moves: &[(&str, &str)], want: &str| {
        for (from, to) in moves {
            for sq in [from, to] {
                let rect = h.get_by_role(egui::accesskit::Role::Grid).rect();
                let cell = rect.width() / 8.0;
                let b = sq.as_bytes();
                let (c, r) = (f32::from(b[0] - b'a'), f32::from(b'8' - b[1]));
                let seq = pane_seq(st(h), "sample-chess");
                click_at(h, rect.min + vec2((c + 0.5) * cell, (r + 0.5) * cell));
                wait(h, "the board answered", |s| {
                    pane_seq(s, "sample-chess") > seq
                });
            }
        }
        wait(h, want, |s| text(s).contains(want));
    };
    play(&mut h, &[("e2", "e4")], "1. e4 *");
    assert!(
        st(&mut h)
            .docs
            .get(&note)
            .is_some_and(iron_sheets::docs::Doc::is_dirty),
        "the move is an unsaved edit"
    );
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
    let doc = st(&mut h)
        .docs
        .get(&note)
        .map(|d| d.text.clone())
        .unwrap_or_default();
    assert!(
        doc.contains("[Result \"*\"]\n\n1. e4 e5 2. Nf3 *\n```"),
        "{doc}"
    );
    let v = st(&mut h).docs.get(&note).map_or(0, |d| d.version);
    let bad = doc
        .replace("2. Nf3 *", "2. Nf3 Ke7?? Qxe5 *")
        .replace("Ke7??", "Kd5");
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

const GREEN_SPAN: &str = r##","decos":[{"range":[0,4],"style":"highlight","bg":"#00ff00ff"}]}"##;

fn green_in(png: &Path, r: egui::Rect) -> usize {
    let img = image::open(png).expect("png").to_rgba8();
    let (w, h) = img.dimensions();
    let (x0, y0) = (r.left().max(0.0) as u32, r.top().max(0.0) as u32);
    let (x1, y1) = ((r.right() as u32).min(w), (r.bottom() as u32).min(h));
    (y0..y1)
        .flat_map(|y| (x0..x1).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let p = img.get_pixel(x, y).0;
            p[1] > 200 && p[0] < 80 && p[2] < 80
        })
        .count()
}

fn decorated_preview(fx: &Fx, name: &str, text: &str, span: &str) -> (H, std::path::PathBuf) {
    use iron_sheets_core::config::ViewMode;
    let p = fx.notes().join(name);
    std::fs::write(&p, text).expect("note");
    let manifest = format!("{}viewport = true\n", plugins::DECORATE);
    plugins::install(&fx.dirs(), "deco", &manifest, &plugins::decorate_with(span));
    let mut o = fx.opts(vec![fx.notes()]);
    plugins::grant(&mut o.config, "deco", true, false);
    let mut h = harness(o);
    h.ctx
        .set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    h.set_size(vec2(900.0, 600.0));
    open_note(&mut h, &p);
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Preview));
    settle(&mut h);
    preview_answered(&mut h);
    (h, p)
}

fn preview_answered(h: &mut H) {
    wait(h, "decorations", |s| {
        let host = s.modules.get::<PluginHost>(PLUGINS).expect("host");
        host.cached() >= 1 && host.in_flight() == 0
    });
    settle(h);
}

fn block_rect(h: &mut H, i: usize) -> egui::Rect {
    st(h)
        .ui
        .md_preview
        .block_rects
        .iter()
        .find(|(k, _)| *k == i)
        .map(|(_, r)| *r)
        .expect("block painted")
}

#[test]
fn a_preview_background_shows_inside_code_blocks_callouts_and_table_headers() {
    let fx = Fx::new();
    let text = "Intro words of the note.\n\n````text\nCODE line one here\n````\n\n> [!NOTE]\n> CALLOUT body words\n\n| HEADER | other |\n|--------|-------|\n| cell 1 | cell2 |\n";
    let (mut h, _) = decorated_preview(&fx, "Fills.md", text, GREEN_SPAN);
    let png = shot(&mut h, "plugins_preview_fills");
    for (i, what) in [
        (0, "paragraph"),
        (1, "code block"),
        (2, "callout"),
        (3, "table header"),
    ] {
        let r = block_rect(&mut h, i);
        let n = green_in(&png, r);
        assert!(
            n >= 20,
            "{what}: the background is not covered by the block's fill ({n} green pixels in {r:?})"
        );
    }
}

#[test]
fn a_preview_decoration_follows_a_source_change_the_render_hides() {
    let fx = Fx::new();
    let (mut h, p) = decorated_preview(&fx, "Stale.md", "- abcdefgh item\n", GREEN_SPAN);
    let r = block_rect(&mut h, 0);
    let before = green_in(&shot(&mut h, "plugins_stale_before"), r);
    assert!(before >= 20, "'ab' is green: {before}");
    if let Some(d) = st(&mut h).docs.get_mut(&p) {
        d.apply_edit(1..2, "   ");
    }
    settle(&mut h);
    preview_answered(&mut h);
    let r = block_rect(&mut h, 0);
    let after = green_in(&shot(&mut h, "plugins_stale_after"), r);
    assert!(
        after < 5,
        "the range now covers only the marker and spaces: {after} green pixels (before {before})"
    );
}

#[test]
fn a_preview_span_over_multibyte_text_covers_its_characters() {
    let fx = Fx::new();
    let span = r##","decos":[{"range":[0,6],"style":"highlight","bg":"#00ff00ff"}]}"##;
    let (mut h, _) = decorated_preview(&fx, "Cjk.md", "漢字かなカナ and more words\n", span);
    let r = block_rect(&mut h, 0);
    let png = shot(&mut h, "plugins_preview_cjk");
    let img = image::open(&png).expect("png").to_rgba8();
    let green: Vec<u32> = (r.top() as u32..r.bottom() as u32)
        .flat_map(|y| (r.left() as u32..r.right() as u32).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let p = img.get_pixel(x, y).0;
            p[1] > 200 && p[0] < 80 && p[2] < 80
        })
        .map(|(x, _)| x)
        .collect();
    let (lo, hi) = (
        green.iter().min().copied().unwrap_or(0),
        green.iter().max().copied().unwrap_or(0),
    );
    let w = hi.saturating_sub(lo) as f32;
    assert!(!green.is_empty(), "the first two characters are green");
    assert!(
        (lo as f32 - r.left()).abs() < 12.0,
        "the span starts at the text: {lo} vs {r:?}"
    );
    assert!(
        (12.0..60.0).contains(&w),
        "two wide characters, not six bytes: {w} px"
    );
}

#[test]
fn split_view_reports_both_surfaces_in_one_snapshot() {
    use iron_sheets::core::plugins::Surface;
    use iron_sheets_core::config::ViewMode;
    let fx = Fx::new();
    let (mut h, _) = decorated_preview(&fx, "Split.md", SURFACE_NOTE, GREEN_SPAN);
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Split));
    settle(&mut h);
    wait(&mut h, "two surfaces", |s| {
        let host = s.modules.get::<PluginHost>(PLUGINS).expect("host");
        host.last_editor_snap()
            .is_some_and(|e| e.surfaces.len() == 2)
    });
    let snap = host(&mut h).last_editor_snap().cloned().expect("snapshot");
    let kinds: Vec<Surface> = snap.surfaces.iter().map(|s| s.surface).collect();
    assert_eq!(kinds, [Surface::Source, Surface::Preview]);
    assert_eq!(
        snap.surface,
        Surface::Source,
        "the top level mirrors the first"
    );
    let (a, b) = (snap.surfaces[0].rect, snap.surfaces[1].rect);
    assert!(
        a[0] + a[2] <= b[0] + 1.0,
        "editor left of preview: {a:?} {b:?}"
    );
    shot(&mut h, "plugins_split_surfaces");
}

fn toast_if(needle: &str, toast: &str) -> Vec<u8> {
    let reply = format!(r#"{{"toast":"{toast}"}}"#);
    let n = needle.len();
    let wat = format!(
        r#"(module
  (import "iron" "args" (func $args (param i32)))
  (import "iron" "reply" (func $reply (param i32 i32)))
  (memory (export "memory") 48)
  (data (i32.const 0) "{reply}")
  (data (i32.const 512) "{{}}")
  (data (i32.const 2097152) "{needle}")
  (func (export "iron_call") (param $len i32) (result i32)
    (local $i i32) (local $j i32)
    (call $args (i32.const 65536))
    (block $found
      (block $none
        (loop $scan
          (br_if $none (i32.gt_u (i32.add (local.get $i) (i32.const {n})) (local.get $len)))
          (local.set $j (i32.const 0))
          (block $miss
            (loop $cmp
              (br_if $found (i32.eq (local.get $j) (i32.const {n})))
              (br_if $miss (i32.ne
                (i32.load8_u (i32.add (i32.const 65536) (i32.add (local.get $i) (local.get $j))))
                (i32.load8_u (i32.add (i32.const 2097152) (local.get $j)))))
              (local.set $j (i32.add (local.get $j) (i32.const 1)))
              (br $cmp)))
          (local.set $i (i32.add (local.get $i) (i32.const 1)))
          (br $scan)))
      (call $reply (i32.const 512) (i32.const 2))
      (return (i32.const 0)))
    (call $reply (i32.const 0) (i32.const {rl}))
    (i32.const 0)))"#,
        reply = reply.replace('\\', "\\\\").replace('"', "\\\""),
        needle = needle.replace('\\', "\\\\").replace('"', "\\\""),
        rl = reply.len(),
    );
    wat::parse_str(wat).expect("fixture compiles")
}

#[test]
fn the_preview_context_menu_event_names_the_preview_and_has_no_selection() {
    use iron_sheets_core::config::ViewMode;
    let fx = Fx::new();
    let p = fx.notes().join("Menu.md");
    std::fs::write(&p, "Some words in a paragraph.\n").expect("note");
    let manifest = "[permissions]\nread = true\nvisual = true\n[events]\nstartup = true\ncontext_menu = true\n[[context_menu]]\nid = \"probe\"\ntitle = \"Probe surface\"\ncmd = \"probe\"\ntarget = \"all\"\n";
    plugins::install(
        &fx.dirs(),
        "probe",
        manifest,
        &toast_if(
            r#""selection":null,"text":null,"surface":"preview""#,
            "preview event",
        ),
    );
    let mut o = fx.opts(vec![fx.notes()]);
    plugins::grant(&mut o.config, "probe", true, false);
    if let Some(g) = o.config.plugins.get_mut("probe") {
        g.visual = true;
    }
    let mut h = harness(o);
    h.set_size(vec2(900.0, 500.0));
    open_note(&mut h, &p);
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Preview));
    settle(&mut h);
    wait(&mut h, "menu item listed", |s| {
        let host = s.modules.get::<PluginHost>(PLUGINS).expect("host");
        !host.context_menu_items().is_empty()
    });
    let r = block_rect(&mut h, 0);
    right_click(&mut h, r.left_top() + vec2(30.0, 8.0));
    h.get_by_label("Probe surface").click();
    settle(&mut h);
    wait(&mut h, "the plugin saw a preview event", |s| {
        notice(s) == "probe: preview event"
    });
}

const GREEN_FIRST: &str = r##","decos":[{"range":[0,1],"style":"highlight","bg":"#00ff00ff"}]}"##;

fn colours(png: &Path, r: egui::Rect) -> usize {
    let img = image::open(png).expect("png").to_rgba8();
    (r.top() as u32..r.bottom() as u32)
        .flat_map(|y| (r.left() as u32..r.right() as u32).map(move |x| (x, y)))
        .filter_map(|(x, y)| img.get_pixel_checked(x, y).map(|p| p.0))
        .collect::<std::collections::HashSet<[u8; 4]>>()
        .len()
}

#[test]
fn a_preview_background_shows_on_math_images_and_embeds() {
    let fx = Fx::new();
    image::RgbaImage::from_pixel(60, 40, image::Rgba([255, 255, 255, 255]))
        .save(fx.notes().join("white.png"))
        .expect("png");
    let text = "Intro words.\n\n$$\nx + y = z\n$$\n\n![white](white.png)\n\n![[Ideas]]\n\n```mermaid\ngraph TD\n  Alpha --> Beta\n```\n";
    let (mut h, _) = decorated_preview(&fx, "Kinds.md", text, GREEN_FIRST);
    let count = |png: &Path, r: egui::Rect, f: &dyn Fn([u8; 4]) -> bool| {
        let img = image::open(png).expect("png").to_rgba8();
        let (w, hh) = img.dimensions();
        (r.top().max(0.0) as u32..(r.bottom() as u32).min(hh))
            .flat_map(|y| {
                (r.left().max(0.0) as u32..(r.right() as u32).min(w)).map(move |x| (x, y))
            })
            .filter(|&(x, y)| f(img.get_pixel(x, y).0))
            .count()
    };
    let green = |p: [u8; 4]| p[1] > 200 && p[0] < 80 && p[2] < 80;
    let t = Instant::now();
    let png = loop {
        wait_background_idle(&mut h);
        settle(&mut h);
        let png = shot(&mut h, "plugins_preview_kinds");
        let r = block_rect(&mut h, 4);
        if colours(&png, r) >= 30 || t.elapsed() > Duration::from_secs(20) {
            break png;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    for (i, what) in [(0, "paragraph"), (1, "math"), (3, "embed")] {
        let r = block_rect(&mut h, i);
        let n = count(&png, r, &green);
        assert!(
            n >= 4,
            "{what}: the background shows ({n} green pixels in {r:?})"
        );
    }
    let r = block_rect(&mut h, 2);
    let tinted = count(&png, r, &|p: [u8; 4]| {
        p[1] > 200 && p[0] > 100 && u16::from(p[0]) + 40 < u16::from(p[1])
    });
    let solid = count(&png, r, &green);
    assert!(
        tinted >= 20 && solid == 0,
        "image: tinted, still visible ({tinted} tinted, {solid} solid green)"
    );
    let r = block_rect(&mut h, 4);
    let tint = |p: [u8; 4]| p[1] > 60 && u16::from(p[0]) + 40 < u16::from(p[1]);
    let n = count(&png, r, &tint);
    let bright = colours(&png, r);
    assert!(n >= 20, "diagram: the background shows ({n} tinted pixels)");
    assert!(
        bright >= 30,
        "diagram: labels and boxes stay visible ({bright} colours)"
    );
}

#[test]
fn a_one_character_span_on_a_narrow_glyph_is_painted() {
    let fx = Fx::new();
    let (mut h, _) = decorated_preview(&fx, "Narrow.md", "i, l and more words\n", GREEN_FIRST);
    let r = block_rect(&mut h, 0);
    let n = green_in(&shot(&mut h, "plugins_preview_narrow"), r);
    assert!(n >= 4, "the 'i' is green: {n} pixels");
}

fn glyph_sub_shot(name: &str, file: &str, plugin: bool) -> image::RgbaImage {
    let fx = Fx::new();
    let p = fx.notes().join(file);
    std::fs::write(&p, "one\n\nlet a -> b;\nlet c -> d;\n").expect("note");
    let reply = r#"{"editor_style":{"glyph_substitutions":[["->","@@"]]}}"#;
    let wasm = wat::parse_str(format!(
        r#"(module
  (import "iron" "reply" (func $reply (param i32 i32)))
  (memory (export "memory") 1)
  (data (i32.const 0) "{}")
  (func (export "iron_call") (param i32) (result i32)
    (call $reply (i32.const 0) (i32.const {}))
    (i32.const 0)))"#,
        reply.replace('"', "\\\""),
        reply.len()
    ))
    .expect("fixture compiles");
    let manifest = "[permissions]\nvisual = true\n[events]\nstartup = true\n";
    plugins::install(&fx.dirs(), "subs", manifest, &wasm);
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.module_codehl = false;
    if plugin {
        plugins::grant(&mut o.config, "subs", false, false);
        o.config.plugins.get_mut("subs").expect("grant").visual = true;
    }
    let mut h = harness(o);
    h.set_size(vec2(900.0, 500.0));
    open_note(&mut h, &p);
    if plugin {
        wait(&mut h, "the substitution", |s| {
            s.modules
                .get::<PluginHost>(PLUGINS)
                .is_some_and(|p| p.editor_style().glyph_substitutions.is_some())
        });
    }
    settle(&mut h);
    let r = h
        .get_by_role(egui::accesskit::Role::MultilineTextInput)
        .rect();
    let img = image::open(shot(&mut h, name)).expect("png").to_rgba8();
    image::imageops::crop_imm(
        &img,
        r.left() as u32,
        r.top() as u32 + 30,
        r.width() as u32 / 2,
        80,
    )
    .to_image()
}

#[test]
fn glyph_substitutions_apply_to_markdown_notes_only() {
    let code = glyph_sub_shot("plugins_glyph_subs_rs", "code.rs", true);
    let plain = glyph_sub_shot("plugins_glyph_subs_rs_off", "code.rs", false);
    assert!(code == plain, "a .rs file is drawn as typed");
    let note = glyph_sub_shot("plugins_glyph_subs_md", "Note.md", true);
    let plain = glyph_sub_shot("plugins_glyph_subs_md_off", "Note.md", false);
    assert!(note != plain, "a Markdown note shows the substitutions");
}

#[test]
fn a_fence_that_begins_above_the_view_has_a_correct_code_block_rect() {
    let fx = Fx::new();
    let p = fx.notes().join("Fence.md");
    let mut code = vec!["let x = 1;"; 60];
    code[50] = "```";
    let text = format!(
        "intro\n\n````rust\n{}\n````\n\n{}",
        code.join("\n"),
        "after the block\n\n".repeat(60)
    );
    let close = 3 + code.len();
    std::fs::write(&p, text).expect("note");
    let manifest = "[permissions]\nread = true\n[events]\nviewport = true\n";
    plugins::install(&fx.dirs(), "deco", manifest, &plugins::decorate());
    let mut o = fx.opts(vec![fx.notes()]);
    plugins::grant(&mut o.config, "deco", true, false);
    let mut h = harness(o);
    h.set_size(vec2(900.0, 500.0));
    open_note(&mut h, &p);
    wait(&mut h, "a snapshot", |s| {
        let host = s.modules.get::<PluginHost>(PLUGINS).expect("host");
        host.last_editor_snap().is_some()
    });
    for (line, name) in [
        (40, "plugins_fence_inside"),
        (close, "plugins_fence_closing"),
    ] {
        let t = st(&mut h).tabs.active_tab_mut().expect("tab");
        t.editor_scroll.force = Some(line as f32 * 18.0);
        settle(&mut h);
        wait(&mut h, "the scrolled snapshot", |s| {
            let host = s.modules.get::<PluginHost>(PLUGINS).expect("host");
            host.last_editor_snap()
                .is_some_and(|e| e.visible_lines[0].abs_diff(line) <= 1)
        });
        settle(&mut h);
        shot(&mut h, name);
        let snap = host(&mut h).last_editor_snap().cloned().expect("snapshot");
        let blocks = &snap.visible_code_blocks;
        assert_eq!(blocks.len(), 1, "{name}: {blocks:?}");
        let last = snap.visible_lines[1];
        assert!(
            line == close || last > 53,
            "the inner fence is in view: {:?}",
            snap.visible_lines
        );
        let (b, ed) = (&blocks[0], snap.editor_rect.expect("editor rect"));
        assert_eq!(
            (b.start_line, b.end_line, b.lang.as_str()),
            (2, if line == close { close } else { last }, "rust"),
            "{name}"
        );
        assert!((b.rect[1] - ed[1]).abs() < 1.0, "{name}: {b:?} {ed:?}");
        assert!(
            b.rect[0] >= ed[0] - 0.5 && b.rect[0] + b.rect[2] <= ed[0] + ed[2] + 0.5,
            "{name}: inside the editor: {b:?} {ed:?}"
        );
        if line == close {
            assert!(b.rect[3] < 40.0, "only the closing line: {b:?}");
        }
    }
}

#[test]
fn the_preview_reports_the_code_blocks_own_rect() {
    use iron_sheets_core::config::ViewMode;
    let fx = Fx::new();
    let p = fx.notes().join("Indented.md");
    std::fs::write(&p, "# Head\n\n- item\n\n  ```rust\n  let x = 1;\n  ```\n").expect("note");
    let manifest = "[permissions]\nread = true\n[events]\nviewport = true\n";
    plugins::install(&fx.dirs(), "deco", manifest, &plugins::decorate());
    let mut o = fx.opts(vec![fx.notes()]);
    plugins::grant(&mut o.config, "deco", true, false);
    let mut h = harness(o);
    h.set_size(vec2(900.0, 500.0));
    open_note(&mut h, &p);
    st(&mut h)
        .commands
        .push(Command::SetViewMode(ViewMode::Preview));
    settle(&mut h);
    wait(&mut h, "the preview snapshot", |s| {
        let host = s.modules.get::<PluginHost>(PLUGINS).expect("host");
        host.last_editor_snap().is_some_and(|e| {
            e.surfaces.len() == 1
                && !e.visible_code_blocks.is_empty()
                && !e.visible_headings.is_empty()
                && e.editor_rect.is_some_and(|r| r[2] > 500.0)
        })
    });
    settle(&mut h);
    shot(&mut h, "plugins_preview_code_rect");
    let snap = host(&mut h).last_editor_snap().cloned().expect("snapshot");
    let (code, head) = (
        snap.visible_code_blocks[0].rect,
        snap.visible_headings[0].rect,
    );
    assert!(code[0] > head[0] + 10.0, "indented: {code:?} {head:?}");
}

#[test]
fn a_plugin_caret_height_neither_scrolls_nor_takes_focus() {
    let fx = Fx::new();
    let p = fx.notes().join("Long.md");
    std::fs::write(&p, "a line of the note\n\n".repeat(80)).expect("note");
    let wasm = |reply: &str| {
        wat::parse_str(format!(
            r#"(module
  (import "iron" "reply" (func $reply (param i32 i32)))
  (memory (export "memory") 1)
  (data (i32.const 0) "{}")
  (func (export "iron_call") (param i32) (result i32)
    (call $reply (i32.const 0) (i32.const {}))
    (i32.const 0)))"#,
            reply.replace('"', "\\\""),
            reply.len()
        ))
        .expect("fixture compiles")
    };
    let manifest = "[permissions]\nvisual = true\n[[commands]]\nid = \"go\"\ntitle = \"Go\"\n";
    let set = r#"{"editor_style":{"center_caret_y":0.5}}"#;
    let clear = r#"{"editor_style":{"clear":true}}"#;
    plugins::install(&fx.dirs(), "tw", manifest, &wasm(set));
    let dir = iron_sheets_core::plugins::plugins_dir(&fx.dirs()).join("tw");
    let mut o = fx.opts(vec![fx.notes()]);
    plugins::grant(&mut o.config, "tw", false, false);
    o.config.plugins.get_mut("tw").expect("grant").visual = true;
    let mut h = harness(o);
    h.set_size(vec2(900.0, 500.0));
    open_note(&mut h, &p);
    wait(&mut h, "command listed", |s| {
        s.modules
            .get::<PluginHost>(PLUGINS)
            .is_some_and(|p| p.commands().len() == 1)
    });
    let t = st(&mut h).tabs.active_tab_mut().expect("tab");
    t.pending_cursor = Some(800..800);
    settle(&mut h);
    let t = st(&mut h).tabs.active_tab_mut().expect("tab");
    t.editor_scroll.force = Some(100.0);
    settle(&mut h);
    st(&mut h).commands.push(Command::FocusSidebar);
    settle(&mut h);
    for (on, reply) in [(true, set), (false, clear)] {
        write_wasm(&dir, &wasm(reply));
        st(&mut h).commands.push(Command::Plugin {
            id: "@reload".into(),
            arg: String::new(),
        });
        settle(&mut h);
        st(&mut h).commands.push(Command::Plugin {
            id: "tw/go".into(),
            arg: String::new(),
        });
        wait(&mut h, "the style", |s| {
            let host = s.modules.get::<PluginHost>(PLUGINS).expect("host");
            host.editor_style().center_caret_y.is_some() == on
        });
        settle(&mut h);
        let editor = h.get_by_role(egui::accesskit::Role::MultilineTextInput);
        assert!(!editor.is_focused(), "center_caret_y set: {on}");
        let t = st(&mut h).tabs.active_tab().expect("tab");
        assert!(
            (t.editor_scroll.offset - 100.0).abs() < 1.0,
            "center_caret_y set: {on}: {}",
            t.editor_scroll.offset
        );
    }
}

const LAYERS: &str = r##"{"draw_layers":[{"id":"e","target":"editor_overlay","z":0,"space":"px","clear":true,"cmds":[{"op":"rect","x":0,"y":0,"w":12,"h":12,"fill":"#ff0000ff"}]},{"id":"u","target":"editor_underlay","z":0,"space":"norm","clear":true,"cmds":[{"op":"rect","x":0,"y":0,"w":1,"h":1,"fill":"#202840ff"}]},{"id":"p","target":"preview_overlay","z":0,"space":"px","clear":true,"cmds":[{"op":"rect","x":0,"y":0,"w":12,"h":12,"fill":"#00ff00ff"}]}]}"##;

#[test]
fn editor_layers_and_editor_rect_cover_the_whole_pane() {
    use iron_sheets_core::config::ViewMode;
    let fx = Fx::new();
    let p = fx.notes().join("Layers.md");
    std::fs::write(&p, "# Head\n\nsome text\n").expect("note");
    let wasm = wat::parse_str(format!(
        r#"(module
  (import "iron" "reply" (func $reply (param i32 i32)))
  (memory (export "memory") 1)
  (data (i32.const 0) "{}")
  (func (export "iron_call") (param i32) (result i32)
    (call $reply (i32.const 0) (i32.const {}))
    (i32.const 0)))"#,
        LAYERS.replace('"', "\\\""),
        LAYERS.len()
    ))
    .expect("fixture compiles");
    let manifest =
        "[permissions]\nread = true\nvisual = true\n[events]\nstartup = true\nviewport = true\n";
    plugins::install(&fx.dirs(), "layers", manifest, &wasm);
    let mut o = fx.opts(vec![fx.notes()]);
    plugins::grant(&mut o.config, "layers", true, false);
    o.config.plugins.get_mut("layers").expect("grant").visual = true;
    o.config.show_line_numbers = true;
    o.config.editor_readable_width = true;
    let mut h = harness(o);
    h.set_size(vec2(1400.0, 500.0));
    open_note(&mut h, &p);
    for (mode, name) in [
        (ViewMode::Source, "plugins_pane_layers_source"),
        (ViewMode::Split, "plugins_pane_layers_split"),
        (ViewMode::Preview, "plugins_pane_layers_preview"),
    ] {
        st(&mut h).commands.push(Command::SetViewMode(mode));
        settle(&mut h);
        let count = if mode == ViewMode::Split { 2 } else { 1 };
        wait(&mut h, "the snapshot", |s| {
            let host = s.modules.get::<PluginHost>(PLUGINS).expect("host");
            host.last_editor_snap()
                .is_some_and(|e| e.surfaces.len() == count)
        });
        settle(&mut h);
        let png = shot(&mut h, name);
        let img = image::open(png).expect("png").to_rgba8();
        let snap = host(&mut h).last_editor_snap().cloned().expect("snapshot");
        for s in &snap.surfaces {
            let want = match s.surface {
                iron_sheets::core::plugins::Surface::Preview => [0, 255, 0],
                _ => [255, 0, 0],
            };
            for d in [1, 10] {
                let at = (s.rect[0].ceil() as u32 + d, s.rect[1].ceil() as u32 + d);
                let got = img.get_pixel(at.0, at.1).0;
                assert_eq!(got[..3], want, "{name}: the layer starts at {:?}", s.rect);
            }
        }
        if mode == ViewMode::Preview {
            continue;
        }
        let text = snap.caret_rect.expect("caret")[0];
        let left = snap.editor_rect.expect("rect")[0];
        let pane = h
            .get_by_role(egui::accesskit::Role::MultilineTextInput)
            .rect();
        assert!(
            left + 20.0 < text && left <= pane.left() + 0.5,
            "{name}: gutter and margins belong to the pane: {left} {text} {pane:?}"
        );
    }
}

#[test]
fn theme_uniforms_are_the_editor_and_the_bar_backgrounds() {
    let fx = Fx::new();
    let p = fx.notes().join("Theme.md");
    std::fs::write(&p, "some text\n").expect("note");
    let manifest = "[permissions]\nread = true\n[events]\nviewport = true\n";
    plugins::install(&fx.dirs(), "deco", manifest, &plugins::decorate());
    let mut o = fx.opts(vec![fx.notes()]);
    plugins::grant(&mut o.config, "deco", true, false);
    o.config.theme = iron_sheets_core::config::ThemePref::Light;
    let mut h = harness(o);
    h.set_size(vec2(900.0, 500.0));
    open_note(&mut h, &p);
    wait(&mut h, "a snapshot", |s| {
        let host = s.modules.get::<PluginHost>(PLUGINS).expect("host");
        host.last_editor_snap().is_some()
    });
    settle(&mut h);
    let img = image::open(shot(&mut h, "plugins_theme_uniforms"))
        .expect("png")
        .to_rgba8();
    let editor = h
        .get_by_role(egui::accesskit::Role::MultilineTextInput)
        .rect();
    let behind_text = img
        .get_pixel(editor.center().x as u32, editor.center().y as u32)
        .0;
    let bar = img.get_pixel(450, 488).0;
    assert_ne!(behind_text, bar, "the light theme tints the bars");
    let f = &st(&mut h).ui.gpu_frame;
    let byte = |c: [f32; 4]| [0, 1, 2].map(|i| (c[i] * 255.0).round() as u8);
    assert_eq!(byte(f.theme_bg), behind_text[..3], "u_theme_bg");
    assert_eq!(byte(f.theme_panel), bar[..3], "u_theme_panel");
}

#[test]
fn a_window_overlay_stays_under_an_interactive_hud_and_menus_stay_above() {
    let fx = Fx::new();
    let reply = r##"{"huds":[{"id":"h","anchor":"top_left","offset":[0,60],"interactive":true,"widgets":[{"kind":"label","text":"HUD HUD HUD HUD HUD"}]}],"draw_layers":[{"id":"o","target":"window_overlay","z":0,"space":"norm","clear":true,"cmds":[{"op":"rect","x":0,"y":0,"w":1,"h":1,"fill":"#ff0000ff"}]}]}"##;
    let wasm = wat::parse_str(format!(
        r#"(module
  (import "iron" "reply" (func $reply (param i32 i32)))
  (memory (export "memory") 1)
  (data (i32.const 0) "{}")
  (func (export "iron_call") (param i32) (result i32)
    (call $reply (i32.const 0) (i32.const {}))
    (i32.const 0)))"#,
        reply.replace('"', "\\\""),
        reply.len()
    ))
    .expect("fixture compiles");
    let manifest = "[permissions]\nvisual = true\n[events]\nstartup = true\n";
    plugins::install(&fx.dirs(), "hud", manifest, &wasm);
    let mut o = fx.opts(vec![fx.notes()]);
    plugins::grant(&mut o.config, "hud", false, false);
    o.config.plugins.get_mut("hud").expect("grant").visual = true;
    o.config.theme = iron_sheets_core::config::ThemePref::Dark;
    let mut h = harness(o);
    h.set_size(vec2(900.0, 500.0));
    wait(&mut h, "the hud", |s| {
        s.modules
            .get::<PluginHost>(PLUGINS)
            .is_some_and(|p| !p.huds().is_empty())
    });
    settle(&mut h);
    let red = |img: &image::RgbaImage, r: egui::Rect| {
        let p = img.get_pixel(r.center().x as u32, r.center().y as u32).0;
        p[0] > 200 && p[1] < 60
    };
    let img = image::open(shot(&mut h, "plugins_hud_overlay"))
        .expect("png")
        .to_rgba8();
    let hud = h.get_by_label("HUD HUD HUD HUD HUD").rect();
    let corner = egui::Rect::from_min_size(egui::pos2(600.0, 300.0), vec2(10.0, 10.0));
    assert!(red(&img, corner), "the overlay covers the window");
    assert!(!red(&img, hud), "the hud is above the overlay");
    h.get_by_label("File").click();
    settle(&mut h);
    let img = image::open(shot(&mut h, "plugins_hud_menu"))
        .expect("png")
        .to_rgba8();
    let item = h.get_by_label_contains("Settings").rect();
    assert!(
        !red(&img, item),
        "the menu is above the overlay and the hud"
    );
}

#[test]
fn a_refreshed_plugin_panel_keeps_the_selected_row() {
    let fx = Fx::new();
    for i in 1..=3 {
        std::fs::write(fx.notes().join(format!("n{i}.md")), "x\n").expect("note");
    }
    let rows = (1..=3).map(|i| format!(r#"{{"text":"Note {i}","path":"n{i}.md"}}"#));
    let panel = panel_json("Notes", rows);
    let manifest = "[permissions]\nread = true\n[events]\npanel = true\nsave = true\n";
    plugins::install(&fx.dirs(), "pa", manifest, &plugins::by_event("{}", &panel));
    let mut o = fx.opts(vec![fx.notes()]);
    plugins::grant(&mut o.config, "pa", true, false);
    let mut h = harness(o);
    show_plugins_view(&mut h);
    let host = |s: &AppState| {
        let host = s.modules.get::<PluginHost>(PLUGINS).expect("host");
        (host.panel_view().len(), host.panel_gen())
    };
    wait(&mut h, "the panel", |s| host(s).0 == 4);
    settle(&mut h);
    h.key_press(egui::Key::ArrowDown);
    h.key_press(egui::Key::ArrowDown);
    settle(&mut h);
    let seen = host(st(&mut h)).1;
    let n1 = fx.notes().join("n1.md");
    st(&mut h).modules.on_save(&n1);
    wait(&mut h, "a new panel", |s| host(s).1 != seen);
    settle(&mut h);
    h.key_press(egui::Key::Enter);
    let n2 = fx.notes().join("n2.md");
    wait(&mut h, "the second row still runs", |s| {
        s.tabs.active_path() == Some(n2.as_path())
    });
}
