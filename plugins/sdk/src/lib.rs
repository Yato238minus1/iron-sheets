#[cfg(target_arch = "wasm32")]
mod abi {
    #[link(wasm_import_module = "iron")]
    unsafe extern "C" {
        fn args(ptr: *mut u8);
        fn reply(ptr: *const u8, len: usize);
        fn host(ptr: *const u8, len: usize) -> i32;
    }

    pub fn read_args(buf: &mut [u8]) {
        // SAFETY: the host writes exactly `buf.len()` bytes into `buf`.
        unsafe { args(buf.as_mut_ptr()) };
    }

    pub fn write_reply(out: &[u8]) {
        // SAFETY: the host copies `out.len()` bytes from `out` before `iron_call` returns.
        unsafe { reply(out.as_ptr(), out.len()) };
    }

    pub fn host_req(req: &[u8]) -> i32 {
        // SAFETY: the host reads `req.len()` bytes from `req` and keeps no pointer.
        unsafe { host(req.as_ptr(), req.len()) }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod abi {
    fn args(_ptr: *mut u8) {}
    fn reply(_ptr: *const u8, _len: usize) {}
    fn host(_ptr: *const u8, _len: usize) -> i32 {
        -3
    }

    pub fn read_args(buf: &mut [u8]) {
        args(buf.as_mut_ptr());
    }

    pub fn write_reply(out: &[u8]) {
        reply(out.as_ptr(), out.len());
    }

    pub fn host_req(req: &[u8]) -> i32 {
        host(req.as_ptr(), req.len())
    }
}

fn fetch(len: usize) -> String {
    let mut buf = vec![0u8; len];
    abi::read_args(&mut buf);
    String::from_utf8(buf).unwrap_or_default()
}

pub fn request(req: &str) -> Option<String> {
    let n = abi::host_req(req.as_bytes());
    usize::try_from(n).ok().map(fetch)
}

pub const API_MINOR: u32 = 2;

pub const SURFACES: [&str; 3] = ["source", "live", "preview"];

pub fn surface(ev: &str) -> Option<&'static str> {
    let at = ev.find("\"surface\":\"")? + 11;
    SURFACES
        .into_iter()
        .find(|s| ev[at..].starts_with(&format!("{s}\"")))
}

pub fn deco_span(
    range: [usize; 2],
    style: &str,
    tooltip: Option<&str>,
    surfaces: &[&str],
) -> String {
    let mut out = format!(
        r#"{{"range":[{},{}],"style":{}"#,
        range[0],
        range[1],
        json_escape(style)
    );
    if let Some(t) = tooltip {
        out.push_str(&format!(r#","tooltip":{}"#, json_escape(t)));
    }
    if !surfaces.is_empty() {
        let list: Vec<String> = surfaces.iter().map(|s| json_escape(s)).collect();
        out.push_str(&format!(r#","surfaces":[{}]"#, list.join(",")));
    }
    out.push('}');
    out
}

pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn log(text: &str) {
    let req = format!(r#"{{"type":"log","text":{}}}"#, json_escape(text));
    let _ = request(&req);
}

pub fn load_state() -> Option<String> {
    request(r#"{"type":"load_state"}"#)
}

pub fn save_state(data: &str) -> bool {
    let req = format!(r#"{{"type":"save_state","data":{}}}"#, json_escape(data));
    request(&req).is_some()
}

pub fn kv_get(key: &str) -> Option<String> {
    let req = format!(r#"{{"type":"kv_get","key":{}}}"#, json_escape(key));
    request(&req)
}

pub fn kv_set(key: &str, json_value: &str) -> bool {
    let req = format!(
        r#"{{"type":"kv_set","key":{},"value":{json_value}}}"#,
        json_escape(key)
    );
    request(&req).is_some()
}

pub fn kv_list() -> Option<String> {
    request(r#"{"type":"kv_list"}"#)
}

pub fn read_asset(path: &str) -> Option<String> {
    let req = format!(r#"{{"type":"read_asset","path":{}}}"#, json_escape(path));
    request(&req)
}

pub fn read_asset_base64(path: &str) -> Option<String> {
    let req = format!(
        r#"{{"type":"read_asset_base64","path":{}}}"#,
        json_escape(path)
    );
    request(&req)
}

pub fn get_theme() -> Option<String> {
    request(r#"{"type":"get_theme"}"#)
}

pub fn clock() -> Option<String> {
    request(r#"{"type":"clock"}"#)
}

pub fn app_info() -> Option<String> {
    request(r#"{"type":"app_info"}"#)
}

pub fn editor_state() -> Option<String> {
    request(r#"{"type":"editor_state"}"#)
}

pub fn workspace_graph() -> Option<String> {
    request(r#"{"type":"workspace_graph"}"#)
}

pub fn query_tags() -> Option<String> {
    request(r#"{"type":"query_tags"}"#)
}

pub fn search_notes(query: &str, limit: usize) -> Option<String> {
    let req = format!(
        r#"{{"type":"search_notes","query":{},"limit":{limit}}}"#,
        json_escape(query)
    );
    request(&req)
}

pub fn run_call(len: usize, handler: fn(&str) -> String) -> i32 {
    let out = handler(&fetch(len));
    abi::write_reply(out.as_bytes());
    0
}

#[macro_export]
macro_rules! export {
    ($handler:path, $manifest_path:expr) => {
        #[cfg(target_arch = "wasm32")]
        #[allow(unsafe_code)]
        #[unsafe(link_section = "iron-sheets.manifest")]
        #[used]
        static MANIFEST: [u8; include_bytes!($manifest_path).len()] =
            *include_bytes!($manifest_path);

        #[allow(unsafe_code)]
        #[unsafe(no_mangle)]
        pub extern "C" fn iron_call(len: usize) -> i32 {
            $crate::run_call(len, $handler)
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_stubs_are_safe_no_ops() {
        assert_eq!(request(r#"{"type":"list_notes"}"#), None);
        assert_eq!(load_state(), None);
        assert!(!save_state("{}"));
        assert_eq!(kv_get("k"), None);
        assert!(!kv_set("k", "1"));
        assert_eq!(kv_list(), None);
        assert_eq!(read_asset("a.txt"), None);
        assert_eq!(read_asset_base64("a.bin"), None);
        assert_eq!(get_theme(), None);
        assert_eq!(clock(), None);
        assert_eq!(app_info(), None);
        assert_eq!(editor_state(), None);
        assert_eq!(workspace_graph(), None);
        assert_eq!(query_tags(), None);
        assert_eq!(search_notes("todo", 10), None);
        log("ok");
        assert_eq!(run_call(4, |ev| format!("{{\"len\":{}}}", ev.len())), 0);
    }

    #[test]
    fn surface_and_deco_span_helpers() {
        assert_eq!(
            surface(r#"{"type":"context_menu","item":"x","surface":"preview"}"#),
            Some("preview")
        );
        assert_eq!(surface(r#"{"surface":"print"}"#), None);
        assert_eq!(surface(r#"{"type":"start"}"#), None);
        assert_eq!(
            deco_span([1, 4], "highlight", None, &[]),
            r#"{"range":[1,4],"style":"highlight"}"#
        );
        assert_eq!(
            deco_span([0, 2], "underline", Some("a \"tip\""), &["preview"]),
            r#"{"range":[0,2],"style":"underline","tooltip":"a \"tip\"","surfaces":["preview"]}"#
        );
    }

    #[test]
    fn json_escape_handles_controls_and_quotes() {
        assert_eq!(json_escape(r#"a"b\c"#), r#""a\"b\\c""#);
        assert_eq!(json_escape("line1\n\t\x08"), r#""line1\n\t\u0008""#);
    }
}
