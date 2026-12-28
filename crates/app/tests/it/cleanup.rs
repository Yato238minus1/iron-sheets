#![cfg(unix)]
use crate::common::{RUN_PREFIX, remove_finished_runs};
use std::fs::{File, create_dir_all, write};
use std::path::{Path, PathBuf};

fn run(temp: &Path, name: &str, old: bool) -> (PathBuf, File) {
    let dir = temp.join(format!("{RUN_PREFIX}{name}"));
    create_dir_all(dir.join("notes")).expect("mkdir");
    write(dir.join("notes/a.md"), "a").expect("write");
    let lock = File::create(dir.join("lock")).expect("lock");
    if old {
        let hour = std::time::Duration::from_secs(3600);
        let then = std::time::SystemTime::now().checked_sub(hour);
        let d = File::open(&dir).expect("open");
        d.set_modified(then.expect("time")).expect("set time");
    }
    (dir, lock)
}

#[test]
fn only_finished_runs_are_removed_and_no_symlink_is_followed() {
    let t = tempfile::tempdir().expect("tempdir");
    let temp = t.path().join("temp");
    let (done, _) = run(&temp, "done", true);
    let (busy, held) = run(&temp, "busy", true);
    held.try_lock().expect("free");
    let (new, _) = run(&temp, "new", false);
    let foreign = temp.join("other");
    create_dir_all(&foreign).expect("mkdir");
    let (elsewhere, _) = run(t.path(), "elsewhere", true);
    let link = temp.join(format!("{RUN_PREFIX}link"));
    std::os::unix::fs::symlink(&elsewhere, link).expect("link");

    remove_finished_runs(&temp);
    assert!(!done.exists());
    for p in [&busy, &new, &elsewhere] {
        assert!(p.join("notes/a.md").exists(), "{}", p.display());
    }
    assert!(foreign.exists());
}

#[cfg(target_os = "linux")]
#[test]
fn what_tests_delete_goes_to_the_folder_of_their_run() {
    let run = tempfile::env::temp_dir();
    let name = run.file_name().expect("name").to_string_lossy();
    assert!(name.starts_with(RUN_PREFIX), "{name}");
    let home = PathBuf::from(std::env::var_os("XDG_DATA_HOME").expect("set"));
    assert!(home.starts_with(&run));
    let note = run.join("to the trash.md");
    write(&note, "x").expect("write");
    iron_sheets_core::ops::trash(&note).expect("trash");
    assert!(home.join("Trash/files/to the trash.md").exists());
}
