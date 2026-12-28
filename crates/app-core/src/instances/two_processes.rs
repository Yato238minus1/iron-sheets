use super::two_states::{app, type_note};
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

const HOME: &str = "IRON_SHEETS_TEST_HOME";

#[test]
#[ignore = "the second process of the test below"]
fn second_process() {
    let Some(home) = std::env::var_os(HOME) else {
        return;
    };
    let mut st = app(home.as_ref(), "w");
    let p = type_note(&mut st, "typed before the crash");
    st.flush_session();
    println!("\nnote {}", p.display());
    std::thread::sleep(std::time::Duration::from_secs(60));
}

#[test]
fn a_killed_process_leaves_its_note_and_session_and_no_lock() {
    let t = tempfile::tempdir().unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "instances::two_processes::second_process"])
        .args(["--ignored", "--nocapture"])
        .env(HOME, t.path())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let note = BufReader::new(child.stdout.take().unwrap())
        .lines()
        .map_while(Result::ok)
        .find_map(|l| l.strip_prefix("note ").map(std::path::PathBuf::from));
    let while_running = {
        let mut st = app(t.path(), "w");
        let mine = type_note(&mut st, "in this process");
        (st.instance.session_elsewhere, mine)
    };
    child.kill().unwrap();
    child.wait().unwrap();
    let note = note.expect("the other process is ready");
    assert!(while_running.0, "its session lock is seen");
    assert_ne!(while_running.1, note, "its note number is not used twice");
    let st = app(t.path(), "w");
    assert!(!st.instance.session_elsewhere, "the lock went with it");
    assert!(st.instance.skipped.is_empty() && st.tabs.is_open(&note));
    assert_eq!(
        std::fs::read_to_string(&note).unwrap(),
        "typed before the crash"
    );
}
