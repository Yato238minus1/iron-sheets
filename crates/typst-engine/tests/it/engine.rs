use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use iron_sheets_typst::{
    DocSnapshot, Engine, EngineConfig, ExportFormat, IdeAnswer, IdeAsk, IdeReply, IdeRequest,
    MathRequest, MathState, PageState, SourceTarget, TypTok, highlight, symbols,
};

struct Harness {
    engine: Engine,
    count: Arc<(Mutex<u64>, Condvar)>,
    notified: Arc<AtomicUsize>,
}

fn harness(system_fonts: bool) -> Harness {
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

    fn doc(&self, id: u64, version: u64) -> Arc<DocSnapshot> {
        self.wait(|| self.engine.document(id).filter(|s| s.version >= version))
    }
}

fn tmp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "iron-sheets-typst-test-{}-{name}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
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

#[cfg(feature = "pdf")]
#[test]
fn pdf_export() {
    let h = harness(false);
    let dir = tmp_dir("pdf");
    h.engine.export_pdf(9, dir.join("none.pdf"));
    assert!(h.wait(|| h.engine.take_export_result(9)).is_err());
    h.engine.set_document(1, None, None, DOC.to_string(), 1);
    h.doc(1, 1);
    let out = dir.join("out.pdf");
    h.engine.export_pdf(1, out.clone());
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
        .set_document(1, Some(main), Some(dir), text.to_string(), 3);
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
        let (version, bytes) = h.wait(|| h.engine.pdf(7).filter(|p| p.0 == v));
        assert_eq!(version, v);
        let bytes = bytes.expect("export works");
        assert!(bytes.starts_with(b"%PDF"), "a PDF file");
    }
    h.engine.close_document(7);
    assert!(h.engine.pdf(7).is_none(), "closed documents export nothing");
}

const EXPORT_DOC: &str = "= Intro\n\nSome *bold* and _emph_ text with a #link(\"https://example.com\")[link].\n\n- one\n- two\n  - nested\n\n#table(columns: 2, [a], [b], [c], [d])\n\n$ x^2 + y^2 = z^2 $\n\n#pagebreak()\n\n= Second\n\nInline $a + b$ math.\n\n```rust\nfn main() {}\n```\n";

fn exported(h: &Harness, id: u64, out: PathBuf, format: ExportFormat) -> PathBuf {
    h.engine.export(id, out, format);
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
    let dir = std::env::temp_dir().join(format!("isheets-md-starts-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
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
fn a_document_reads_open_buffers_and_reports_lines_and_errors_per_file() {
    let h = harness(false);
    let dir = tmp_dir("files");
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
    assert_eq!(lines(&snap.anchors), [1], "anchors of the main file");
    assert_eq!(snap.files[&main], snap.anchors);
    assert_eq!(lines(&snap.files[&ch]), [0, 2], "lines of the open buffer");
    assert!(!snap.files.contains_key(&other), "only files it reads");
    let snap = set(2, None, "ok\n#nosuchfn()\n");
    let err = snap.diagnostics.iter().find(|d| d.error).unwrap();
    assert_eq!((err.file.as_ref(), err.line), (Some(&ch), 1), "{err:?}");
    assert_eq!(lines(&snap.files[&ch]), [0, 2], "the last good lines stay");
    let snap = set(3, Some("#nosuchfn()\n"), "ok\n");
    let err = snap.diagnostics.iter().find(|d| d.error).unwrap();
    assert_eq!((err.file.as_ref(), err.line), (None, 0), "{err:?}");
    assert!(snap.files.contains_key(&ch), "still one of its files");
    std::fs::remove_file(&main).unwrap();
    let snap = set(4, None, "ok\n");
    assert!(!snap.ok && snap.diagnostics.iter().any(|d| d.error));
    assert_eq!(h.engine.compiles(), 4);
    let _ = std::fs::remove_dir_all(&dir);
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
    let _ = std::fs::remove_dir_all(&dir);
}
