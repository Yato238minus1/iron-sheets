#[path = "../../../core/src/office/fixture.rs"]
pub mod fixture;

use crate::common::*;
use iron_sheets::command::Command;
use std::fmt::Write;
use std::time::Instant;

const ROWS: usize = 400_000;

#[test]
fn a_big_sheet_opens_in_the_background_and_scrolls_within_a_frame() {
    let fx = Fx::new();
    let p = fx.notes().join("Big.xlsx");
    let mut rows = String::new();
    for r in 1..=ROWS {
        let _ = write!(
            rows,
            "<row r=\"{r}\"><c r=\"A{r}\" t=\"s\"><v>{}</v></c>",
            r % 3
        );
        for (c, s) in [
            ("B", 0),
            ("C", 1),
            ("D", 1),
            ("E", 2),
            ("F", 0),
            ("G", 0),
            ("H", 1),
        ] {
            let _ = write!(
                rows,
                "<c r=\"{c}{r}\" s=\"{s}\"><v>{}.25</v></c>",
                r % 45_000
            );
        }
        rows.push_str("</row>");
    }
    fixture::xlsx(
        &p,
        &[("Big", &rows)],
        &["#,##0.00", "yyyy-mm-dd"],
        &["a", "b", "c"],
    );
    drop(rows);
    let t = Instant::now();
    let b = iron_sheets_core::office::sheet::load(&p, &Default::default()).expect("load");
    eprintln!(
        "{ROWS} rows x 8 columns, {:.1} MB on disk: read in {:.0} ms",
        std::fs::metadata(&p).expect("meta").len() as f64 / 1e6,
        t.elapsed().as_secs_f64() * 1000.0
    );
    let t = Instant::now();
    let all = b.sheets[0].tsv(0..ROWS, 0..8).expect("fits");
    eprintln!(
        "copy of all cells: {:.0} ms for {:.1} MB",
        t.elapsed().as_secs_f64() * 1000.0,
        all.len() as f64 / 1e6
    );
    drop((b, all));
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    let time = |h: &mut egui_kittest::Harness<'static, Slot>| {
        let t = Instant::now();
        h.step();
        t.elapsed().as_secs_f64() * 1000.0
    };
    let (start, mut worst) = (Instant::now(), 0f64);
    for _ in 0..10 {
        worst = worst.max(time(&mut h));
    }
    while h.state_mut().app().state.ui.sheets.in_flight() > 0 && start.elapsed().as_secs() < 60 {
        worst = worst.max(time(&mut h));
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    eprintln!(
        "open to grid: {:.0} ms, worst frame {worst:.2} ms",
        start.elapsed().as_secs_f64() * 1000.0
    );
    settle(&mut h);
    h.event(egui::Event::PointerMoved(egui::pos2(700.0, 400.0)));
    let mut ms = Vec::new();
    for _ in 0..200 {
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Page,
            delta: egui::vec2(0.0, -40.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        });
        ms.push(time(&mut h));
    }
    ms.sort_by(f64::total_cmp);
    eprintln!("scrolling: median {:.2} ms, p99 {:.2} ms", ms[100], ms[198]);
    shot(&mut h, "office-big");
    assert!(ms[100] < 16.0);
}

#[test]
fn a_long_document_converts_in_the_background() {
    let fx = Fx::new();
    let p = fx.notes().join("Long.docx");
    let mut body = String::new();
    for i in 0..20_000 {
        let _ = write!(
            body,
            "<w:p><w:r><w:t>Paragraph {i} with </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>bold</w:t></w:r><w:r><w:t> words.</w:t></w:r></w:p>"
        );
    }
    fixture::docx(&p, &body, b"");
    let t = Instant::now();
    let md = iron_sheets_core::office::document::load(&p, &Default::default()).expect("load");
    eprintln!(
        "20 000 paragraphs, {:.1} MB of Markdown: converted in {:.0} ms",
        md.len() as f64 / 1e6,
        t.elapsed().as_secs_f64() * 1000.0
    );
    assert!(md.starts_with("Paragraph 0 with **bold** words"));
}
