#[path = "../../../core/src/office/fixture.rs"]
pub mod fixture;

use crate::common::*;
use egui::{Event, Key, Modifiers, PointerButton, pos2};
use egui_kittest::{Harness, kittest::Queryable};
use iron_sheets::command::Command;
use iron_sheets_core::FileKind;
use std::path::{Path, PathBuf};

type H = Harness<'static, Slot>;

fn open(fx: &Fx, p: &Path) -> H {
    let mut h = harness(fx.opts(vec![fx.notes()]));
    show(&mut h, p);
    h
}

fn show(h: &mut H, p: &Path) {
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: p.to_path_buf(),
        new_tab: true,
        line: None,
    });
    ready(h);
}

fn ready(h: &mut H) {
    settle(h);
    for _ in wait_frames() {
        h.step();
        if h.state_mut().app().state.ui.sheets.in_flight() == 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    settle(h);
}

fn book(fx: &Fx) -> PathBuf {
    let p = fx.notes().join("Numbers.xlsx");
    let mut rows = String::from(
        "<row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c><c r=\"B1\" t=\"s\"><v>1</v></c></row>",
    );
    for r in 2..=300 {
        rows += &format!(
            "<row r=\"{r}\"><c r=\"A{r}\" t=\"inlineStr\"><is><t>item {r}</t></is></c><c r=\"B{r}\" s=\"1\"><v>{}</v></c><c r=\"C{r}\" s=\"2\"><v>{}</v></c></row>",
            r * 1000,
            45_000 + r
        );
    }
    let second = "<row r=\"1\"><c r=\"A1\"><v>7</v></c></row>";
    fixture::xlsx(
        &p,
        &[("Items", &rows), ("Other", second), ("Void", "")],
        &["#,##0.00", "yyyy-mm-dd"],
        &["Name", "Amount"],
    );
    p
}

fn copied(h: &mut H) -> Vec<String> {
    h.event(Event::Copy);
    h.step();
    let c = h.output().platform_output.commands.iter();
    c.filter_map(|c| match c {
        egui::OutputCommand::CopyText(t) => Some(t.clone()),
        _ => None,
    })
    .collect()
}

fn press(h: &mut H, key: Key, modifiers: Modifiers) {
    h.key_press_modifiers(modifiers, key);
    h.step();
    h.step();
}

fn click(h: &mut H, pos: egui::Pos2) {
    for pressed in [true, false] {
        h.event(Event::PointerMoved(pos));
        h.event(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
}

#[test]
fn a_workbook_opens_as_a_grid_and_copies_cells_as_tsv() {
    let fx = Fx::new();
    let p = book(&fx);
    let before = std::fs::read(&p).expect("read");
    let mut h = open(&fx, &p);
    shot(&mut h, "office-sheet");
    let grid = h.get_by_label("Spreadsheet").rect();
    click(&mut h, grid.min + egui::vec2(5.0, 5.0));
    let shift = Modifiers::SHIFT;
    press(&mut h, Key::ArrowDown, shift);
    press(&mut h, Key::ArrowRight, shift);
    press(&mut h, Key::ArrowRight, shift);
    assert_eq!(
        copied(&mut h),
        ["Name\tAmount\t\nitem 2\t2,000.00\t2023-03-17"]
    );
    press(&mut h, Key::End, Modifiers::COMMAND);
    assert_eq!(copied(&mut h), ["2024-01-09"], "the last cell");
    shot(&mut h, "office-sheet-end");
    press(&mut h, Key::A, Modifiers::COMMAND);
    assert_eq!(copied(&mut h)[0].lines().count(), 300);
    h.get_by_label("Void").click();
    settle(&mut h);
    assert!(h.query_by_label("This sheet is empty").is_some());
    h.get_by_label("Other").click();
    settle(&mut h);
    let grid = h.get_by_label("Spreadsheet").rect();
    click(&mut h, pos2(grid.min.x + 5.0, grid.min.y + 5.0));
    assert_eq!(copied(&mut h), ["7"]);
    assert_eq!(std::fs::read(&p).expect("read"), before);
}

#[test]
fn a_changed_workbook_is_read_again_and_a_broken_one_offers_the_way_out() {
    let fx = Fx::new();
    let p = fx.notes().join("Broken.xlsx");
    std::fs::write(&p, b"not a workbook").expect("write");
    let mut h = open(&fx, &p);
    assert!(h.query_by_label_contains("The file is damaged").is_some());
    assert!(h.query_by_label("Open in default app").is_some());
    shot(&mut h, "office-broken");
    fixture::xlsx(
        &p,
        &[("Good", "<row r=\"1\"><c r=\"A1\"><v>1</v></c></row>")],
        &[],
        &[],
    );
    h.get_by_label("Retry").click();
    ready(&mut h);
    let grid = h.get_by_label("Spreadsheet").rect();
    click(&mut h, grid.min + egui::vec2(5.0, 5.0));
    assert_eq!(copied(&mut h), ["1"]);
}

#[cfg(all(windows, feature = "pdf-view"))]
#[test]
fn the_exact_view_shows_the_pages_of_the_office_program() {
    use iron_sheets_ui_egui::office_exact::Pdf;
    use std::path::Path;
    fn pages(p: &Path, _: &iron_sheets_core::office::Stop) -> Pdf {
        let n = std::fs::read(p).map_err(|e| e.to_string())?.len();
        let page = ("Exact page words", (0.9, 0.9, 1.0));
        let all = vec![page; if n > 5000 { 3 } else { 2 }];
        Ok(crate::pdf::test_pdf_bytes(&all, [595.0, 842.0]).into())
    }
    let fx = Fx::new();
    let p = fx.notes().join("Letter.docx");
    let text = |n: usize| format!("<w:p><w:r><w:t>{}</w:t></w:r></w:p>", "word ".repeat(n));
    fixture::docx(&p, &text(3), &[]);
    let before = std::fs::read(&p).expect("read");
    let mut h = open(&fx, &p);
    h.state_mut().app().state.ui.office_exact.export = pages;
    let count = |h: &mut H| h.state_mut().app().state.ui.pdf_preview.page_count(&p);
    let wait = |h: &mut H, n: Option<usize>| {
        for _ in wait_frames() {
            h.step();
            if h.state_mut().app().state.ui.pdf_preview.page_count(&p) == n {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        settle(h);
    };
    assert_eq!(count(&mut h), None);
    h.get_by_label("Exact view").click();
    wait(&mut h, Some(2));
    assert_eq!(count(&mut h), Some(2));
    wait_background_idle(&mut h);
    shot(&mut h, "office-exact");
    let tab = h.state_mut().app().state.tabs.tabs[0].id;
    press(&mut h, Key::F, Modifiers::COMMAND);
    let find = h.state_mut().app().state.ui.pdf_preview.tab_find_state(tab);
    assert!(find.is_some(), "Ctrl+F searches the pages");
    assert_eq!(std::fs::read(&p).expect("read"), before);
    std::fs::write(&p, [&before[..], &[0; 6000]].concat()).expect("saved in Word");
    wait(&mut h, Some(3));
    assert_eq!(count(&mut h), Some(3), "a save in Word shows up");
    h.state_mut().app().state.ui.office_exact.export = |_, _| Err("no such program".into());
    std::fs::write(&p, &before).expect("saved again");
    for _ in wait_frames() {
        h.step();
        if h.query_by_label_contains("no such program").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        h.query_by_label_contains("Word could not show the file")
            .is_some()
    );
    assert!(h.query_by_label("Retry").is_some());
    assert_eq!(count(&mut h), Some(3), "the last good pages stay");
    h.get_by_label("Exact view").click();
    settle(&mut h);
    assert_eq!(h.state_mut().app().state.ui.office_exact.in_flight(), 0);
}

#[test]
fn a_document_shows_in_the_preview_and_is_never_written() {
    let fx = Fx::new();
    let p = fx.notes().join("My report.docx");
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(120, 60, image::Rgba([20, 120, 220, 255]))
        .write_to(&mut png, image::ImageFormat::Png)
        .expect("png");
    image::RgbaImage::from_pixel(9, 9, image::Rgba([255, 0, 0, 255]))
        .save(fx.notes().join("i.png"))
        .expect("decoy");
    let para = |style: &str, runs: &str| {
        format!("<w:p><w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr>{runs}</w:p>")
    };
    let run = |props: &str, t: &str| {
        format!("<w:r><w:rPr>{props}</w:rPr><w:t xml:space=\"preserve\">{t}</w:t></w:r>")
    };
    let cell = |t: &str| format!("<w:tc><w:p>{}</w:p></w:tc>", run("", t));
    let body = para("Heading1", &run("", "Report #1"))
        + &para(
            "",
            &(run("", "Costs $5 and $6, ")
                + &run("<w:b/>", "bold")
                + &run("", " [[not a link]] ")
                + &run("<w:i/>", "italic")),
        )
        + "<w:p><w:pPr><w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"1\"/></w:numPr></w:pPr><w:r><w:t>point</w:t></w:r></w:p>"
        + &format!(
            "<w:tbl><w:tr>{}{}</w:tr><w:tr>{}{}</w:tr></w:tbl>",
            cell("h1"),
            cell("h2"),
            cell("a|b"),
            cell("2")
        )
        + "<w:p><w:r><w:drawing><wp:extent cx=\"1143000\"/><a:blip r:embed=\"img\"/></w:drawing></w:r></w:p>";
    fixture::docx(&p, &body, png.get_ref());
    let before = std::fs::read(&p).expect("read");
    let mut h = open(&fx, &p);
    wait_background_idle(&mut h);
    shot(&mut h, "office-document");
    let st = &mut h.state_mut().app().state;
    let doc = st.docs.get(&p).expect("doc");
    assert_eq!(doc.kind, FileKind::Document);
    assert!(doc.read_only);
    let (_, parsed) = st.ui.md_preview.parsed(&p).expect("parsed");
    let kinds: Vec<String> = parsed
        .blocks
        .iter()
        .map(|b| {
            format!("{:?}", b.kind)
                .split([' ', '(', '{'])
                .next()
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    assert_eq!(
        kinds,
        ["Heading", "Paragraph", "Paragraph", "Table", "Image"],
        "{:?}",
        doc.text
    );
    let img = fx.notes().join("My report.docx/word/media/i.png");
    assert_eq!(st.ui.md_preview.texture_size(&img), Some([120, 60]));
    st.commands.push(Command::Save);
    settle(&mut h);
    assert_eq!(std::fs::read(&p).expect("read"), before);
    let status = &h.state_mut().app().state.status;
    let said = status.current().map(|m| m.text.as_str());
    assert_eq!(said, Some("This file cannot be written back"));
}

#[test]
fn a_huge_picture_inside_a_document_is_not_decoded() {
    let fx = Fx::new();
    let p = fx.notes().join("Huge.docx");
    let mut png = std::io::Cursor::new(Vec::new());
    image::GrayImage::new(9000, 8000)
        .write_to(&mut png, image::ImageFormat::Png)
        .expect("png");
    let body = "<w:p><w:r><w:drawing><a:blip r:embed=\"img\"/></w:drawing></w:r></w:p>";
    fixture::docx(&p, body, png.get_ref());
    let mut h = open(&fx, &p);
    wait_background_idle(&mut h);
    shot(&mut h, "office-huge-picture");
    let img = fx.notes().join("Huge.docx/word/media/i.png");
    let st = &mut h.state_mut().app().state;
    assert_eq!(st.ui.md_preview.texture_size(&img), None);
    assert_eq!(st.ui.md_preview.in_flight_decodes(), 0);
}

#[test]
fn a_transparent_picture_with_the_wrong_name_is_copied() {
    use iron_sheets::preview::markdown::rich::Sink;
    use std::sync::{Arc, Mutex};
    let fx = Fx::new();
    let p = fx.notes().join("Named.docx");
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(40, 20, image::Rgba([200, 10, 10, 128]))
        .write_to(&mut png, image::ImageFormat::Png)
        .expect("png");
    let body = "<w:document xmlns:w=\"w\" xmlns:r=\"r\" xmlns:a=\"a\"><w:body><w:p><w:r><w:t>text</w:t></w:r></w:p><w:p><w:r><w:drawing><a:blip r:embed=\"img\"/></w:drawing></w:r></w:p></w:body></w:document>";
    let rels = "<Relationships><Relationship Id=\"img\" Target=\"media/i.jpg\"/></Relationships>";
    fixture::archive(
        &p,
        &[
            ("word/document.xml", body.as_bytes()),
            ("word/_rels/document.xml.rels", rels.as_bytes()),
            ("word/media/i.jpg", png.get_ref()),
        ],
    );
    let mut h = open(&fx, &p);
    let got = Arc::new(Mutex::new(Vec::new()));
    let seen = got.clone();
    let st = &mut h.state_mut().app().state;
    st.ui.md_preview.rich.sink = Some(Sink {
        room: || 32 << 20,
        upgrade: Arc::new(move |r, _| {
            seen.lock().expect("lock").push((r.html, r.left_out));
            Ok(true)
        }),
    });
    st.commands.push(Command::CopyRich);
    h.step();
    for _ in wait_frames() {
        h.step();
        if !h.state_mut().app().state.ui.md_preview.rich.busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let got = got.lock().expect("lock");
    let [(html, left_out)] = got.as_slice() else {
        panic!("copied once")
    };
    assert!(html.contains("src=\"data:image/png;"), "{html}");
    assert_eq!(*left_out, 0);
}
