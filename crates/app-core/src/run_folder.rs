pub const RUN_PREFIX: &str = ".ist-";

pub fn one_temp_dir_for_this_run() {
    static HELD: std::sync::LazyLock<std::fs::File> = std::sync::LazyLock::new(|| {
        let run = tempfile::Builder::new()
            .prefix(RUN_PREFIX)
            .tempdir_in(std::env::temp_dir())
            .expect("run folder")
            .keep();
        let lock = std::fs::File::create(run.join("lock")).expect("lock file");
        lock.try_lock().expect("a new file is free");
        tempfile::env::override_temp_dir(&run).expect("set once");
        #[cfg(target_os = "linux")]
        // SAFETY: runs from `BEFORE_MAIN`, while the process has only its first thread.
        unsafe {
            std::env::set_var("XDG_DATA_HOME", run.join("data"));
            std::env::set_var("TMPDIR", &run);
            atexit(after_main);
        }
        lock
    });
    std::sync::LazyLock::force(&HELD);
}

#[cfg(target_os = "linux")]
unsafe extern "C" {
    fn atexit(f: extern "C" fn()) -> std::ffi::c_int;
}

#[cfg(target_os = "linux")]
extern "C" fn before_main() {
    one_temp_dir_for_this_run();
}

#[cfg(target_os = "linux")]
extern "C" fn after_main() {
    let run = tempfile::env::temp_dir();
    for _ in 0..50 {
        let _ = std::fs::remove_dir_all(&run);
        if !run.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[cfg(target_os = "linux")]
#[used]
// SAFETY: the loader calls each entry of this section once, before `main`; the type is the one it expects.
#[unsafe(link_section = ".init_array")]
static BEFORE_MAIN: extern "C" fn() = before_main;
