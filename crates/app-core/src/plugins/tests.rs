use super::abi::{Answer, DecoItem, DecoSpan, Event, HostError, HostReq, MAX_MSG, Style};
use super::host::{FUEL_PER_CALL, Host, NoHost, Plugin};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const DEADLINE: Duration = Duration::from_secs(120);

const PRELUDE: &str = r#"
  (import "iron" "args" (func $args (param i32)))
  (import "iron" "reply" (func $reply (param i32 i32)))
  (import "iron" "host" (func $host (param i32 i32) (result i32)))
  (memory (export "memory") 48)
"#;

const TOAST: &str = r#"{"toast":"Hello from plugin"}"#;

fn wat_str(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn module(extra: &str, data: &[(u32, &str)], body: &str) -> Vec<u8> {
    let data: String = data
        .iter()
        .map(|(at, s)| format!("(data (i32.const {at}) \"{}\")\n", wat_str(s)))
        .collect();
    let wat = format!(
        "(module {PRELUDE} {extra} {data} (func (export \"iron_call\") (param $len i32) (result i32) {body}))"
    );
    wat::parse_str(&wat).unwrap()
}

fn reply_const(at: u32, s: &str) -> String {
    format!(
        "(call $reply (i32.const {at}) (i32.const {})) (i32.const 0)",
        s.len()
    )
}

fn echo() -> Vec<u8> {
    module(
        "",
        &[],
        "(call $args (i32.const 0)) (call $reply (i32.const 0) (local.get $len)) (i32.const 0)",
    )
}

fn toast() -> Vec<u8> {
    module("", &[(0, TOAST)], &reply_const(0, TOAST))
}

const D_OPEN: &str = r#"{"decorations":["#;
const D_KEY: &str = r#"{"key":"#;
const D_SPAN: &str = r#","decos":[{"range":[0,4],"style":"squiggle"}]}"#;
const D_CLOSE: &str = "]}";
const D_PAT: &str = r#""key":"#;

fn decorate() -> Vec<u8> {
    decorate_with(D_SPAN)
}

fn decorate_with(span: &str) -> Vec<u8> {
    let put = |at: u32, s: &str| format!("(call $put (i32.const {at}) (i32.const {}))", s.len());
    let extra = r#"
  (global $o (mut i32) (i32.const 0))
  (func $put (param $s i32) (param $n i32)
    (memory.copy (global.get $o) (local.get $s) (local.get $n))
    (global.set $o (i32.add (global.get $o) (local.get $n))))"#;
    let body = format!(
        r#"(local $i i32) (local $first i32)
    (call $args (i32.const 0))
    (global.set $o (i32.const 1048576))
    {open}
    (local.set $first (i32.const 1))
    (block $done (loop $scan
      (br_if $done (i32.gt_u (i32.add (local.get $i) (i32.const 6)) (local.get $len)))
      (if (i32.and
            (i32.eq (i32.load (local.get $i)) (i32.load (i32.const 2097400)))
            (i32.eq (i32.load16_u offset=4 (local.get $i)) (i32.load16_u (i32.const 2097404))))
        (then
          (if (i32.eqz (local.get $first)) (then {comma}))
          (local.set $first (i32.const 0))
          {key}
          (local.set $i (i32.add (local.get $i) (i32.const 6)))
          (block $nd (loop $dig
            (br_if $nd (i32.ge_u (local.get $i) (local.get $len)))
            (br_if $nd (i32.gt_u (i32.sub (i32.load8_u (local.get $i)) (i32.const 48)) (i32.const 9)))
            (i32.store8 (global.get $o) (i32.load8_u (local.get $i)))
            (global.set $o (i32.add (global.get $o) (i32.const 1)))
            (local.set $i (i32.add (local.get $i) (i32.const 1)))
            (br $dig)))
          {span})
        (else (local.set $i (i32.add (local.get $i) (i32.const 1)))))
      (br $scan)))
    {close}
    (call $reply (i32.const 1048576) (i32.sub (global.get $o) (i32.const 1048576)))
    (i32.const 0)"#,
        open = put(2097152, D_OPEN),
        comma = put(2097300, ","),
        key = put(2097200, D_KEY),
        span = put(2098000, span),
        close = put(2097310, D_CLOSE),
    );
    module(
        extra,
        &[
            (2097152, D_OPEN),
            (2097200, D_KEY),
            (2098000, span),
            (2097300, ","),
            (2097310, D_CLOSE),
            (2097400, D_PAT),
        ],
        &body,
    )
}

const REQ: &str = r#"{"type":"log","text":"hi"}"#;
const DENIED: &str = r#"{"toast":"denied"}"#;
const PREFIX: &str = r#"{"toast":"#;

fn proxy() -> Vec<u8> {
    let after = 12288 + PREFIX.len();
    let body = format!(
        r#"(local $n i32)
    (local.set $n (call $host (i32.const 4096) (i32.const {req})))
    (if (i32.lt_s (local.get $n) (i32.const 0))
      (then (call $reply (i32.const 8192) (i32.const {denied})) (return (i32.const 0))))
    (call $args (i32.const {after}))
    (i32.store8 (i32.add (i32.const {after}) (local.get $n)) (i32.const 125))
    (call $reply (i32.const 12288) (i32.add (local.get $n) (i32.const {plus})))
    (i32.const 0)"#,
        req = REQ.len(),
        denied = DENIED.len(),
        plus = PREFIX.len() + 1,
    );
    module("", &[(4096, REQ), (8192, DENIED), (12288, PREFIX)], &body)
}

fn cmd() -> Event {
    Event::Command {
        cmd: "hello".into(),
        arg: String::new(),
        active: None,
    }
}

fn items(texts: &[&str]) -> Event {
    Event::Decorate {
        items: texts
            .iter()
            .enumerate()
            .map(|(i, t)| DecoItem {
                key: (i as u64 + 1) * 11,
                text: (*t).to_string(),
                skip: vec![],
            })
            .collect(),
    }
}

fn run(wasm: &[u8], event: &Event) -> Result<super::abi::Reply, String> {
    let mut p = Plugin::new(wasm, Box::new(NoHost)).map_err(|f| f.0)?;
    p.call(event).map_err(|f| f.0)
}

#[test]
fn plugin_is_send() {
    fn send<T: Send>() {}
    send::<Plugin>();
}

#[test]
fn command_fixture_replies_with_a_toast() {
    let r = run(&toast(), &cmd()).unwrap();
    assert_eq!(r.toast.as_deref(), Some("Hello from plugin"));
}

#[test]
fn echo_round_trips_a_large_event() {
    let ev = Event::Command {
        cmd: "x".into(),
        arg: "y".repeat(MAX_MSG - 100),
        active: None,
    };
    let mut p = Plugin::new(&echo(), Box::new(NoHost)).unwrap();
    assert!(p.call(&ev).unwrap().toast.is_none());
    assert!(p.call(&cmd()).is_ok());
    let over = Event::Command {
        cmd: "x".into(),
        arg: "y".repeat(MAX_MSG),
        active: None,
    };
    assert!(p.call(&over).unwrap_err().0.contains("1 MB"));
    assert!(
        p.call(&cmd()).is_ok(),
        "an oversized event is not the plugin's fault"
    );
}

#[test]
fn decorate_fixture_squiggles_the_first_four_bytes() {
    let ev = items(&["alpha beta", "über alles", "gamma"]);
    let r = run(&decorate(), &ev).unwrap();
    let keys: Vec<u64> = r.decorations.iter().map(|d| d.key).collect();
    assert_eq!(keys, [11, 22, 33]);
    for d in &r.decorations {
        assert_eq!(
            d.decos,
            [DecoSpan {
                range: [0, 4],
                style: Style::Squiggle,
                ..DecoSpan::default()
            }]
        );
    }
}

#[test]
fn decorate_range_off_a_char_boundary_fails() {
    let err = run(&decorate(), &items(&["ünïcode"])).unwrap_err();
    assert!(err.contains("char boundaries"), "{err}");
    let err = run(&decorate(), &items(&["ab"])).unwrap_err();
    assert!(err.contains("0..4"), "{err}");
}

#[test]
fn failures() {
    let cases: Vec<(Vec<u8>, &str)> = vec![
        (
            module("", &[], "(loop $l (br $l)) (i32.const 0)"),
            "out of fuel",
        ),
        (
            module(
                "",
                &[],
                "(drop (memory.grow (i32.const 1024))) (i32.const 0)",
            ),
            "out of memory",
        ),
        (module("", &[], "unreachable"), "unreachable"),
        (
            module(
                "",
                &[],
                "(loop $l (call $reply (i32.const 0) (i32.const 1048576)) (br $l)) (i32.const 0)",
            ),
            "out of fuel",
        ),
        (
            module(
                "(table $t 1 funcref)",
                &[],
                "(drop (table.grow $t (ref.null func) (i32.const 1000000000))) (i32.const 0)",
            ),
            "limit",
        ),
        (
            module("", &[(0, "{not json")], &reply_const(0, "{not json")),
            "bad reply",
        ),
        (
            module(
                "",
                &[],
                "(call $reply (i32.const 0) (i32.const 1048577)) (i32.const 0)",
            ),
            "1 MB",
        ),
        (module("", &[], "(i32.const 0)"), "without a reply"),
        (module("", &[], "(i32.const 7)"), "error code 7"),
        (
            module("", &[], "(call $args (i32.const 0x2fffff0)) (i32.const 0)"),
            "outside",
        ),
        (
            module(
                "",
                &[],
                "(call $reply (i32.const 0x2fffff0) (i32.const 64)) (i32.const 0)",
            ),
            "outside",
        ),
    ];
    for (wasm, want) in cases {
        let mut p = Plugin::new(&wasm, Box::new(NoHost)).unwrap();
        let err = p.call(&cmd()).unwrap_err();
        assert!(err.0.contains(want), "{err} lacks {want}");
        assert_eq!(
            p.call(&cmd()).unwrap_err(),
            err,
            "a failed plugin stays failed"
        );
    }
}

#[test]
fn out_of_fuel_is_bounded() {
    let t = Instant::now();
    let err = run(&module("", &[], "(loop $l (br $l)) (i32.const 0)"), &cmd()).unwrap_err();
    assert!(err.contains("fuel"));
    assert!(t.elapsed() < Duration::from_secs(20), "{:?}", t.elapsed());
}

#[test]
fn load_refusals() {
    let cases: Vec<(String, &str)> = vec![
        (
            r#"(module (import "wasi_snapshot_preview1" "fd_write" (func (param i32 i32 i32 i32) (result i32)))
               (memory (export "memory") 1) (func (export "iron_call") (param i32) (result i32) (i32.const 0)))"#
                .into(),
            "wasi_snapshot_preview1.fd_write",
        ),
        (
            r#"(module (import "iron" "exec" (func)) (memory (export "memory") 1)
               (func (export "iron_call") (param i32) (result i32) (i32.const 0)))"#
                .into(),
            "iron.exec",
        ),
        (
            r#"(module (import "iron" "args" (func (param i64))) (memory (export "memory") 1)
               (func (export "iron_call") (param i32) (result i32) (i32.const 0)))"#
                .into(),
            "args",
        ),
        (
            r#"(module (func (export "iron_call") (param i32) (result i32) (i32.const 0)))"#.into(),
            "memory",
        ),
        (r#"(module (memory (export "memory") 1))"#.into(), "iron_call"),
        (
            r#"(module (memory (export "memory") 1) (func (export "iron_call") (param i64) (result i32) (i32.const 0)))"#
                .into(),
            "iron_call",
        ),
        (r#"(module (memory (export "memory") 2000))"#.into(), "memory"),
        (
            r#"(module (memory (export "memory") 1) (table 1000000000 funcref))"#.into(),
            "limit",
        ),
        (
            r#"(module (memory (export "memory") 1) (func $s (loop $l (br $l))) (start $s))"#.into(),
            "fuel",
        ),
    ];
    for (wat, want) in cases {
        let wasm = wat::parse_str(&wat).unwrap();
        let err = Plugin::new(&wasm, Box::new(NoHost)).err().unwrap();
        assert!(err.0.contains(want), "{err} lacks {want}");
    }
    let err = Plugin::new(b"\0asm junk", Box::new(NoHost)).err().unwrap();
    assert!(err.0.contains("not a valid WebAssembly module"), "{err}");
}

struct Recorder(Arc<Mutex<Vec<HostReq>>>);

impl Host for Recorder {
    fn request(&mut self, req: HostReq) -> Result<Answer, HostError> {
        if let Ok(mut seen) = self.0.lock() {
            seen.push(req);
        }
        Ok(Answer::Text("pong".into()))
    }
}

#[test]
fn host_requests_reach_the_host_and_answers_reach_the_guest() {
    let r = run(&proxy(), &cmd()).unwrap();
    assert_eq!(r.toast.as_deref(), Some("denied"));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut p = Plugin::new(&proxy(), Box::new(Recorder(seen.clone()))).unwrap();
    assert_eq!(p.call(&cmd()).unwrap().toast.as_deref(), Some("pong"));
    assert_eq!(*seen.lock().unwrap(), [HostReq::Log { text: "hi".into() }]);
}

#[test]
fn end_to_end_from_a_plugin_folder() {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path().join("plugins").join("hello");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("plugin.toml"),
        "id = \"hello\"\nname = \"Hello\"\napi = 1\n[[commands]]\nid = \"hello\"\ntitle = \"Hello: greet\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("plugin.wasm"), toast()).unwrap();
    let found = iron_sheets_core::plugins::discover(&t.path().join("plugins"));
    let manifest = found[0].as_ref().unwrap();
    let mut p = Plugin::load(manifest, Box::new(NoHost)).unwrap();
    let r = p.call(&cmd()).unwrap();
    assert_eq!(r.toast.as_deref(), Some("Hello from plugin"));
}

fn median(mut v: Vec<Duration>) -> Duration {
    v.sort();
    v[v.len() / 2]
}

fn time(n: usize, mut f: impl FnMut()) -> Duration {
    median(
        (0..n)
            .map(|_| {
                let t = Instant::now();
                f();
                t.elapsed()
            })
            .collect(),
    )
}

#[test]
#[ignore = "measurement, run with --profile perf -- --ignored --nocapture"]
fn measure() {
    let funcs: String = (0..2500)
        .map(|i| {
            let adds: String = (0..20)
                .map(|j| format!("(i32.const {}) i32.add ", i + j))
                .collect();
            format!("(func (result i32) (i32.const 0) {adds})\n")
        })
        .collect();
    let big = module(&funcs, &[], &reply_const(0, "{}"));
    let small = toast();
    let inst_small = time(50, || drop(Plugin::new(&small, Box::new(NoHost)).unwrap()));
    let inst_big = time(20, || drop(Plugin::new(&big, Box::new(NoHost)).unwrap()));
    let mut p = Plugin::new(&small, Box::new(NoHost)).unwrap();
    let empty = time(2000, || {
        drop(p.call(&Event::IndexChanged { generation: 1 }).unwrap());
    });
    let mut e = Plugin::new(&echo(), Box::new(NoHost)).unwrap();
    let kb = Event::Command {
        cmd: "x".into(),
        arg: "y".repeat(1000),
        active: None,
    };
    let round = time(2000, || drop(e.call(&kb).unwrap()));
    let para = "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor.";
    let batch = items(&[para; 50]);
    let mut d = Plugin::new(&decorate(), Box::new(NoHost)).unwrap();
    let deco = time(500, || {
        assert_eq!(d.call(&batch).unwrap().decorations.len(), 50);
    });
    let spin = module("", &[], "(loop $l (br $l)) (i32.const 0)");
    let fuel = time(5, || drop(run(&spin, &cmd()).unwrap_err()));
    let per_100m = fuel.as_secs_f64() * 1e3 * 1e8 / FUEL_PER_CALL as f64;
    println!(
        "module sizes: small {} B, big {} B\ninstantiate small {inst_small:?}, 200 KB {inst_big:?}\nempty call {empty:?}\n1 KB round trip {round:?}\n50-paragraph decorate {deco:?}\nout of fuel ({FUEL_PER_CALL}) {fuel:?} = {per_100m:.1} ms per 100 M fuel",
        small.len(),
        big.len(),
    );
}

fn recorder() -> Vec<u8> {
    recording(u32::MAX)
}

fn recording(longest: u32) -> Vec<u8> {
    module(
        "",
        &[(0, r#"{"toast":""#)],
        &format!(
            r#"(local $i i32) (local $c i32)
    (call $args (i32.const 4096))
    (if (i32.gt_u (local.get $len) (i32.const {longest}))
      (then (local.set $len (i32.const {longest}))))
    (block $d (loop $l
      (br_if $d (i32.ge_u (local.get $i) (local.get $len)))
      (local.set $c (i32.load8_u (i32.add (i32.const 4096) (local.get $i))))
      (i32.store8 (i32.add (i32.const 10) (local.get $i))
        (select (i32.const 39) (local.get $c) (i32.eq (local.get $c) (i32.const 34))))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $l)))
    (i32.store16 (i32.add (i32.const 10) (local.get $len)) (i32.const 32034))
    (call $reply (i32.const 0) (i32.add (local.get $len) (i32.const 12)))
    (i32.const 0)"#
        ),
    )
}

fn spin() -> Vec<u8> {
    module("", &[], "(loop $l (br $l)) (i32.const 0)")
}

fn on_command(reply: &str) -> Vec<u8> {
    let body = format!(
        r#"(call $args (i32.const 65536))
    (if (i32.eq (i32.load8_u (i32.const 65545)) (i32.const 99))
      (then (call $reply (i32.const 0) (i32.const {})))
      (else (call $reply (i32.const 60000) (i32.const 2))))
    (i32.const 0)"#,
        reply.len()
    );
    module("", &[(0, reply), (60000, "{}")], &body)
}

fn host_code(req: &str) -> Vec<u8> {
    const T: &str = r#"{"toast":"-0"}"#;
    let body = format!(
        r#"(local $n i32)
    (local.set $n (call $host (i32.const 4096) (i32.const {})))
    (if (i32.lt_s (local.get $n) (i32.const 0))
      (then (i32.store8 (i32.const 8203) (i32.sub (i32.const 48) (local.get $n)))))
    (call $reply (i32.const 8192) (i32.const {}))
    (i32.const 0)"#,
        req.len(),
        T.len()
    );
    module("", &[(4096, req), (8192, T)], &body)
}

#[test]
#[ignore = "needs plugins/sample-chess built for wasm32 (the app's sample_chess kittest builds it)"]
fn measure_sample_chess() {
    let wasm_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../plugins/sample-chess/target/wasm32-unknown-unknown/release/sample_chess.wasm");
    const GAME: &str = "# Game\n\n```chess\n[Event \"Casual game\"]\n[White \"White\"]\n[Black \"Black\"]\n[Result \"*\"]\n\n*\n```\n";
    struct Note;
    impl Host for Note {
        fn request(&mut self, req: HostReq) -> Result<Answer, HostError> {
            match req {
                HostReq::ReadNote { live: true, .. } => Ok(Answer::Live {
                    text: GAME.into(),
                    version: Some(1),
                }),
                _ => Err(HostError::Unavailable),
            }
        }
    }
    let wasm = std::fs::read(&wasm_path).expect("wasm");
    let start = Event::Start {
        roots: vec![std::path::PathBuf::from("/notes")],
        api: 1,
        api_minor: super::abi::API_MINOR,
    };
    let median = |mut v: Vec<Duration>| {
        v.sort();
        v[v.len() / 2]
    };
    let mut loads = Vec::new();
    for _ in 0..20 {
        let t = Instant::now();
        let mut p = Plugin::new(&wasm, Box::new(Note)).expect("loads");
        p.call(&start).expect("start");
        loads.push(t.elapsed());
    }
    let mut p = Plugin::new(&wasm, Box::new(Note)).expect("loads");
    p.call(&Event::PaneOpen {
        pane: "board".into(),
        active: Some(super::abi::Active {
            path: "/notes/Game.md".into(),
            version: 1,
            sel: [0, 0],
        }),
    })
    .expect("open");
    let cell = |c: usize| Event::PanelCell {
        cell: c,
        pane: "board".into(),
    };
    let (mut select, mut mv) = (Vec::new(), Vec::new());
    for _ in 0..200 {
        let t = Instant::now();
        let r = p.call(&cell(52)).expect("select e2");
        select.push(t.elapsed());
        assert!(r.pane.is_some() && r.edits.is_empty());
        let t = Instant::now();
        let r = p.call(&cell(36)).expect("move e4");
        mv.push(t.elapsed());
        assert_eq!(r.edits.len(), 1);
    }
    eprintln!(
        "sample-chess: wasm {} B; load + start {:?} (median of 20); select click {:?}, move click (validate, PGN edit, new grid) {:?} (median of 200)",
        wasm.len(),
        median(loads),
        median(select),
        median(mv)
    );
}

mod running {
    use super::super::module::{PluginHost, PluginState};
    use super::super::worker::{self, Job, Msg, Spawn, granted, runnable};
    use super::*;
    use crate::command::Command;
    use crate::modules::{Module, ModuleCx, PLUGINS, Registry};
    use crate::platform::Waker;
    use crate::test_support::NoopWaker;
    use crossbeam_channel::{Receiver, Sender, unbounded};
    use iron_sheets_core::config::{AppConfig, PluginGrant};
    use iron_sheets_core::plugins::{MANIFEST, parse};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::AtomicUsize;

    const ON: PluginGrant = PluginGrant {
        enabled: true,
        read: false,
        write: false,
        visual: false,
        theme: false,
        input: false,
        network: false,
        network_domains: Vec::new(),
    };
    const CMD: &str = "[[commands]]\nid = \"go\"\ntitle = \"Go\"\n";

    fn put(dir: &Path, id: &str, extra: &str, wasm: &[u8]) {
        let d = dir.join(id);
        std::fs::create_dir_all(&d).unwrap();
        let name = format!("{}{}", id[..1].to_uppercase(), &id[1..]);
        std::fs::write(
            d.join(MANIFEST),
            format!("id = \"{id}\"\nname = \"{name}\"\napi = 1\n{extra}"),
        )
        .unwrap();
        std::fs::write(d.join("plugin.wasm"), wasm).unwrap();
    }

    struct W {
        jobs: Sender<Job>,
        msgs: Receiver<Msg>,
        snapshots: worker::Snapshots,
        dir: PathBuf,
        _t: tempfile::TempDir,
    }

    fn worker(plugins: &[(&str, &str, Vec<u8>)], grants: &[(&str, PluginGrant)]) -> W {
        worker_with(plugins, grants, Vec::new())
    }

    fn worker_with(
        plugins: &[(&str, &str, Vec<u8>)],
        grants: &[(&str, PluginGrant)],
        queued: Vec<Job>,
    ) -> W {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("plugins");
        for (id, extra, wasm) in plugins {
            put(&dir, id, extra, wasm);
        }
        let (jobs, jrx) = unbounded();
        for j in queued {
            jobs.send(j).unwrap();
        }
        let (mtx, msgs) = unbounded();
        let snapshots = worker::Snapshots::default();
        let sp = Spawn {
            dir: dir.clone(),
            grants: grants
                .iter()
                .map(|(k, g)| (k.to_string(), g.clone()))
                .collect(),
            roots: vec![t.path().join("root")],
            index: None,
            wakes: Arc::new(AtomicUsize::new(0)),
            busy: Arc::new(AtomicUsize::new(0)),
            stop: Arc::default(),
            snapshots: snapshots.clone(),
            jobs_tx: Some(jobs.clone()),
        };
        let waker: Arc<dyn Waker> = Arc::new(NoopWaker);
        std::thread::spawn(move || worker::run(jrx, mtx, waker, sp));
        let w = W {
            jobs,
            msgs,
            snapshots,
            dir,
            _t: t,
        };
        assert!(matches!(w.msgs.recv_timeout(DEADLINE), Ok(Msg::Listed(_))));
        w
    }

    impl W {
        fn live(&self, path: &Path, doc: Option<(u64, &str, bool)>) {
            self.snapshots
                .lock()
                .insert(path.to_path_buf(), doc.map(|(v, t, c)| (v, t.into(), c)));
            self.jobs.send(Job::Live).unwrap();
        }
    }

    fn collect(w: &W) -> Vec<Msg> {
        collect_until(w, |_| true)
    }

    fn collect_until(w: &W, done: impl Fn(&[Msg]) -> bool) -> Vec<Msg> {
        let mut out = Vec::new();
        let t = Instant::now();
        while !done(&out) {
            let left = DEADLINE.saturating_sub(t.elapsed());
            out.push(
                w.msgs
                    .recv_timeout(left)
                    .expect("message before the deadline"),
            );
        }
        w.jobs.send(Job::Ping).unwrap();
        loop {
            match w.msgs.recv_timeout(DEADLINE) {
                Ok(Msg::Pong) => return out,
                Ok(m) => out.push(m),
                Err(e) => panic!("worker did not answer the ping: {e}"),
            }
        }
    }

    fn toasts(msgs: &[Msg]) -> Vec<(String, String)> {
        msgs.iter()
            .filter_map(|m| match m {
                Msg::Toast { plugin, text } => Some((plugin.clone(), text.clone())),
                _ => None,
            })
            .collect()
    }

    fn command(plugin: &str) -> Job {
        Job::Command {
            plugin: plugin.into(),
            cmd: "go".into(),
            arg: "x".into(),
            active: None,
        }
    }

    #[test]
    fn approval_is_per_permission_set() {
        let t = tempfile::tempdir().unwrap();
        put(
            t.path(),
            "p",
            "[permissions]\nread = true\nwrite = true\n",
            b"",
        );
        let text = std::fs::read_to_string(t.path().join("p").join(MANIFEST)).unwrap();
        let m = parse(&t.path().join("p"), &text).unwrap();
        let g = |enabled, read, write| PluginGrant {
            enabled,
            read,
            write,
            visual: false,
            theme: false,
            input: false,
            network: false,
            network_domains: Vec::new(),
        };
        assert!(
            granted(&m, None).is_none() && !runnable(&m, None),
            "new: not loaded"
        );
        assert!(
            !runnable(&m, Some(&g(true, true, false))),
            "the set grew: approve again"
        );
        assert!(granted(&m, Some(&g(false, true, true))).is_some());
        assert!(!runnable(&m, Some(&g(false, true, true))), "disabled");
        assert!(runnable(&m, Some(&g(true, true, true))));
    }

    #[test]
    fn events_reach_only_approved_subscribed_plugins() {
        let save = format!("[events]\nsave = true\n{CMD}");
        let read = format!("[permissions]\nread = true\n{save}");
        let w = worker(
            &[
                ("blind", &save, recorder()),
                ("new", &save, recorder()),
                ("off", &save, recorder()),
                ("rec", &read, recorder()),
            ],
            &[
                ("blind", ON),
                (
                    "off",
                    PluginGrant {
                        enabled: false,
                        ..ON
                    },
                ),
                ("rec", PluginGrant { read: true, ..ON }),
            ],
        );
        w.jobs.send(Job::Roots(vec![PathBuf::from("r")])).unwrap();
        w.jobs.send(Job::Save(PathBuf::from("a.md"))).unwrap();
        for p in ["rec", "new", "off"] {
            w.jobs.send(command(p)).unwrap();
        }
        let t = toasts(&collect(&w));
        let of = |p: &str| -> Vec<String> {
            t.iter()
                .filter(|(q, _)| q == p)
                .map(|(_, s)| s.clone())
                .collect()
        };
        assert_eq!(t.len(), 5, "{t:?}");
        assert_eq!(
            of("rec"),
            [
                "{'type':'start','roots':['r'],'api':1,'api_minor':2}",
                "{'type':'save','path':'a.md'}",
                "{'type':'command','cmd':'go','arg':'x','active':null}",
            ]
        );
        assert_eq!(
            of("blind"),
            [
                "{'type':'start','roots':[],'api':1,'api_minor':2}",
                "{'type':'save','path':''}",
            ],
            "no paths without the read permission"
        );
        put(&w.dir, "more", "", &recorder());
        w.jobs.send(Job::Reload).unwrap();
        let msgs = collect(&w);
        assert!(
            matches!(&msgs[..], [Msg::Listed(l)] if l.len() == 5),
            "{msgs:?}"
        );
    }

    #[test]
    fn doc_and_index_events_are_debounced_and_coalesced() {
        let ev = "[permissions]\nread = true\n[events]\ndoc_changed = true\nindex = true\n";
        let w = worker(
            &[("rec", ev, recorder())],
            &[("rec", PluginGrant { read: true, ..ON })],
        );
        let t0 = Instant::now();
        for v in 1..=5 {
            w.jobs
                .send(Job::DocChanged(PathBuf::from("a.md"), v))
                .unwrap();
            w.jobs.send(Job::FsChanged).unwrap();
        }
        w.jobs
            .send(Job::DocChanged(PathBuf::from("b.md"), 1))
            .unwrap();
        let mut got = Vec::new();
        while got.len() < 4 {
            match w.msgs.recv_timeout(DEADLINE) {
                Ok(Msg::Toast { text, .. }) => got.push((text, t0.elapsed())),
                Ok(_) => {}
                Err(e) => panic!("{e}: {got:?}"),
            }
        }
        assert!(got[0].0.contains("start"));
        assert_eq!(got[1].0, "{'type':'doc_changed','path':'a.md','version':5}");
        assert_eq!(got[2].0, "{'type':'doc_changed','path':'b.md','version':1}");
        assert_eq!(got[3].0, "{'type':'index_changed','generation':5}");
        assert!(got[1].1 >= worker::DOC_DEBOUNCE, "{:?}", got[1].1);
        assert!(got[3].1 >= worker::INDEX_DEBOUNCE, "{:?}", got[3].1);
        assert!(toasts(&collect(&w)).is_empty());
    }

    #[test]
    fn a_failure_is_final_until_retry_which_reads_the_wasm_again() {
        let w = worker(&[("spin", CMD, spin())], &[("spin", ON)]);
        w.jobs.send(command("spin")).unwrap();
        let msg = w.msgs.recv_timeout(DEADLINE);
        assert!(
            matches!(&msg, Ok(Msg::Failed { plugin, reason }) if plugin == "spin" && reason.contains("fuel")),
            "{msg:?}"
        );
        w.jobs.send(command("spin")).unwrap();
        assert!(collect(&w).is_empty(), "no retry by itself");
        std::fs::write(w.dir.join("spin").join("plugin.wasm"), recorder()).unwrap();
        w.jobs.send(Job::Retry("spin".into())).unwrap();
        w.jobs.send(command("spin")).unwrap();
        let t = toasts(&collect(&w));
        assert_eq!(t.len(), 2, "{t:?}");
        assert!(t[1].1.contains("'cmd':'go'"));
    }

    #[test]
    fn reads_without_the_grant_are_denied_and_log_needs_none() {
        let read = format!("[permissions]\nread = true\n{CMD}");
        let w = worker(
            &[
                (
                    "noread",
                    CMD,
                    host_code(r#"{"type":"read_note","path":"a.md"}"#),
                ),
                ("reader", &read, host_code(r#"{"type":"list_notes"}"#)),
                (
                    "logger",
                    CMD,
                    host_code(r#"{"type":"log","text":"hi\u0007"}"#),
                ),
            ],
            &[
                ("noread", ON),
                ("reader", PluginGrant { read: true, ..ON }),
                ("logger", ON),
            ],
        );
        for p in ["noread", "reader", "logger"] {
            w.jobs.send(command(p)).unwrap();
        }
        let msgs = collect(&w);
        let t = toasts(&msgs);
        let last = |p: &str| t.iter().rev().find(|(q, _)| q == p).map(|(_, s)| s.clone());
        assert_eq!(last("noread").as_deref(), Some("-2"), "denied");
        assert_eq!(
            last("reader").as_deref(),
            Some("-3"),
            "allowed, but no index yet"
        );
        assert_eq!(last("logger").as_deref(), Some("-0"));
        let logs: Vec<&Msg> = msgs
            .iter()
            .filter(|m| matches!(m, Msg::Log { .. }))
            .collect();
        assert_eq!(logs.len(), 2, "start and command each log once: {logs:?}");
        assert!(
            matches!(logs[0], Msg::Log { plugin, line } if plugin == "logger" && line == "hi"),
            "control characters are dropped"
        );
    }

    fn live_host(dir: &Path, grants: &[(&str, PluginGrant)]) -> PluginHost {
        let waker: Arc<dyn Waker> = Arc::new(NoopWaker);
        let mut cmds = Vec::new();
        let mut h = PluginHost::default();
        h.start(&mut ModuleCx {
            waker: &waker,
            commands: &mut cmds,
        });
        assert!(!h.running(), "no thread before the folder is known");
        h.configure(
            dir.to_path_buf(),
            grants
                .iter()
                .map(|(k, g)| (k.to_string(), g.clone()))
                .collect(),
        );
        assert!(h.running());
        let t = Instant::now();
        while h.plugins().is_none() {
            h.poll();
            assert!(t.elapsed() < DEADLINE);
            std::thread::sleep(Duration::from_millis(5));
        }
        h
    }

    #[test]
    fn idle_host_thread_never_wakes_and_no_thread_when_off() {
        let t = tempfile::tempdir().unwrap();
        put(t.path(), "rec", CMD, &recorder());
        let mut h = live_host(t.path(), &[("rec", ON)]);
        let w0 = h.wakes();
        std::thread::sleep(Duration::from_secs(3));
        assert!(!h.poll());
        assert_eq!(
            (h.wakes() - w0, h.in_flight()),
            (0, 0),
            "idle: no wake-ups in 3 s"
        );
        let waker: Arc<dyn Waker> = Arc::new(NoopWaker);
        let mut cmds = Vec::new();
        let mut cx = ModuleCx {
            waker: &waker,
            commands: &mut cmds,
        };
        let mut r = Registry::default();
        r.go_live(&mut cx);
        let off = AppConfig {
            module_plugins: false,
            ..AppConfig::default()
        };
        r.sync(crate::modules::DEFS, &off, &mut cx);
        assert!(!r.enabled(PLUGINS), "toggle off: no module, so no thread");
        r.sync(crate::modules::DEFS, &AppConfig::default(), &mut cx);
        let host = r.get::<PluginHost>(PLUGINS).unwrap();
        assert!(
            !host.running(),
            "on, but no thread until the folder is configured"
        );
    }

    fn wait_notice(h: &mut PluginHost, what: &str) -> (String, Option<(&'static str, Command)>) {
        let t0 = Instant::now();
        loop {
            h.poll();
            if let Some(n) = h.take_notices().into_iter().find(|n| n.0.contains(what)) {
                return (n.0, n.1);
            }
            assert!(t0.elapsed() < DEADLINE, "no notice {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn an_ignored_plugin_stays_off_and_enabling_it_asks_for_the_grown_set() {
        let t = tempfile::tempdir().unwrap();
        put(
            t.path(),
            "p",
            &format!("[permissions]\nread = true\n{CMD}"),
            &recorder(),
        );
        let ignored = PluginGrant {
            enabled: false,
            ..ON
        };
        let mut h = live_host(t.path(), &[("p", ignored)]);
        let state = |h: &PluginHost| h.state(&h.plugins().unwrap()[0]);
        assert_eq!(state(&h), PluginState::Disabled);
        assert!(h.take_notices().is_empty(), "an ignored plugin is not new");
        let dir = t.path().to_path_buf();
        h.configure(dir.clone(), [("p".to_string(), ON)].into());
        assert_eq!(
            state(&h),
            PluginState::New,
            "enabled, but read is not granted"
        );
        assert!(h.commands().is_empty());
        h.configure(
            dir,
            [("p".to_string(), PluginGrant { read: true, ..ON })].into(),
        );
        assert_eq!(state(&h), PluginState::Enabled);
        assert_eq!(h.commands().len(), 1);
    }

    #[test]
    fn host_states_commands_and_notices() {
        let t = tempfile::tempdir().unwrap();
        put(t.path(), "rec", CMD, &recorder());
        put(t.path(), "spin", CMD, &spin());
        std::fs::create_dir_all(t.path().join("broken")).unwrap();
        let mut h = live_host(t.path(), &[]);
        let states: Vec<PluginState> = h.plugins().unwrap().iter().map(|p| h.state(p)).collect();
        assert!(
            matches!(&states[0], PluginState::Failed(e) if e.contains(MANIFEST)),
            "{states:?}"
        );
        assert_eq!(states[1..], [PluginState::New, PluginState::New]);
        assert!(h.commands().is_empty());
        let n = h.take_notices();
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].0, "2 new plugins");
        assert!(
            matches!(&n[0].1, Some(("Review", Command::Plugin { id, .. })) if &**id == "@review")
        );
        h.configure(
            t.path().to_path_buf(),
            [("rec".to_string(), ON), ("spin".to_string(), ON)].into(),
        );
        let ids: Vec<&str> = h.commands().iter().map(|c| &*c.id).collect();
        assert_eq!(ids, ["rec/go", "spin/go"]);
        assert_eq!(h.commands()[0].plugin, "Rec");
        assert!(!h.command("spin", "nope", String::new(), None));
        assert!(h.command("spin", "go", String::new(), None));
        let (text, action) = wait_notice(&mut h, "stopped");
        assert!(
            text.starts_with("Plugin Spin stopped: out of fuel"),
            "{text}"
        );
        assert!(
            matches!(&action, Some(("Retry", Command::Plugin { id, .. })) if &**id == "spin/@retry")
        );
        let ids: Vec<&str> = h.commands().iter().map(|c| &*c.id).collect();
        assert_eq!(ids, ["rec/go"], "a failed plugin's commands go");
        assert!(!h.command("spin", "go", String::new(), None));
        assert!(h.command("rec", "go", String::new(), None));
        let (text, _) = wait_notice(&mut h, "'type':'command'");
        assert!(text.starts_with("Rec: {'type':'command'"), "{text}");
        let rec = h
            .plugins()
            .unwrap()
            .iter()
            .find(|p| p.id() == "rec")
            .unwrap();
        assert!(matches!(
            h.state(rec),
            PluginState::Enabled | PluginState::Slow(_)
        ));
    }

    #[test]
    fn palette_runs_a_plugin_command_through_execute() {
        use crate::command::execute;
        use crate::palette_model::{PaletteMode, RowKind};
        use crate::state::AppState;
        struct P;
        impl crate::platform::Platform for P {
            fn waker(&self) -> Arc<dyn Waker> {
                Arc::new(NoopWaker)
            }
            fn clipboard_set(&mut self, _: &str) {}
            fn close_window(&mut self) {}
            fn set_title(&mut self, _: &str) {}
        }
        fn wait(state: &mut AppState, f: impl Fn(&AppState) -> bool) {
            let t = Instant::now();
            while !f(state) {
                state.modules.frame(None);
                super::super::report(state);
                assert!(t.elapsed() < DEADLINE);
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        let (_d, mut state) = crate::test_support::state_with(&[("a.md", "x")]);
        put(
            &iron_sheets_core::plugins::plugins_dir(&state.dirs),
            "rec",
            CMD,
            &recorder(),
        );
        state.modules.go_live(&mut ModuleCx {
            waker: &state.waker,
            commands: &mut state.commands,
        });
        wait(&mut state, |s| {
            s.notice.as_ref().is_some_and(|n| n.text == "1 new plugin")
        });
        let review = state.notice.take().and_then(|n| n.action).unwrap().1;
        let _ = execute(&mut state, &mut P, review);
        assert!(
            matches!(state.commands[..], [Command::OpenSettings]),
            "review opens Settings through the command, so an open window is raised"
        );
        for c in std::mem::take(&mut state.commands) {
            let _ = execute(&mut state, &mut P, c);
        }
        assert!(
            state.settings.open
                && state.settings.section == crate::settings_model::Section::Plugins
        );
        state.config.plugins.insert("rec".into(), ON);
        crate::settings_model::apply(&mut state, false);
        let mut pal = std::mem::take(&mut state.palette);
        pal.begin(PaletteMode::Commands);
        pal.query = "go".into();
        pal.refresh(&state);
        let i = pal
            .rows()
            .iter()
            .position(|r| matches!(r.kind, RowKind::PluginCmd(_)))
            .unwrap();
        assert_eq!(
            (pal.rows()[i].name.as_str(), pal.rows()[i].hint.as_str()),
            ("Go", "Rec")
        );
        pal.activate(i, false, &mut state);
        for c in std::mem::take(&mut state.commands) {
            let _ = execute(&mut state, &mut P, c);
        }
        wait(&mut state, |s| {
            s.notice
                .as_ref()
                .is_some_and(|n| n.text.contains("'type':'command'"))
        });
        let bad = Command::Plugin {
            id: "rec/nope".into(),
            arg: String::new(),
        };
        let _ = execute(&mut state, &mut P, bad);
        assert!(
            state
                .status
                .msgs
                .iter()
                .any(|m| m.error && m.text.contains("rec/nope"))
        );
    }

    struct P;
    impl crate::platform::Platform for P {
        fn waker(&self) -> Arc<dyn Waker> {
            Arc::new(NoopWaker)
        }
        fn clipboard_set(&mut self, _: &str) {}
        fn close_window(&mut self) {}
        fn set_title(&mut self, _: &str) {}
    }

    fn logs(msgs: &[Msg], of: &str) -> Vec<String> {
        msgs.iter()
            .filter_map(|m| match m {
                Msg::Log { plugin, line } if plugin == of => Some(line.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_config_dir_is_denied_under_windows_name_folding() {
        use super::super::worker::{denied, windows_alias};
        let cfg = Path::new("/h/AppData/iron-sheets");
        for (p, win) in [
            ("/h/AppData/iron-sheets/config.toml", false),
            ("/h/AppData/iron-sheets/config.toml", true),
            ("/h/appdata/IRON-SHEETS/config.toml", true),
            ("/h/AppData/iron-sheets. /config.toml", true),
            ("/h/AppData/iron-sheets/plugins./x", true),
            ("/h/AppData/iron-\u{17f}heets/config.toml", true),
        ] {
            assert!(denied(Path::new(p), cfg, win), "{p} windows={win}");
        }
        assert!(
            !denied(Path::new("/h/appdata/IRON-SHEETS/c"), cfg, false),
            "case matters on Linux"
        );
        assert!(!denied(Path::new("/h/AppData/iron-sheets-2/c"), cfg, true));
        assert!(windows_alias(Path::new("IRON-S~1/config.toml")));
        assert!(windows_alias(Path::new(
            "iron-sheets::$INDEX_ALLOCATION/config.toml"
        )));
        assert!(!windows_alias(Path::new("a~b/n.md")));
        assert!(!windows_alias(Path::new("Meeting ~2pm.md")));
        assert!(!windows_alias(Path::new("long-draft~2.md")));
    }

    #[test]
    fn read_requests_answer_from_saved_files_and_the_index() {
        use super::super::worker::{Env, links, list_notes, read_note};
        let (_d, state) = crate::test_support::state_with(&[
            ("a.md", "# Alpha\nsee [[b]] and [[b]]\n"),
            ("sub/b.md", "[[a]]\n"),
            ("c.md", "x\r\n"),
        ]);
        let roots = state.workspace.roots.clone();
        let p = |r: &str| r.split('/').fold(roots[0].clone(), |p, c| p.join(c));
        let env = Env {
            roots: roots.clone(),
            index: Some(state.indexer.index()),
            deny: Some(roots[0].join("cfg")),
            ..Env::default()
        };
        assert_eq!(
            read_note(&env, "c.md"),
            Ok(Answer::Text("x\n".into())),
            "saved text, line endings normalised"
        );
        assert_eq!(read_note(&env, "../c.md"), Err(HostError::Denied));
        std::fs::create_dir_all(p("cfg")).unwrap();
        std::fs::write(p("cfg/config.json"), "{}").unwrap();
        assert_eq!(
            read_note(&env, "cfg/config.json"),
            Err(HostError::Denied),
            "the config dir"
        );
        assert_eq!(read_note(&env, "nope.md"), Err(HostError::NotFound));
        std::fs::write(p("big.md"), vec![b'x'; super::super::abi::MAX_NOTE + 1]).unwrap();
        assert_eq!(read_note(&env, "big.md"), Err(HostError::TooLarge));
        let Ok(Answer::Notes(all)) = list_notes(&env, None) else {
            panic!("notes")
        };
        let got: Vec<(PathBuf, &str)> = all
            .iter()
            .map(|n| (n.path.clone(), n.title.as_str()))
            .collect();
        assert_eq!(
            got,
            [(p("a.md"), "Alpha"), (p("c.md"), "c"), (p("sub/b.md"), "b")]
        );
        let Ok(Answer::Notes(sub)) = list_notes(&env, Some("sub")) else {
            panic!("notes under sub")
        };
        assert_eq!(sub.len(), 1);
        assert_eq!(list_notes(&env, Some("..")), Err(HostError::Denied));
        assert_eq!(
            links(&env, "a.md", false),
            Ok(Answer::Paths(vec![p("sub/b.md")])),
            "resolved and deduplicated"
        );
        assert_eq!(
            links(&env, "a.md", true),
            Ok(Answer::Paths(vec![p("sub/b.md")]))
        );
        assert_eq!(links(&env, "nope.md", true), Err(HostError::NotFound));
        let ix = state.indexer.index();
        let held = ix.write();
        assert_eq!(
            list_notes(&env, None),
            Err(HostError::Unavailable),
            "never waits for the indexer"
        );
        drop(held);
        let none = Env {
            roots,
            index: None,
            deny: None,
            ..Env::default()
        };
        assert_eq!(links(&none, "a.md", false), Err(HostError::Unavailable));
    }

    #[test]
    fn reply_effects_follow_the_permissions_and_stay_inside_the_roots() {
        const ACTS: &str = r#"{"edits":[{"path":"a.md","version":3,"range":[0,1],"text":"X"},{"path":"a.md","version":3,"range":[2,2],"text":"Y"},{"path":"../out.md","version":3,"range":[0,0],"text":"Z"}],"insert":"ins","create":{"dir":"","name":"Idea.md","text":"new"},"open":{"path":"a.md","line":2}}"#;
        const EVIL: &str = r#"{"create":{"dir":"","name":"/tmp/evil.md","text":"x"}}"#;
        let rw = format!("[permissions]\nread = true\nwrite = true\n{CMD}");
        let both = PluginGrant {
            read: true,
            write: true,
            ..ON
        };
        let w = worker(
            &[
                ("rw", &rw, on_command(ACTS)),
                ("none", CMD, on_command(ACTS)),
                ("evil", &rw, on_command(EVIL)),
            ],
            &[("rw", both.clone()), ("none", ON), ("evil", both)],
        );
        let root = w.dir.parent().unwrap().join("root");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("Idea.md"), "old").unwrap();
        w.jobs.send(command("rw")).unwrap();
        let msgs = collect(&w);
        let a = root.join("a.md");
        let created = root.join("Idea 1.md");
        assert!(
            msgs.contains(&Msg::Edit {
                plugin: "rw".into(),
                path: a.clone(),
                version: 3,
                live: false,
                edits: vec![(0..1, "X".into()), (2..2, "Y".into())],
            }),
            "{msgs:?}"
        );
        assert!(msgs.contains(&Msg::Insert { text: "ins".into() }));
        assert!(msgs.contains(&Msg::Open {
            path: created.clone(),
            line: None
        }));
        assert!(msgs.contains(&Msg::Open {
            path: a,
            line: Some(2)
        }));
        assert_eq!(std::fs::read_to_string(&created).unwrap(), "new");
        assert_eq!(
            std::fs::read_to_string(root.join("Idea.md")).unwrap(),
            "old",
            "never overwrites"
        );
        assert_eq!(
            logs(&msgs, "rw"),
            ["edit dropped: ../out.md is outside the workspace"]
        );
        w.jobs.send(command("none")).unwrap();
        w.jobs.send(command("evil")).unwrap();
        let msgs = collect(&w);
        assert!(
            !msgs
                .iter()
                .any(|m| matches!(m, Msg::Edit { .. } | Msg::Insert { .. } | Msg::Open { .. })),
            "{msgs:?}"
        );
        assert_eq!(
            logs(&msgs, "none"),
            [
                "edits denied: the plugin has no write permission",
                "insert denied: the plugin has no write permission",
                "create denied: the plugin has no write permission",
                "open denied: the plugin has no read permission",
            ]
        );
        assert_eq!(
            logs(&msgs, "evil"),
            ["create failed: \"/tmp/evil.md\" is not a plain file name"]
        );
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 2);
    }

    #[test]
    fn plugin_edits_are_one_undo_step_and_stale_or_bad_ones_are_dropped() {
        use crate::command::execute;
        use std::ops::Range;
        let (_d, mut state) = crate::test_support::state_with(&[("a.md", "hello wörld")]);
        crate::test_support::activate_tab(&mut state, "a.md");
        let p = state.vault_path("a.md");
        state.docs.open(&p).unwrap();
        put(
            &iron_sheets_core::plugins::plugins_dir(&state.dirs),
            "p",
            CMD,
            &recorder(),
        );
        state.modules.go_live(&mut ModuleCx {
            waker: &state.waker,
            commands: &mut state.commands,
        });
        fn host(s: &mut crate::state::AppState) -> &mut PluginHost {
            s.modules.get_mut::<PluginHost>(PLUGINS).unwrap()
        }
        let t = Instant::now();
        while host(&mut state).plugins().is_none() {
            state.modules.frame(None);
            assert!(t.elapsed() < DEADLINE);
            std::thread::sleep(Duration::from_millis(5));
        }
        let edit = |version: u64, edits: &[(Range<usize>, &str)]| Msg::Edit {
            plugin: "p".into(),
            path: p.clone(),
            version,
            live: false,
            edits: edits
                .iter()
                .map(|(r, t)| (r.clone(), t.to_string()))
                .collect(),
        };
        let drain = |state: &mut crate::state::AppState| {
            while !state.commands.is_empty() {
                let c = state.commands.remove(0);
                let _ = execute(state, &mut P, c);
            }
        };
        let run = |state: &mut crate::state::AppState| {
            drain(state);
            super::super::report(state);
            drain(state);
        };
        let text = |s: &crate::state::AppState| s.docs.get(&p).unwrap().text.clone();
        drain(&mut state);
        let v = state.docs.get(&p).unwrap().version;
        host(&mut state).acts.extend([
            edit(v + 1, &[(0..0, "stale")]),
            edit(v, &[(6..12, "WÖRLD"), (0..5, "HELLO")]),
            Msg::Insert { text: "!".into() },
            edit(v, &[(0..0, ">")]),
        ]);
        state.commands.push(Command::ScrollToLine(0));
        super::super::report(&mut state);
        assert_eq!(
            host(&mut state).acts.len(),
            4,
            "plugin edits wait until the queued commands ran"
        );
        run(&mut state);
        assert_eq!(text(&state), "HELLO WÖRLD!");
        let v = state.docs.get(&p).unwrap().version;
        host(&mut state).acts.push(edit(v, &[(0..0, "x")]));
        run(&mut state);
        state.docs.get_mut(&p).unwrap().saved_version = v;
        host(&mut state)
            .acts
            .extend([edit(v, &[(7..8, "x")]), edit(v, &[(0..99, "x")])]);
        run(&mut state);
        assert_eq!(text(&state), "HELLO WÖRLD!");
        let doc = state.docs.get_mut(&p).unwrap();
        doc.undo();
        assert_eq!(doc.text, "HELLO WÖRLD");
        doc.undo();
        assert_eq!(
            doc.text, "hello wörld",
            "the plugin's edits are one undo step"
        );
        let log: Vec<String> = host(&mut state).plugins().unwrap()[0]
            .log
            .iter()
            .cloned()
            .collect();
        assert_eq!(log.len(), 5, "{log:?}");
        assert!(
            log[0].starts_with("edit dropped: the note changed (version"),
            "{log:?}"
        );
        assert_eq!(
            log[1],
            "edit dropped: the note changed (by an earlier plugin edit)"
        );
        assert_eq!(log[2], "edit dropped: the note has unsaved changes");
        assert_eq!(log[3], "edit dropped: edit inside a character");
        assert_eq!(log[4], "edit dropped: edit outside the text");
    }

    fn settle(h: &mut PluginHost) {
        let t = Instant::now();
        while h.in_flight() > 0 {
            h.poll();
            assert!(t.elapsed() < DEADLINE, "decorations answered");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn decorations_are_cached_by_text_and_an_edit_asks_only_its_paragraph_again() {
        use crate::modules::{Deco, DecoStyle};
        let t = tempfile::tempdir().unwrap();
        put(
            t.path(),
            "deco",
            "[permissions]\nread = true\n[events]\ndecorate = true\n",
            &decorate(),
        );
        put(
            t.path(),
            "blind",
            "[events]\ndecorate = true\n",
            &recorder(),
        );
        let mut h = live_host(
            t.path(),
            &[("deco", PluginGrant { read: true, ..ON }), ("blind", ON)],
        );
        let note = t.path().join("a.md");
        h.on_workspace_roots(&[t.path().to_path_buf()]);
        let mut outside = Vec::new();
        assert!(!h.decorate(Path::new("/elsewhere/b.md"), "x", &[], &mut outside));
        let ask = |h: &PluginHost, texts: &[&str]| {
            let mut outs = Vec::new();
            let pending = texts
                .iter()
                .filter(|t| {
                    let mut out = Vec::new();
                    let p = h.decorate(&note, t, &[], &mut out);
                    outs.push(out);
                    p
                })
                .count();
            (pending, outs)
        };
        let paras = ["first para", "second para", "third para"];
        assert_eq!(ask(&h, &paras).0, 3);
        assert_eq!(ask(&h, &paras).0, 3);
        assert_eq!(h.in_flight(), 3, "a paragraph is queued once");
        let e0 = h.epoch();
        settle(&mut h);
        assert!(h.epoch() > e0);
        let (pending, outs) = ask(&h, &paras);
        let squiggle = Deco::new(0..4, DecoStyle::Squiggle);
        assert_eq!(pending, 0);
        assert!(
            outs.iter().all(|o| o == std::slice::from_ref(&squiggle)),
            "{outs:?}"
        );
        let edited = ["first para", "second para!", "third para"];
        assert_eq!(ask(&h, &edited).0, 1, "one keystroke: one paragraph asked");
        assert_eq!(h.in_flight(), 1);
        settle(&mut h);
        assert_eq!(h.cached(), 4);
        assert!(
            !h.take_notices().iter().any(|n| n.0.starts_with("Blind")),
            "no decorations without the read permission"
        );
        let g = h.generation();
        h.retry("deco");
        assert!(h.generation() > g && h.cached() == 0);
        assert_eq!(ask(&h, &edited).0, 3, "a new generation asks again");
    }

    #[test]
    fn decorations_carry_their_surfaces_and_tooltip() {
        use crate::modules::{SURFACE_LIVE, SURFACE_PREVIEW, SURFACE_SOURCE};
        let t = tempfile::tempdir().unwrap();
        let span = r#","decos":[{"range":[0,4],"style":"squiggle","surfaces":["preview","live"],"tooltip":"a tip"},{"range":[5,9]},{"range":[10,14],"surfaces":[]},{"range":[15,19],"surfaces":["sidebar","live"]}]}"#;
        put(
            t.path(),
            "deco",
            "[permissions]\nread = true\n[events]\ndecorate = true\n",
            &decorate_with(span),
        );
        let mut h = live_host(t.path(), &[("deco", PluginGrant { read: true, ..ON })]);
        h.on_workspace_roots(&[t.path().to_path_buf()]);
        let note = t.path().join("a.md");
        let mut out = Vec::new();
        let text = "some words here now";
        assert!(h.decorate(&note, text, &[], &mut out));
        settle(&mut h);
        out.clear();
        assert!(!h.decorate(&note, text, &[], &mut out));
        assert_eq!(
            out.len(),
            4,
            "an unknown surface name keeps the reply: {out:?}"
        );
        let ex = out[0].extra.as_ref().expect("extra");
        assert_eq!(
            ex.surfaces,
            crate::modules::SURFACES_LISTED | SURFACE_PREVIEW | SURFACE_LIVE
        );
        assert_eq!(ex.tooltip.as_deref(), Some("a tip"));
        assert!(!out[0].shown_on(SURFACE_SOURCE));
        assert!(out[0].shown_on(SURFACE_LIVE) && out[0].shown_on(SURFACE_PREVIEW));
        assert!(out[1].extra.is_none(), "an old-style span has no extra");
        assert!(
            [SURFACE_SOURCE, SURFACE_LIVE, SURFACE_PREVIEW]
                .iter()
                .all(|&s| out[1].shown_on(s))
        );
        assert!(
            [SURFACE_SOURCE, SURFACE_LIVE, SURFACE_PREVIEW]
                .iter()
                .all(|&s| !out[2].shown_on(s)),
            "an empty list shows the span nowhere"
        );
        assert!(out[3].shown_on(SURFACE_LIVE));
        assert!(!out[3].shown_on(SURFACE_SOURCE) && !out[3].shown_on(SURFACE_PREVIEW));
    }

    #[test]
    fn queued_paragraphs_go_out_in_one_decorate_event() {
        let ev = "[permissions]\nread = true\n[events]\ndecorate = true\n";
        let job = |generation, key, text: &str| Job::Decorate {
            generation,
            key,
            text: text.into(),
            skip: vec![[0, 1]],
        };
        let w = worker_with(
            &[("rec", ev, recorder())],
            &[("rec", PluginGrant { read: true, ..ON })],
            vec![
                job(6, 9, "old"),
                job(7, 1, "a"),
                job(7, 2, "b"),
                job(7, 3, "c"),
            ],
        );
        let msgs = collect(&w);
        let t = toasts(&msgs);
        assert_eq!(t.len(), 2, "start + one decorate call: {t:?}");
        assert_eq!(
            t[1].1,
            "{'type':'decorate','items':[{'key':1,'text':'a','skip':[[0,1]]},{'key':2,'text':'b','skip':[[0,1]]},{'key':3,'text':'c','skip':[[0,1]]}]}"
        );
        let answered: Vec<(u64, u64)> = msgs
            .iter()
            .filter_map(|m| match m {
                Msg::Decorated {
                    generation,
                    key,
                    decos,
                } if decos.is_empty() => Some((*generation, *key)),
                _ => None,
            })
            .collect();
        assert_eq!(
            answered,
            [(7, 1), (7, 2), (7, 3)],
            "every key of the newest generation is answered, older ones are dropped"
        );
    }

    const PANEL: &str = r#"{"panel":{"title":"TODO\u0007s","rows":[{"text":"a\u202e","path":"a.md"},{"text":"out","path":"../x.md"},{"text":"run","cmd":"go"},{"text":"other","cmd":"nope"},{"text":"plain"}]}}"#;

    #[test]
    fn panel_replies_become_plain_checked_models() {
        use super::super::module::{PanelModel, PanelRow};
        let read = format!("[permissions]\nread = true\n{CMD}");
        let w = worker(
            &[
                ("pan", &read, on_command(PANEL)),
                ("blind", CMD, on_command(PANEL)),
            ],
            &[("pan", PluginGrant { read: true, ..ON }), ("blind", ON)],
        );
        let root = w.dir.parent().unwrap().join("root");
        w.jobs.send(command("pan")).unwrap();
        w.jobs.send(command("blind")).unwrap();
        let msgs = collect(&w);
        let row = |text: &str, path: Option<PathBuf>, cmd: Option<&str>, inert| PanelRow {
            text: text.into(),
            path,
            cmd: cmd.map(Into::into),
            inert,
        };
        let panel = |path: Option<PathBuf>, seq| PanelModel {
            title: "TODOs".into(),
            rows: vec![
                row("a", path.clone(), None, path.is_none()),
                row("out", None, None, true),
                row("run", None, Some("go"), false),
                row("other", None, None, true),
                row("plain", None, None, false),
            ],
            seq,
            ..PanelModel::default()
        };
        assert!(
            msgs.contains(&Msg::Panel {
                plugin: "pan".into(),
                pane: None,
                panel: panel(Some(root.join("a.md")), 1),
            }),
            "{msgs:?}"
        );
        assert!(msgs.contains(&Msg::Panel {
            plugin: "blind".into(),
            pane: None,
            panel: panel(None, 2),
        }));
        assert_eq!(
            logs(&msgs, "pan"),
            [
                "panel: 1 row path outside the workspace dropped",
                "panel: 1 row command the plugin does not declare dropped",
            ]
        );
        assert_eq!(
            logs(&msgs, "blind"),
            [
                "panel paths denied: the plugin has no read permission",
                "panel: 1 row command the plugin does not declare dropped",
            ]
        );
    }

    #[test]
    fn panel_row_events_reach_only_panel_subscribers() {
        let panel = format!("[events]\npanel = true\n{CMD}");
        let w = worker(
            &[("rec", &panel, recorder()), ("deaf", CMD, recorder())],
            &[("rec", ON), ("deaf", ON)],
        );
        for plugin in ["rec", "deaf"] {
            w.jobs
                .send(Job::PanelRow {
                    plugin: plugin.into(),
                    pane: None,
                    row: 3,
                    seq: 0,
                })
                .unwrap();
        }
        let t = toasts(&collect(&w));
        assert_eq!(
            t,
            [
                (
                    "rec".to_string(),
                    "{'type':'start','roots':[],'api':1,'api_minor':2}".to_string()
                ),
                (
                    "rec".to_string(),
                    "{'type':'panel_row','row':3}".to_string()
                ),
            ]
        );
        w.jobs.send(Job::Panels).unwrap();
        assert!(
            toasts(&collect(&w)).is_empty(),
            "a loaded panel plugin is not started again"
        );
        w.jobs
            .send(Job::PanelRow {
                plugin: "rec".into(),
                pane: None,
                row: 1,
                seq: 9,
            })
            .unwrap();
        let msgs = collect(&w);
        assert!(
            toasts(&msgs).is_empty(),
            "a click on an older panel does not reach the plugin"
        );
        assert_eq!(logs(&msgs, "rec"), ["panel row dropped: the panel changed"]);
    }

    #[test]
    fn opening_the_panels_starts_unloaded_panel_plugins_once() {
        let panel = format!("[events]\npanel = true\n{CMD}");
        let w = worker(
            &[("rec", &panel, recorder()), ("deaf", CMD, recorder())],
            &[("rec", ON), ("deaf", ON)],
        );
        w.jobs.send(Job::Panels).unwrap();
        w.jobs.send(Job::Panels).unwrap();
        let t = toasts(&collect(&w));
        assert_eq!(
            t,
            [(
                "rec".to_string(),
                "{'type':'start','roots':[],'api':1,'api_minor':2}".to_string()
            )]
        );
    }

    fn wait_for(h: &mut PluginHost, what: &str, f: impl Fn(&PluginHost) -> bool) {
        let t = Instant::now();
        while !f(h) {
            h.poll();
            assert!(t.elapsed() < DEADLINE, "timeout: {what}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn panel_lines_and_their_actions() {
        use super::super::module::PanelLine;
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("root");
        let read = format!("[permissions]\nread = true\n[events]\npanel = true\n{CMD}");
        put(t.path(), "pan", &read, &on_command(PANEL));
        put(
            t.path(),
            "spin",
            &format!("[events]\npanel = true\n{CMD}"),
            &spin(),
        );
        put(t.path(), "quiet", CMD, &on_command("{}"));
        let mut h = live_host(
            t.path(),
            &[
                ("pan", PluginGrant { read: true, ..ON }),
                ("spin", ON),
                ("quiet", ON),
            ],
        );
        h.on_workspace_roots(std::slice::from_ref(&root));
        let lines = |h: &PluginHost| {
            let v = h.panel_view();
            (0..v.len()).filter_map(|i| v.line(i)).collect::<Vec<_>>()
        };
        assert_eq!(
            lines(&h),
            [
                PanelLine::Header(0),
                PanelLine::Empty(0),
                PanelLine::Header(2),
                PanelLine::Empty(2),
            ],
            "panel subscribers show before they answer; quiet has no panel"
        );
        assert!(h.command("pan", "go", String::new(), None));
        wait_for(&mut h, "the panel", |h| h.panel_view().len() == 8);
        let l = lines(&h);
        assert_eq!(
            l[..6],
            [
                PanelLine::Header(0),
                PanelLine::Row(0, 0),
                PanelLine::Row(0, 1),
                PanelLine::Row(0, 2),
                PanelLine::Row(0, 3),
                PanelLine::Row(0, 4),
            ]
        );
        assert_eq!(h.panel_title(0), "Pan · TODOs");
        assert_eq!(h.panel_title(2), "Spin");
        assert!(
            matches!(h.line_command(PanelLine::Row(0, 0)), Some(Command::OpenPath { path, new_tab: false, line: None }) if path == root.join("a.md"))
        );
        assert!(
            matches!(h.line_command(PanelLine::Row(0, 2)), Some(Command::Plugin { id, arg }) if &*id == "pan/go" && arg.is_empty())
        );
        assert!(
            matches!(h.line_command(PanelLine::Row(0, 4)), Some(Command::Plugin { id, arg }) if &*id == "pan/@row" && arg == "4 1")
        );
        assert!(
            h.line_command(PanelLine::Row(0, 1)).is_none()
                && h.line_command(PanelLine::Row(0, 3)).is_none(),
            "a row whose path or command was dropped does nothing"
        );
        assert!(h.line_command(PanelLine::Header(0)).is_none());
        assert!(h.panel_row("pan", 4, 1));
        assert!(!h.panel_row("pan", 5, 1), "no such row");
        assert!(!h.panel_row("quiet", 0, 0), "not a panel subscriber");
        let v = h.panel_view();
        assert_eq!(v.step(&h, None, 1), Some(1));
        assert_eq!(
            v.step(&h, Some(5), 1),
            Some(5),
            "the empty spin section has no action"
        );

        h.on_workspace_roots(&[t.path().join("elsewhere")]);
        assert!(
            h.line_command(PanelLine::Row(0, 0)).is_none(),
            "a path outside the current roots does not open"
        );

        assert!(h.command("spin", "go", String::new(), None));
        wait_for(&mut h, "the failure", |h| {
            h.panel_view().line(7) == Some(PanelLine::Failed(2))
        });
        assert!(
            matches!(h.line_command(PanelLine::Failed(2)), Some(Command::Plugin { id, .. }) if &*id == "spin/@retry")
        );
        assert!(h.panel_reason(2).is_some_and(|r| r.contains("fuel")));
        h.configure(t.path().to_path_buf(), [("quiet".to_string(), ON)].into());
        assert!(
            lines(&h).is_empty(),
            "disabled plugins have no section: {:?}",
            lines(&h)
        );
    }

    const PANE: &str = "[[panes]]\nid = \"board\"\ntitle = \"Board\"\n";

    fn host_then_reply(req: &str, reply: &str) -> Vec<u8> {
        let body = format!(
            "(drop (call $host (i32.const 4096) (i32.const {}))) (call $reply (i32.const 8192) (i32.const {})) (i32.const 0)",
            req.len(),
            reply.len()
        );
        module("", &[(4096, req), (8192, reply)], &body)
    }

    #[test]
    fn pane_replies_become_grid_models_and_undeclared_panes_are_dropped() {
        use super::super::abi::Mark;
        use super::super::module::GridCell;
        const GRID: &str = r##"{"pane":{"id":"board","title":"White to move","cols":2,"cells":[{"text":"♞","fg":"#000000","bg":"#B58863","mark":"dot"},{}],"rows":[{"text":"New game"}]}}"##;
        const OTHER: &str = r#"{"pane":{"id":"other","title":"x"}}"#;
        let w = worker(
            &[
                ("g", &format!("{CMD}{PANE}"), on_command(GRID)),
                ("o", &format!("{CMD}{PANE}"), on_command(OTHER)),
            ],
            &[("g", ON), ("o", ON)],
        );
        w.jobs.send(command("g")).unwrap();
        w.jobs.send(command("o")).unwrap();
        let msgs = collect(&w);
        let panel = msgs.iter().find_map(|m| match m {
            Msg::Panel {
                plugin,
                pane,
                panel,
            } if plugin == "g" => Some((pane.clone(), panel.clone())),
            _ => None,
        });
        let (pane, panel) = panel.expect("a pane model");
        assert_eq!(pane.as_deref(), Some("board"));
        assert_eq!(
            (panel.title.as_str(), panel.cols, panel.rows.len()),
            ("White to move", 2, 1)
        );
        assert_eq!(
            panel.cells,
            [
                GridCell {
                    text: "♞".into(),
                    fg: Some([0, 0, 0]),
                    bg: Some([0xb5, 0x88, 0x63]),
                    mark: Some(Mark::Dot),
                },
                GridCell {
                    text: String::new(),
                    fg: None,
                    bg: None,
                    mark: None,
                },
            ]
        );
        assert_eq!(
            logs(&msgs, "o"),
            ["pane \"other\" dropped: the plugin does not declare it"]
        );
        assert!(
            !msgs
                .iter()
                .any(|m| matches!(m, Msg::Panel { plugin, .. } if plugin == "o"))
        );
        w.jobs.send(command("g")).unwrap();
        let again = collect(&w);
        assert!(
            again
                .iter()
                .any(|m| matches!(m, Msg::Panel { panel: p, .. } if p.seq > panel.seq))
        );
        for seq in [panel.seq, panel.seq + 100] {
            w.jobs
                .send(Job::PanelCell {
                    plugin: "g".into(),
                    pane: "board".into(),
                    cell: 0,
                    seq,
                })
                .unwrap();
        }
        w.jobs
            .send(Job::PanelRow {
                plugin: "g".into(),
                pane: Some("board".into()),
                row: 0,
                seq: panel.seq,
            })
            .unwrap();
        let msgs = collect(&w);
        assert_eq!(
            logs(&msgs, "g"),
            [
                "panel cell dropped: the panel changed",
                "panel row dropped: the panel changed"
            ],
            "a cell click on an older grid of the same shape still counts, one on an unknown grid does not; \
             a row click needs the newest panel"
        );
    }

    #[test]
    fn pane_events_reach_only_plugins_declaring_the_pane() {
        let w = worker(
            &[("rec", PANE, recorder()), ("deaf", CMD, recorder())],
            &[("rec", ON), ("deaf", ON)],
        );
        for plugin in ["rec", "deaf"] {
            let (plugin, pane) = (plugin.to_string(), "board".to_string());
            w.jobs
                .send(Job::PaneOpen {
                    plugin: plugin.clone(),
                    pane: pane.clone(),
                    active: None,
                })
                .unwrap();
            w.jobs
                .send(Job::PanelCell {
                    plugin: plugin.clone(),
                    pane: pane.clone(),
                    cell: 12,
                    seq: 0,
                })
                .unwrap();
            w.jobs
                .send(Job::PanelRow {
                    plugin,
                    pane: Some(pane),
                    row: 2,
                    seq: 0,
                })
                .unwrap();
        }
        let msgs = collect(&w);
        let t: Vec<String> = toasts(&msgs).into_iter().map(|t| t.1).collect();
        assert_eq!(
            t,
            [
                "{'type':'start','roots':[],'api':1,'api_minor':2}",
                "{'type':'pane_open','pane':'board','active':null}",
                "{'type':'panel_cell','cell':12,'pane':'board'}",
                "{'type':'panel_row','row':2,'pane':'board'}",
            ]
        );
        w.jobs
            .send(Job::PaneOpen {
                plugin: "rec".into(),
                pane: "board".into(),
                active: Some(super::super::abi::Active {
                    path: "/secret/a.md".into(),
                    version: 3,
                    sel: [1, 2],
                }),
            })
            .unwrap();
        assert_eq!(
            toasts(&collect(&w))[0].1,
            "{'type':'pane_open','pane':'board','active':null}",
            "without read a pane does not learn the active note"
        );
        w.jobs
            .send(Job::PanelCell {
                plugin: "rec".into(),
                pane: "board".into(),
                cell: 1,
                seq: 7,
            })
            .unwrap();
        let msgs = collect(&w);
        assert!(
            toasts(&msgs).is_empty(),
            "a click on an older grid is dropped"
        );
        assert_eq!(
            logs(&msgs, "rec"),
            ["panel cell dropped: the panel changed"]
        );
    }

    #[test]
    fn live_reads_see_the_open_buffer_and_mark_edits_made_from_it() {
        let rw = format!(
            "[permissions]\nread = true\nwrite = true\n[events]\ndoc_changed = true\ndoc_changed_ms = 50\n{CMD}"
        );
        let edit = |v: u64| {
            format!(r#"{{"edits":[{{"path":"a.md","version":{v},"range":[0,0],"text":"X"}}]}}"#)
        };
        let live = r#"{"type":"read_note","path":"a.md","live":true}"#;
        let saved = r#"{"type":"read_note","path":"a.md"}"#;
        let grant = PluginGrant {
            read: true,
            write: true,
            ..ON
        };
        let w = worker(
            &[
                ("live", &rw, host_then_reply(live, &edit(7))),
                ("stale", &rw, host_then_reply(live, &edit(6))),
                ("saved", &rw, host_then_reply(saved, &edit(7))),
            ],
            &[
                ("live", grant.clone()),
                ("stale", grant.clone()),
                ("saved", grant),
            ],
        );
        let root = w.dir.parent().unwrap().join("root");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.md"), "on disk").unwrap();
        let a = root.join("a.md");
        w.live(&a, Some((6, "first", false)));
        assert!(
            collect(&w).is_empty(),
            "the first snapshot of a note is no change"
        );
        w.live(&a, Some((7, "unsaved", true)));
        w.live(&a, Some((7, "unsaved", true)));
        for p in ["live", "stale", "saved"] {
            w.jobs.send(command(p)).unwrap();
        }
        let edits_of = |msgs: &[Msg], of: &str| {
            msgs.iter()
                .filter(|m| matches!(m, Msg::Edit { plugin, .. } if plugin == of))
                .count()
        };
        let msgs = collect_until(&w, |m| {
            ["live", "stale", "saved"]
                .iter()
                .all(|p| edits_of(m, p) >= 3)
        });
        let edits: Vec<(String, u64, bool)> = msgs
            .iter()
            .filter_map(|m| match m {
                Msg::Edit {
                    plugin,
                    version,
                    live,
                    ..
                } => Some((plugin.clone(), *version, *live)),
                _ => None,
            })
            .collect();
        assert!(
            edits.iter().all(|(p, _, live)| *live == (p == "live")),
            "{edits:?}"
        );
        assert_eq!(
            edits.iter().filter(|e| e.0 == "live").count(),
            3,
            "start, one doc_changed for two snapshots of version 7, command: {edits:?}"
        );
        let mut env = super::super::worker::Env {
            roots: vec![root],
            live: [(a.clone(), (7, "unsaved".into()))].into_iter().collect(),
            ..Default::default()
        };
        assert_eq!(
            super::super::worker::read_live(&mut env, "a.md"),
            Ok(Answer::Live {
                text: "unsaved".into(),
                version: Some(7)
            })
        );
        assert_eq!(env.reads, [(a, 7)]);
        env.live.clear();
        assert_eq!(
            super::super::worker::read_live(&mut env, "a.md"),
            Ok(Answer::Live {
                text: "on disk".into(),
                version: None
            }),
            "a note that is not open answers its saved text without a version"
        );
        assert_eq!(
            super::super::worker::read_live(&mut env, "../x.md"),
            Err(HostError::Denied)
        );
    }

    #[test]
    fn a_fast_doc_changed_plugin_gets_events_after_its_own_debounce() {
        let ev = "[permissions]\nread = true\n[events]\ndoc_changed = true\ndoc_changed_ms = 50\n";
        let w = worker(
            &[("rec", ev, recorder())],
            &[("rec", PluginGrant { read: true, ..ON })],
        );
        w.jobs.send(Job::Retry("rec".into())).unwrap();
        w.live(&PathBuf::from("b.md"), Some((1, "x", false)));
        let _ = collect(&w);
        let t0 = Instant::now();
        w.snapshots.lock().extend([
            (PathBuf::from("b.md"), Some((2, "xy".into(), true))),
            (PathBuf::from("b.md"), Some((3, "xyz".into(), true))),
        ]);
        w.jobs.send(Job::Live).unwrap();
        loop {
            match w.msgs.recv_timeout(DEADLINE) {
                Ok(Msg::Toast { text, .. }) => {
                    assert_eq!(
                        text, "{'type':'doc_changed','path':'b.md','version':3}",
                        "queued snapshots of one note collapse to the newest"
                    );
                    break;
                }
                Ok(_) => {}
                Err(e) => panic!("{e}"),
            }
        }
        assert!(t0.elapsed() >= Duration::from_millis(50));
        assert!(toasts(&collect(&w)).is_empty());
        w.live(
            &PathBuf::from("c.md"),
            Some((5, "edited right after opening", true)),
        );
        let t = toasts(&collect_until(&w, |m| !toasts(m).is_empty()));
        assert_eq!(
            t[0].1, "{'type':'doc_changed','path':'c.md','version':5}",
            "an edit whose first snapshot was replaced in the queue still counts"
        );
        let ms = Duration::from_millis;
        assert_eq!(worker::debounce([Some(50), None].into_iter()), ms(50));
        assert_eq!(
            worker::debounce([Some(10)].into_iter()),
            ms(50),
            "at least 50 ms"
        );
        assert_eq!(
            worker::debounce([None, Some(900)].into_iter()),
            worker::DOC_DEBOUNCE
        );
    }

    #[test]
    fn an_edit_from_a_live_read_applies_to_a_note_with_unsaved_changes() {
        use crate::command::execute;
        let (_d, mut state) = crate::test_support::state_with(&[("a.md", "hello")]);
        crate::test_support::activate_tab(&mut state, "a.md");
        let p = state.vault_path("a.md");
        state.docs.open(&p).unwrap();
        put(
            &iron_sheets_core::plugins::plugins_dir(&state.dirs),
            "p",
            CMD,
            &recorder(),
        );
        state.modules.go_live(&mut ModuleCx {
            waker: &state.waker,
            commands: &mut state.commands,
        });
        fn host(s: &mut crate::state::AppState) -> &mut PluginHost {
            s.modules.get_mut::<PluginHost>(PLUGINS).unwrap()
        }
        let t = Instant::now();
        while host(&mut state).plugins().is_none() {
            state.modules.frame(None);
            assert!(t.elapsed() < DEADLINE);
            std::thread::sleep(Duration::from_millis(5));
        }
        let doc = state.docs.get_mut(&p).unwrap();
        doc.text.push('!');
        doc.touch();
        assert!(doc.is_dirty());
        let v = doc.version;
        let edit = |live| Msg::Edit {
            plugin: "p".into(),
            path: p.clone(),
            version: v,
            live,
            edits: vec![(0..0, ">".into())],
        };
        host(&mut state).acts.push(edit(false));
        super::super::report(&mut state);
        assert!(
            state.commands.is_empty(),
            "a saved-text edit on an unsaved note is dropped"
        );
        host(&mut state).acts.push(edit(true));
        super::super::report(&mut state);
        for c in std::mem::take(&mut state.commands) {
            let _ = execute(&mut state, &mut P, c);
        }
        assert_eq!(state.docs.get(&p).unwrap().text, ">hello!");
    }

    #[test]
    fn open_docs_are_sent_as_live_snapshots_only_while_a_live_plugin_runs() {
        let big = "x".repeat(super::super::abi::MAX_NOTE + 1);
        let (_d, mut state) =
            crate::test_support::state_with(&[("a.md", "hello"), ("big.md", big.as_str())]);
        let p = state.vault_path("a.md");
        let b = state.vault_path("big.md");
        state.docs.open(&p).unwrap();
        state.docs.open(&b).unwrap();
        let dir = iron_sheets_core::plugins::plugins_dir(&state.dirs);
        let ev = "[permissions]\nread = true\n[events]\ndoc_changed = true\ndoc_changed_ms = 50\n";
        put(&dir, "rec", ev, &recorder());
        state.modules.go_live(&mut ModuleCx {
            waker: &state.waker,
            commands: &mut state.commands,
        });
        crate::settings_model::apply(&mut state, false);
        fn host(s: &mut crate::state::AppState) -> &mut PluginHost {
            s.modules.get_mut::<PluginHost>(PLUGINS).unwrap()
        }
        let pump = |state: &mut crate::state::AppState,
                    f: &dyn Fn(&mut crate::state::AppState) -> bool| {
            let t = Instant::now();
            while !f(state) {
                state.modules.frame(None);
                super::super::report(state);
                assert!(
                    t.elapsed() < DEADLINE,
                    "{:?}",
                    state.notice.as_ref().map(|n| &n.text)
                );
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        pump(&mut state, &|s| host(s).plugins().is_some());
        super::super::report(&mut state);
        assert!(
            host(&mut state).live_sent.is_empty(),
            "no snapshots without a live plugin"
        );
        state
            .config
            .plugins
            .insert("rec".into(), PluginGrant { read: true, ..ON });
        crate::settings_model::apply(&mut state, false);
        pump(&mut state, &|s| host(s).live_sent.contains_key(&p));
        assert!(
            !host(&mut state).live_sent.contains_key(&b),
            "a note over the read_note limit is never sent"
        );
        let doc = state.docs.get_mut(&p).unwrap();
        doc.text.push('!');
        doc.touch();
        let want = format!("'path':'{}','version':{}", p.display(), doc.version);
        pump(&mut state, &|s| {
            s.notice
                .as_ref()
                .is_some_and(|n| n.text.contains("doc_changed") && n.text.contains(&want))
        });
        let h = host(&mut state);
        h.snapshot([(p.clone(), Some((90, "a".into(), true)))]);
        h.snapshot([(p.clone(), Some((91, "b".into(), true)))]);
        let inbox = h.snapshots.lock();
        assert!(
            inbox.len() <= 1
                && inbox
                    .get(&p)
                    .is_none_or(|d| d.as_ref().is_some_and(|d| d.0 == 91)),
            "a queued snapshot is replaced by the newer one"
        );
    }

    #[test]
    fn the_pane_command_opens_one_dock_tab_and_its_clicks_reach_the_plugin() {
        use super::super::module::PaneState;
        use crate::command::execute;
        const GRID: &str = r#"{"pane":{"id":"board","title":"T","cols":2,"cells":[{},{}],"rows":[{"text":"New"}]}}"#;
        let (_d, mut state) = crate::test_support::state_with(&[("a.md", "x")]);
        crate::test_support::activate_tab(&mut state, "a.md");
        let a = state.vault_path("a.md");
        state.docs.open(&a).unwrap();
        let dir = iron_sheets_core::plugins::plugins_dir(&state.dirs);
        put(
            &dir,
            "g",
            PANE,
            &module("", &[(0, GRID)], &reply_const(0, GRID)),
        );
        put(
            &dir,
            "rec",
            &format!("[permissions]\nread = true\n{PANE}"),
            &recorder(),
        );
        state.config.plugins.insert("g".into(), ON);
        state
            .config
            .plugins
            .insert("rec".into(), PluginGrant { read: true, ..ON });
        state.modules.go_live(&mut ModuleCx {
            waker: &state.waker,
            commands: &mut state.commands,
        });
        crate::settings_model::apply(&mut state, false);
        fn host(s: &mut crate::state::AppState) -> &mut PluginHost {
            s.modules.get_mut::<PluginHost>(PLUGINS).unwrap()
        }
        let pump = |state: &mut crate::state::AppState,
                    f: &dyn Fn(&mut crate::state::AppState) -> bool| {
            let t = Instant::now();
            while !f(state) {
                state.modules.frame(None);
                super::super::report(state);
                for c in std::mem::take(&mut state.commands) {
                    let _ = execute(state, &mut P, c);
                }
                if t.elapsed() > DEADLINE {
                    let n = state.notice.as_ref().map(|n| n.text.clone());
                    let h = host(state);
                    panic!(
                        "{:?} {:?} {:?}",
                        n,
                        h.commands(),
                        h.plugins()
                            .map(|l| l.iter().map(|p| (p.id(), h.state(p))).collect::<Vec<_>>())
                    );
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        pump(&mut state, &|s| {
            host(s)
                .commands()
                .iter()
                .any(|c| &*c.id == "rec/@pane/board")
        });
        assert_eq!(host(&mut state).pane("g", "nope"), PaneState::Missing);
        assert_eq!(host(&mut state).pane("g", "board"), PaneState::Waiting);
        let open = Command::Plugin {
            id: "rec/@pane/board".into(),
            arg: String::new(),
        };
        let _ = execute(&mut state, &mut P, open.clone());
        pump(&mut state, &|s| {
            s.notice.as_ref().is_some_and(|n| {
                n.text
                    .contains("'type':'pane_open','pane':'board','active':{'path':")
            })
        });
        let _ = execute(&mut state, &mut P, open);
        let panes: Vec<_> = state
            .tabs
            .tabs
            .iter()
            .filter_map(|t| t.pane.clone())
            .collect();
        assert_eq!(panes, ["rec/board"], "one tab per pane");
        assert_eq!(
            state.tabs.active_tab().and_then(|t| t.pane.as_deref()),
            Some("rec/board")
        );
        host(&mut state).ensure_pane("g", "board");
        pump(&mut state, &|s| {
            matches!(host(s).pane("g", "board"), PaneState::Ready(_))
        });
        let PaneState::Ready(m) = host(&mut state).pane("g", "board") else {
            unreachable!()
        };
        let seq = m.seq;
        let h = host(&mut state);
        assert!(h.pane_cell_command("g", "board", 2).is_none());
        let cell = h.pane_cell_command("g", "board", 1).unwrap();
        assert!(
            matches!(&cell, Command::Plugin { id, arg } if &**id == "g/@cell" && *arg == format!("1 {seq} board"))
        );
        assert!(
            matches!(h.pane_row_command("g", "board", 0), Some(Command::Plugin { id, arg }) if &*id == "g/@row" && arg == format!("0 {seq} board"))
        );
        let _ = execute(&mut state, &mut P, cell);
        pump(
            &mut state,
            &|s| matches!(host(s).pane("g", "board"), PaneState::Ready(m) if m.seq > seq),
        );
        assert!(
            !state.status.msgs.iter().any(|m| m.error),
            "{:?}",
            state
                .status
                .msgs
                .iter()
                .map(|m| &m.text)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn state_kv_assets_clock_and_app_info_requests_work() {
        use crate::plugins::network::RateLimiter;
        use crate::plugins::worker::{AppInfoSnap, Bridge, Env};
        use parking_lot::Mutex;
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("assets")).unwrap();
        std::fs::write(dir.path().join("assets/hello.txt"), "hello world").unwrap();
        std::fs::write(dir.path().join("assets/bin.dat"), [0xff_u8, 0x00, 0x7f]).unwrap();

        let (tx, _rx) = unbounded();
        let env = Arc::new(Mutex::new(Env {
            app_info: AppInfoSnap {
                dark: true,
                professional: false,
                animations: true,
            },
            ..Env::default()
        }));
        let mut b = Bridge {
            id: "p".into(),
            plugin_dir: dir.path().to_path_buf(),
            perms: iron_sheets_core::plugins::Permissions::default(),
            tx,
            env,
            rate_limiter: Arc::new(Mutex::new(RateLimiter::default())),
            started_at: Instant::now(),
        };
        assert_eq!(
            b.request(HostReq::LoadState),
            Ok(Answer::Text(String::new()))
        );
        assert_eq!(
            b.request(HostReq::SaveState {
                data: "{\"ok\":1}".into()
            }),
            Ok(Answer::Done)
        );
        assert_eq!(
            b.request(HostReq::LoadState),
            Ok(Answer::Text("{\"ok\":1}".into()))
        );
        assert_eq!(
            b.request(HostReq::KvSet {
                key: "count".into(),
                value: serde_json::json!(42)
            }),
            Ok(Answer::Done)
        );
        assert_eq!(
            b.request(HostReq::KvGet {
                key: "count".into()
            }),
            Ok(Answer::Json(serde_json::json!(42)))
        );
        assert_eq!(
            b.request(HostReq::KvList),
            Ok(Answer::Json(serde_json::json!(["count"])))
        );
        assert_eq!(
            b.request(HostReq::KvSet {
                key: "count".into(),
                value: serde_json::Value::Null
            }),
            Ok(Answer::Done)
        );
        assert_eq!(
            b.request(HostReq::KvGet {
                key: "count".into()
            }),
            Ok(Answer::Json(serde_json::Value::Null))
        );
        assert_eq!(
            b.request(HostReq::ReadAsset {
                path: "assets/hello.txt".into()
            }),
            Ok(Answer::Text("hello world".into()))
        );
        assert_eq!(
            b.request(HostReq::ReadAssetBase64 {
                path: "assets/bin.dat".into()
            }),
            Ok(Answer::Text("/wB/".into()))
        );
        assert_eq!(
            b.request(HostReq::ReadAsset {
                path: "../secret.txt".into()
            }),
            Err(HostError::Denied)
        );
        assert!(matches!(
            b.request(HostReq::Clock),
            Ok(Answer::Clock { local_hour, .. }) if local_hour < 24
        ));
        assert_eq!(
            b.request(HostReq::AppInfo),
            Ok(Answer::AppInfo {
                version: env!("CARGO_PKG_VERSION").to_string(),
                api: iron_sheets_core::plugins::API,
                api_minor: crate::plugins::API_MINOR,
                dark: true,
                professional: false,
                animations: true,
                os: std::env::consts::OS.to_string(),
            })
        );
    }

    #[test]
    fn startup_plugins_start_automatically_and_settings_commands_run() {
        let reply = r#"{"toast":"started","settings":[{"group":"FX","label":"Glow","cmd":"toggle-glow","kind":"toggle","checked":true},{"group":"FX","label":"Gain","cmd":"set-gain","kind":"slider","value":0.5,"min":0.0,"max":1.0}]}"#;
        let startup_toml = "[events]\nstartup = true\n";
        let wasm = module("", &[(0, reply)], &reply_const(0, reply));
        let w = worker(&[("boot", startup_toml, wasm)], &[("boot", ON)]);
        let msgs = collect(&w);
        assert!(
            toasts(&msgs)
                .iter()
                .any(|(p, t)| p == "boot" && t == "started"),
            "{msgs:?}"
        );
        assert!(msgs.iter().any(|m| matches!(m, Msg::Settings { plugin, controls } if plugin == "boot" && controls.len() == 2)));
    }

    #[test]
    fn network_url_validation_and_rate_limiter() {
        use crate::plugins::network::{MAX_REQS_PER_MIN, RateLimiter, validate_url};
        let allow = vec![
            "api.open-meteo.com".to_string(),
            "*.github.com".to_string(),
            "127.0.0.1".to_string(),
        ];
        assert!(validate_url("https://api.open-meteo.com/v1/forecast", &allow).is_ok());
        assert!(validate_url("https://raw.github.com/a/b", &allow).is_ok());
        assert!(validate_url("http://127.0.0.1:8080/ok", &allow).is_ok());
        for bad in [
            "http://api.open-meteo.com/v1",
            "https://evil-github.com/a",
            "https://user:pass@api.open-meteo.com/",
            "file:///etc/passwd",
            "https://example.com/",
        ] {
            assert_eq!(validate_url(bad, &allow), Err(HostError::Denied), "{bad}");
        }
        let mut rl = RateLimiter::default();
        let t0 = Instant::now();
        for _ in 0..MAX_REQS_PER_MIN {
            assert!(rl.try_sync("p", t0).is_ok());
        }
        assert_eq!(rl.try_sync("p", t0), Err(HostError::Unavailable));
        assert!(rl.try_sync("p", t0 + Duration::from_secs(61)).is_ok());
    }

    #[test]
    fn network_sync_and_async_http_round_trip_on_loopback() {
        use crate::plugins::network::RateLimiter;
        use crate::plugins::worker::{AppInfoSnap, Bridge, Env};
        use parking_lot::Mutex;
        use std::io::{Read, Write};
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let srv = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 512];
                let _ = stream.read(&mut buf);
                let body = r#"{"temp":21}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(resp.as_bytes()).unwrap();
            }
        });

        let url = format!("http://127.0.0.1:{}/wx", addr.port());
        let dir = tempfile::tempdir().unwrap();
        let (tx, _rx) = unbounded();
        let perms = iron_sheets_core::plugins::Permissions {
            network: true,
            network_domains: vec!["127.0.0.1".into()],
            ..Default::default()
        };
        let mut b = Bridge {
            id: "syncp".into(),
            plugin_dir: dir.path().to_path_buf(),
            perms,
            tx,
            env: Arc::new(Mutex::new(Env {
                app_info: AppInfoSnap::default(),
                ..Env::default()
            })),
            rate_limiter: Arc::new(Mutex::new(RateLimiter::default())),
            started_at: Instant::now(),
        };
        let ans = b
            .request(HostReq::HttpRequest(crate::plugins::abi::HttpRequest {
                method: crate::plugins::abi::HttpMethod::Get,
                url: url.clone(),
                headers: Default::default(),
                body: None,
                timeout_ms: Some(2000),
            }))
            .unwrap();
        assert!(
            matches!(ans, Answer::HttpResponse { status: 200, body, .. } if body == r#"{"temp":21}"#)
        );

        let net_toml =
            format!("[permissions]\nnetwork = true\nnetwork_domains = [\"127.0.0.1\"]\n{CMD}");
        let grant = PluginGrant {
            network: true,
            network_domains: vec!["127.0.0.1".into()],
            ..ON
        };
        let async_reply =
            format!(r#"{{"http_requests":[{{"id":"wx1","method":"GET","url":"{url}"}}]}}"#);
        let wasm_body = format!(
            r#"(local $i i32) (local $c i32) (local $n i32)
    (call $args (i32.const 4096))
    (if (i32.eq (i32.load8_u (i32.const 4105)) (i32.const 99))
      (then (call $reply (i32.const 65536) (i32.const {})))
      (else
        (local.set $n (select (i32.const 180) (local.get $len) (i32.gt_u (local.get $len) (i32.const 180))))
        (block $d (loop $l
          (br_if $d (i32.ge_u (local.get $i) (local.get $n)))
          (local.set $c (i32.load8_u (i32.add (i32.const 4096) (local.get $i))))
          (local.set $c (select (i32.const 32) (local.get $c) (i32.eq (local.get $c) (i32.const 92))))
          (i32.store8 (i32.add (i32.const 10) (local.get $i))
            (select (i32.const 39) (local.get $c) (i32.eq (local.get $c) (i32.const 34))))
          (local.set $i (i32.add (local.get $i) (i32.const 1)))
          (br $l)))
        (i32.store16 (i32.add (i32.const 10) (local.get $n)) (i32.const 32034))
        (call $reply (i32.const 0) (i32.add (local.get $n) (i32.const 12)))))
    (i32.const 0)"#,
            async_reply.len()
        );
        let wasm = module(
            "",
            &[(0, r#"{"toast":""#), (65536, &async_reply)],
            &wasm_body,
        );
        let w = worker(&[("asyncp", &net_toml, wasm)], &[("asyncp", grant)]);
        w.jobs.send(command("asyncp")).unwrap();

        let deadline = Instant::now() + Duration::from_secs(5);
        let mut seen = Vec::new();
        let mut saw_async = false;
        while Instant::now() < deadline && !saw_async {
            while let Ok(m) = w.msgs.try_recv() {
                if let Msg::Toast { plugin, text } = &m {
                    if plugin == "asyncp"
                        && text.contains("http_response")
                        && text.contains("wx1")
                        && text.contains("200")
                    {
                        saw_async = true;
                    }
                }
                seen.push(m);
            }
            if !saw_async {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        let _ = srv.join();
        assert!(
            saw_async,
            "async HTTP response event should reach plugin: {seen:?}"
        );
    }

    #[test]
    fn theme_overrides_editor_style_fonts_and_textures_lifecycle() {
        let toml = "[permissions]\nvisual = true\ntheme = true\n[events]\ntheme_changed = true\n";
        let font_b64 = crate::plugins::abi::b64_encode(b"\0\x01\0\0dummyttf");
        let rgba_b64 = crate::plugins::abi::b64_encode(&[255, 0, 128, 255]);
        let reply = format!(
            r##"{{"theme_overrides":{{"tokens":{{"editor_bg":"#110022"}},"tint":{{"color":"#ff0080","strength":0.25,"scope":"accent"}}}},"editor_style":{{"font_family":"plugin:thm/f1","font_size_delta":2.0,"line_height_scale":1.2,"column_max_width":720.0,"center_caret_y":0.5,"hide_chrome":true}},"register_fonts":[{{"id":"f1","bytes_b64":"{font_b64}"}}],"register_textures":[{{"id":"t1","kind":"rgba8","width":1,"height":1,"data_b64":"{rgba_b64}"}}]}}"##
        );
        let wasm = module("", &[(0, &reply)], &reply_const(0, &reply));
        let grant = PluginGrant {
            visual: true,
            theme: true,
            ..ON
        };
        let w = worker(&[("thm", toml, wasm)], &[("thm", grant)]);
        let snap = crate::plugins::abi::ThemeSnapshot {
            id: "rose".into(),
            name: "Rosé".into(),
            dark: true,
            high_contrast: false,
            colors: Default::default(),
            extra: serde_json::json!({"glow": true}),
        };
        w.jobs.send(Job::ThemeChanged(snap)).unwrap();
        let msgs = collect(&w);
        assert!(
            msgs.iter()
                .any(|m| matches!(m, Msg::ThemeOverride { plugin, .. } if plugin == "thm"))
        );
        assert!(msgs.iter().any(|m| matches!(m, Msg::EditorStyle { plugin, patch } if plugin == "thm" && patch.hide_chrome == Some(true))));
        assert!(
            msgs.iter()
                .any(|m| matches!(m, Msg::RegisterFont(f) if f.plugin == "thm" && f.id == "f1"))
        );
        assert!(
            msgs.iter()
                .any(|m| matches!(m, Msg::RegisterTexture(t) if t.plugin == "thm" && t.id == "t1"))
        );
    }

    fn neon() -> crate::plugins::abi::ThemeSnapshot {
        crate::plugins::abi::ThemeSnapshot {
            id: "neon".into(),
            name: "Neon".into(),
            dark: true,
            high_contrast: false,
            colors: Default::default(),
            extra: serde_json::json!({"glow_color": "#ff00ff"}),
        }
    }

    const THEMED: &str = "[permissions]\nread = true\nvisual = true\ntheme = true\n[events]\nstartup = true\ntheme_changed = true\nviewport = true\n";

    #[test]
    fn reload_and_retry_resend_theme_and_viewport() {
        let grant = PluginGrant {
            read: true,
            visual: true,
            theme: true,
            ..ON
        };
        let w = worker(&[("thm", THEMED, recording(190))], &[("thm", grant)]);
        let snap = crate::plugins::abi::EditorSnapshot {
            active_tab_id: Some(7),
            visible_lines: [1, 3],
            ..Default::default()
        };
        w.jobs.send(Job::ThemeChanged(neon())).unwrap();
        w.jobs.send(Job::EditorSnap(Box::new(snap))).unwrap();
        let _ = collect(&w);
        for job in [Job::Reload, Job::Retry("thm".into())] {
            w.jobs.send(job).unwrap();
            let t = toasts(&collect(&w));
            let got = |a: &str, b: &str| t.iter().any(|(_, m)| m.contains(a) && m.contains(b));
            assert!(got("'type':'theme_changed'", "#ff00ff"), "{t:?}");
            assert!(
                got("'type':'viewport_changed'", "'active_tab_id':7"),
                "{t:?}"
            );
        }
    }

    #[test]
    fn a_theme_set_before_the_thread_starts_reaches_the_plugin() {
        let t = tempfile::tempdir().unwrap();
        put(t.path(), "thm", THEMED, &recorder());
        let grant = PluginGrant {
            read: true,
            visual: true,
            theme: true,
            ..ON
        };
        let mut h = PluginHost::default();
        h.set_theme(neon());
        h.configure(t.path().to_path_buf(), [("thm".to_string(), grant)].into());
        let waker: Arc<dyn Waker> = Arc::new(NoopWaker);
        let mut commands = Default::default();
        h.start(&mut ModuleCx {
            waker: &waker,
            commands: &mut commands,
        });
        let mut seen = String::new();
        let t0 = Instant::now();
        while !seen.contains("theme_changed") {
            h.poll();
            for (text, _, _) in h.take_notices() {
                seen.push_str(&text);
            }
            assert!(t0.elapsed() < DEADLINE, "no theme_changed: {seen}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn rich_deco_span_validation_and_build() {
        let ev = Event::Decorate {
            items: vec![DecoItem {
                key: 7,
                text: "hello world".into(),
                skip: vec![],
            }],
        };
        let ok_json = r##"{"decorations":[{"key":7,"decos":[{"range":[0,5],"fg":"#ff00aa","bg":"#11223344","underline_color":"#00ff00","border_color":"#abcdef","glow_color":"#ffffff80","glow_radius":6.0,"bold":true,"italic":true,"strikethrough":true,"inline_before":{"text":"[pre]","color":"#111111","bg":"#eeeeee","cmd":"act"},"inline_after":{"text":"[post]"},"glyph_replace":"★"}]}]}"##;
        let r = crate::plugins::abi::decode_reply(ok_json.as_bytes(), &ev).unwrap();
        let span = &r.decorations[0].decos[0];
        assert_eq!(span.style, Style::Custom);
        assert_eq!(span.glow_radius, Some(6.0));
        assert!(span.bold && span.italic && span.strikethrough);
        assert_eq!(span.glyph_replace.as_deref(), Some("★"));
        assert_eq!(
            span.inline_before.as_ref().unwrap().cmd.as_deref(),
            Some("act")
        );

        let bad_cases = [
            r##"{"decorations":[{"key":7,"decos":[{"range":[0,5],"fg":"nothex"}]}]}"##,
            r##"{"decorations":[{"key":7,"decos":[{"range":[0,5],"glow_radius":99.0}]}]}"##,
            r##"{"decorations":[{"key":7,"decos":[{"range":[0,5],"inline_before":{"text":"a","color":"bad"}}]}]}"##,
        ];
        for b in bad_cases {
            assert!(
                crate::plugins::abi::decode_reply(b.as_bytes(), &ev).is_err(),
                "{b}"
            );
        }
    }

    #[test]
    fn workspace_graph_tags_search_and_editor_state_host_reqs() {
        use crate::plugins::network::RateLimiter;
        use crate::plugins::worker::{AppInfoSnap, Bridge, Env};
        use parking_lot::Mutex;

        let (_d, state) = crate::test_support::state_with(&[
            ("alpha.md", "# Alpha\n\nLink to [[beta]] #rust\n"),
            ("beta.md", "# Beta\n\nBack home #wiki\n"),
        ]);
        state.indexer.start_now();
        let a_path = state.vault_path("alpha.md");
        let b_path = state.vault_path("beta.md");
        state
            .indexer
            .update_from_text(&a_path, "# Alpha\n\nLink to [[beta]] #rust\n");
        state
            .indexer
            .update_from_text(&b_path, "# Beta\n\nBack home #wiki\n");
        assert!(state.indexer.wait_idle(Duration::from_secs(5)));

        let snap = crate::plugins::abi::EditorSnapshot {
            path: Some(a_path.clone()),
            visible_lines: [1, 3],
            ..Default::default()
        };

        let env = Arc::new(Mutex::new(Env {
            roots: state.workspace.roots.clone(),
            index: Some(state.indexer.index()),
            app_info: AppInfoSnap::default(),
            editor: snap.clone(),
            ..Env::default()
        }));

        let dir = tempfile::tempdir().unwrap();
        let (tx, _rx) = unbounded();
        let perms_read = iron_sheets_core::plugins::Permissions {
            read: true,
            ..Default::default()
        };
        let mut b_read = Bridge {
            id: "r".into(),
            plugin_dir: dir.path().to_path_buf(),
            perms: perms_read,
            tx: tx.clone(),
            env: env.clone(),
            rate_limiter: Arc::new(Mutex::new(RateLimiter::default())),
            started_at: Instant::now(),
        };

        let es = b_read.request(HostReq::EditorState).unwrap();
        assert_eq!(es, Answer::EditorState(Box::new(snap)));

        let g = b_read.request(HostReq::WorkspaceGraph).unwrap();
        match g {
            Answer::Graph { nodes, edges } => {
                assert_eq!(nodes.len(), 2);
                assert_eq!(edges, vec![[0, 1]]);
            }
            other => panic!("unexpected graph: {other:?}"),
        }

        let tags = b_read.request(HostReq::QueryTags).unwrap();
        match tags {
            Answer::Tags(map) => {
                assert_eq!(map.get("rust").unwrap(), &vec![a_path]);
                assert_eq!(map.get("wiki").unwrap(), &vec![b_path]);
            }
            other => panic!("unexpected tags: {other:?}"),
        }

        let hits = b_read
            .request(HostReq::SearchNotes {
                query: "Beta".into(),
                limit: Some(10),
            })
            .unwrap();
        match hits {
            Answer::SearchHits(list) => assert!(!list.is_empty()),
            other => panic!("unexpected hits: {other:?}"),
        }

        let mut b_blind = Bridge {
            id: "blind".into(),
            plugin_dir: dir.path().to_path_buf(),
            perms: iron_sheets_core::plugins::Permissions::default(),
            tx,
            env,
            rate_limiter: Arc::new(Mutex::new(RateLimiter::default())),
            started_at: Instant::now(),
        };
        assert_eq!(
            b_blind.request(HostReq::EditorState),
            Err(HostError::Denied)
        );
        assert_eq!(
            b_blind.request(HostReq::WorkspaceGraph),
            Err(HostError::Denied)
        );
        assert_eq!(b_blind.request(HostReq::QueryTags), Err(HostError::Denied));
        assert_eq!(
            b_blind.request(HostReq::SearchNotes {
                query: "Beta".into(),
                limit: None,
            }),
            Err(HostError::Denied)
        );
    }

    #[test]
    fn scroll_to_set_selection_and_tick_hz_lifecycle() {
        let toml = "[permissions]\nread = true\nwrite = true\ninput = true\n[events]\nstartup = true\ninput = true\n";
        let reply = r#"{"scroll_to":{"line":12,"offset":48.5},"set_selection":[2,6],"set_tick_hz":30,"idle_threshold_ms":500}"#;
        let wasm = module("", &[(0, reply)], &reply_const(0, reply));
        let (_d, mut state) = crate::test_support::state_with(&[("a.md", "héllo wörld\nline2")]);
        crate::test_support::activate_tab(&mut state, "a.md");
        let p = state.vault_path("a.md");
        state.docs.open(&p).unwrap();
        let grant = PluginGrant {
            read: true,
            write: true,
            input: true,
            ..ON
        };
        let plugins_dir = iron_sheets_core::plugins::plugins_dir(&state.dirs);
        let mut grants = crate::plugins::worker::Grants::new();
        grants.insert("inp".into(), grant);
        put(&plugins_dir, "inp", toml, &wasm);
        state
            .modules
            .get_mut::<PluginHost>(PLUGINS)
            .unwrap()
            .configure(plugins_dir, grants);
        state.modules.go_live(&mut ModuleCx {
            waker: &state.waker,
            commands: &mut state.commands,
        });
        fn host(s: &mut crate::state::AppState) -> &mut PluginHost {
            s.modules.get_mut::<PluginHost>(PLUGINS).unwrap()
        }
        let t = Instant::now();
        while host(&mut state).active_tick_hz() == 0 {
            state.modules.frame(None);
            assert!(t.elapsed() < DEADLINE);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(host(&mut state).active_tick_hz(), 30);
        assert!(host(&mut state).wants_input());

        state.commands.clear();
        super::super::report(&mut state);
        let tab = state.tabs.active_tab().unwrap();
        assert_eq!(tab.pending_line, Some(12));
        assert_eq!(tab.editor_scroll.force, Some(48.5));
        assert_eq!(tab.pending_cursor, Some(1..6));

        let no_input_toml = "[permissions]\nread = true\n[events]\ninput = true\n";
        let tick_w = worker(
            &[("muted", no_input_toml, recorder())],
            &[("muted", PluginGrant { read: true, ..ON })],
        );
        tick_w
            .jobs
            .send(Job::InputEvent(Event::Focus { focused: true }))
            .unwrap();
        let msgs = collect(&tick_w);
        assert!(
            toasts(&msgs).is_empty(),
            "input event must not fire without input perm: {msgs:?}"
        );
    }

    #[test]
    fn draw_list_and_widget_validation() {
        let ev = cmd();
        let ok = r##"{"draw_layers":[{"id":"bg","target":"window_bg","z":-1,"space":"norm","cmds":[{"op":"rect","x":0.0,"y":0.0,"w":1.0,"h":1.0,"fill":"#10102080"},{"op":"mesh","verts":[[0.0,0.0],[1.0,0.0],[0.5,1.0]],"indices":[0,1,2]}]}],"huds":[{"id":"hud1","anchor":"top_right","offset":[-8.0,8.0],"widgets":[{"kind":"row","children":[{"kind":"label","text":"FPS"},{"kind":"sparkline","values":[1.0,2.0,3.0]}]}]}]}"##;
        let r = crate::plugins::abi::decode_reply(ok.as_bytes(), &ev).unwrap();
        assert_eq!(r.draw_layers.len(), 1);
        assert_eq!(r.huds.len(), 1);

        let bad_mesh = r#"{"draw_layers":[{"id":"m","target":"window_bg","cmds":[{"op":"mesh","verts":[[0.0,0.0],[1.0,0.0],[0.5,1.0]],"indices":[0,1,9]}]}]}"#;
        assert!(crate::plugins::abi::decode_reply(bad_mesh.as_bytes(), &ev).is_err());

        let bad_indices = r#"{"draw_layers":[{"id":"m","target":"window_bg","cmds":[{"op":"mesh","verts":[[0.0,0.0],[1.0,0.0]],"indices":[0,1]}]}]}"#;
        assert!(crate::plugins::abi::decode_reply(bad_indices.as_bytes(), &ev).is_err());

        let deep = r#"{"huds":[{"id":"h","widgets":[{"kind":"column","children":[{"kind":"row","children":[{"kind":"column","children":[{"kind":"row","children":[{"kind":"separator"}]}]}]}]}]}]}"#;
        assert!(crate::plugins::abi::decode_reply(deep.as_bytes(), &ev).is_err());
    }

    #[test]
    fn ui_surfaces_and_visual_permission_lifecycle() {
        let vis_toml = "[permissions]\nvisual = true\n[events]\nstartup = true\n[[views]]\nid = \"galaxy\"\ntitle = \"Galaxy View\"\n";
        let vis_reply = r##"{"draw_layers":[{"id":"stars","target":"window_bg","z":0,"cmds":[{"op":"circle","cx":10.0,"cy":20.0,"r":2.0,"fill":"#ffffff"}]}],"status_items":[{"id":"st","text":"Larp On","side":"right","cmd":"act"}],"toolbar_buttons":[{"id":"tb","label":"FX","location":"tab_bar","cmd":"act"}],"context_menu":[{"id":"cm","label":"Inspect","cmd":"act"}],"huds":[{"id":"h","anchor":"top_right","widgets":[{"kind":"button","id":"b","label":"Go"}]}]}"##;
        let wasm = module("", &[(0, vis_reply)], &reply_const(0, vis_reply));
        let blind_toml = "[events]\nstartup = true\n";
        let blind_wasm = module("", &[(0, vis_reply)], &reply_const(0, vis_reply));

        let t = tempfile::tempdir().unwrap();
        put(t.path(), "vis", vis_toml, &wasm);
        put(t.path(), "blind", blind_toml, &blind_wasm);

        let mut h = live_host(
            t.path(),
            &[("vis", PluginGrant { visual: true, ..ON }), ("blind", ON)],
        );
        let deadline = Instant::now() + DEADLINE;
        while h.status_items().is_empty() {
            h.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        settle(&mut h);

        assert_eq!(
            h.draw_layers_for(&crate::plugins::LayerTarget::WindowBg)
                .len(),
            1
        );
        assert_eq!(h.status_items().len(), 1);
        assert_eq!(
            h.toolbar_buttons(crate::plugins::ToolbarLocation::TabBar)
                .len(),
            1
        );
        assert_eq!(h.context_menu_items().len(), 1);
        assert_eq!(h.huds().len(), 1);
        assert!(h.commands().iter().any(|c| &*c.id == "vis/@view/galaxy"));
        assert_eq!(
            h.pane_title("vis", "galaxy").as_deref(),
            Some("Galaxy View")
        );

        h.retry("vis");
        assert!(
            h.draw_layers_for(&crate::plugins::LayerTarget::WindowBg)
                .is_empty()
        );
        assert!(h.status_items().is_empty());
        assert!(h.huds().is_empty());
    }

    #[test]
    fn gpu_shader_buffer_pass_lifecycle_and_permissions() {
        let vis_toml = "[permissions]\nvisual = true\n[events]\nstartup = true\n";
        let buf_b64 = crate::plugins::abi::b64_encode(&[0u8; 24]);
        let vis_reply = format!(
            r##"{{"shaders":[{{"op":"register_shader","id":"s1","frag":"out vec4 o; void main() {{ o = vec4(1.0); }}"}},{{"op":"upload_buffer","id":"vb","kind":"vertex","data_b64":"{buf_b64}","layout":{{"stride":12,"attrs":[{{"location":0,"kind":"vec3","offset":0}}]}}}},{{"op":"set_pass","id":"p1","target":"window_bg","z":-5,"shader":"s1","blend":"additive","uniforms":{{"u_val":{{"t":"float","v":0.75}}}},"draw":{{"kind":"arrays","vertex_buf":"vb","mode":"triangles","first":0,"count":2,"instances":1}},"capture_screen":false,"feedback":true,"animated":true,"fps":45,"enabled":true}}]}}"##
        );
        let wasm = module("", &[(0, &vis_reply)], &reply_const(0, &vis_reply));
        let blind_toml = "[events]\nstartup = true\n";
        let blind_wasm = module("", &[(0, &vis_reply)], &reply_const(0, &vis_reply));

        let t = tempfile::tempdir().unwrap();
        put(t.path(), "vis", vis_toml, &wasm);
        put(t.path(), "blind", blind_toml, &blind_wasm);

        let mut h = live_host(
            t.path(),
            &[("vis", PluginGrant { visual: true, ..ON }), ("blind", ON)],
        );
        let deadline = Instant::now() + DEADLINE;
        while h.any_animated_fps() == 0 {
            h.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(h.any_animated_fps(), 45);
        assert!(h.shaders_gen() > 0);
        assert!(h.gpu_shader("vis", "s1").is_some());
        assert!(h.gpu_buffer("vis", "vb").is_some());
        assert_eq!(
            h.gpu_passes_for(&crate::plugins::LayerTarget::WindowBg)
                .len(),
            1
        );
        assert!(h.gpu_shader("blind", "s1").is_none());

        let rec_toml = "[permissions]\nvisual = true\n[events]\nstartup = true\n";
        let w = worker(
            &[("rec", rec_toml, recorder())],
            &[("rec", PluginGrant { visual: true, ..ON })],
        );
        w.jobs
            .send(Job::ShaderError {
                plugin: "rec".into(),
                shader: "s1".into(),
                error: "syntax error".into(),
            })
            .unwrap();
        let msgs = collect(&w);
        assert!(
            toasts(&msgs).iter().any(|(p, t)| p == "rec"
                && t.contains("shader_error")
                && t.contains("syntax error")),
            "{msgs:?}"
        );
    }

    #[test]
    fn reload_clears_stale_gpu_passes_and_shaders() {
        let toml = "[permissions]\nvisual = true\n[events]\nstartup = true\n";
        let r1 = r#"{"shaders":[{"op":"register_shader","id":"s1","frag":"out vec4 o; void main() { o = vec4(1.0); }"},{"op":"set_pass","id":"p1","target":"window_bg","z":0,"shader":"s1","blend":"alpha","enabled":true}]}"#;
        let r2 = r#"{"shaders":[{"op":"register_shader","id":"s2","frag":"out vec4 o; void main() { o = vec4(0.5); }"},{"op":"set_pass","id":"p2","target":"window_bg","z":0,"shader":"s2","blend":"alpha","enabled":true}]}"#;
        let wasm1 = module("", &[(0, r1)], &reply_const(0, r1));
        let wasm2 = module("", &[(0, r2)], &reply_const(0, r2));

        let t = tempfile::tempdir().unwrap();
        put(t.path(), "vis", toml, &wasm1);
        let mut h = live_host(t.path(), &[("vis", PluginGrant { visual: true, ..ON })]);
        let deadline = Instant::now() + DEADLINE;
        while h.gpu_shader("vis", "s1").is_none() {
            h.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            h.gpu_passes_for(&crate::plugins::LayerTarget::WindowBg)
                .len(),
            1
        );

        put(t.path(), "vis", toml, &wasm2);
        h.reload();
        let deadline = Instant::now() + DEADLINE;
        while h.gpu_shader("vis", "s2").is_none() {
            h.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            h.gpu_shader("vis", "s1").is_none(),
            "stale shader must be cleared on @reload"
        );
        let passes = h.gpu_passes_for(&crate::plugins::LayerTarget::WindowBg);
        assert_eq!(passes.len(), 1);
        assert_eq!(passes[0].1.id, "p2");
    }

    #[test]
    fn failure_clears_plugin_settings_and_disables_commands() {
        let toml = "[events]\nstartup = true\n[[commands]]\nid = \"ok\"\ntitle = \"Ok\"\n";
        let set_reply =
            r#"{"settings":[{"group":"G","label":"Ok","cmd":"ok","kind":"button","text":"Go"}]}"#;
        let extra = "(global $calls (mut i32) (i32.const 0))";
        let body = format!(
            "(if (i32.eqz (global.get $calls)) (then (global.set $calls (i32.const 1)) (call $reply (i32.const 0) (i32.const {})) (return (i32.const 0)))) (i32.const 1)",
            set_reply.len()
        );
        let wasm = module(extra, &[(0, set_reply)], &body);

        let t = tempfile::tempdir().unwrap();
        put(t.path(), "f", toml, &wasm);
        let mut h = live_host(t.path(), &[("f", ON)]);
        let deadline = Instant::now() + DEADLINE;
        while h.plugins().unwrap()[0].settings.is_empty() {
            h.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(h.command("f", "ok", String::new(), None));
        let deadline = Instant::now() + DEADLINE;
        while h.plugins().unwrap()[0].failed.is_none() {
            h.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        let p = &h.plugins().unwrap()[0];
        assert!(p.settings.is_empty(), "settings must clear on Msg::Failed");
        assert!(!h.command("f", "ok", String::new(), None));
    }

    #[test]
    fn preview_underlay_parses() {
        assert_eq!(
            crate::plugins::LayerTarget::parse("preview_underlay"),
            Ok(crate::plugins::LayerTarget::PreviewUnderlay)
        );
    }

    #[test]
    fn panel_camera_3d_deserializes_and_camera_events_coalesce() {
        let p: crate::plugins::abi::Panel = serde_json::from_str(
            r#"{"title":"Galaxy","canvas":"galaxy","camera_3d":{"reset_seq":3}}"#,
        )
        .unwrap();
        let cam = p.camera_3d.expect("camera_3d");
        assert_eq!(cam.reset_seq, 3);
        assert!((cam.distance - 6.2).abs() < 1e-4);
        assert!((cam.fov_deg - 48.0).abs() < 1e-4);

        let toml =
            "[permissions]\nvisual = true\ninput = true\n[events]\nstartup = true\ninput = true\n";
        let grant = PluginGrant {
            visual: true,
            input: true,
            ..ON
        };
        let cam = |pane: &str, yaw: f32| {
            Job::InputEvent(Event::Camera {
                pane: pane.into(),
                yaw,
                pitch: 0.2,
                distance: 5.0,
                target: [0.0, 0.0, 0.0],
                aspect: 1.5,
            })
        };
        let pointer = |x: f32| {
            Job::InputEvent(Event::Pointer {
                kind: "move".into(),
                pos: [x, 0.0],
                delta: [0.0, 0.0],
                button: None,
                pane: None,
                norm: None,
            })
        };
        let queued = vec![
            cam("galaxy", 1.0),
            cam("galaxy", 2.0),
            pointer(11.0),
            pointer(12.0),
            cam("galaxy", 3.0),
            cam("other", 4.0),
        ];
        let w = worker_with(&[("gal", toml, recorder())], &[("gal", grant)], queued);
        let got: Vec<String> = toasts(&collect(&w))
            .into_iter()
            .filter_map(|(_, m)| {
                [
                    "'yaw':1.0",
                    "'yaw':2.0",
                    "'yaw':3.0",
                    "'yaw':4.0",
                    "[11.0",
                    "[12.0",
                ]
                .into_iter()
                .find(|k| m.contains(k))
                .map(str::to_string)
            })
            .collect();
        assert_eq!(
            got,
            ["'yaw':2.0", "[11.0", "[12.0", "'yaw':3.0", "'yaw':4.0"]
        );
    }

    #[test]
    fn only_enabled_feedback_passes_keep_their_buffers() {
        use crate::plugins::gpu::{BlendMode, DrawCall, LoadedPass};
        let pass = LoadedPass {
            id: "own".into(),
            target: crate::plugins::LayerTarget::WindowBg,
            z: 0,
            shader: "s".into(),
            blend: BlendMode::Alpha,
            depth_test: false,
            uniforms: Default::default(),
            textures: Vec::new(),
            draw: DrawCall::Fullscreen,
            capture_screen: false,
            feedback: true,
            output_target: None,
            resolution_scale: 1.0,
            animated: false,
            fps: 60,
            enabled: true,
        };
        let mut named = pass.clone();
        named.id = "writer".into();
        named.output_target = Some("trail".into());
        let mut off = pass.clone();
        off.id = "off".into();
        off.enabled = false;
        let mut off_named = named.clone();
        off_named.id = "off_writer".into();
        off_named.output_target = Some("gone".into());
        off_named.enabled = false;
        let mut h = PluginHost::default();
        h.gpu_passes
            .extend([pass, named, off, off_named].map(|p| ("p".to_string(), p)));
        assert_eq!(
            h.gpu_live_feedback_keys(),
            [("p", "own"), ("p", "trail")].map(|(p, k)| (p.to_string(), k.to_string()))
        );
    }
}
