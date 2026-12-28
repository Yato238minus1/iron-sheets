#![cfg(all(target_os = "linux", target_env = "gnu"))]

use iron_sheets_typst::{Engine, EngineConfig};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn rss_mb() -> usize {
    let s = std::fs::read_to_string("/proc/self/status").expect("status");
    let line = s.lines().find(|l| l.starts_with("VmRSS")).expect("VmRSS");
    let kb = line.split_whitespace().nth(1).expect("a number");
    kb.parse::<usize>().expect("a number") / 1024
}

fn wait(cond: impl Fn() -> bool) {
    let start = Instant::now();
    while !cond() {
        assert!(start.elapsed() < Duration::from_secs(60), "timed out");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn closing_the_last_document_gives_its_memory_back_to_the_system() {
    let engine = Engine::new(EngineConfig {
        system_fonts: false,
        notify: Arc::new(|| {}),
    });
    let text = "#for i in range(600) [ #lorem(300) #i #pagebreak() ]";
    engine.set_document(1, None, None, text.into(), 1);
    wait(|| engine.document(1).is_some());
    let open = rss_mb();
    engine.close_document(1);
    wait(|| engine.cache_clears() == 1);
    let closed = rss_mb();
    assert!(closed * 2 < open, "{open} -> {closed} MB");
}
