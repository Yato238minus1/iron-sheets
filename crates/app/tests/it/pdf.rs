use crate::common::{Fx, Slot, harness_dt, settle, shot, wait_background_idle};
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::pdf::text::PageText;
use iron_sheets_core::FileKind;
use iron_sheets_core::config::{ThemePref, ViewMode};
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub(crate) fn test_pdf_bytes(pages: &[(&str, (f32, f32, f32))], size_pt: [f32; 2]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n");
    let mut offsets = Vec::new();
    let w = size_pt[0];
    let h = size_pt[1];

    offsets.push(out.len());
    out.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");

    let kids: String = (0..pages.len())
        .map(|i| format!("{} 0 R", 4 + i * 2))
        .collect::<Vec<_>>()
        .join(" ");
    offsets.push(out.len());
    out.extend_from_slice(
        format!(
            "2 0 obj\n<< /Type /Pages /Kids [{kids}] /Count {} >>\nendobj\n",
            pages.len()
        )
        .as_bytes(),
    );

    offsets.push(out.len());
    out.extend_from_slice(
        b"3 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n",
    );

    for (i, (title, (r, g, b))) in pages.iter().enumerate() {
        let page_id = 4 + i * 2;
        let stream_id = page_id + 1;
        offsets.push(out.len());
        out.extend_from_slice(
            format!(
                "{page_id} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Resources << /Font << /F1 3 0 R >> >> /Contents {stream_id} 0 R >>\nendobj\n"
            )
            .as_bytes(),
        );
        let esc = title
            .replace('\\', "\\\\")
            .replace('(', "\\(")
            .replace(')', "\\)");
        let stream = format!(
            "{r:.2} {g:.2} {b:.2} rg 40 {y_box:.1} {box_w:.1} 96 re f \
             0.15 0.15 0.15 RG 2 w 30 30 {frame_w:.1} {frame_h:.1} re S \
             0.90 0.90 0.90 rg 48 160 {body_w:.1} 360 re f \
             0 0 0 rg BT /F1 26 Tf 56 {y_title:.1} Td ({esc}) Tj ET \
             BT /F1 16 Tf 56 {y_sub:.1} Td (Iron Sheets PDF Viewer - Page {} of {}) Tj ET",
            i + 1,
            pages.len(),
            y_box = h - 136.0,
            box_w = w - 80.0,
            frame_w = w - 60.0,
            frame_h = h - 60.0,
            body_w = w - 96.0,
            y_title = h - 98.0,
            y_sub = h - 180.0,
        );
        offsets.push(out.len());
        out.extend_from_slice(
            format!(
                "{stream_id} 0 obj\n<< /Length {} >>\nstream\n{stream}\nendstream\nendobj\n",
                stream.len()
            )
            .as_bytes(),
        );
    }

    let xref_pos = out.len();
    let count = offsets.len() + 1;
    out.extend_from_slice(format!("xref\n0 {count}\n0000000000 65535 f \n").as_bytes());
    for off in offsets {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n")
            .as_bytes(),
    );
    out
}

fn encrypted_test_pdf_bytes() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n");
    let mut offsets = Vec::new();
    offsets.push(out.len());
    out.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
    offsets.push(out.len());
    out.extend_from_slice(b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n");
    offsets.push(out.len());
    out.extend_from_slice(
        b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >>\nendobj\n",
    );
    offsets.push(out.len());
    out.extend_from_slice(
        b"4 0 obj\n<< /Filter /Standard /V 1 /R 2 /O (00000000000000000000000000000000) /U (00000000000000000000000000000000) /P -4 >>\nendobj\n",
    );
    let xref_pos = out.len();
    out.extend_from_slice(b"xref\n0 5\n0000000000 65535 f \n");
    for off in offsets {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size 5 /Root 1 0 R /Encrypt 4 0 R /ID [<0123456789ABCDEF><0123456789ABCDEF>] >>\nstartxref\n{xref_pos}\n%%EOF\n"
        )
        .as_bytes(),
    );
    out
}

fn wait_until(
    h: &mut egui_kittest::Harness<'static, Slot>,
    what: &str,
    mut cond: impl FnMut(&mut egui_kittest::Harness<'static, Slot>) -> bool,
) {
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(60) {
        h.step();
        if cond(h) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for: {what}");
}

#[test]
fn pdf_viewer_renders_navigates_zooms_thumbs_and_dark_invert() {
    let fx = Fx::new();
    let pdf_path = fx.notes().join("Guide.pdf");
    std::fs::write(
        &pdf_path,
        test_pdf_bytes(
            &[
                ("Chapter 1: Overview", (0.25, 0.55, 0.90)),
                ("Chapter 2: Details", (0.85, 0.35, 0.25)),
                ("Chapter 3: Summary", (0.25, 0.75, 0.45)),
                ("Chapter 4: Appendix", (0.65, 0.40, 0.85)),
            ],
            [612.0, 792.0],
        ),
    )
    .expect("write Guide.pdf");
    assert_eq!(FileKind::from_path(&pdf_path), FileKind::Pdf);

    let mut opts = fx.opts(vec![fx.notes()]);
    opts.config.theme = ThemePref::Light;
    let mut h = harness_dt(opts, 0.05);
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: pdf_path.clone(),
        new_tab: true,
        line: None,
    });
    wait_until(&mut h, "pdf loaded and rendered", |h| {
        let st = &h.state_mut().app().state;
        st.ui.pdf_preview.page_count(&pdf_path) == Some(4)
            && st.ui.pdf_preview.in_flight() == 0
            && st.ui.pdf_preview.cached_page_textures(&pdf_path) > 0
            && h.query_by_label("/ 4").is_some()
    });
    settle(&mut h);
    h.get_by_label("PDF · 4 pages");
    {
        let st = &mut h.state_mut().app().state;
        assert_eq!(st.tabs.active_tab().unwrap().view, ViewMode::Preview);
        let doc = st.docs.get(&pdf_path).expect("doc present");
        assert!(doc.text.is_empty());
        assert!(!doc.is_dirty());
        assert_eq!(doc.kind, FileKind::Pdf);
        st.commands.push(Command::SetViewMode(ViewMode::Source));
    }
    wait_background_idle(&mut h);
    shot(&mut h, "pdf-viewer-light");

    h.get_by_label("Next page").click();
    wait_until(&mut h, "page 2 rendered", |h| {
        h.state_mut().app().state.ui.pdf_preview.in_flight() == 0
    });
    settle(&mut h);
    assert_eq!(h.get_by_label("Page number").value().as_deref(), Some("2"));

    h.get_by_label("Page number").click();
    h.step();
    h.key_press(egui::Key::Backspace);
    h.key_press(egui::Key::Backspace);
    h.get_by_label("Page number").type_text("4");
    h.key_press(egui::Key::Enter);
    wait_until(&mut h, "page 4 rendered", |h| {
        h.state_mut().app().state.ui.pdf_preview.in_flight() == 0
    });
    settle(&mut h);
    assert_eq!(h.get_by_label("Page number").value().as_deref(), Some("4"));

    h.get_by_label("Previous page").click();
    wait_until(&mut h, "page 3 rendered", |h| {
        h.state_mut().app().state.ui.pdf_preview.in_flight() == 0
    });
    settle(&mut h);
    assert_eq!(h.get_by_label("Page number").value().as_deref(), Some("3"));

    h.get_by_label("100%").click();
    wait_until(&mut h, "100% zoom rendered", |h| {
        h.state_mut().app().state.ui.pdf_preview.in_flight() == 0
            && h.query_all_by_label("100%").count() >= 2
    });
    h.get_by_label("Zoom in").click();
    wait_until(&mut h, "125% zoom rendered", |h| {
        h.state_mut().app().state.ui.pdf_preview.in_flight() == 0
            && h.query_by_label("125%").is_some()
    });
    h.get_by_label("Zoom out").click();
    wait_until(&mut h, "zoom out rendered", |h| {
        h.state_mut().app().state.ui.pdf_preview.in_flight() == 0
            && h.query_all_by_label("100%").count() >= 2
    });
    h.get_by_label("Fit width").click();
    wait_until(&mut h, "fit width rendered", |h| {
        h.state_mut().app().state.ui.pdf_preview.in_flight() == 0
    });
    settle(&mut h);

    h.get_by_label("Thumbnails").click();
    wait_until(&mut h, "thumbnails rendered", |h| {
        h.state_mut().app().state.ui.pdf_preview.in_flight() == 0
            && h.query_by_label("Page 1").is_some()
    });
    settle(&mut h);
    shot(&mut h, "pdf-viewer-thumbs");

    h.get_by_label("Page 1").click();
    wait_until(&mut h, "thumbnail jump to page 1", |h| {
        h.state_mut().app().state.ui.pdf_preview.in_flight() == 0
    });
    settle(&mut h);
    assert_eq!(h.get_by_label("Page number").value().as_deref(), Some("1"));

    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetTheme(ThemePref::Dark));
    settle(&mut h);
    h.get_by_label("Invert").click();
    wait_until(&mut h, "dark inverted pages rendered", |h| {
        h.state_mut().app().state.ui.theme.dark
            && h.state_mut().app().state.ui.pdf_preview.in_flight() == 0
    });
    wait_background_idle(&mut h);
    shot(&mut h, "pdf-viewer-dark-invert");
}

#[test]
fn pdf_viewer_error_retry_and_encrypted_states() {
    let fx = Fx::new();
    let bad = fx.notes().join("Broken.pdf");
    std::fs::write(&bad, b"not a valid pdf").expect("write broken pdf");
    let enc = fx.notes().join("Locked.pdf");
    std::fs::write(&enc, encrypted_test_pdf_bytes()).expect("write encrypted pdf");

    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: bad.clone(),
        new_tab: true,
        line: None,
    });
    wait_until(&mut h, "corrupt error shown", |h| {
        h.query_by_label("Retry").is_some()
            && h.query_by_label_contains("Cannot open PDF:").is_some()
            && h.state_mut().app().state.ui.pdf_preview.in_flight() == 0
    });
    settle(&mut h);
    shot(&mut h, "pdf-viewer-error");

    std::fs::write(
        &bad,
        test_pdf_bytes(
            &[
                ("Recovered Page 1", (0.2, 0.6, 0.4)),
                ("Recovered Page 2", (0.3, 0.5, 0.8)),
            ],
            [612.0, 792.0],
        ),
    )
    .expect("repair pdf");
    h.get_by_label("Retry").click();
    wait_until(&mut h, "retry succeeded", |h| {
        let st = &h.state_mut().app().state;
        st.ui.pdf_preview.page_count(&bad) == Some(2)
            && st.ui.pdf_preview.in_flight() == 0
            && h.query_by_label("Retry").is_none()
    });
    settle(&mut h);

    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: enc.clone(),
        new_tab: true,
        line: None,
    });
    wait_until(&mut h, "encrypted state shown", |h| {
        h.state_mut().app().state.ui.pdf_preview.is_encrypted(&enc)
            && h.state_mut().app().state.ui.pdf_preview.in_flight() == 0
            && h.query_by_label("Encrypted PDF").is_some()
            && h.query_by_label_contains("Password-protected PDF files are not supported")
                .is_some()
    });
    settle(&mut h);
    shot(&mut h, "pdf-viewer-encrypted");
}

fn custom_pdf_bytes(pages: &[(&str, &str, (f32, f32, f32))], size_pt: [f32; 2]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n");
    let mut offsets = Vec::new();
    let w = size_pt[0];
    let h = size_pt[1];

    offsets.push(out.len());
    out.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");

    let kids: String = (0..pages.len())
        .map(|i| format!("{} 0 R", 4 + i * 2))
        .collect::<Vec<_>>()
        .join(" ");
    offsets.push(out.len());
    out.extend_from_slice(
        format!(
            "2 0 obj\n<< /Type /Pages /Kids [{kids}] /Count {} >>\nendobj\n",
            pages.len()
        )
        .as_bytes(),
    );

    offsets.push(out.len());
    out.extend_from_slice(
        b"3 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n",
    );

    for (i, (title, body, (r, g, b))) in pages.iter().enumerate() {
        let page_id = 4 + i * 2;
        let stream_id = page_id + 1;
        offsets.push(out.len());
        out.extend_from_slice(
            format!(
                "{page_id} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Resources << /Font << /F1 3 0 R >> >> /Contents {stream_id} 0 R >>\nendobj\n"
            )
            .as_bytes(),
        );
        let esc_t = title
            .replace('\\', "\\\\")
            .replace('(', "\\(")
            .replace(')', "\\)");
        let esc_b = body
            .replace('\\', "\\\\")
            .replace('(', "\\(")
            .replace(')', "\\)");
        let stream = format!(
            "{r:.2} {g:.2} {b:.2} rg 40 {y_box:.1} {box_w:.1} 96 re f \
             0.15 0.15 0.15 RG 2 w 30 30 {frame_w:.1} {frame_h:.1} re S \
             0.94 0.94 0.94 rg 48 160 {body_w:.1} 360 re f \
             0 0 0 rg BT /F1 26 Tf 56 {y_title:.1} Td ({esc_t}) Tj ET \
             BT /F1 16 Tf 56 {y_sub:.1} Td ({esc_b}) Tj ET",
            y_box = h - 136.0,
            box_w = w - 80.0,
            frame_w = w - 60.0,
            frame_h = h - 60.0,
            body_w = w - 96.0,
            y_title = h - 98.0,
            y_sub = h - 180.0,
        );
        offsets.push(out.len());
        out.extend_from_slice(
            format!(
                "{stream_id} 0 obj\n<< /Length {} >>\nstream\n{stream}\nendstream\nendobj\n",
                stream.len()
            )
            .as_bytes(),
        );
    }

    let xref_pos = out.len();
    let count = offsets.len() + 1;
    out.extend_from_slice(format!("xref\n0 {count}\n0000000000 65535 f \n").as_bytes());
    for off in offsets {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n")
            .as_bytes(),
    );
    out
}

fn drag(h: &mut egui_kittest::Harness<'static, Slot>, from: egui::Pos2, to: egui::Pos2) {
    h.event(egui::Event::PointerMoved(from));
    h.step();
    h.event(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
    for k in 1..=5 {
        let p = from + (to - from) * (k as f32 / 5.0);
        h.event(egui::Event::PointerMoved(p));
        h.step();
    }
    h.event(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
    settle(h);
}

fn copied_texts(h: &egui_kittest::Harness<'static, Slot>) -> Vec<String> {
    h.output()
        .platform_output
        .commands
        .iter()
        .filter_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
        .collect()
}

fn phrase_screen_span(
    pt: &PageText,
    page_rect: egui::Rect,
    phrase: &str,
) -> (egui::Pos2, egui::Pos2) {
    let b0 = pt.text.find(phrase).expect("phrase present in page text");
    let c0 = pt.text[..b0].chars().count();
    let c1 = c0 + phrase.chars().count();
    let r0 = PageText::rect_to_screen(pt.chars[c0].rect, page_rect, pt.page_size_pt);
    let r1 = PageText::rect_to_screen(pt.chars[c1 - 1].rect, page_rect, pt.page_size_pt);
    (
        egui::pos2(r0.left() + 1.0, r0.center().y),
        egui::pos2(r1.right() - 1.0, r1.center().y),
    )
}

#[test]
fn pdf_text_selection_and_copy() {
    let fx = Fx::new();
    let pdf_path = fx.notes().join("SelectCopy.pdf");
    std::fs::write(
        &pdf_path,
        custom_pdf_bytes(
            &[
                (
                    "Alpha Overview",
                    "Iron Sheets PDF Viewer - First Page Body",
                    (0.75, 0.85, 0.96),
                ),
                ("Beta Details", "Second Page Content", (0.85, 0.92, 0.82)),
            ],
            [612.0, 792.0],
        ),
    )
    .expect("write SelectCopy.pdf");

    let mut opts = fx.opts(vec![fx.notes()]);
    opts.config.theme = ThemePref::Light;
    let mut h = harness_dt(opts, 0.05);
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: pdf_path.clone(),
        new_tab: true,
        line: None,
    });

    let mut tab_id = 0u64;
    wait_until(&mut h, "pdf loaded with text layer", |h| {
        let st = &h.state_mut().app().state;
        tab_id = st.tabs.active_tab().map_or(0, |t| t.id);
        st.ui.pdf_preview.page_count(&pdf_path) == Some(2)
            && st.ui.pdf_preview.in_flight() == 0
            && st.ui.pdf_preview.page_text(&pdf_path, 0).is_some()
            && st.ui.pdf_preview.tab_page_rect(tab_id, 0).is_some()
    });
    settle(&mut h);

    let (from, to) = {
        let st = &h.state_mut().app().state;
        let pt = st
            .ui
            .pdf_preview
            .page_text(&pdf_path, 0)
            .expect("page text");
        let rect = st
            .ui
            .pdf_preview
            .tab_page_rect(tab_id, 0)
            .expect("page rect");
        phrase_screen_span(&pt, rect, "Alpha Overview")
    };

    drag(&mut h, from, to);
    assert!(
        h.state_mut()
            .app()
            .state
            .ui
            .pdf_preview
            .tab_selection(tab_id)
            .is_some_and(|s| !s.is_empty()),
        "selection should be non-empty after drag"
    );
    shot(&mut h, "pdf-text-selection");

    h.event(egui::Event::ModifiersChanged(egui::Modifiers::COMMAND));
    h.step();
    h.event(egui::Event::Key {
        key: egui::Key::C,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    });
    h.step();
    assert_eq!(copied_texts(&h), vec!["Alpha Overview".to_string()]);
    h.event(egui::Event::Key {
        key: egui::Key::C,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    });
    h.step();
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.step();

    h.event(egui::Event::Copy);
    h.step();
    assert_eq!(copied_texts(&h), vec!["Alpha Overview".to_string()]);

    let word_center = {
        let st = &h.state_mut().app().state;
        let pt = st
            .ui
            .pdf_preview
            .page_text(&pdf_path, 0)
            .expect("page text");
        let rect = st
            .ui
            .pdf_preview
            .tab_page_rect(tab_id, 0)
            .expect("page rect");
        let (a, b) = phrase_screen_span(&pt, rect, "Overview");
        egui::pos2(0.5 * (a.x + b.x), a.y)
    };
    h.event(egui::Event::PointerMoved(word_center));
    h.step();
    for _ in 0..2 {
        h.event(egui::Event::PointerButton {
            pos: word_center,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
        h.event(egui::Event::PointerButton {
            pos: word_center,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    settle(&mut h);
    h.event(egui::Event::Copy);
    h.step();
    assert_eq!(copied_texts(&h), vec!["Overview".to_string()]);
}

#[test]
fn pdf_find_across_pages_highlights_and_autoscrolls() {
    let fx = Fx::new();
    let pdf_path = fx.notes().join("SearchGuide.pdf");
    std::fs::write(
        &pdf_path,
        custom_pdf_bytes(
            &[
                (
                    "Chapter 1: Needle Alpha",
                    "First page needle summary",
                    (0.78, 0.88, 0.97),
                ),
                (
                    "Chapter 2: Beta",
                    "Second page ordinary body",
                    (0.95, 0.84, 0.80),
                ),
                (
                    "Chapter 3: Gamma",
                    "Third page ordinary body",
                    (0.82, 0.93, 0.85),
                ),
                (
                    "Chapter 4: Delta",
                    "Closing Needle on final page",
                    (0.89, 0.83, 0.96),
                ),
            ],
            [612.0, 792.0],
        ),
    )
    .expect("write SearchGuide.pdf");

    let mut opts = fx.opts(vec![fx.notes()]);
    opts.config.theme = ThemePref::Light;
    let mut h = harness_dt(opts, 0.05);
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: pdf_path.clone(),
        new_tab: true,
        line: None,
    });

    let mut tab_id = 0u64;
    wait_until(&mut h, "search guide pdf loaded", |h| {
        let st = &h.state_mut().app().state;
        tab_id = st.tabs.active_tab().map_or(0, |t| t.id);
        st.ui.pdf_preview.page_count(&pdf_path) == Some(4)
            && st.ui.pdf_preview.in_flight() == 0
            && st.ui.pdf_preview.cached_page_textures(&pdf_path) > 0
    });
    settle(&mut h);

    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
    settle(&mut h);
    assert!(h.query_by_label("Find in PDF").is_some());

    h.event(egui::Event::Text("needle".into()));
    wait_until(&mut h, "all pages scanned for needle", |h| {
        let st = &h.state_mut().app().state;
        st.ui.pdf_preview.in_flight() == 0
            && st.ui.pdf_preview.tab_find_state(tab_id) == Some((1, 3, false))
            && h.query_by_label("1 / 3").is_some()
    });
    wait_background_idle(&mut h);
    shot(&mut h, "pdf-text-find-p1");

    h.key_press(egui::Key::Enter);
    settle(&mut h);
    assert_eq!(
        h.state_mut()
            .app()
            .state
            .ui
            .pdf_preview
            .tab_find_state(tab_id),
        Some((2, 3, false))
    );
    assert!(h.query_by_label("2 / 3").is_some());

    h.key_press(egui::Key::F3);
    wait_until(&mut h, "auto-scrolled to page 4 match", |h| {
        let ready = {
            let st = &h.state_mut().app().state;
            st.ui.pdf_preview.in_flight() == 0
                && st.ui.pdf_preview.tab_find_state(tab_id) == Some((3, 3, false))
                && st.ui.pdf_preview.page_text(&pdf_path, 3).is_some()
        };
        ready && h.get_by_label("Page number").value().as_deref() == Some("4")
    });
    settle(&mut h);
    assert!(h.query_by_label("3 / 3").is_some());
    shot(&mut h, "pdf-text-find-p4");

    h.get_by_label("Previous").click();
    wait_until(&mut h, "navigated back to page 1 match 2", |h| {
        let st = &h.state_mut().app().state;
        st.ui.pdf_preview.in_flight() == 0
            && st.ui.pdf_preview.tab_find_state(tab_id) == Some((2, 3, false))
            && h.get_by_label("Page number").value().as_deref() == Some("1")
    });
    settle(&mut h);
    assert!(h.query_by_label("2 / 3").is_some());

    h.get_by_label("Aa").click();
    wait_until(&mut h, "case sensitive match count", |h| {
        h.state_mut().app().state.ui.pdf_preview.in_flight() == 0
            && h.query_by_label("0 / 0").is_some()
    });

    h.get_by_label("Aa").click();
    wait_until(&mut h, "case insensitive restored", |h| {
        h.state_mut().app().state.ui.pdf_preview.in_flight() == 0
            && h.query_by_label("1 / 3").is_some()
    });

    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert!(h.query_by_label("Find in PDF").is_none());
    assert!(
        h.state_mut()
            .app()
            .state
            .ui
            .pdf_preview
            .tab_find_state(tab_id)
            .is_none()
    );
}

#[test]
fn pdf_link_fragment_opens_target_page_and_embeds_in_preview_and_live() {
    let fx = Fx::new();
    let pdf_path = fx.notes().join("Guide.pdf");
    std::fs::write(
        &pdf_path,
        test_pdf_bytes(
            &[
                ("Chapter 1: Overview", (0.25, 0.55, 0.90)),
                ("Chapter 2: Details", (0.85, 0.35, 0.25)),
                ("Chapter 3: Summary", (0.25, 0.75, 0.45)),
                ("Chapter 4: Appendix", (0.65, 0.40, 0.85)),
            ],
            [612.0, 792.0],
        ),
    )
    .expect("write Guide.pdf");

    let host_path = fx.notes().join("Host.md");
    std::fs::write(
        &host_path,
        "# Host Note\n\nSee [[Guide.pdf#page=3]] for details.\n\n![[Guide.pdf#page=2&height=240]]\n",
    )
    .expect("write Host.md");

    let mut opts = fx.opts(vec![fx.notes()]);
    opts.config.theme = ThemePref::Light;
    let mut h = harness_dt(opts, 0.05);
    wait_until(&mut h, "index ready", |h| {
        let st = &h.state_mut().app().state;
        !st.indexer.partial() && !st.indexer.status().scanning
    });

    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: host_path.clone(),
        new_tab: true,
        line: None,
    });
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(ViewMode::Preview));
    wait_until(&mut h, "pdf embed rendered in markdown preview", |h| {
        let st = &h.state_mut().app().state;
        st.ui.pdf_preview.in_flight() == 0
            && st.ui.md_preview.textures_painted > 0
            && st.ui.md_preview.hits.iter().any(|(_, k)| k == "pdf-embed")
    });
    wait_background_idle(&mut h);
    let embed_rect = h
        .state_mut()
        .app()
        .state
        .ui
        .md_preview
        .hits
        .iter()
        .find(|(_, k)| k == "pdf-embed")
        .map(|(r, _)| *r)
        .expect("pdf-embed hit");
    assert!(
        (embed_rect.height() - 240.0).abs() < 2.0,
        "embed height should match #height=240, got {}",
        embed_rect.height()
    );
    assert!(
        (embed_rect.width() / embed_rect.height() - 612.0 / 792.0).abs() < 0.02,
        "embed should preserve page aspect ratio"
    );
    shot(&mut h, "pdf-links-preview-embed");

    h.event(egui::Event::PointerMoved(embed_rect.center()));
    h.step();
    for mods in [egui::Modifiers::NONE, egui::Modifiers::COMMAND] {
        h.event(egui::Event::ModifiersChanged(mods));
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: embed_rect.center(),
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: mods,
            });
            h.step();
        }
        h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
        settle(&mut h);
        if mods.is_none() {
            assert_eq!(
                h.state_mut().app().state.tabs.active_path(),
                Some(host_path.as_path()),
                "a plain click on the embed does not open it"
            );
        }
    }
    wait_until(&mut h, "ctrl+clicking pdf embed opens page 2", |h| {
        let ready = {
            let st = &h.state_mut().app().state;
            st.tabs.active_path() == Some(pdf_path.as_path()) && st.ui.pdf_preview.in_flight() == 0
        };
        ready
            && h.query_by_label("Page number")
                .and_then(|n| n.value())
                .as_deref()
                == Some("2")
    });
    settle(&mut h);

    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: host_path.clone(),
        new_tab: true,
        line: None,
    });
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(ViewMode::Live));
    if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
        t.pending_cursor = Some(0..0);
    }
    wait_until(&mut h, "pdf embed rendered in live mode", |h| {
        let st = &h.state_mut().app().state;
        st.tabs.active_path() == Some(host_path.as_path())
            && st.ui.pdf_preview.in_flight() == 0
            && st.ui.editor.live_painted > 0
    });
    wait_background_idle(&mut h);
    shot(&mut h, "pdf-links-live-embed");

    h.state_mut().app().state.commands.push(Command::OpenLink {
        note: "Guide.pdf".into(),
        heading: Some("page=3".into()),
        from: Some(host_path),
        new_tab: true,
    });
    wait_until(&mut h, "Guide.pdf opened at page 3", |h| {
        let ready = {
            let st = &h.state_mut().app().state;
            st.tabs.active_path() == Some(pdf_path.as_path())
                && st.ui.pdf_preview.in_flight() == 0
                && st.ui.pdf_preview.cached_page_textures(&pdf_path) > 0
        };
        ready
            && h.query_by_label("Page number")
                .and_then(|n| n.value())
                .as_deref()
                == Some("3")
    });
    wait_background_idle(&mut h);
    shot(&mut h, "pdf-links-open-page3");
}

#[test]
fn pdf_copy_link_to_page_and_selection_roundtrip() {
    let fx = Fx::new();
    let pdf_path = fx.notes().join("Paper.pdf");
    std::fs::write(
        &pdf_path,
        custom_pdf_bytes(
            &[
                (
                    "Title Page",
                    "Introductory text on page one",
                    (0.80, 0.88, 0.96),
                ),
                (
                    "Methodology Section",
                    "Second page target phrase for linking",
                    (0.95, 0.87, 0.78),
                ),
                (
                    "Conclusion",
                    "Final remarks on page three",
                    (0.82, 0.93, 0.84),
                ),
            ],
            [612.0, 792.0],
        ),
    )
    .expect("write Paper.pdf");

    let mut opts = fx.opts(vec![fx.notes()]);
    opts.config.theme = ThemePref::Light;
    let mut h = harness_dt(opts, 0.05);
    wait_until(&mut h, "index ready", |h| {
        let st = &h.state_mut().app().state;
        !st.indexer.partial() && !st.indexer.status().scanning
    });

    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: pdf_path.clone(),
        new_tab: true,
        line: None,
    });
    wait_until(&mut h, "Paper.pdf loaded", |h| {
        let st = &h.state_mut().app().state;
        st.ui.pdf_preview.page_count(&pdf_path) == Some(3) && st.ui.pdf_preview.in_flight() == 0
    });
    settle(&mut h);

    h.get_by_label("Next page").click();
    let mut tab_id = 0u64;
    wait_until(&mut h, "page 2 text extracted", |h| {
        let ready = {
            let st = &h.state_mut().app().state;
            tab_id = st.tabs.active_tab().map_or(0, |t| t.id);
            st.ui.pdf_preview.in_flight() == 0
                && st.ui.pdf_preview.page_text(&pdf_path, 1).is_some()
                && st.ui.pdf_preview.tab_page_rect(tab_id, 1).is_some()
        };
        ready && h.get_by_label("Page number").value().as_deref() == Some("2")
    });
    settle(&mut h);

    h.get_by_label("Copy link to page").click();
    h.step();
    assert!(
        copied_texts(&h).contains(&"[[Paper.pdf#page=2]]".to_string()),
        "clipboard should receive page link, got {:?}",
        copied_texts(&h)
    );
    assert!(
        h.state_mut()
            .app()
            .state
            .status
            .msgs
            .iter()
            .any(|m| m.text.contains("[[Paper.pdf#page=2]]")),
        "statusbar should confirm copied page link"
    );

    let (from, to) = {
        let st = &h.state_mut().app().state;
        let pt = st
            .ui
            .pdf_preview
            .page_text(&pdf_path, 1)
            .expect("page 2 text");
        let rect = st
            .ui
            .pdf_preview
            .tab_page_rect(tab_id, 1)
            .expect("page 2 rect");
        phrase_screen_span(&pt, rect, "target phrase")
    };
    drag(&mut h, from, to);

    h.get_by_label("Copy link to selection").click();
    h.step();
    let sel_link = copied_texts(&h)
        .into_iter()
        .find(|t| t.starts_with("[[Paper.pdf#page=2&selection="))
        .expect("selection link copied to clipboard");
    assert!(
        h.state_mut()
            .app()
            .state
            .status
            .msgs
            .iter()
            .any(|m| m.text.contains(&sel_link)),
        "statusbar should confirm copied selection link"
    );

    let note_path = fx.notes().join("Notes.md");
    std::fs::write(&note_path, format!("Ref: {sel_link}\n")).expect("write Notes.md");
    let pdf_tab_idx = h
        .state_mut()
        .app()
        .state
        .tabs
        .find(&pdf_path)
        .expect("pdf tab idx");
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::CloseTab(pdf_tab_idx));
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: note_path.clone(),
        new_tab: true,
        line: None,
    });
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(ViewMode::Preview));
    wait_until(&mut h, "Notes.md preview rendered", |h| {
        let st = &h.state_mut().app().state;
        st.tabs.active_path() == Some(note_path.as_path()) && !st.ui.md_preview.hits.is_empty()
    });
    settle(&mut h);

    let link_rect = h
        .state_mut()
        .app()
        .state
        .ui
        .md_preview
        .hits
        .iter()
        .find(|(_, l)| l.starts_with("link:"))
        .map(|(r, _)| *r)
        .expect("pasted pdf selection link hit");
    h.event(egui::Event::PointerMoved(link_rect.center()));
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: link_rect.center(),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }

    let mut reopened_tab = 0u64;
    wait_until(
        &mut h,
        "selection link reopened Paper.pdf at page 2 with selection",
        |h| {
            let ready = {
                let st = &h.state_mut().app().state;
                reopened_tab = st.tabs.active_tab().map_or(0, |t| t.id);
                st.tabs.active_path() == Some(pdf_path.as_path())
                    && st.ui.pdf_preview.in_flight() == 0
                    && st
                        .ui
                        .pdf_preview
                        .tab_selection(reopened_tab)
                        .is_some_and(|s| !s.is_empty())
            };
            ready && h.get_by_label("Page number").value().as_deref() == Some("2")
        },
    );
    settle(&mut h);
    let selected = {
        let st = &h.state_mut().app().state;
        let sel = st
            .ui
            .pdf_preview
            .tab_selection(reopened_tab)
            .expect("selection restored");
        let pt = st
            .ui
            .pdf_preview
            .page_text(&pdf_path, 1)
            .expect("page 2 text");
        let range = sel
            .page_char_range(1, pt.chars.len())
            .expect("page 2 range");
        pt.slice_for_char_range(range).to_string()
    };
    assert_eq!(selected, "target phrase");
    wait_background_idle(&mut h);
    shot(&mut h, "pdf-links-selection-roundtrip");
}

#[test]
fn a_pdf_is_drawn_again_once_after_the_window_was_dragged() {
    let fx = Fx::new();
    let pdf = fx.notes().join("One.pdf");
    let page = [("One", (0.25, 0.55, 0.90))];
    std::fs::write(&pdf, test_pdf_bytes(&page, [612.0, 792.0])).expect("write");
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    h.set_size(egui::vec2(1200.0, 720.0));
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: pdf.clone(),
        new_tab: true,
        line: None,
    });
    let drawn = |h: &mut egui_kittest::Harness<'static, Slot>| {
        let pdfs = &h.state_mut().app().state.ui.pdf_preview;
        (pdfs.in_flight() == 0).then(|| pdfs.cached_page_textures(&pdf))
    };
    wait_until(&mut h, "page drawn", |h| drawn(h) == Some(1));
    settle(&mut h);
    assert_eq!(drawn(&mut h), Some(1));
    for k in 0..40 {
        h.set_size(egui::vec2(1200.0 - 12.0 * k as f32, 720.0));
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    let during = h
        .state_mut()
        .app()
        .state
        .ui
        .pdf_preview
        .cached_page_textures(&pdf);
    assert!(during <= 2, "{during} sizes drawn while dragging");
    wait_until(&mut h, "page drawn at the last width", |h| {
        drawn(h) == Some(during + 1)
    });
}

#[test]
fn a_pdf_dragged_narrower_and_straight_back_is_not_drawn_again() {
    let fx = Fx::new();
    let pdf = fx.notes().join("One.pdf");
    let page = [("One", (0.25, 0.55, 0.90))];
    std::fs::write(&pdf, test_pdf_bytes(&page, [612.0, 792.0])).expect("write");
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    h.set_size(egui::vec2(1200.0, 720.0));
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: pdf.clone(),
        new_tab: true,
        line: None,
    });
    let drawn = |h: &mut egui_kittest::Harness<'static, Slot>| {
        let pdfs = &h.state_mut().app().state.ui.pdf_preview;
        (pdfs.in_flight() == 0).then(|| pdfs.cached_page_textures(&pdf))
    };
    wait_until(&mut h, "page drawn", |h| drawn(h) == Some(1));
    settle(&mut h);
    std::thread::sleep(Duration::from_millis(200));
    settle(&mut h);
    for w in [700.0, 1200.0] {
        h.set_size(egui::vec2(w, 720.0));
        h.step();
    }
    for _ in 0..40 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(drawn(&mut h), Some(1));
}

#[test]
fn each_pdf_reopens_at_the_page_it_was_left_on() {
    let fx = Fx::new();
    let pages = [
        ("One", (0.25, 0.55, 0.90)),
        ("Two", (0.85, 0.35, 0.25)),
        ("Three", (0.25, 0.75, 0.45)),
        ("Four", (0.65, 0.40, 0.85)),
    ];
    let guide = fx.notes().join("Guide.pdf");
    let other = fx.notes().join("Other.pdf");
    std::fs::write(&guide, test_pdf_bytes(&pages, [612.0, 792.0])).expect("write guide");
    std::fs::write(&other, test_pdf_bytes(&pages, [612.0, 792.0])).expect("write other");
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    let open = |h: &mut egui_kittest::Harness<'static, Slot>, path: &std::path::Path| {
        h.state_mut().app().state.commands.push(Command::OpenPath {
            path: path.to_path_buf(),
            new_tab: false,
            line: None,
        });
        wait_until(h, "pdf shown", |h| {
            h.state_mut().app().state.ui.pdf_preview.in_flight() == 0
                && h.query_by_label("/ 4").is_some()
        });
        settle(h);
    };
    let page = |h: &mut egui_kittest::Harness<'static, Slot>| h.get_by_label("Page number").value();
    open(&mut h, &guide);
    h.get_by_label("Page number").click();
    h.step();
    h.key_press(egui::Key::Backspace);
    h.get_by_label("Page number").type_text("3");
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    assert_eq!(page(&mut h).as_deref(), Some("3"));
    open(&mut h, &other);
    assert_eq!(
        page(&mut h).as_deref(),
        Some("1"),
        "another PDF starts at its own top"
    );
    open(&mut h, &guide);
    assert_eq!(
        page(&mut h).as_deref(),
        Some("3"),
        "reopened where it was left"
    );
    shot(&mut h, "pdf-reopened-at-page");
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::HistoryBack);
    settle(&mut h);
    assert_eq!(page(&mut h).as_deref(), Some("1"));
}

#[test]
fn pdf_zoom_invert_and_page_survive_a_restart() {
    use iron_sheets_core::workspace::{PdfView, PdfZoom};
    let fx = Fx::new();
    let pages = [
        ("One", (0.25, 0.55, 0.90)),
        ("Two", (0.85, 0.35, 0.25)),
        ("Three", (0.25, 0.75, 0.45)),
        ("Four", (0.65, 0.40, 0.85)),
    ];
    let guide = fx.notes().join("Guide.pdf");
    std::fs::write(&guide, test_pdf_bytes(&pages, [612.0, 792.0])).expect("write guide");
    let shown = |h: &mut egui_kittest::Harness<'static, Slot>| {
        wait_until(h, "pdf shown", |h| {
            h.state_mut().app().state.ui.pdf_preview.in_flight() == 0
                && h.query_by_label("/ 4").is_some()
        });
        settle(h);
    };
    let saved = |h: &mut egui_kittest::Harness<'static, Slot>| {
        let st = &h.state_mut().app().state;
        st.tabs.active_tab().and_then(|t| t.pdf)
    };
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: guide.clone(),
        new_tab: false,
        line: None,
    });
    shown(&mut h);
    h.get_by_label("Fit height").click();
    shown(&mut h);
    h.get_by_label("Invert").click();
    shown(&mut h);
    h.get_by_label("Next page").click();
    shown(&mut h);
    assert_eq!(h.get_by_label("Page number").value().as_deref(), Some("2"));
    let before = saved(&mut h).expect("pdf view recorded");
    assert_eq!((before.zoom, before.invert), (PdfZoom::FitHeight, true));
    assert!((before.page - 1.0).abs() < 0.1, "{}", before.page);
    shot(&mut h, "pdf-restart-before");
    h.state_mut().app().state.flush_session();
    drop(h);

    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    shown(&mut h);
    assert_eq!(h.get_by_label("Page number").value().as_deref(), Some("2"));
    let after: Option<PdfView> = saved(&mut h);
    assert_eq!(
        after.map(|v| (v.zoom, v.invert)),
        Some((PdfZoom::FitHeight, true))
    );
    assert!(
        h.state_mut()
            .app()
            .state
            .ui
            .pdf_preview
            .embed_invert(&guide)
    );
    shot(&mut h, "pdf-restart-after");
}

#[test]
fn professional_mode_shows_pdfs_in_their_own_colours() {
    let fx = Fx::new();
    let guide = fx.notes().join("Guide.pdf");
    std::fs::write(
        &guide,
        test_pdf_bytes(&[("Light pages", (0.25, 0.55, 0.90))], [612.0, 792.0]),
    )
    .expect("write guide");
    let mut opts = fx.opts(vec![fx.notes()]);
    opts.config.theme = ThemePref::Dark;
    let mut h = harness_dt(opts, 0.05);
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: guide.clone(),
        new_tab: false,
        line: None,
    });
    let shown = |h: &mut egui_kittest::Harness<'static, Slot>| {
        wait_until(h, "pdf shown", |h| {
            h.state_mut().app().state.ui.pdf_preview.in_flight() == 0
                && h.query_by_label("/ 1").is_some()
        });
        settle(h);
    };
    shown(&mut h);
    h.get_by_label("Invert").click();
    shown(&mut h);
    assert!(
        h.state_mut()
            .app()
            .state
            .ui
            .pdf_preview
            .embed_invert(&guide)
    );

    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::ToggleProfessional);
    shown(&mut h);
    assert!(h.state_mut().app().state.config.professional);
    {
        let st = &h.state_mut().app().state;
        assert!(!st.ui.theme.dark, "professional mode is light");
        assert!(
            !st.ui.pdf_preview.embed_invert(&guide),
            "pages and embeds are not inverted"
        );
        assert_eq!(
            st.tabs.active_tab().and_then(|t| t.pdf).map(|v| v.invert),
            Some(true),
            "the tab keeps the user's choice for later"
        );
    }
    assert!(
        h.query_by_label("Invert").is_none(),
        "no invert toggle in professional mode"
    );
    shot(&mut h, "pdf-professional-light");

    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::ToggleProfessional);
    shown(&mut h);
    assert!(
        h.state_mut()
            .app()
            .state
            .ui
            .pdf_preview
            .embed_invert(&guide)
    );
    assert!(h.query_by_label("Invert").is_some());
}

type H = egui_kittest::Harness<'static, Slot>;

type Opened = (
    Fx,
    egui_kittest::Harness<'static, Slot>,
    std::path::PathBuf,
    u64,
);

fn open_pdf(name: &str, pages: &[(&str, &str, (f32, f32, f32))]) -> Opened {
    let fx = Fx::new();
    let pdf_path = fx.notes().join(name);
    std::fs::write(&pdf_path, custom_pdf_bytes(pages, [612.0, 792.0])).expect("write pdf");
    let mut opts = fx.opts(vec![fx.notes()]);
    opts.config.theme = ThemePref::Light;
    let mut h = harness_dt(opts, 0.05);
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: pdf_path.clone(),
        new_tab: true,
        line: None,
    });
    let mut tab_id = 0u64;
    let n = pages.len();
    wait_until(&mut h, "pdf loaded", |h| {
        let st = &h.state_mut().app().state;
        tab_id = st.tabs.active_tab().map_or(0, |t| t.id);
        st.ui.pdf_preview.page_count(&pdf_path) == Some(n)
            && st.ui.pdf_preview.in_flight() == 0
            && st.ui.pdf_preview.cached_page_textures(&pdf_path) > 0
    });
    settle(&mut h);
    (fx, h, pdf_path, tab_id)
}

#[test]
fn pdf_find_without_a_text_layer_says_so() {
    let grey = (0.9, 0.9, 0.9);
    let (_fx, mut h, _p, _tab) = open_pdf("Scan.pdf", &[("", "", grey), ("", "", grey)]);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
    settle(&mut h);
    h.event(egui::Event::Text("needle".into()));
    wait_until(&mut h, "no text state", |h| {
        h.state_mut().app().state.ui.pdf_preview.in_flight() == 0
            && h.query_by_label("No text in this PDF").is_some()
    });
    settle(&mut h);
    shot(&mut h, "pdf-find-no-text");
    let (_fx, mut h, _p, _tab) = open_pdf(
        "Text.pdf",
        &[("Alpha", "body", grey), ("Beta", "body", grey)],
    );
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
    settle(&mut h);
    h.event(egui::Event::Text("needle".into()));
    wait_until(&mut h, "zero matches", |h| {
        h.state_mut().app().state.ui.pdf_preview.in_flight() == 0
            && h.query_by_label("0 / 0").is_some()
    });
    assert!(h.query_by_label("No text in this PDF").is_none());
}

#[test]
fn closing_pdf_find_keeps_the_page_of_the_match() {
    let grey = (0.9, 0.9, 0.9);
    let (_fx, mut h, _p, tab_id) = open_pdf(
        "Keep.pdf",
        &[
            ("One", "needle", grey),
            ("Two", "body", grey),
            ("Three", "body", grey),
            ("Four", "needle", grey),
        ],
    );
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
    settle(&mut h);
    h.event(egui::Event::Text("needle".into()));
    wait_until(&mut h, "both found", |h| {
        let pdf = &h.state_mut().app().state.ui.pdf_preview;
        pdf.in_flight() == 0 && pdf.tab_find_state(tab_id) == Some((1, 2, false))
    });
    h.key_press(egui::Key::Enter);
    wait_until(&mut h, "on page 4", |h| {
        h.get_by_label("Page number").value().as_deref() == Some("4")
    });
    settle(&mut h);
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert!(h.query_by_label("Find in PDF").is_none());
    assert_eq!(h.get_by_label("Page number").value().as_deref(), Some("4"));
}

#[test]
fn pdf_find_in_a_pdf_that_broke_never_claims_it_has_no_text() {
    let grey = (0.9, 0.9, 0.9);
    let (_fx, mut h, path, _tab) = open_pdf(
        "Gone.pdf",
        &[("Alpha", "body", grey), ("Beta", "body", grey)],
    );
    std::fs::write(&path, b"%PDF-1.4\nnot a pdf any more\n").expect("break the pdf");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
    settle(&mut h);
    h.event(egui::Event::Text("needle".into()));
    wait_until(&mut h, "failed state", |h| {
        h.state_mut().app().state.ui.pdf_preview.in_flight() == 0
            && h.query_by_label_contains("Cannot open PDF").is_some()
    });
    for _ in 0..20 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    shot(&mut h, "pdf-find-broken");
    assert!(h.query_by_label("No text in this PDF").is_none());
    assert!(h.query_by_label("Retry").is_some());
}

#[test]
fn pdf_arrow_keys_scroll_and_turn_pages_unless_typing() {
    let grey = (0.9, 0.9, 0.9);
    let (_fx, mut h, _p, tab_id) = open_pdf(
        "Keys.pdf",
        &[
            ("One", "body", grey),
            ("Two", "body", grey),
            ("Three", "body", grey),
            ("Four", "body", grey),
        ],
    );
    let page = |h: &mut egui_kittest::Harness<'static, Slot>| {
        h.get_by_label("Page number").value().unwrap_or_default()
    };
    let top = |h: &mut egui_kittest::Harness<'static, Slot>| {
        let pdf = &h.state_mut().app().state.ui.pdf_preview;
        pdf.last_viewport(tab_id).map_or(-1.0, |v| v.min.y)
    };
    let press = |h: &mut egui_kittest::Harness<'static, Slot>, k| {
        h.key_press(k);
        settle(h);
    };
    assert_eq!(page(&mut h), "1");
    let t0 = top(&mut h);
    press(&mut h, egui::Key::ArrowDown);
    let t1 = top(&mut h);
    assert!(t1 > t0 + 30.0, "down scrolls a line: {t0} -> {t1}");
    press(&mut h, egui::Key::ArrowUp);
    assert!((top(&mut h) - t0).abs() < 1.0, "up scrolls back");
    press(&mut h, egui::Key::PageDown);
    assert_eq!(page(&mut h), "2");
    press(&mut h, egui::Key::ArrowRight);
    assert_eq!(page(&mut h), "3", "right turns the page when it fits");
    shot(&mut h, "pdf-keys-page-3");
    press(&mut h, egui::Key::ArrowLeft);
    assert_eq!(page(&mut h), "2");
    press(&mut h, egui::Key::PageUp);
    assert_eq!(page(&mut h), "1");
    press(&mut h, egui::Key::End);
    assert_eq!(page(&mut h), "4");
    press(&mut h, egui::Key::Home);
    assert_eq!(page(&mut h), "1");
    for m in [egui::Modifiers::SHIFT, egui::Modifiers::ALT] {
        h.key_press_modifiers(m, egui::Key::End);
        h.key_press_modifiers(m, egui::Key::PageDown);
        settle(&mut h);
        assert_eq!(page(&mut h), "1", "{m:?} variants are left to others");
    }

    h.state_mut().app().state.settings.open = true;
    settle(&mut h);
    let t = top(&mut h);
    press(&mut h, egui::Key::ArrowDown);
    press(&mut h, egui::Key::End);
    h.state_mut().app().state.settings.open = false;
    settle(&mut h);
    assert_eq!(
        page(&mut h),
        "1",
        "keys go to the open settings, not the PDF"
    );
    assert!(
        (top(&mut h) - t).abs() < 1.0,
        "no scroll while settings are open"
    );

    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
    settle(&mut h);
    h.event(egui::Event::Text("body".into()));
    press(&mut h, egui::Key::End);
    press(&mut h, egui::Key::PageDown);
    assert!(h.query_by_label("Find in PDF").is_some());
    assert_eq!(
        page(&mut h),
        "1",
        "keys stay with the find field while typing"
    );
}

#[test]
fn ctrl_wheel_zoom_keeps_the_point_under_the_pointer() {
    use iron_sheets::pdf::state::{compute_page_layout, page_position};
    let fx = Fx::new();
    let pdf_path = fx.notes().join("Zoom.pdf");
    let pages: Vec<(&str, (f32, f32, f32))> = (0..4).map(|_| ("Page", (0.3, 0.5, 0.8))).collect();
    std::fs::write(&pdf_path, test_pdf_bytes(&pages, [612.0, 792.0])).expect("write pdf");
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: pdf_path.clone(),
        new_tab: true,
        line: None,
    });
    wait_until(&mut h, "pdf loaded", |h| {
        let st = &h.state_mut().app().state;
        st.ui.pdf_preview.page_count(&pdf_path) == Some(4)
            && st.ui.pdf_preview.in_flight() == 0
            && st.ui.pdf_preview.cached_page_textures(&pdf_path) > 0
            && h.query_by_label("/ 4").is_some()
    });
    settle(&mut h);
    h.get_by_label("100%").click();
    settle(&mut h);
    h.get_by_label("Next page").click();
    settle(&mut h);
    let pane = h
        .ctx
        .data(|d| d.get_temp::<(egui::Rect, u64)>(iron_sheets::app::wheel_owner_id()))
        .expect("pdf pane")
        .0;
    let tab = h.state_mut().app().state.tabs.active_tab().expect("tab").id;
    let vp = |h: &mut egui_kittest::Harness<'static, Slot>| {
        h.state_mut()
            .app()
            .state
            .ui
            .pdf_preview
            .last_viewport(tab)
            .expect("viewport")
    };
    let p = pane.min + egui::vec2(pane.width() * 0.7, pane.height() * 0.6);
    let d = p - pane.min;
    let sizes = [[612.0f32, 792.0]; 4];
    let v0 = vp(&mut h);
    let before = page_position(&compute_page_layout(&sizes, 1.0).pages, v0.min.y + d.y);
    h.event(egui::Event::PointerMoved(p));
    h.step();
    h.event(egui::Event::Zoom(1.5));
    settle(&mut h);
    let v1 = vp(&mut h);
    let after = page_position(&compute_page_layout(&sizes, 1.5).pages, v1.min.y + d.y);
    assert!(
        (after - before).abs() < 0.01,
        "page position under the pointer: {before} -> {after}"
    );
    let cx = |v: egui::Rect, w: f32| v.min.x + d.x - w.max(pane.width()) / 2.0;
    let w0 = compute_page_layout(&sizes, 1.0).max_width;
    let w1 = compute_page_layout(&sizes, 1.5).max_width;
    assert!(
        (cx(v1, w1) - cx(v0, w0) * 1.5).abs() < 2.0,
        "x under the pointer: {} -> {} ({v0:?} {v1:?} {pane:?} {w0} {w1} {d:?})",
        cx(v0, w0),
        cx(v1, w1)
    );
}

#[test]
fn arrow_keys_turn_pdf_pages_after_clicks_and_the_page_field() {
    let fx = Fx::new();
    let pages = [
        ("One", (0.25, 0.55, 0.90)),
        ("Two", (0.85, 0.35, 0.25)),
        ("Three", (0.25, 0.75, 0.45)),
        ("Four", (0.65, 0.40, 0.85)),
    ];
    let guide = fx.notes().join("Guide.pdf");
    std::fs::write(&guide, test_pdf_bytes(&pages, [612.0, 792.0])).expect("write guide");
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    settle(&mut h);
    h.get_by_label("Guide.pdf").click();
    wait_until(&mut h, "pdf shown", |h| {
        h.state_mut().app().state.ui.pdf_preview.in_flight() == 0
            && h.query_by_label("/ 4").is_some()
    });
    settle(&mut h);
    let page = |h: &mut egui_kittest::Harness<'static, Slot>| {
        settle(h);
        h.get_by_label("Page number").value()
    };
    let tab = h.state_mut().app().state.tabs.active_tab().expect("tab").id;
    let click_page = |h: &mut egui_kittest::Harness<'static, Slot>, i: usize| {
        let pos = h
            .state_mut()
            .app()
            .state
            .ui
            .pdf_preview
            .tab_page_rect(tab, i)
            .expect("page shown")
            .center();
        h.event(egui::Event::PointerMoved(pos));
        h.step();
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            h.step();
        }
        settle(h);
    };
    click_page(&mut h, 0);
    h.key_press(egui::Key::ArrowRight);
    assert_eq!(page(&mut h).as_deref(), Some("2"), "Right turns the page");
    h.key_press(egui::Key::ArrowLeft);
    assert_eq!(page(&mut h).as_deref(), Some("1"), "Left turns back");

    h.get_by_label("Page number").click();
    h.step();
    h.key_press(egui::Key::Escape);
    h.key_press(egui::Key::ArrowRight);
    assert_eq!(
        page(&mut h).as_deref(),
        Some("2"),
        "after Esc in the page field"
    );

    h.get_by_label("Page number").click();
    h.step();
    h.key_press(egui::Key::Backspace);
    h.get_by_label("Page number").type_text("3");
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    h.key_press(egui::Key::ArrowRight);
    assert_eq!(
        page(&mut h).as_deref(),
        Some("4"),
        "after Enter in the page field"
    );

    click_page(&mut h, 3);
    h.key_press(egui::Key::ArrowLeft);
    assert_eq!(page(&mut h).as_deref(), Some("3"), "after clicking a page");

    for _ in 0..6 {
        h.get_by_label("Zoom in").click();
        settle(&mut h);
    }
    wait_until(&mut h, "zoomed render", |h| {
        h.state_mut().app().state.ui.pdf_preview.in_flight() == 0
    });
    settle(&mut h);
    let x0 = h
        .state_mut()
        .app()
        .state
        .ui
        .pdf_preview
        .last_viewport(tab)
        .expect("vp")
        .min
        .x;
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::ArrowRight);
    settle(&mut h);
    let x1 = h
        .state_mut()
        .app()
        .state
        .ui
        .pdf_preview
        .last_viewport(tab)
        .expect("vp")
        .min
        .x;
    assert!(
        x1 > x0,
        "Shift+Right scrolls sideways when zoomed: {x0} -> {x1}"
    );
    let before: usize = page(&mut h).and_then(|p| p.parse().ok()).expect("page");
    h.key_press(egui::Key::ArrowRight);
    assert_eq!(
        page(&mut h),
        Some((before + 1).to_string()),
        "Right turns the page when zoomed"
    );
    shot(&mut h, "pdf-arrow-keys-zoomed");
}

#[test]
fn a_narrow_pdf_toolbar_moves_its_last_buttons_into_a_more_menu() {
    let fx = Fx::new();
    let pdf_path = fx.notes().join("Guide.pdf");
    std::fs::write(
        &pdf_path,
        test_pdf_bytes(&[("Page one", (0.25, 0.55, 0.90))], [612.0, 792.0]),
    )
    .expect("write Guide.pdf");
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    h.set_size(egui::vec2(1600.0, 700.0));
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: pdf_path.clone(),
        new_tab: true,
        line: None,
    });
    wait_until(&mut h, "pdf loaded", |h| {
        h.state_mut()
            .app()
            .state
            .ui
            .pdf_preview
            .page_count(&pdf_path)
            == Some(1)
    });
    settle(&mut h);
    assert!(h.query_by_label("Open externally").is_some(), "wide: icons");
    assert!(h.query_by_label("\u{2026}").is_none());
    h.set_size(egui::vec2(640.0, 700.0));
    settle(&mut h);
    shot(&mut h, "pdf_toolbar_narrow");
    assert!(
        h.query_by_label("Open externally").is_none(),
        "narrow: in the menu"
    );
    h.get_by_label("\u{2026}").click();
    settle(&mut h);
    shot(&mut h, "pdf_toolbar_more_menu");
    h.get_by_label("Open externally");
    h.get_by_label("Actual size (100%)").click();
    settle(&mut h);
    assert!(h.query_by_label("100%").is_some(), "zoom from the menu");
    h.get_by_label("\u{2026}").click();
    settle(&mut h);
    h.get_by_label("Find in PDF").click();
    settle(&mut h);
    assert!(h.query_by_label("\u{2026}").is_some() && h.query_by_label("Find in PDF").is_some());
}

#[test]
fn a_closed_pdf_gives_its_pages_back_except_the_one_a_note_embeds() {
    let pages: Vec<_> = (0..12).map(|_| ("Page", "text", (0.3, 0.5, 0.8))).collect();
    let (fx, mut h, pdf, _) = open_pdf("Big.pdf", &pages);
    let host = fx.notes().join("Host.md");
    std::fs::write(&host, "# Host\n\n![[Big.pdf#page=2&height=240]]\n").expect("note");
    for _ in 0..4 {
        h.key_press(egui::Key::PageDown);
        settle(&mut h);
    }
    wait_background_idle(&mut h);
    let textures = |h: &mut egui_kittest::Harness<'static, Slot>| {
        let st = &h.state_mut().app().state;
        st.ui.pdf_preview.cached_page_textures(&pdf)
    };
    let full = textures(&mut h);
    assert!(full > 2, "{full} pages drawn");
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: host,
        new_tab: true,
        line: None,
    });
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(ViewMode::Preview));
    wait_until(&mut h, "the embed is drawn", |h| {
        let st = &h.state_mut().app().state;
        st.ui.pdf_preview.in_flight() == 0
            && st.ui.md_preview.hits.iter().any(|(_, k)| k == "pdf-embed")
    });
    wait_background_idle(&mut h);
    let st = &mut h.state_mut().app().state;
    let i = st.tabs.find(&pdf).expect("the pdf tab");
    st.commands.push(Command::CloseTab(i));
    settle(&mut h);
    wait_background_idle(&mut h);
    assert_eq!(textures(&mut h), 1, "the embedded page stays");
    shot(&mut h, "pdf_closed_embed_stays");
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::CloseActiveTab);
    settle(&mut h);
    assert_eq!(textures(&mut h), 0);
}

fn many_pdfs_in(host: &str, link: impl Fn(usize) -> String) -> (Fx, H, Vec<std::path::PathBuf>) {
    let fx = Fx::new();
    let pdfs: Vec<_> = (0..9)
        .map(|i| fx.notes().join(format!("P{i}.pdf")))
        .collect();
    let page = [("Page", "text", (0.3, 0.5, 0.8))];
    for p in &pdfs {
        std::fs::write(p, custom_pdf_bytes(&page, [612.0, 792.0])).expect("pdf");
    }
    let host = fx.notes().join(host);
    std::fs::write(&host, (0..9).map(link).collect::<String>()).expect("host");
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    h.set_size(egui::vec2(1100.0, 1400.0));
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: host,
        new_tab: false,
        line: None,
    });
    st.commands.push(Command::SetViewMode(ViewMode::Preview));
    (fx, h, pdfs)
}

fn pages_of(h: &mut H, pdfs: &[std::path::PathBuf]) -> Vec<usize> {
    let p = &h.state_mut().app().state.ui.pdf_preview;
    pdfs.iter().map(|x| p.cached_page_textures(x)).collect()
}

#[test]
fn pdfs_a_note_shows_stay_loaded_however_long_they_are_shown() {
    let (_fx, mut h, pdfs) = many_pdfs_in("Host.md", |i| format!("![[P{i}.pdf#height=60]]\n\n"));
    wait_until(&mut h, "nine pages", |h| pages_of(h, &pdfs) == [1; 9]);
    wait_background_idle(&mut h);
    for _ in 0..310 {
        h.step();
    }
    let sidebar = Command::ToggleSidebar;
    h.state_mut().app().state.commands.push(sidebar);
    for i in 0..5 {
        h.step();
        assert_eq!(pages_of(&mut h, &pdfs), [1; 9], "frame {i}");
    }
}

#[test]
fn pdfs_a_web_page_shows_are_not_loaded_again_by_every_command() {
    let (_fx, mut h, pdfs) = many_pdfs_in("page.html", |i| match i {
        0 => "<p>One</p>\n<img src=\"P0.pdf\">\n".into(),
        _ => String::new(),
    });
    wait_until(&mut h, "the page", |h| pages_of(h, &pdfs[..1]) == [1]);
    wait_background_idle(&mut h);
    for i in 0..10 {
        let sidebar = Command::ToggleSidebar;
        h.state_mut().app().state.commands.push(sidebar);
        for _ in 0..4 {
            h.step();
            assert_ne!(pages_of(&mut h, &pdfs[..1]), [0], "command {i}");
        }
    }
}

#[test]
fn a_pdf_opened_from_the_palette_gets_the_keys_and_not_the_tree_row() {
    let pages: Vec<_> = (0..12).map(|_| ("Page", "text", (0.3, 0.5, 0.8))).collect();
    let (_fx, mut h, pdf, tab) = open_pdf("Big.pdf", &pages);
    h.get_by_label("Ideas.md").focus();
    settle(&mut h);
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::QuickOpen);
    settle(&mut h);
    h.event(egui::Event::Text("Big".into()));
    settle(&mut h);
    h.key_press(egui::Key::Enter);
    wait_until(&mut h, "the palette to close", |h| {
        !h.state_mut().app().state.palette.open
    });
    settle(&mut h);
    let top = |h: &mut H| {
        let p = &h.state_mut().app().state.ui.pdf_preview;
        p.last_viewport(tab).expect("shown").min.y
    };
    let before = top(&mut h);
    for key in [egui::Key::PageDown, egui::Key::Space, egui::Key::Delete] {
        h.key_press(key);
        settle(&mut h);
    }
    assert!(top(&mut h) > before + 100.0, "the pages scrolled");
    let st = &h.state_mut().app().state;
    assert_eq!(st.tabs.active_path(), Some(pdf.as_path()));
    assert!(st.dialogs.current.is_none(), "Delete asked for the row");
}

#[cfg(all(feature = "typst", feature = "pdf"))]
#[test]
fn a_typst_embed_opened_late_beside_a_pdf_gets_its_page() {
    let page = [("Page", "text", (0.3, 0.5, 0.8))];
    let (fx, mut h, _, pdf_tab) = open_pdf("Beside.pdf", &page);
    let typ = fx.notes().join("x.typ");
    std::fs::write(&typ, "= Embedded\n").expect("typ");
    let host = fx.notes().join("Host.md");
    std::fs::write(&host, "# Host\n\n![[x.typ]]\n").expect("note");
    for _ in 0..310 {
        h.step();
    }
    let st = &mut h.state_mut().app().state;
    st.commands.push(Command::OpenPath {
        path: host.clone(),
        new_tab: true,
        line: None,
    });
    st.commands.push(Command::SetViewMode(ViewMode::Preview));
    wait_until(&mut h, "the note's text", |h| {
        h.state_mut().app().state.docs.get(&host).is_some()
    });
    let st = &mut h.state_mut().app().state;
    let note = st.tabs.active_tab().expect("tab").id;
    assert_ne!(note, pdf_tab);
    st.ui.dock.layout.show(pdf_tab);
    crate::common::split_off(st, note);
    let t = Instant::now();
    while h
        .state_mut()
        .app()
        .state
        .ui
        .pdf_preview
        .typ_page_textures(&typ)
        == 0
    {
        assert!(t.elapsed() < Duration::from_secs(20), "still a placeholder");
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn arrow_keys_in_a_menu_over_a_pdf_leave_its_pages() {
    let pages: Vec<_> = (0..12).map(|_| ("Page", "text", (0.3, 0.5, 0.8))).collect();
    let (_fx, mut h, _, tab) = open_pdf("Big.pdf", &pages);
    let view = |h: &mut H| {
        let p = &h.state_mut().app().state.ui.pdf_preview;
        p.last_viewport(tab).expect("shown").min.y
    };
    let at = egui::pos2(700.0, 300.0);
    for pressed in [true, false] {
        h.event(egui::Event::PointerMoved(at));
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    settle(&mut h);
    assert!(egui::Popup::is_any_open(&h.ctx), "a menu is open");
    let before = view(&mut h);
    h.key_press(egui::Key::ArrowDown);
    settle(&mut h);
    assert_eq!(view(&mut h), before);
}

fn numbered_pdf(titles: &[String]) -> Vec<u8> {
    let pages: Vec<_> = titles
        .iter()
        .map(|t| (t.as_str(), (0.3, 0.5, 0.8)))
        .collect();
    test_pdf_bytes(&pages, [612.0, 792.0])
}

fn show_page(h: &mut egui_kittest::Harness<'static, Slot>, p: &std::path::Path, page: usize) {
    let st = &mut h.state_mut().app().state;
    let tab = st.tabs.active_tab_mut().expect("tab");
    tab.pending_pdf = Some(iron_sheets_app_core::tabs::PdfTarget {
        page: Some(page),
        selection: None,
    });
    wait_until(h, "the page is drawn", |h| {
        let st = &h.state_mut().app().state;
        let id = st.tabs.active_tab().expect("tab").id;
        let pdf = &st.ui.pdf_preview;
        pdf.page_text(p, page - 1).is_some()
            && pdf.tab_page_rect(id, page - 1).is_some()
            && pdf.in_flight() == 0
    });
}

fn page_number(h: &egui_kittest::Harness<'static, Slot>) -> Option<String> {
    h.get_by_label("Page number").value()
}

#[test]
fn a_search_goes_on_from_the_page_in_view() {
    let fx = Fx::new();
    let p = fx.notes().join("Book.pdf");
    let title = |i: usize| match i {
        1 | 30 => format!("needle {i}"),
        _ => format!("Title {i}"),
    };
    std::fs::write(&p, numbered_pdf(&(1..=40).map(title).collect::<Vec<_>>())).expect("pdf");
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: p.clone(),
        new_tab: true,
        line: None,
    });
    wait_until(&mut h, "pages known", |h| {
        h.state_mut().app().state.ui.pdf_preview.page_count(&p) == Some(40)
    });
    show_page(&mut h, &p, 1);
    show_page(&mut h, &p, 20);
    h.state_mut().app().state.find_request = true;
    h.step();
    h.step();
    h.event(egui::Event::Text("needle".into()));
    wait_until(&mut h, "search done", |h| {
        let st = &h.state_mut().app().state;
        let id = st.tabs.active_tab().expect("tab").id;
        st.ui.pdf_preview.tab_find_state(id) == Some((2, 2, false))
    });
    wait_until(&mut h, "the match after page 20", |h| {
        page_number(h).as_deref() == Some("30")
    });
    settle(&mut h);
    shot(&mut h, "pdf-search-goes-on");
    h.key_press(egui::Key::Enter);
    wait_until(&mut h, "then from the start", |h| {
        page_number(h).as_deref() == Some("1")
    });
}

#[test]
fn a_pdf_written_again_keeps_its_pages_and_place_until_the_new_ones_are_drawn() {
    let fx = Fx::new();
    let p = fx.notes().join("Paper.pdf");
    let titles = |v: &str| (1..=9).map(|i| format!("{v} {i}")).collect::<Vec<_>>();
    std::fs::write(&p, numbered_pdf(&titles("old"))).expect("pdf");
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: p.clone(),
        new_tab: true,
        line: None,
    });
    wait_until(&mut h, "pages known", |h| {
        h.state_mut().app().state.ui.pdf_preview.page_count(&p) == Some(9)
    });
    show_page(&mut h, &p, 6);
    let stays = |h: &mut egui_kittest::Harness<'static, Slot>| {
        let pdf = &h.state_mut().app().state.ui.pdf_preview;
        assert_eq!(pdf.page_count(&p), Some(9), "no placeholder");
        assert!(pdf.cached_page_textures(&p) > 0, "no blank page");
        assert_eq!(page_number(h).as_deref(), Some("6"));
    };
    let new_text = |h: &mut egui_kittest::Harness<'static, Slot>| {
        let pdf = &h.state_mut().app().state.ui.pdf_preview;
        pdf.page_text(&p, 5).is_some_and(|t| t.text.contains("new"))
    };

    let whole = numbered_pdf(&titles("new"));
    for cut in [300, whole.len() / 2] {
        std::fs::write(&p, &whole[..cut]).expect("part of a pdf");
        h.state_mut().app().state.ui.pdf_preview.invalidate(&p);
        wait_until(&mut h, "the part is read", |h| {
            stays(h);
            h.state_mut().app().state.ui.pdf_preview.in_flight() == 0
        });
    }
    std::fs::write(&p, &whole).expect("pdf");
    h.state_mut().app().state.ui.pdf_preview.invalidate(&p);
    wait_until(&mut h, "the new text", |h| {
        stays(h);
        new_text(h)
    });

    std::fs::write(&p, "broken").expect("broken pdf");
    h.state_mut().app().state.ui.pdf_preview.invalidate(&p);
    h.step();
    stays(&mut h);
    wait_until(&mut h, "a lasting error is told", |h| {
        h.query_by_label_contains("Cannot open PDF:").is_some()
    });
}

fn open_book(titles: &[String]) -> (Fx, egui_kittest::Harness<'static, Slot>, PathBuf, u64) {
    let fx = Fx::new();
    let p = fx.notes().join("Book.pdf");
    std::fs::write(&p, numbered_pdf(titles)).expect("pdf");
    let mut h = harness_dt(fx.opts(vec![fx.notes()]), 0.05);
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: p.clone(),
        new_tab: true,
        line: None,
    });
    wait_until(&mut h, "pages known", |h| {
        h.state_mut().app().state.ui.pdf_preview.page_count(&p) == Some(titles.len())
    });
    let tab = h.state_mut().app().state.tabs.active_tab().expect("tab").id;
    (fx, h, p, tab)
}

fn search_for(h: &mut egui_kittest::Harness<'static, Slot>, word: &str) {
    h.state_mut().app().state.find_request = true;
    h.step();
    h.step();
    h.event(egui::Event::Text(word.into()));
}

fn link_to(h: &mut egui_kittest::Harness<'static, Slot>, page: usize) {
    let tab = h.state_mut().app().state.tabs.active_tab_mut();
    tab.expect("tab").pending_pdf = Some(iron_sheets_app_core::tabs::PdfTarget {
        page: Some(page),
        selection: None,
    });
}

fn wheel_on(h: &mut egui_kittest::Harness<'static, Slot>, dy: f32) {
    h.event(egui::Event::PointerMoved(egui::pos2(800.0, 400.0)));
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, dy),
        modifiers: egui::Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
    });
}

#[test]
fn a_search_right_after_a_wheel_turn_still_jumps() {
    let titles: Vec<_> = (1..=40)
        .map(|i| {
            if i == 30 {
                "needle".into()
            } else {
                format!("Title {i}")
            }
        })
        .collect();
    let (_fx, mut h, _p, _tab) = open_book(&titles);
    h.state_mut().app().state.find_request = true;
    h.step();
    h.step();
    wheel_on(&mut h, -400.0);
    h.step();
    h.event(egui::Event::Text("needle".into()));
    wait_until(&mut h, "the search jumps", |h| {
        page_number(h).as_deref() == Some("30")
    });
}

#[test]
fn a_page_the_user_asks_for_wins_over_a_search_jump() {
    let long = "needle and more words ".repeat(6000);
    let title = |i: usize| match i {
        30 => long.clone(),
        _ => format!("Title {i}"),
    };
    let titles: Vec<_> = (1..=40).map(title).collect();
    for way in ["link", "thumbnail", "page field", "wheel", "small wheel"] {
        let (_fx, mut h, p, tab) = open_book(&titles);
        h.get_by_label("Thumbnails").click();
        show_page(&mut h, &p, 20);
        search_for(&mut h, "needle");
        let t = Instant::now();
        while page_number(&h).as_deref() != Some("30") {
            h.step();
            assert!(t.elapsed() < Duration::from_secs(12), "the search jumps");
        }
        let top = |h: &mut egui_kittest::Harness<'static, Slot>| {
            let pdf = &h.state_mut().app().state.ui.pdf_preview;
            pdf.last_viewport(tab).expect("shown").min.y
        };
        let before = top(&mut h);
        match way {
            "link" => link_to(&mut h, 10),
            "thumbnail" => {
                while h.query_by_label("Page 29").is_none() {
                    h.step();
                    assert!(t.elapsed() < Duration::from_secs(12), "the strip follows");
                }
                for _ in 0..8 {
                    h.step();
                }
                h.get_by_label("Page 29").click();
            }
            "page field" => {
                h.get_by_label("Page number").click();
                h.step();
                h.key_press(egui::Key::End);
                h.key_press(egui::Key::Backspace);
                h.key_press(egui::Key::Backspace);
                h.get_by_label("Page number").type_text("10");
                h.key_press(egui::Key::Enter);
            }
            "wheel" => wheel_on(&mut h, -4000.0),
            _ => wheel_on(&mut h, -200.0),
        }
        for _ in 0..8 {
            h.step();
        }
        wait_until(&mut h, "all is read", |h| {
            h.state_mut().app().state.ui.pdf_preview.in_flight() == 0
        });
        settle(&mut h);
        let (page, after) = (page_number(&h).unwrap_or_default(), top(&mut h));
        match way {
            "link" | "page field" => assert_eq!(page, "10", "{way}"),
            "thumbnail" => assert_eq!(page, "29"),
            "wheel" => assert!(after > before + 3000.0, "{way}: {before} -> {after}"),
            _ => assert!(after > before + 150.0, "{way}: {before} -> {after}"),
        }
    }
}

#[test]
fn a_late_first_match_leaves_a_user_who_moved_on() {
    let title = |i: usize| match i {
        39 => "needle".to_string(),
        _ => format!("Title {i} {}", "and more words ".repeat(1500)),
    };
    let titles: Vec<_> = (1..=40).map(title).collect();
    for way in ["link", "wheel"] {
        let (_fx, mut h, p, tab) = open_book(&titles);
        show_page(&mut h, &p, 1);
        search_for(&mut h, "needle");
        h.step();
        let found = |h: &mut egui_kittest::Harness<'static, Slot>| {
            let pdf = &h.state_mut().app().state.ui.pdf_preview;
            pdf.tab_find_state(tab).expect("search open")
        };
        assert_eq!(found(&mut h), (0, 0, true), "still reading");
        match way {
            "link" => link_to(&mut h, 5),
            _ => wheel_on(&mut h, -1700.0),
        }
        wait_until(&mut h, "search done", |h| found(h) == (1, 1, false));
        settle(&mut h);
        let page = page_number(&h).unwrap_or_default();
        assert!(
            ["2", "3", "4", "5"].contains(&page.as_str()),
            "{way}: {page}"
        );
        h.key_press(egui::Key::Enter);
        wait_until(&mut h, "Enter goes there", |h| {
            page_number(h).as_deref() == Some("39")
        });
    }
}

#[test]
fn a_pdf_written_again_with_the_search_open_does_not_move() {
    let title = |i: usize| match i % 10 {
        0 => format!("needle {i}"),
        _ => format!("Title {i}"),
    };
    let titles: Vec<_> = (1..=40).map(title).collect();
    let (_fx, mut h, p, tab) = open_book(&titles);
    show_page(&mut h, &p, 1);
    search_for(&mut h, "needle");
    let found = |h: &mut egui_kittest::Harness<'static, Slot>| {
        let pdf = &h.state_mut().app().state.ui.pdf_preview;
        pdf.tab_find_state(tab).expect("search open")
    };
    wait_until(&mut h, "the first match", |h| {
        found(h) == (1, 4, false) && page_number(h).as_deref() == Some("10")
    });
    show_page(&mut h, &p, 15);
    h.state_mut().app().state.ui.pdf_preview.invalidate(&p);
    h.step();
    wait_until(&mut h, "searched again", |h| {
        found(h) == (2, 4, false) && h.state_mut().app().state.ui.pdf_preview.in_flight() == 0
    });
    settle(&mut h);
    assert_eq!(page_number(&h).as_deref(), Some("15"));
}

#[test]
fn a_link_past_the_old_end_waits_for_the_new_page_count() {
    let titles: Vec<_> = (1..=12).map(|i| format!("Title {i}")).collect();
    let (_fx, mut h, p, _) = open_book(&titles[..9]);
    show_page(&mut h, &p, 1);
    std::fs::write(&p, numbered_pdf(&titles)).expect("pdf");
    h.state_mut().app().state.ui.pdf_preview.invalidate(&p);
    link_to(&mut h, 12);
    wait_until(&mut h, "the new pages", |h| {
        let pdf = &h.state_mut().app().state.ui.pdf_preview;
        pdf.page_count(&p) == Some(12) && pdf.in_flight() == 0
    });
    settle(&mut h);
    assert_eq!(page_number(&h).as_deref(), Some("12"));
}

#[test]
fn a_page_that_cannot_be_drawn_says_so_and_is_drawn_after_a_retry() {
    let titles: Vec<String> = (1..=3).map(|i| format!("Page {i}")).collect();
    let (_fx, mut h, path, tab) = open_book(&titles);
    wait_until(&mut h, "the first page", |h| {
        let pdf = &h.state_mut().app().state.ui.pdf_preview;
        pdf.page_text(&path, 0).is_some() && pdf.in_flight() == 0
    });
    fn pdf(h: &mut H) -> &mut iron_sheets::pdf::PdfPreview {
        &mut h.state_mut().app().state.ui.pdf_preview
    }
    let left = |h: &mut H| {
        let pdf = pdf(h);
        (pdf.in_flight(), pdf.page_text(&path, 0).is_some())
    };
    pdf(&mut h).fail_page(&path, 0, true);
    for _ in 0..10 {
        h.step();
        assert_eq!(left(&mut h), (0, false), "not asked for again");
    }
    shot(&mut h, "pdf-page-failed");
    h.get_by_label("Retry").click();
    wait_until(&mut h, "drawn after the retry", |h| left(h) == (0, true));
    assert!(h.query_by_label("Retry").is_none());

    pdf(&mut h).fail_page(&path, 0, false);
    let page = pdf(&mut h).tab_page_rect(tab, 0).expect("page");
    h.event(egui::Event::PointerMoved(
        page.left_top() + egui::vec2(60.0, 60.0),
    ));
    for _ in 0..10 {
        h.step();
        assert_eq!(left(&mut h), (0, false), "not asked for again");
    }
    assert!(
        h.query_by_label("The text of this page cannot be read")
            .is_some()
    );
    shot(&mut h, "pdf-text-failed");
    link_to(&mut h, 2);
    wait_until(&mut h, "the next page", |h| {
        pdf(h).page_text(&path, 1).is_some()
    });
    link_to(&mut h, 1);
    h.step();
    let next = pdf(&mut h).page_text(&path, 1).expect("text");
    wait_until(&mut h, "the note again", |h| {
        h.query_by_label("Retry").is_some()
    });
    h.get_by_label("Retry").click();
    wait_until(&mut h, "read after the retry", |h| left(h) == (0, true));
    link_to(&mut h, 2);
    wait_until(&mut h, "the whole file is read again", |h| {
        let now = pdf(h).page_text(&path, 1);
        now.is_some_and(|t| !std::sync::Arc::ptr_eq(&t, &next))
    });
}
