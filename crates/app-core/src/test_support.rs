use crate::platform::Waker;
use crate::state::{AppOptions, AppState};
use iron_sheets_core::config::ViewMode;
use iron_sheets_core::paths::AppDirs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

pub struct NoopWaker;

impl Waker for NoopWaker {
    fn wake(&self) {}
}

pub fn state_with(files: &[(&str, &str)]) -> (tempfile::TempDir, AppState) {
    state_with_roots(&["vault"], files)
}

pub fn state_with_roots(roots: &[&str], files: &[(&str, &str)]) -> (tempfile::TempDir, AppState) {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = if roots.len() == 1 {
        dir.path().join(roots[0])
    } else {
        dir.path().to_path_buf()
    };
    for (rel, text) in files {
        let p = base.join(rel);
        std::fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
        std::fs::write(p, text).expect("write note");
    }
    let mut opts = AppOptions::new(AppDirs::at(&dir.path().join("home")));
    opts.paths = roots.iter().map(|r| dir.path().join(r)).collect();
    for r in &opts.paths {
        std::fs::create_dir_all(r).expect("mkdir root");
    }
    opts.workspace = Some("test".into());
    let mut state = AppState::new(Arc::new(NoopWaker), opts, ());
    state.tabs.tabs.clear();
    state.tabs.active = None;
    assert!(
        state.indexer.wait_idle(Duration::from_secs(20)),
        "index settled"
    );
    (dir, state)
}

impl<U> crate::state::AppState<U> {
    pub fn vault_path(&self, rel: &str) -> PathBuf {
        self.workspace.roots[0].join(rel)
    }
}

pub fn activate_tab(state: &mut AppState, rel: &str) {
    let p = state.vault_path(rel);
    let i = state.tabs.push_tab(p, ViewMode::Source, true);
    state.tabs.active = Some(i);
}

pub fn state_with_many(n: usize) -> (tempfile::TempDir, AppState) {
    let files: Vec<(String, String)> = (0..n)
        .map(|i| {
            (
                format!("f{:03}/Note Ünï {i:05}.md", i % 500),
                format!("# N{i}\n"),
            )
        })
        .collect();
    let refs: Vec<(&str, &str)> = files
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    state_with(&refs)
}
