use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::{Duration, Instant};

use iron_sheets_typst::{
    DocSnapshot, Engine, EngineConfig, ExportError, ExportFormat, IdeAnswer, IdeAsk, IdeReply,
    IdeRequest, MathRequest, MathState, PageState, SourceTarget, TypTok, WriteFile, highlight,
    symbols,
};

pub(crate) struct Harness {
    pub(crate) engine: Engine,
    count: Arc<(Mutex<u64>, Condvar)>,
    notified: Arc<AtomicUsize>,
}

pub(crate) fn harness(system_fonts: bool) -> Harness {
    let count = Arc::new((Mutex::new(0u64), Condvar::new()));
    let notified = Arc::new(AtomicUsize::new(0));
    let (c, n) = (count.clone(), notified.clone());
    let engine = Engine::new(EngineConfig {
        system_fonts,
        notify: Arc::new(move || {
            n.fetch_add(1, Ordering::SeqCst);
            *c.0.lock().unwrap() += 1;
            c.1.notify_all();
        }),
    });
    Harness {
        engine,
        count,
        notified,
    }
}

impl Harness {
    fn wait<T>(&self, mut f: impl FnMut() -> Option<T>) -> T {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            if let Some(v) = f() {
                return v;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for the engine"
            );
            let guard = self.count.0.lock().unwrap();
            let seen = *guard;
            let _ = self
                .count
                .1
                .wait_timeout_while(guard, Duration::from_millis(200), |c| *c == seen)
                .unwrap();
        }
    }

    fn math(&self, source: &str, display: bool) -> MathState {
        self.wait(|| {
            match self.engine.math(&MathRequest {
                source,
                display,
                font_size_pt: 14.0,
                color: [0, 0, 0, 255],
                pixels_per_pt: 2.0,
                latex: false,
            }) {
                MathState::Pending => None,
                s => Some(s),
            }
        })
    }

    pub(crate) fn doc(&self, id: u64, version: u64) -> Arc<DocSnapshot> {
        self.wait(|| self.engine.document(id).filter(|s| s.version >= version))
    }
}

pub(crate) struct TmpDir(PathBuf);

impl std::ops::Deref for TmpDir {
    type Target = PathBuf;

    fn deref(&self) -> &PathBuf {
        &self.0
    }
}

impl Drop for TmpDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn tmp_dir(name: &str) -> TmpDir {
    let dir = std::env::temp_dir().join(format!(
        "iron-sheets-typst-test-{}-{name}",
        std::process::id()
    ));
    std::fs::create_dir(&dir).unwrap();
    TmpDir(dir)
}

#[test]
fn engine_is_send_sync() {
    fn check<T: Send + Sync>() {}
    check::<Engine>();
    check::<Arc<Engine>>();
}

#[test]
fn engine_new_does_not_start_anything() {
    let h = harness(true);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(h.notified.load(Ordering::SeqCst), 0);
}

#[test]
fn math_valid_is_ready() {
    let h = harness(false);
    let MathState::Ready(img) = h.math("x_i^2", false) else {
        panic!("expected Ready")
    };
    assert!(img.width > 0 && img.height > 0);
    assert_eq!(img.rgba.len(), (img.width * img.height * 4) as usize);
    assert!(
        img.rgba.chunks(4).any(|p| p[3] != 0),
        "image must contain ink"
    );
    assert!(
        img.rgba.chunks(4).any(|p| p[3] == 0),
        "background must be transparent"
    );
    assert!((img.size_pt[0] * 2.0 - img.width as f32).abs() <= 1.0);
    assert!((img.size_pt[1] * 2.0 - img.height as f32).abs() <= 1.0);
}

#[test]
fn math_with_blank_lines_renders() {
    let h = harness(false);
    assert!(matches!(h.math("A + B\n\n= C", true), MathState::Ready(_)));
}

#[test]
fn math_baseline_is_inside_image_and_below_the_top() {
    let h = harness(false);
    for (src, display) in [
        ("x_i^2", false),
        ("sum_(k=0)^n k", false),
        ("sum_(k=0)^n k", true),
        ("a", false),
    ] {
        let MathState::Ready(img) = h.math(src, display) else {
            panic!("{src}: expected Ready")
        };
        assert!(img.baseline_pt > 0.0, "{src}: baseline {}", img.baseline_pt);
        assert!(
            img.baseline_pt <= img.size_pt[1] + 0.01,
            "{src}: baseline {} height {}",
            img.baseline_pt,
            img.size_pt[1]
        );
    }
    let MathState::Ready(img) = h.math("x_i", false) else {
        panic!()
    };
    assert!(img.baseline_pt < img.size_pt[1] - 1.0);
}

#[test]
fn math_color_is_applied() {
    let h = harness(false);
    let state = h.wait(|| {
        match h.engine.math(&MathRequest {
            source: "x",
            display: false,
            font_size_pt: 20.0,
            color: [255, 0, 0, 255],
            pixels_per_pt: 2.0,
            latex: false,
        }) {
            MathState::Pending => None,
            s => Some(s),
        }
    });
    let MathState::Ready(img) = state else {
        panic!()
    };
    let opaque = img
        .rgba
        .chunks(4)
        .filter(|p| p[3] == 255)
        .collect::<Vec<_>>();
    assert!(!opaque.is_empty());
    assert!(opaque.iter().all(|p| p[0] == 255 && p[1] == 0 && p[2] == 0));
}

#[test]
fn check_equations_flags_only_the_failing_ones() {
    let h = harness(false);
    let eqs = [
        "$a + b$",
        "$foo$",
        "$ x^2 $",
        "$#`$",
        "$#h(1em) sum_i$",
        "$#nope(1)$",
    ];
    assert_eq!(
        h.engine.check_equations(&eqs),
        vec![true, false, true, false, true, false]
    );
    assert!(h.engine.check_equations(&[]).is_empty());
    assert_eq!(
        h.engine.check_equations(&["$\"x$", "$y\"$"]),
        vec![false, false]
    );
}

#[test]
fn math_invalid_is_error_with_message() {
    let h = harness(false);
    match h.math("x_", false) {
        MathState::Error(msg) => assert!(!msg.is_empty()),
        other => panic!("expected Error, got {other:?}"),
    }
    match h.math("#unknown_function(1)", false) {
        MathState::Error(msg) => assert!(!msg.is_empty()),
        other => panic!("expected Error, got {other:?}"),
    }
}

#[test]
fn math_cannot_read_files() {
    let h = harness(false);
    match h.math("#read(\"/etc/passwd\")", false) {
        MathState::Error(_) => {}
        other => panic!("file access must be denied, got {other:?}"),
    }
}

#[test]
fn math_is_cached() {
    let h = harness(false);
    let MathState::Ready(a) = h.math("alpha + beta", true) else {
        panic!()
    };
    let before = h.notified.load(Ordering::SeqCst);
    let MathState::Ready(b) = h.math("alpha + beta", true) else {
        panic!()
    };
    assert!(Arc::ptr_eq(&a, &b));
    assert_eq!(a.key, b.key);
    assert_eq!(before, h.notified.load(Ordering::SeqCst));
}

#[test]
fn math_many_formulas_with_errors_isolated() {
    let h = harness(false);
    let sources: Vec<String> = (0..60)
        .map(|i| {
            if i % 10 == 3 {
                format!("x_{i} + #undefined_{i}")
            } else {
                format!("x_{i}^2 + y")
            }
        })
        .collect();
    for (i, s) in sources.iter().enumerate() {
        let state = h.math(s, i % 2 == 0);
        if i % 10 == 3 {
            assert!(matches!(state, MathState::Error(_)), "{i}");
        } else {
            assert!(matches!(state, MathState::Ready(_)), "{i}");
        }
    }
}

const DOC: &str = "#set page(width: 200pt, height: 150pt, margin: 10pt)\n= Title\n\nHello *world* $x^2$.\n\n#pagebreak()\n\nSecond page.\n";

#[test]
fn document_snapshot_has_pages() {
    let h = harness(false);
    h.engine.set_document(7, None, None, DOC.to_string(), 1);
    let snap = h.doc(7, 1);
    assert!(snap.ok, "{:?}", snap.diagnostics);
    assert_eq!(snap.version, 1);
    assert_eq!(snap.pages.len(), 2);
    assert!((snap.pages[0][0] - 200.0).abs() < 0.01 && (snap.pages[0][1] - 150.0).abs() < 0.01);
    assert!(snap.compile_ms > 0.0);
    assert!(!snap.anchors.is_empty());
}

#[test]
fn document_error_has_correct_line_and_keeps_last_good_pages() {
    let h = harness(false);
    h.engine.set_document(1, None, None, DOC.to_string(), 1);
    assert!(h.doc(1, 1).ok);
    let bad =
        "#set page(width: 200pt, height: 150pt)\nfine\n\n#let x = 1 +\n= Heading\n#unknown-fn()\n";
    h.engine.set_document(1, None, None, bad.to_string(), 2);
    let snap = h.doc(1, 2);
    assert!(!snap.ok);
    let err = snap.diagnostics.iter().find(|d| d.error).expect("an error");
    assert!(err.file.is_none());
    assert!(!err.message.is_empty());
    assert!(err.line == 3 || err.line == 4, "line {}", err.line);
    assert_eq!(snap.pages.len(), 2);

    let unknown = "line 0\nline 1\n#nope()\n";
    h.engine.set_document(2, None, None, unknown.to_string(), 1);
    let snap = h.doc(2, 1);
    let err = snap.diagnostics.iter().find(|d| d.error).unwrap();
    assert_eq!(err.line, 2);
    assert_eq!(err.column, 1);
    assert!(snap.pages.is_empty());
}

#[test]
fn document_warnings_are_reported() {
    let h = harness(false);
    h.engine.set_document(
        1,
        None,
        None,
        "#set text(font: \"Definitely Not A Font\")\nhi".to_string(),
        1,
    );
    let snap = h.doc(1, 1);
    assert!(snap.ok);
    assert!(
        snap.diagnostics.iter().any(|d| !d.error),
        "{:?}",
        snap.diagnostics
    );
}

#[test]
fn anchors_are_sorted_and_monotonic() {
    let h = harness(false);
    let mut text = String::from("#set page(width: 300pt, height: 200pt, margin: 12pt)\n");
    for i in 0..60 {
        text.push_str(&format!("Line number {i} of the text with some words.\n\n"));
    }
    h.engine.set_document(1, None, None, text, 1);
    let snap = h.doc(1, 1);
    assert!(snap.ok);
    assert!(snap.pages.len() >= 3, "pages {}", snap.pages.len());
    assert!(snap.anchors.len() > 30);
    assert!(snap.anchors.iter().all(|a| a.flow));
    for w in snap.anchors.windows(2) {
        assert!(w[0].line < w[1].line, "{w:?}");
        assert!((w[0].page, w[0].y_pt) <= (w[1].page, w[1].y_pt), "{w:?}");
    }
    let last = snap.anchors.last().unwrap();
    assert!(last.page as usize == snap.pages.len() - 1);
    assert!(
        snap.anchors
            .iter()
            .all(|a| a.y_pt >= 0.0 && a.y_pt <= snap.pages[a.page as usize][1])
    );
}

#[test]
fn every_part_of_a_project_gets_its_place_in_the_main_file() {
    let h = harness(false);
    let dir = tmp_dir("anchor-map");
    let main = dir.join("main.typ");
    let long = "A sentence that fills the line. ".repeat(120);
    let text = format!(
        "#set page(width: 300pt, height: 200pt, margin: 20pt, header: context {{\n  \
         let h = query(selector(heading).before(here()))\n  if h != () {{ h.last().body }}\n}})\n\
         #outline()\n#pagebreak()\n= First\nIntro text.\n\n#include \"ch.typ\"\n\n\
         = Second\n#figure(\n  rect(height: 40pt)[box],\n  placement: top,\n  \
         caption: [Floating],\n)\nAfter the figure.\n\n#let unused = 1\n#let more = 2\n\n{long}\n\n\
         #rect(\n  height: 90pt,\n)\n\nThe end.\n"
    );
    std::fs::write(&main, &text).unwrap();
    let chapter: String = (0..40).map(|i| format!("Chapter row {i}.\n\n")).collect();
    std::fs::write(dir.join("ch.typ"), chapter).unwrap();
    h.engine
        .set_document(1, Some(main), Some(dir.clone()), text.clone(), 1);
    let snap = h.doc(1, 1);
    assert!(snap.ok, "{:?}", snap.diagnostics);
    let line = |what: &str| text.lines().position(|l| l.contains(what)).unwrap() as u32;
    let at = |what: &str| {
        let line = line(what);
        (snap.anchors.iter().find(|a| a.line == line))
            .unwrap_or_else(|| panic!("no anchor for {what}: {:?}", snap.anchors))
    };
    let first = at("= First");
    assert_eq!((first.page, first.flow), (1, true), "not the outline entry");
    assert!(first.y_pt >= 15.0, "not the running header: {first:?}");
    let include = at("#include");
    assert!(include.flow && include.page == 1, "{include:?}");
    assert!(include.end_page >= include.page + 4, "{include:?}");
    let second = at("= Second");
    assert!(
        second.flow && second.page >= include.end_page && second.y_pt >= 15.0,
        "{second:?}"
    );
    assert!(!at("rect(height: 40pt)").flow, "it floats to the top");
    let long = at("A sentence");
    assert!(long.flow && long.end_page > long.page, "{long:?}");
    let rect = at("#rect(");
    assert_eq!(rect.last, rect.line + 2, "{rect:?}");
    assert!((rect.end_y_pt - rect.y_pt - 90.0).abs() < 1.0, "{rect:?}");
    let flow: Vec<_> = snap.anchors.iter().filter(|a| a.flow).collect();
    for w in flow.windows(2) {
        assert!(w[0].line < w[1].line && w[0].last < w[1].line, "{w:?}");
        assert!((w[0].page, w[0].y_pt) <= (w[0].end_page, w[0].end_y_pt));
        assert!((w[0].end_page, w[0].end_y_pt) <= (w[1].page, w[1].y_pt));
    }
}

#[test]
fn the_anchors_of_a_failed_compile_name_the_version_they_belong_to() {
    let h = harness(false);
    h.engine.set_document(1, None, None, DOC.to_string(), 1);
    assert_eq!(h.doc(1, 1).anchors_version, 1);
    h.engine.set_document(1, None, None, "#nope()".into(), 2);
    assert_eq!(h.doc(1, 2).anchors_version, 1);
    h.engine.set_document(1, None, None, DOC.to_string(), 3);
    assert_eq!(h.doc(1, 3).anchors_version, 3);
}

#[test]
fn latest_wins_under_rapid_set_document() {
    let h = harness(false);
    let make = |n: u64| {
        let mut s = String::from("#set page(width: 300pt, height: 200pt)\n");
        for i in 0..150 {
            s.push_str(&format!("Paragraph {i} version {n}: $sum_(k=0)^{i} k^2 = frac({i}, 2)$ and more text to lay out here.\n\n"));
        }
        s
    };
    h.engine.set_document(1, None, None, make(0), 0);
    h.doc(1, 0);
    let total = 100u64;
    for v in 1..=total {
        h.engine.set_document(1, None, None, make(v), v);
    }
    let mut seen = std::collections::BTreeSet::new();
    let last = h.wait(|| {
        let s = h.engine.document(1).unwrap();
        seen.insert(s.version);
        (s.version == total).then_some(s)
    });
    assert_eq!(last.version, total);
    assert!(
        seen.len() < 20,
        "compiled too many stale versions: {seen:?}"
    );
}

#[test]
fn page_rendering_and_stale_while_revalidate() {
    let h = harness(false);
    h.engine.set_document(1, None, None, DOC.to_string(), 1);
    h.doc(1, 1);
    assert!(
        matches!(h.engine.page(1, 5, 2.0), PageState::Pending),
        "out of range page"
    );
    let img = h.wait(|| match h.engine.page(1, 0, 2.0) {
        PageState::Ready(i) => Some(i),
        PageState::Pending => None,
    });
    assert_eq!((img.width, img.height), (400, 300));
    assert_eq!(img.version, 1);
    assert_eq!(img.page, 0);
    assert_eq!(&img.rgba[0..4], &[255, 255, 255, 255]);
    assert!(img.rgba.chunks(4).any(|p| p[0] < 128), "text ink present");

    h.engine
        .set_document(1, None, None, DOC.replace("Hello", "Howdy"), 2);
    h.doc(1, 2);
    match h.engine.page(1, 0, 2.0) {
        PageState::Ready(i) => assert!(i.version == 1 || i.version == 2),
        PageState::Pending => panic!("must not flicker to Pending"),
    }
    let fresh = h.wait(|| match h.engine.page(1, 0, 2.0) {
        PageState::Ready(i) if i.version == 2 => Some(i),
        _ => None,
    });
    assert_ne!(fresh.rgba, img.rgba);
    h.engine.close_document(1);
    assert!(h.engine.document(1).is_none());
    assert!(matches!(h.engine.page(1, 0, 2.0), PageState::Pending));
}

#[test]
fn the_compiler_cache_is_given_back_when_the_last_document_closes() {
    let h = harness(false);
    for id in [1, 2] {
        h.engine.set_document(id, None, None, DOC.into(), 1);
        h.doc(id, 1);
    }
    h.engine.close_document(1);
    h.engine.set_document(2, None, None, DOC.into(), 2);
    h.doc(2, 2);
    assert_eq!(h.engine.cache_clears(), 0, "one is still open");
    h.engine.close_document(2);
    h.engine.close_document(2);
    h.wait(|| (h.engine.cache_clears() == 1).then_some(()));
    h.engine.set_document(1, None, None, DOC.into(), 1);
    assert!(h.doc(1, 1).ok);
    assert_eq!(h.engine.cache_clears(), 1);
}

#[test]
fn click_jumps_to_source_line() {
    let h = harness(false);
    let text = "#set page(width: 200pt, height: 100pt, margin: 10pt)\nfirst line\n\nsecond paragraph here\n";
    h.engine.set_document(1, None, None, text.to_string(), 1);
    h.doc(1, 1);
    let snap = h.engine.document(1).unwrap();
    let a = snap
        .anchors
        .iter()
        .find(|a| a.line == 3)
        .expect("anchor for line 3");
    let click = h.engine.jump_from_click(1, a.page, 20.0, a.y_pt + 5.0);
    let target = h.wait(|| h.engine.take_jump(1, click));
    assert!(
        matches!(target, SourceTarget::Main { line: 3, .. }),
        "{target:?}"
    );
    assert!(h.engine.take_jump(1, click).is_none());
    let old = h.engine.jump_from_click(1, 99, 0.0, 0.0);
    let click = h.engine.jump_from_click(1, a.page, 190.0, a.y_pt + 5.0);
    let target = h.wait(|| h.engine.take_jump(1, click));
    assert!(
        matches!(target, SourceTarget::Main { line: 3, .. }),
        "a click right of the text lands on the nearest glyph: {target:?}"
    );
    assert!(
        h.engine.take_jump(1, old).is_none(),
        "an older click has no answer"
    );
}

#[test]
fn click_on_included_content_jumps_into_the_other_file() {
    let h = harness(false);
    let dir = tmp_dir("jump-include");
    let main = dir.join("main.typ");
    let text = "#set page(width: 200pt, height: 100pt, margin: 10pt)\nIntro\n#pagebreak()\n#include \"ch.typ\"\n";
    std::fs::write(&main, text).unwrap();
    std::fs::write(
        dir.join("ch.typ"),
        "Chapter body here\n\nSecond chapter line\n",
    )
    .unwrap();
    h.engine
        .set_document(1, Some(main), None, text.to_string(), 1);
    let snap = h.doc(1, 1);
    assert!(snap.ok, "{:?}", snap.diagnostics);
    assert_eq!(snap.pages.len(), 2);
    let click = h.engine.jump_from_click(1, 1, 20.0, 15.0);
    let target = h.wait(|| h.engine.take_jump(1, click));
    assert_eq!(
        target,
        SourceTarget::File {
            path: dir.join("ch.typ"),
            line: 0,
            column: 1
        }
    );
    let click = h.engine.jump_from_click(1, 1, 150.0, 90.0);
    let target = h.wait(|| h.engine.take_jump(1, click));
    assert_eq!(target, SourceTarget::Nothing, "far from any text");
}

fn to_disk() -> WriteFile {
    Arc::new(iron_sheets_core::textio::atomic_write)
}

#[cfg(feature = "pdf")]
#[test]
fn pdf_export() {
    let h = harness(false);
    let dir = tmp_dir("pdf");
    h.engine.export_pdf(9, dir.join("none.pdf"), to_disk());
    assert!(h.wait(|| h.engine.take_export_result(9)).is_err());
    h.engine.set_document(1, None, None, DOC.to_string(), 1);
    h.doc(1, 1);
    let out = dir.join("out.pdf");
    h.engine.export_pdf(1, out.clone(), to_disk());
    let result = h.wait(|| h.engine.take_export_result(1));
    assert_eq!(result.unwrap(), out);
    let bytes = std::fs::read(&out).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
}

#[cfg(not(feature = "packages"))]
#[test]
fn missing_preview_package_is_a_diagnostic_without_downloader() {
    let h = harness(false);
    h.engine.set_document(
        1,
        None,
        None,
        "#import \"@preview/no-such-pkg:9.9.9\": x".to_string(),
        1,
    );
    let snap = h.doc(1, 1);
    assert!(!snap.ok);
    assert!(
        snap.diagnostics
            .iter()
            .any(|d| d.message.contains("not compiled in")),
        "{:?}",
        snap.diagnostics
    );
}

#[test]
fn project_files_are_read_and_reread_when_changed() {
    let h = harness(false);
    let dir = tmp_dir("files");
    std::fs::write(dir.join("part.typ"), "Included text ONE").unwrap();
    let main = dir.join("main.typ");
    let text = "#set page(width: 200pt, height: 100pt)\n#include \"part.typ\"\n";
    h.engine.set_document(
        1,
        Some(main.clone()),
        Some(dir.clone()),
        text.to_string(),
        1,
    );
    let snap = h.doc(1, 1);
    assert!(snap.ok, "{:?}", snap.diagnostics);
    let first = h.wait(|| match h.engine.page(1, 0, 1.0) {
        PageState::Ready(i) => Some(i),
        _ => None,
    });
    std::fs::write(
        dir.join("part.typ"),
        "Included text TWO, now much longer than before",
    )
    .unwrap();
    h.engine.set_document(
        1,
        Some(main.clone()),
        Some(dir.clone()),
        text.to_string(),
        2,
    );
    h.doc(1, 2);
    let second = h.wait(|| match h.engine.page(1, 0, 1.0) {
        PageState::Ready(i) if i.version == 2 => Some(i),
        _ => None,
    });
    assert_ne!(first.rgba, second.rgba);

    std::fs::remove_file(dir.join("part.typ")).unwrap();
    h.engine
        .set_document(1, Some(main), Some(dir.clone()), text.to_string(), 3);
    let snap = h.doc(1, 3);
    assert!(!snap.ok);
    let err = snap.diagnostics.iter().find(|d| d.error).unwrap();
    assert_eq!(err.line, 1);
    assert!(
        err.message.contains("file not found") || err.message.contains("part.typ"),
        "{}",
        err.message
    );
}

#[test]
fn errors_in_other_files_carry_the_file() {
    let h = harness(false);
    let dir = tmp_dir("otherfile");
    std::fs::write(dir.join("bad.typ"), "ok\n#nope()\n").unwrap();
    let main = dir.join("main.typ");
    h.engine.set_document(
        1,
        Some(main),
        Some(dir.clone()),
        "#include \"bad.typ\"".to_string(),
        1,
    );
    let snap = h.doc(1, 1);
    let err = snap.diagnostics.iter().find(|d| d.error).unwrap();
    assert_eq!(err.file.as_deref(), Some(dir.join("bad.typ").as_path()));
    assert_eq!(err.line, 1);
}

#[test]
fn works_with_system_fonts_enabled() {
    let h = harness(true);
    h.engine.set_document(1, None, None, DOC.to_string(), 1);
    assert!(h.doc(1, 1).ok);
    assert!(matches!(h.math("a + b", false), MathState::Ready(_)));
}

#[test]
fn symbols_table() {
    let syms = symbols();
    assert!(syms.len() > 500, "{}", syms.len());
    for name in ["alpha", "arrow.r", "sum", "arrow.r.long", "eq.not"] {
        assert!(syms.iter().any(|s| s.name == name), "missing {name}");
    }
    let alpha = syms.iter().find(|s| s.name == "alpha").unwrap();
    assert_eq!(alpha.ch, Some('α'));
    assert_eq!(alpha.value, "α");
    let sum = syms.iter().find(|s| s.name == "sum").unwrap();
    assert_eq!(sum.ch, Some('∑'));
    let mut names: Vec<_> = syms.iter().map(|s| s.name.as_str()).collect();
    names.sort_unstable();
    let n = names.len();
    names.dedup();
    assert_eq!(n, names.len(), "duplicate symbol names");
}

fn check_coverage(text: &str) {
    let mut out = vec![(0..0, TypTok::Text)];
    highlight(text, &mut out);
    let mut pos = 0;
    for (range, _) in &out {
        assert_eq!(range.start, pos, "gap or overlap in {text:?}");
        assert!(range.end > range.start, "empty range in {text:?}");
        assert!(text.is_char_boundary(range.start) && text.is_char_boundary(range.end));
        pos = range.end;
    }
    assert_eq!(pos, text.len(), "not covering {text:?}");
}

#[test]
fn highlight_covers_text_exactly() {
    for text in [
        "",
        "plain",
        "= Heading\n*strong* _emph_ `raw` <label> @ref https://x.y\n",
        "#let f(x) = x + 1 // comment\n#f(2) /* block */ \"str\" 12pt\n",
        "$ sum_(i=0)^n x_i dot \"text\" = alpha $ and $x$\n",
        "- item\n+ num\n/ Term: desc\n",
        "unterminated $ math and #( paren and \"string",
        "ünïcödé 日本語 émoji 😀 *bold 😀* \\u{1F600}\r\nCRLF\r\n",
        "```rust\nfn main() {}\n```",
    ] {
        check_coverage(text);
    }
    let mut out = Vec::new();
    highlight("= Hi *x*", &mut out);
    assert!(out.iter().any(|(_, t)| *t == TypTok::Heading));
    assert!(out.iter().any(|(_, t)| *t == TypTok::Strong));
    highlight("#let x = 1", &mut out);
    assert!(out.iter().any(|(_, t)| *t == TypTok::Keyword));
    assert!(out.iter().any(|(_, t)| *t == TypTok::Number));
    highlight("", &mut out);
    assert!(out.is_empty());
}

#[cfg(feature = "pdf")]
#[test]
fn pdf_bytes_follow_the_compiled_version() {
    let h = harness(false);
    for v in [1u64, 2] {
        h.engine
            .set_document(7, None, None, format!("= Version {v}\n\nText."), v);
        let layout = h.doc(7, v).layout;
        let (_, bytes) = h.wait(|| h.engine.pdf(7).filter(|p| p.0 == layout));
        let bytes = bytes.expect("export works");
        assert!(bytes.starts_with(b"%PDF"), "a PDF file");
    }
    h.engine.close_document(7);
    assert!(h.engine.pdf(7).is_none(), "closed documents export nothing");
}

#[cfg(feature = "pdf")]
#[test]
fn the_preview_moves_on_while_every_export_is_overtaken_by_an_edit() {
    let h = harness(false);
    let body = "= Part\n\nSome *words* here.\n\n#pagebreak()\n".repeat(80);
    let edit = |v: u64| {
        h.engine
            .set_document(7, None, None, format!("{body}{v}"), v);
        h.doc(7, v).layout
    };
    let first = edit(1);
    assert!(
        h.wait(|| h.engine.pdf(7).filter(|p| p.0 == first))
            .1
            .is_ok()
    );
    let (mut shown, mut last) = (Vec::new(), first);
    for v in 2..=60 {
        if let Some((layout, bytes)) = h.engine.pdf(7)
            && layout != last
        {
            assert!(bytes.is_ok());
            assert!(layout > last, "never an older one");
            shown.push(layout);
            last = layout;
        }
        edit(v);
    }
    eprintln!("{} new previews during 59 edits", shown.len());
    assert!(!shown.is_empty());
}

#[cfg(feature = "pdf")]
#[test]
#[ignore = "timing"]
fn preview_pdf_of_100_pages() {
    let h = harness(false);
    let body: String = (0..100)
        .map(|i| {
            format!(
                "= Chapter {i}\n\n{}$ x^2 + {i} $\n\n#table(columns: 3, [a], [b], [c], [1], [2], [3])\n#pagebreak()\n",
                "Some *bold* words and a longer sentence to fill the line.\n\n".repeat(12)
            )
        })
        .collect();
    for v in 1..=12u64 {
        h.engine
            .set_document(7, None, None, format!("{body}{v}"), v);
        let layout = h.doc(7, v).layout;
        let t = Instant::now();
        let (_, bytes) = h.wait(|| h.engine.pdf(7).filter(|p| p.0 == layout));
        let n = bytes.expect("export").len();
        println!(
            "PREVIEW PDF {:.1} ms, {} KB",
            t.elapsed().as_secs_f64() * 1e3,
            n / 1024
        );
    }
}

const EXPORT_DOC: &str = "= Intro\n\nSome *bold* and _emph_ text with a #link(\"https://example.com\")[link].\n\n- one\n- two\n  - nested\n\n#table(columns: 2, [a], [b], [c], [d])\n\n$ x^2 + y^2 = z^2 $\n\n#pagebreak()\n\n= Second\n\nInline $a + b$ math.\n\n```rust\nfn main() {}\n```\n";

fn exported(h: &Harness, id: u64, out: PathBuf, format: ExportFormat) -> PathBuf {
    h.engine.export(id, out, format, to_disk());
    h.wait(|| h.engine.take_export_result(id))
        .expect("export works")
}

#[test]
fn markdown_export_escapes_text_that_would_start_a_block() {
    let h = harness(false);
    let text = "\\# no heading\n\n\\- no item\n\n\\+ no item \\\n1986\\. was a year\n\n#1 stays, -1 too\n\n- \\- in a list\n";
    h.engine
        .set_document(1, None, None, text.replace("#1", "\\#1"), 1);
    h.doc(1, 1);
    let dir = tmp_dir("md-starts");
    let out = exported(&h, 1, dir.join("t.md"), ExportFormat::Markdown);
    let md = std::fs::read_to_string(out).expect("markdown");
    for want in [
        "\\# no heading",
        "\\- no item",
        "\\+ no item",
        "1986\\. was a year",
        "#1 stays, ",
        "- \\- in a list",
    ] {
        assert!(md.contains(want), "{want:?} in {md}");
    }
    assert!(!md.contains("\\#1"), "{md}");
}

fn export_harness() -> Harness {
    let h = harness(false);
    h.engine
        .set_document(1, None, None, EXPORT_DOC.to_string(), 1);
    assert_eq!(h.doc(1, 1).pages.len(), 2);
    h
}

#[test]
fn export_format_extensions() {
    assert_eq!(ExportFormat::Html.extension(), "html");
    assert_eq!(ExportFormat::Markdown.extension(), "md");
    assert_eq!(ExportFormat::Text.extension(), "txt");
    assert_eq!(
        ExportFormat::Png {
            ppi: 72.0,
            pages: None
        }
        .extension(),
        "png"
    );
}

#[test]
fn export_png_writes_one_file_per_page_or_one_for_a_single_page() {
    let h = export_harness();
    let dir = tmp_dir("export-png");
    let main = exported(
        &h,
        1,
        dir.join("doc.png"),
        ExportFormat::Png {
            ppi: 72.0,
            pages: None,
        },
    );
    assert_eq!(main, dir.join("doc-1.png"));
    for name in ["doc-1.png", "doc-2.png"] {
        let bytes = std::fs::read(dir.join(name)).unwrap();
        assert!(bytes.starts_with(b"\x89PNG"), "{name} is a PNG");
    }
    assert!(!dir.join("doc.png").exists());
    let one = exported(
        &h,
        1,
        dir.join("one.png"),
        ExportFormat::Png {
            ppi: 144.0,
            pages: Some((2, 2)),
        },
    );
    assert_eq!(one, dir.join("one.png"));
    assert!(!dir.join("one-1.png").exists());
}

fn export_error(h: &Harness, id: u64) -> ExportError {
    h.wait(|| h.engine.take_export_result(id))
        .expect_err("the export ends with an error")
}

fn png(pages: Option<(u32, u32)>) -> ExportFormat {
    ExportFormat::Png { ppi: 36.0, pages }
}

fn old_files(dir: &Path, names: &[&str]) {
    for name in names {
        std::fs::write(dir.join(name), "old").unwrap();
    }
}

fn is_old(dir: &Path, name: &str) -> bool {
    std::fs::read(dir.join(name)).unwrap() == b"old"
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn full_after(files: usize) -> WriteFile {
    let calls = AtomicUsize::new(0);
    Arc::new(move |path, bytes| {
        if calls.fetch_add(1, Ordering::SeqCst) < files {
            return iron_sheets_core::textio::atomic_write(path, bytes);
        }
        Err(std::io::Error::other("disk full"))
    })
}

const FOUR_PAGES: &str = "1\n#pagebreak()\n2\n#pagebreak()\n3\n#pagebreak()\n4\n";
const FOUR_FILES: [&str; 4] = ["d-1.png", "d-2.png", "d-3.png", "d-4.png"];

fn four_pages(name: &str) -> (Harness, TmpDir) {
    let h = harness(false);
    h.engine
        .set_document(1, None, None, FOUR_PAGES.to_string(), 1);
    assert_eq!(h.doc(1, 1).pages.len(), 4);
    let dir = tmp_dir(name);
    old_files(&dir, &FOUR_FILES);
    (h, dir)
}

#[test]
fn a_failed_export_says_why_first_and_keeps_the_pages_it_did_not_reach() {
    let (h, dir) = four_pages("export-full");
    h.engine
        .export(1, dir.join("d.png"), png(None), full_after(2));
    let e = export_error(&h, 1);
    assert_eq!((e.written, e.files), (2, 4));
    let why = e.reason.expect("a reason");
    assert!(why.starts_with("disk full: "), "{why}");
    assert!(why.ends_with("d-3.png"), "{why}");
    let old = FOUR_FILES.map(|f| is_old(&dir, f));
    assert_eq!(old, [false, false, true, true]);
    assert_eq!(names_in(&dir), FOUR_FILES);
}

#[test]
fn a_failed_markdown_export_leaves_the_old_text_and_its_equations() {
    let h = harness(false);
    let text = "$ a $\n\n$ b $\n".to_string();
    h.engine.set_document(1, None, None, text, 1);
    h.doc(1, 1);
    let dir = tmp_dir("export-md-full");
    let assets = dir.join("d-assets");
    std::fs::create_dir(&assets).unwrap();
    old_files(&dir, &["d.md"]);
    old_files(&assets, &["eq-1.svg", "eq-2.svg"]);
    h.engine.export(
        1,
        dir.join("d.md"),
        ExportFormat::Markdown,
        Arc::new(|_, _| Err(std::io::Error::other("disk full"))),
    );
    let e = export_error(&h, 1);
    assert_eq!((e.written, e.files), (0, 3));
    assert!(is_old(&dir, "d.md") && is_old(&assets, "eq-1.svg"));
}

fn held_at(file: &'static str) -> (WriteFile, mpsc::Receiver<()>, mpsc::Sender<()>) {
    let (reached, at) = mpsc::channel();
    let (go, wait) = mpsc::channel();
    let hold = Mutex::new((reached, wait));
    let write: WriteFile = Arc::new(move |path, bytes| {
        if path.ends_with(file) {
            let hold = hold.lock().unwrap();
            hold.0.send(()).unwrap();
            hold.1.recv().unwrap();
        }
        iron_sheets_core::textio::atomic_write(path, bytes)
    });
    (write, at, go)
}

#[test]
fn a_cancelled_export_ends_after_the_file_it_writes() {
    let (h, dir) = four_pages("export-cancel");
    let (write, reached, go) = held_at("d-2.png");
    h.engine.export(1, dir.join("d.png"), png(None), write);
    reached.recv().unwrap();
    h.engine.cancel_exports();
    go.send(()).unwrap();
    let e = export_error(&h, 1);
    assert_eq!((e.reason, e.written, e.files), (None, 2, 4));
    let old = FOUR_FILES.map(|f| is_old(&dir, f));
    assert_eq!(old, [false, false, true, true]);
    assert_eq!(names_in(&dir), FOUR_FILES);
    let again = exported(&h, 1, dir.join("d.png"), png(None));
    assert_eq!(again, dir.join("d-1.png"), "the next export runs");
    assert!(!is_old(&dir, "d-4.png"));
}

#[test]
fn quitting_waits_for_the_file_that_is_written_but_not_for_ever() {
    let (h, dir) = four_pages("export-quit");
    let (write, reached, go) = held_at("d-1.png");
    h.engine.export(1, dir.join("d.png"), png(None), write);
    reached.recv().unwrap();
    let short = Duration::from_millis(50);
    let start = Instant::now();
    h.engine.finish_exports(short);
    assert!(start.elapsed() >= short, "the file is not there yet");
    go.send(()).unwrap();
    h.engine.finish_exports(Duration::from_secs(60));
    let old = FOUR_FILES.map(|f| is_old(&dir, f));
    assert_eq!(old, [false, true, true, true]);
    let start = Instant::now();
    h.engine.finish_exports(Duration::from_secs(60));
    assert!(start.elapsed() < Duration::from_secs(30), "nothing runs");
}

#[cfg(unix)]
#[test]
fn an_export_to_a_read_only_folder_keeps_the_old_file() {
    use std::os::unix::fs::PermissionsExt;
    let (h, dir) = four_pages("export-locked");
    let mode = |m| std::fs::set_permissions(&*dir, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o555);
    let root = std::fs::write(dir.join("probe"), "").is_ok();
    h.engine
        .export(1, dir.join("d-1.png"), png(Some((1, 1))), to_disk());
    let result = h.wait(|| h.engine.take_export_result(1));
    mode(0o755);
    if root {
        return;
    }
    let why = result.expect_err("no new file here").reason;
    assert!(why.is_some_and(|w| w.starts_with("Permission denied")));
    assert_eq!(names_in(&dir), FOUR_FILES);
    assert!(is_old(&dir, "d-1.png"));
}

#[test]
fn export_png_rejects_an_empty_page_range() {
    let h = export_harness();
    let dir = tmp_dir("export-png-range");
    h.engine.export(
        1,
        dir.join("x.png"),
        ExportFormat::Png {
            ppi: 72.0,
            pages: Some((5, 9)),
        },
        to_disk(),
    );
    assert!(h.wait(|| h.engine.take_export_result(1)).is_err());
}

#[test]
fn export_svg_per_page_and_merged() {
    let h = export_harness();
    let dir = tmp_dir("export-svg");
    exported(
        &h,
        1,
        dir.join("doc.svg"),
        ExportFormat::Svg {
            merged: false,
            pages: None,
        },
    );
    for name in ["doc-1.svg", "doc-2.svg"] {
        let text = std::fs::read_to_string(dir.join(name)).unwrap();
        assert!(text.starts_with("<svg"), "{name} is an SVG");
    }
    let merged = exported(
        &h,
        1,
        dir.join("all.svg"),
        ExportFormat::Svg {
            merged: true,
            pages: None,
        },
    );
    assert_eq!(merged, dir.join("all.svg"));
    let text = std::fs::read_to_string(&merged).unwrap();
    assert_eq!(text.matches("<svg").count(), 1);
}

#[cfg(feature = "pdf")]
#[test]
fn export_pdf_with_page_range_and_standard() {
    let h = export_harness();
    let dir = tmp_dir("export-pdf");
    let all = exported(
        &h,
        1,
        dir.join("all.pdf"),
        ExportFormat::Pdf {
            standard: None,
            pages: None,
        },
    );
    let first = exported(
        &h,
        1,
        dir.join("first.pdf"),
        ExportFormat::Pdf {
            standard: Some(iron_sheets_typst::PdfStandardChoice::A2b),
            pages: Some((1, 1)),
        },
    );
    let all = std::fs::read(all).unwrap();
    let first = std::fs::read(first).unwrap();
    assert!(first.starts_with(b"%PDF"));
    let has = |b: &[u8], s: &str| b.windows(s.len()).any(|w| w == s.as_bytes());
    assert!(has(&all, "/Count 2"), "two pages in the full export");
    assert!(has(&first, "/Count 1"), "one page in the range export");
    assert!(has(&first, "pdfaid"), "PDF/A metadata");
}

#[test]
fn export_html_writes_a_document() {
    let h = export_harness();
    let dir = tmp_dir("export-html");
    let out = exported(&h, 1, dir.join("doc.html"), ExportFormat::Html);
    let html = std::fs::read_to_string(out).unwrap();
    assert!(html.starts_with("<!DOCTYPE html>"));
    for want in ["<table>", "<math", "href=\"https://example.com\"", "<li>"] {
        assert!(html.contains(want), "missing {want} in {html}");
    }
}

#[test]
fn export_markdown_converts_the_html_tree() {
    let h = export_harness();
    let dir = tmp_dir("export-md");
    let out = exported(&h, 1, dir.join("doc.md"), ExportFormat::Markdown);
    let md = std::fs::read_to_string(out).unwrap();
    for want in [
        "# Intro\n",
        "# Second\n",
        "Some **bold** and *emph* text with a [link](https://example.com).",
        "- one\n- two\n  - nested\n",
        "| a | b |\n| --- | --- |\n| c | d |\n",
        "![x^2 + y^2 = z^2](doc-assets/eq-1.svg)",
        "Inline ![a + b](doc-assets/eq-2.svg) math.",
        "```rust\nfn main() {}\n```\n",
    ] {
        assert!(md.contains(want), "missing {want:?} in:\n{md}");
    }
    for eq in ["eq-1.svg", "eq-2.svg"] {
        let svg = std::fs::read_to_string(dir.join("doc-assets").join(eq)).unwrap();
        assert!(svg.starts_with("<svg"), "{eq} is an SVG");
    }
}

#[test]
fn export_text_is_the_reading_order_text() {
    let h = export_harness();
    let dir = tmp_dir("export-txt");
    let out = exported(&h, 1, dir.join("doc.txt"), ExportFormat::Text);
    let text = std::fs::read_to_string(out).unwrap();
    let intro = text.find("Intro").expect("heading text");
    let second = text.find("Second").expect("second heading");
    assert!(intro < second);
    assert!(text.contains("Some bold and emph text"), "{text}");
}

#[test]
fn html_compile_runs_only_for_html_based_exports() {
    let h = export_harness();
    h.engine
        .set_document(1, None, None, format!("{EXPORT_DOC}\nMore."), 2);
    h.doc(1, 2);
    assert_eq!(h.engine.html_compiles(), 0);
    let dir = tmp_dir("export-count");
    exported(&h, 1, dir.join("doc.txt"), ExportFormat::Text);
    assert_eq!(h.engine.html_compiles(), 0);
    exported(&h, 1, dir.join("doc.md"), ExportFormat::Markdown);
    assert_eq!(h.engine.html_compiles(), 1);
}

#[test]
fn export_markdown_footnotes_quotes_and_ordered_lists() {
    let h = harness(false);
    let src = "Text#footnote[A note.] with #strike[gone] and `x*y`.\n\n#quote(block: true)[Quoted *text*.]\n\n+ first\n+ second\n";
    h.engine.set_document(2, None, None, src.to_string(), 1);
    h.doc(2, 1);
    let dir = tmp_dir("export-md-notes");
    let out = exported(&h, 2, dir.join("n.md"), ExportFormat::Markdown);
    let md = std::fs::read_to_string(out).unwrap();
    for want in [
        "Text[^1] with ~~gone~~ and `x*y`.",
        "> Quoted **text**.",
        "1. first\n2. second",
        "[^1]: A note.",
    ] {
        assert!(md.contains(want), "missing {want:?} in:\n{md}");
    }
}

fn ask(
    h: &Harness,
    id: u64,
    path: Option<PathBuf>,
    text: &str,
    cursor: usize,
    ask: IdeAsk,
) -> IdeReply {
    ask_in(h, None, id, path, text, cursor, ask)
}

fn ask_in(
    h: &Harness,
    root: Option<PathBuf>,
    id: u64,
    path: Option<PathBuf>,
    text: &str,
    cursor: usize,
    ask: IdeAsk,
) -> IdeReply {
    h.engine.ide(
        id,
        IdeRequest {
            doc: Some(id),
            path,
            root,
            text: text.to_string(),
            version: 7,
            cursor,
            ask,
        },
    );
    let reply = h.wait(|| h.engine.take_ide(id));
    assert_eq!((reply.version, reply.cursor, reply.ask), (7, cursor, ask));
    eprintln!("{ask:?} at {cursor}: {:.2} ms", reply.ms);
    reply
}

fn path_labels(h: &Harness, root: &Path, main: &Path, marked: &str) -> Vec<String> {
    let at = marked.find('|').unwrap();
    let text = marked.replacen('|', "", 1);
    let reply = ask_in(
        h,
        Some(root.to_path_buf()),
        5,
        Some(main.to_path_buf()),
        &text,
        at,
        IdeAsk::Complete { explicit: true },
    );
    let IdeAnswer::Complete { items, .. } = reply.answer else {
        panic!("{marked}: {:?}", reply.answer)
    };
    let closed = text[at..].starts_with('"');
    items
        .into_iter()
        .filter(|i| i.kind == "path")
        .map(|i| {
            assert_eq!(
                i.insert.ends_with('"'),
                !closed,
                "a closing quote after the caret is kept, not doubled: {i:?}"
            );
            assert_eq!(
                i.insert.trim_end_matches('"'),
                i.label.trim_end_matches('"'),
                "{i:?}"
            );
            i.label
        })
        .collect()
}

#[test]
fn ide_completes_paths_by_function_relative_and_rooted() {
    let h = harness(false);
    let root = tmp_dir("ide-paths");
    let sub = root.join("sub");
    std::fs::create_dir_all(root.join("img")).unwrap();
    std::fs::create_dir_all(&sub).unwrap();
    for f in [
        "lib.typ",
        "img/a.png",
        "data.json",
        "refs.bib",
        "sub/part.typ",
    ] {
        std::fs::write(root.join(f), "").unwrap();
    }
    let main = sub.join("main.typ");
    let has = |labels: &[String], want: &str| labels.iter().any(|l| l == want);

    let l = path_labels(&h, &root, &main, "#import \"|\"");
    assert!(
        has(&l, "\"../lib.typ\"") && has(&l, "\"part.typ\""),
        "{l:?}"
    );
    assert!(!has(&l, "\"../img/a.png\""), "{l:?}");
    let l = path_labels(&h, &root, &main, "#include \"|");
    assert!(has(&l, "\"part.typ\""), "{l:?}");
    let l = path_labels(&h, &root, &main, "#image(\"|\")");
    assert_eq!(l, ["\"../img/a.png\""]);
    let l = path_labels(&h, &root, &main, "#json(\"|");
    assert_eq!(l, ["\"../data.json\""]);
    let l = path_labels(&h, &root, &main, "#bibliography(\"|\")");
    assert_eq!(l, ["\"../refs.bib\""]);
    let l = path_labels(&h, &root, &main, "#image(\"/|\")");
    assert_eq!(l, ["\"/img/a.png\""]);
    let l = path_labels(&h, &root, &main, "#import \"/|");
    assert!(
        has(&l, "\"/lib.typ\"") && has(&l, "\"/sub/part.typ\""),
        "{l:?}"
    );
}

#[test]
fn path_completion_starts_next_to_the_document_in_a_big_folder() {
    let h = harness(false);
    let root = tmp_dir("ide-many");
    let sub = root.join("a/b/c");
    std::fs::create_dir_all(&sub).unwrap();
    for i in 0..2100 {
        std::fs::write(root.join(format!("n{i}.txt")), "").unwrap();
    }
    std::fs::write(sub.join("bild ü.png"), "").unwrap();
    let l = path_labels(&h, &root, &sub.join("main.typ"), "#image(\"|\")");
    assert_eq!(l, ["\"bild ü.png\""]);
}

#[test]
fn ide_completes_describes_and_finds_definitions() {
    let h = harness(false);
    let dir = tmp_dir("ide");
    let main = dir.join("main.typ");
    std::fs::write(dir.join("lib.typ"), "#let helper(x) = x\n").unwrap();
    let text = "#import \"lib.typ\": helper\n#let mine = 1\n#ima\n#mine #helper(2) #image\n";
    let at = |needle: &str| text.find(needle).unwrap() + needle.len();
    let explicit = IdeAsk::Complete { explicit: true };
    let reply = ask(&h, 3, Some(main.clone()), text, at("#ima"), explicit);
    let IdeAnswer::Complete { from, items } = reply.answer else {
        panic!("{:?}", reply.answer)
    };
    assert_eq!(from, at("#ima") - 3, "the word after # is replaced");
    let image = items
        .iter()
        .find(|i| i.label == "image")
        .expect("image offered");
    assert_eq!(image.kind, "fn");
    assert!(image.insert.starts_with("image("), "{image:?}");
    assert!(
        items.iter().any(|i| i.label == "mine"),
        "own bindings are offered"
    );

    let reply = ask(
        &h,
        3,
        Some(main.clone()),
        text,
        at("#imag"),
        IdeAsk::Tooltip,
    );
    assert!(
        matches!(&reply.answer, IdeAnswer::Tooltip { text, .. } if !text.is_empty()),
        "{:?}",
        reply.answer
    );

    let reply = ask(
        &h,
        3,
        Some(main.clone()),
        text,
        at("#mi"),
        IdeAsk::Definition,
    );
    assert_eq!(
        reply.answer,
        IdeAnswer::Definition(SourceTarget::Main { line: 1, column: 5 })
    );
    let reply = ask(
        &h,
        3,
        Some(main.clone()),
        text,
        at("#hel"),
        IdeAsk::Definition,
    );
    assert_eq!(
        reply.answer,
        IdeAnswer::Definition(SourceTarget::File {
            path: dir.join("lib.typ"),
            line: 0,
            column: 5
        })
    );
    let reply = ask(&h, 3, Some(main), text, at("#imag"), IdeAsk::Definition);
    assert_eq!(reply.answer, IdeAnswer::Builtin("image".into()));
}

#[test]
fn a_newer_ide_request_replaces_the_queued_one() {
    let h = harness(false);
    let text = "#ima";
    for v in 1..=20 {
        h.engine.ide(
            4,
            IdeRequest {
                doc: None,
                path: None,
                root: None,
                text: text.into(),
                version: v,
                cursor: 4,
                ask: IdeAsk::Complete { explicit: false },
            },
        );
    }
    let reply = h.wait(|| h.engine.take_ide(4));
    assert_eq!(reply.version, 20, "only the latest request is answered");
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        h.engine.take_ide(4).is_none(),
        "no stale answer arrives later"
    );
}

#[test]
fn ide_traces_never_hold_up_page_renders() {
    let h = harness(false);
    let mut base = String::from("#set page(width: 200pt, height: 200pt)\n");
    for i in 0..400 {
        base.push_str(&format!(
            "= Part {i}\n#let v{i} = range({i} + 50).map(x => x * x).sum()\nValue #v{i} and #lorem(30)\n\n"
        ));
    }
    let dot = format!("{base}#v399.");
    let hover = base.rfind("#v399").unwrap() + 2;
    let cases = [
        ("hover", base.clone(), hover, IdeAsk::Tooltip),
        (
            "x.",
            dot.clone(),
            dot.len(),
            IdeAsk::Complete { explicit: false },
        ),
    ];
    for (n, (what, text, cursor, ask)) in cases.into_iter().enumerate() {
        let version = n as u64 + 1;
        h.engine.set_document(1, None, None, text.clone(), version);
        let snap = h.doc(1, version);
        assert!(!snap.pages.is_empty(), "{:?}", snap.diagnostics);
        for id in [1, 2, 3] {
            h.engine.ide(
                id,
                IdeRequest {
                    doc: Some(id),
                    path: None,
                    root: None,
                    text: text.clone(),
                    version,
                    cursor,
                    ask,
                },
            );
        }
        std::thread::sleep(Duration::from_millis(5));
        let asked = Instant::now();
        let page = h.wait(|| match h.engine.page(1, n as u32 * 3, 1.5) {
            PageState::Ready(_) => Some(asked.elapsed()),
            PageState::Pending => None,
        });
        let reply = h.wait(|| h.engine.take_ide(1));
        let page_ms = page.as_secs_f64() * 1000.0;
        eprintln!(
            "{what}: page render while 3 traces run {page_ms:.1} ms, one trace {:.1} ms",
            reply.ms
        );
        assert!(
            page_ms < f64::from(reply.ms),
            "{what}: the page does not wait for a trace"
        );
    }
}

#[test]
fn each_include_line_gets_its_own_copy_of_a_file() {
    let h = harness(false);
    let dir = tmp_dir("twice");
    let main = dir.join("main.typ");
    let part: String = (0..12).map(|i| format!("Row {i}.\n\n")).collect();
    std::fs::write(dir.join("part.typ"), part).unwrap();
    std::fs::write(
        dir.join("outer.typ"),
        "Outer.\n#pagebreak()\n#include \"part.typ\"\n",
    )
    .unwrap();
    let text = "#set page(width: 200pt, height: 120pt, margin: 10pt)\nStart.\n#pagebreak()\n#include \"part.typ\"\n#pagebreak()\nMiddle.\n#pagebreak()\n#include \"outer.typ\"\n#pagebreak()\nMore.\n#pagebreak()\n#include \"part.typ\"\n#pagebreak()\nEnd.\n#include \"outer.typ\"\n";
    h.engine
        .set_document(1, Some(main), Some(dir.clone()), text.into(), 1);
    let snap = h.doc(1, 1);
    assert!(snap.ok, "{:?}", snap.diagnostics);
    let main = &snap.anchors;
    let page = |line: u32| main.iter().find(|a| a.line == line).unwrap().page;
    assert!(main.iter().all(|a| a.flow), "{main:?}");
    let includes = [3, 7, 11, 14].map(page);
    assert!(includes.is_sorted_by(|a, b| a < b), "{includes:?}");
    let copies = &snap.files[&dir.join("part.typ")];
    assert_eq!(copies.len(), 4);
    let starts: Vec<u32> = copies.iter().map(|c| c[0].page).collect();
    assert_eq!(starts[0], includes[0]);
    assert_eq!(starts[2], includes[2]);
    assert!(copies.iter().all(|c| c.len() == 12), "{copies:?}");
    let outer = &snap.files[&dir.join("outer.typ")];
    assert_eq!(outer.len(), 2);
    assert_eq!(
        [outer[0][0].page, outer[1][0].page],
        [includes[1], includes[3]]
    );
    assert_eq!([outer[0][1].page, outer[1][1].page], [starts[1], starts[3]]);
}

#[test]
fn a_document_reads_open_buffers_and_reports_lines_and_errors_per_file() {
    let h = harness(false);
    let dir = tmp_dir("files-seen");
    let main = dir.join("main.typ");
    let ch = dir.join("ch").join("a.typ");
    let other = dir.join("other.typ");
    std::fs::create_dir_all(dir.join("ch")).unwrap();
    let main_text =
        "\u{feff}#set page(width: 300pt, height: 200pt)\nMain intro.\n\n#include \"ch/a.typ\"\n";
    std::fs::write(&main, main_text).unwrap();
    std::fs::write(&ch, "Disk text.\n").unwrap();
    let set = |version: u64, main_text: Option<&str>, chapter: &str| {
        h.engine.set_document_files(
            1,
            Some(main.clone()),
            Some(dir.clone()),
            main_text.map(str::to_string),
            version,
            vec![
                (ch.clone(), chapter.to_string()),
                (other.clone(), "Not included.".into()),
            ],
        );
        h.doc(1, version)
    };
    let lines = |a: &[iron_sheets_typst::Anchor]| a.iter().map(|a| a.line).collect::<Vec<_>>();
    let snap = set(1, None, "Line zero.\n\nLine two from the buffer.\n");
    assert!(snap.ok, "{:?}", snap.diagnostics);
    assert_eq!(
        snap.pages[0],
        [300.0, 200.0],
        "the main file comes from disk"
    );
    assert_eq!(
        lines(&snap.anchors),
        [1, 3],
        "the main file: its text and the include line"
    );
    assert_eq!(snap.files[&main], std::slice::from_ref(&snap.anchors));
    assert_eq!(
        lines(&snap.files[&ch][0]),
        [0, 2],
        "lines of the open buffer"
    );
    assert!(!snap.files.contains_key(&other), "only files it reads");
    let snap = set(2, None, "ok\n#nosuchfn()\n");
    let err = snap.diagnostics.iter().find(|d| d.error).unwrap();
    assert_eq!((err.file.as_ref(), err.line), (Some(&ch), 1), "{err:?}");
    assert_eq!(
        lines(&snap.files[&ch][0]),
        [0, 2],
        "the last good lines stay"
    );
    let snap = set(3, Some("#nosuchfn()\n"), "ok\n");
    let err = snap.diagnostics.iter().find(|d| d.error).unwrap();
    assert_eq!((err.file.as_ref(), err.line), (None, 0), "{err:?}");
    assert!(snap.files.contains_key(&ch), "still one of its files");
    std::fs::remove_file(&main).unwrap();
    let snap = set(4, None, "ok\n");
    assert!(!snap.ok && snap.diagnostics.iter().any(|d| d.error));
    assert_eq!(h.engine.compiles(), 4);
}

#[test]
fn a_footnote_of_a_repeated_table_header_can_be_used_again() {
    let h = harness(false);
    let rows = "[a], [b], ".repeat(40);
    let doc = |id: u64, repeat: &str| {
        let (note, later) = ("#footnote[Note.]<md-fn-0>", "#footnote(<md-fn-0>)");
        let text = format!(
            "#set page(width: 300pt, height: 200pt)\n#table(columns: 2, table.header({repeat}[A{note}], [B]), {rows})\n\nlater{later}\n"
        );
        h.engine.set_document(id, None, None, text, 1);
        h.doc(id, 1)
    };
    assert!(!doc(1, "").ok, "Typst repeats the label with the header");
    let once = doc(2, "repeat: false, ");
    assert!(once.ok, "{:?}", once.diagnostics);
    assert!(once.pages.len() > 1);
    let linked = "#link(<md-h-2>)[c];\n\n#quote(block: true)[#heading(level: 1)[One]<md-h-2>];";
    h.engine.set_document(3, None, None, linked.into(), 1);
    let linked = h.doc(3, 1);
    assert!(linked.ok, "{:?}", linked.diagnostics);
}

#[test]
fn an_export_has_the_open_buffers_and_alt_text_from_every_file() {
    let h = harness(false);
    let dir = tmp_dir("files-export");
    let main = dir.join("main.typ");
    let ch = dir.join("ch").join("a.typ");
    std::fs::create_dir_all(dir.join("ch")).unwrap();
    let main_text = "Main $x + 1$ text.\n\n#include \"ch/a.typ\"\n";
    std::fs::write(&main, main_text).unwrap();
    std::fs::write(&ch, "Disk.\n").unwrap();
    h.engine.set_document_files(
        1,
        Some(main),
        Some(dir.clone()),
        Some(main_text.into()),
        1,
        vec![(ch, "Buffer $a + b$ here.\n".into())],
    );
    assert!(h.doc(1, 1).ok);
    let out = exported(&h, 1, dir.join("out.md"), ExportFormat::Markdown);
    let md = std::fs::read_to_string(out).unwrap();
    for want in ["![x + 1](", "![a + b](", "Buffer", "Main"] {
        assert!(md.contains(want), "missing {want:?} in:\n{md}");
    }
    assert!(!md.contains("Disk"), "{md}");
}

#[test]
fn the_line_map_of_a_long_document_is_a_small_part_of_the_compile() {
    let h = harness(false);
    let text: String = (0..1200)
        .map(|i| format!("Row {i}: some *strong* and _emph_ text with $x_{i}^2$ in it.\n\n"))
        .collect();
    h.engine.set_document(1, None, None, text, 1);
    let snap = h.doc(1, 1);
    assert!(snap.pages.len() > 20, "{} pages", snap.pages.len());
    let (map, all) = (snap.anchors_ms, snap.compile_ms);
    assert!(map < all * 0.25, "the map took {map} of {all} ms");
}

fn project(h: &Harness, id: u64, files: &[(&str, &str)]) -> (TmpDir, Arc<DocSnapshot>) {
    let dir = tmp_dir(&format!("project-{id}"));
    for (name, text) in files {
        std::fs::write(dir.join(name), text).unwrap();
    }
    let main = dir.join("main.typ");
    let text = files.iter().find(|f| f.0 == "main.typ").unwrap().1;
    (h.engine).set_document(id, Some(main), Some(dir.clone()), text.into(), 1);
    let snap = h.doc(id, 1);
    assert!(snap.ok, "{:?}", snap.diagnostics);
    (dir, snap)
}

#[test]
fn a_file_that_is_only_imported_has_no_part_of_the_book() {
    let h = harness(false);
    let template = "#let note(b) = [*Note:* #b]\n#let conf(doc) = {\n  set page(width: 200pt, height: 120pt, header: [My thesis])\n  doc\n}\n";
    let both = "#let mark = [Mark]\n= Both\nText of both.\n";
    let main = "#import \"template.typ\": conf, note\n#import \"both.typ\": mark\n#show: conf\n#note[a]\n#pagebreak()\n#let name = \"ch.typ\"\n#include name\n#pagebreak()\n#include \"both.typ\"\n#pagebreak()\n#mark\n#note[b]\n#include \"lets.typ\"\n";
    let (dir, snap) = project(
        &h,
        71,
        &[
            ("main.typ", main),
            ("template.typ", template),
            ("both.typ", both),
            (
                "ch.typ",
                "#import \"template.typ\": note\nA chapter.\n\n#note[c]\n",
            ),
            ("lets.typ", "#let body = [Its only text.]\n#body\n"),
        ],
    );
    let lines = |name: &str| -> Vec<Vec<u32>> {
        let copies = &snap.files[&dir.join(name)];
        copies
            .iter()
            .map(|c| c.iter().map(|a| a.line).collect())
            .collect()
    };
    assert_eq!(lines("template.typ"), Vec::<Vec<u32>>::new());
    assert_eq!(lines("ch.typ"), [[1, 3]], "a path in a variable");
    assert_eq!(lines("both.typ"), [[0, 1, 2]], "imported and included");
    assert_eq!(lines("lets.typ"), [[0]]);
}

#[test]
fn a_chapter_ends_in_itself_and_not_in_the_lists_at_the_ends_of_the_book() {
    let h = harness(false);
    let lists = "#outline()\n#pagebreak()\n#outline(target: figure)\n#pagebreak()\n";
    let head = "#set page(width: 200pt, height: 120pt, margin: 10pt)\n";
    let chapter = |n: u32, end: &str| {
        let rows: String = (0..12).map(|i| format!("Row {i}.\n\n")).collect();
        format!("= Chapter {n}\n{rows}{end}")
    };
    let figure = "#figure(\n  rect[F],\n  caption: [The figure],\n)\n";
    let ends = [
        figure.to_string(),
        "== The last heading\n".to_string(),
        format!("== Heading\n{figure}"),
        format!("{figure}{figure}== End\n"),
    ];
    for (n, end) in ends.iter().enumerate() {
        let text = format!(
            "{head}{lists}#include \"a.typ\"\n#pagebreak()\n#include \"b.typ\"\n#pagebreak()\nWords.\n#pagebreak()\n{lists}"
        );
        let (dir, snap) = project(
            &h,
            80 + n as u64,
            &[
                ("main.typ", &text),
                ("a.typ", &chapter(1, end)),
                ("b.typ", &chapter(2, end)),
            ],
        );
        let of = |name: &str| {
            let flow: Vec<_> = (snap.files[&dir.join(name)][0].iter())
                .filter(|a| a.flow)
                .collect();
            (flow[0].page, flow[flow.len() - 1].end_page)
        };
        let (a, b) = (of("a.typ"), of("b.typ"));
        let pages = snap.pages.len() as u32;
        println!("{end:?}: {a:?} {b:?} of {pages}");
        assert!(a.0 >= 2 && a.1 > a.0 && a.1 < a.0 + 5, "{end:?}: {a:?}");
        assert!(b.0 == a.1 + 1 && b.1 < b.0 + 5, "{end:?}: {a:?} {b:?}");
        assert!(b.1 + 2 < pages, "{end:?}: {b:?} of {pages}");
        let line = |l: u32| snap.anchors.iter().find(|a| a.line == l).unwrap();
        assert_eq!((line(5).page, line(5).end_page), a, "the include line");
    }
}

#[test]
fn a_chapter_that_ends_in_generated_output_ends_on_its_last_page() {
    let h = harness(false);
    let head = "#set page(width: 200pt, height: 120pt, margin: 10pt)\n";
    let rows = "Row.\n\n".repeat(6);
    let csv: String = (0..60).map(|i| format!("a{i},b{i}\n")).collect();
    let float = "#figure(placement: top, rect[F], caption: [Cap])\n";
    let ends = [
        ("#for i in range(60) [Item #i \\ ]\n", 5),
        ("#for i in range(20) [\n  == Head #i\n  Text of #i.\n]\n", 5),
        ("#table(columns: 2, ..csv(\"d.csv\").flatten())\n", 5),
        ("#raw(read(\"d.csv\"), block: true)\n", 5),
        (
            "#table(\n  table.header([H]),\n  ..range(60).map(i => [Cell #i]),\n)\n",
            5,
        ),
        (
            "#for i in range(20) [#figure(rect[F], caption: [Cap #i])]\n",
            5,
        ),
        (float, 1),
        ("== The last heading\n", 1),
        ("= The only line\n", 0),
    ];
    let outline = "#outline()\n#outline(target: figure)\n";
    let backs = [
        ("no list", String::new()),
        ("a list", format!("Words.\n#pagebreak()\n{outline}")),
        ("a list at once", outline.to_string()),
    ];
    let mut wrong = Vec::new();
    for (n, (end, least)) in ends.iter().enumerate() {
        for (k, (what, back)) in backs.iter().enumerate() {
            let chapter = match *least {
                0 => end.to_string(),
                _ => format!("= Chapter\n{rows}{end}"),
            };
            let text = format!("{head}#include \"a.typ\"\n#pagebreak()\n{back}");
            let alone = format!("{head}#include \"a.typ\"\n");
            let key = 200 + 10 * n as u64 + 2 * k as u64;
            let files = [("a.typ", chapter.as_str()), ("d.csv", csv.as_str())];
            let (_bare, one) = project(&h, key, &[("main.typ", &alone), files[0], files[1]]);
            let (dir, snap) = project(&h, key + 1, &[("main.typ", &text), files[0], files[1]]);
            let flow = snap.files[&dir.join("a.typ")][0].iter().rfind(|a| a.flow);
            let got = flow.unwrap().end_page;
            let want = one.pages.len() as u32 - 1;
            assert!(want >= *least, "{end:?} runs to {want}");
            println!("{end:?}, {what}: {got}, should be {want}");
            if got != want {
                wrong.push((*end, *what, got, want));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_chapter_written_as_a_let_has_its_part() {
    let h = harness(false);
    let main = "#set page(width: 200pt, height: 120pt)\n#import \"a.typ\": intro\n#import \"t.typ\": mark, box2\nWords.\n#pagebreak()\n#intro\n#mark #box2[x]\n";
    let intro = format!(
        "#let intro = [\n  = Intro\n\n{}]\n",
        "  Some words.\n\n".repeat(12)
    );
    let marks = "#let mark = [\n  My *mark*\n]\n#let box2(b) = [\n  Box:\n  #b\n]\n";
    let (dir, snap) = project(
        &h,
        190,
        &[("main.typ", main), ("a.typ", &intro), ("t.typ", marks)],
    );
    let part = &snap.files[&dir.join("a.typ")];
    assert_eq!(part.len(), 1);
    assert!(part[0][0].page == 1 && part[0][part[0].len() - 1].end_page > 1);
    assert!(snap.files[&dir.join("t.typ")].is_empty());
}
