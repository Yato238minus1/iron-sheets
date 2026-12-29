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
        }
        #[cfg(windows)]
        iron_sheets_core::ops::trash_stand_in::use_folder_instead_of_the_recycle_bin(
            run.join("trash"),
        )
        .expect("trash folder");
        #[cfg(any(target_os = "linux", windows))]
        // SAFETY: `after_main` is a plain function that stays valid until the process ends.
        unsafe {
            atexit(after_main);
        }
        lock
    });
    std::sync::LazyLock::force(&HELD);
}

#[cfg(any(target_os = "linux", windows))]
unsafe extern "C" {
    fn atexit(f: extern "C" fn()) -> std::ffi::c_int;
}

#[cfg(any(target_os = "linux", windows))]
extern "C" fn before_main() {
    one_temp_dir_for_this_run();
}

#[cfg(any(target_os = "linux", windows))]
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

#[cfg(any(target_os = "linux", windows))]
#[used]
// SAFETY: the loader calls each entry of this section once, before `main`; the type is the one it expects.
#[cfg_attr(target_os = "linux", unsafe(link_section = ".init_array"))]
#[cfg_attr(windows, unsafe(link_section = ".CRT$XCU"))]
static BEFORE_MAIN: extern "C" fn() = before_main;
