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
        assert_eq!(run_call(4, |ev| format!("{{\"len\":{}}}", ev.len())), 0);
    }
}
