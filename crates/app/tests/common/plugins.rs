use iron_sheets_core::config::{AppConfig, PluginGrant};
use iron_sheets_core::paths::AppDirs;

const PRELUDE: &str = r#"
  (import "iron" "args" (func $args (param i32)))
  (import "iron" "reply" (func $reply (param i32 i32)))
  (memory (export "memory") 48)
"#;

fn wat_str(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn module(extra: &str, data: &[(u32, &str)], body: &str) -> Vec<u8> {
    let data: String = data
        .iter()
        .map(|(at, s)| format!("(data (i32.const {at}) \"{}\")\n", wat_str(s)))
        .collect();
    wat::parse_str(format!(
        "(module {PRELUDE} {extra} {data} (func (export \"iron_call\") (param $len i32) (result i32) {body}))"
    ))
    .expect("fixture compiles")
}

pub fn install(dirs: &AppDirs, id: &str, manifest: &str, wasm: &[u8]) {
    let d = iron_sheets_core::plugins::plugins_dir(dirs).join(id);
    std::fs::create_dir_all(&d).expect("plugin dir");
    std::fs::write(
        d.join("plugin.toml"),
        format!("id = \"{id}\"\nname = \"{id}\"\napi = 1\n{manifest}"),
    )
    .expect("manifest");
    std::fs::write(d.join("plugin.wasm"), wasm).expect("wasm");
}

pub fn grant(config: &mut AppConfig, id: &str, read: bool, write: bool) {
    grant_with_visual(config, id, read, write, false);
}

pub fn grant_with_visual(
    config: &mut AppConfig,
    id: &str,
    read: bool,
    write: bool,
    visual: bool,
) {
    config.plugins.insert(
        id.to_string(),
        PluginGrant {
            enabled: true,
            read,
            write,
            visual,
        },
    );
}

pub const DECORATE: &str = "[permissions]\nread = true\n[events]\ndecorate = true\n";

const D_OPEN: &str = r#"{"decorations":["#;
const D_KEY: &str = r#"{"key":"#;
const D_SPAN: &str = r#","decos":[{"range":[0,4],"style":"squiggle"},{"range":[4,8],"style":"underline"},{"range":[8,12],"style":"highlight"}]}"#;
const D_CLOSE: &str = "]}";
const D_PAT: &str = r#""key":"#;

pub fn decorate() -> Vec<u8> {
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
        span = put(2097500, D_SPAN),
        close = put(2097310, D_CLOSE),
    );
    module(
        extra,
        &[
            (2097152, D_OPEN),
            (2097200, D_KEY),
            (2097500, D_SPAN),
            (2097300, ","),
            (2097310, D_CLOSE),
            (2097400, D_PAT),
        ],
        &body,
    )
}

pub fn on_command(reply: &str) -> Vec<u8> {
    by_event(reply, "{}")
}

pub fn by_event(on_command: &str, other: &str) -> Vec<u8> {
    let body = format!(
        r#"(call $args (i32.const 65536))
    (if (i32.eq (i32.load8_u (i32.const 65545)) (i32.const 99))
      (then (call $reply (i32.const 0) (i32.const {})))
      (else (call $reply (i32.const 1048576) (i32.const {}))))
    (i32.const 0)"#,
        on_command.len(),
        other.len()
    );
    module("", &[(0, on_command), (1048576, other)], &body)
}
