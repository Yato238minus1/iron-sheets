use crate::run_folder::RUN_PREFIX;
use std::path::PathBuf;

const DELETES: &str = "run_folder_tests::what_tests_delete_goes_to_the_folder_of_their_run";

#[test]
fn what_tests_delete_goes_to_the_folder_of_their_run() {
    let run = std::env::temp_dir();
    let name = run.file_name().expect("name").to_string_lossy();
    assert!(name.starts_with(RUN_PREFIX), "{name}");
    let home = PathBuf::from(std::env::var_os("XDG_DATA_HOME").expect("set"));
    assert!(home.starts_with(&run));
    let note = run.join("to the trash.md");
    std::fs::write(&note, "x").expect("write");
    iron_sheets_core::ops::trash(&note).expect("trash");
    assert!(home.join("Trash/files/to the trash.md").exists());
}

#[test]
fn a_run_leaves_nothing_behind() {
    let temp = tempfile::tempdir().expect("tempdir");
    let done = std::process::Command::new(std::env::current_exe().expect("exe"))
        .args(["--exact", DELETES])
        .env("TMPDIR", temp.path())
        .output()
        .expect("run");
    let said = String::from_utf8_lossy(&done.stdout);
    assert!(done.status.success() && said.contains("1 passed"), "{said}");
    let left: Vec<_> = std::fs::read_dir(temp.path()).expect("list").collect();
    assert!(left.is_empty(), "{left:?}");
}
