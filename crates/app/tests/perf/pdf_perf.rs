use crate::bignote_perf::status_mb;
use crate::common::*;
use crate::general::{frame, stats};
use egui::{Event, Modifiers, Pos2};
use iron_sheets::command::Command;
use iron_sheets::preview::typst::ExportFormat;
use iron_sheets_core::config::{MdPreviewEngine, ViewMode};
use iron_sheets_core::workspace::{PdfView, PdfZoom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

type H = egui_kittest::Harness<'static, Slot>;

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

fn photo(w: u32, h: u32, seed: u32) -> image::RgbImage {
    image::RgbImage::from_fn(w, h, |x, y| {
        let n = (x.wrapping_mul(2_654_435_761) ^ y.wrapping_mul(40_503 + seed)) >> 27;
        image::Rgb([
            (u64::from(x) * 255 / u64::from(w)) as u8 ^ n as u8,
            (u64::from(y) * 255 / u64::from(h)) as u8,
            (((x ^ y) + seed) & 0xff) as u8,
        ])
    })
}

fn pdf(objects: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut at = Vec::new();
    for (i, o) in objects.iter().enumerate() {
        at.push(out.len());
        out.extend(format!("{} 0 obj\n", i + 1).bytes());
        out.extend(o);
        out.extend(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1).bytes());
    for a in &at {
        out.extend(format!("{a:010} 00000 n \n").bytes());
    }
    let n = at.len() + 1;
    out.extend(format!("trailer\n<< /Size {n} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").bytes());
    out
}

fn stream(dict: &str, data: &[u8]) -> Vec<u8> {
    let mut o = format!("<< {dict} /Length {} >>\nstream\n", data.len()).into_bytes();
    o.extend(data);
    o.extend(b"\nendstream");
    o
}

pub(crate) fn text_pdf(pages: usize) -> Vec<u8> {
    let kids: Vec<_> = (0..pages).map(|i| format!("{} 0 R", 4 + 2 * i)).collect();
    let mut o = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {pages} >>",
            kids.join(" ")
        )
        .into_bytes(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
    ];
    for i in 0..pages {
        o.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R >>", 5 + 2 * i).into_bytes());
        let mut s = format!(
            "BT /F1 10 Tf 13 TL 56 780 Td (Page {} topic{}) Tj T*\n",
            i + 1,
            i % 50
        );
        for l in 0..54 {
            s += &format!(
                "(Line {l} of page {i}: lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod) Tj T*\n"
            );
        }
        s += "ET";
        o.push(stream("", s.as_bytes()));
    }
    pdf(&o)
}

fn photo_pdf(pages: usize) -> Vec<u8> {
    const PHOTOS: usize = 4;
    let kids: Vec<_> = (0..pages)
        .map(|i| format!("{} 0 R", 3 + PHOTOS + 2 * i))
        .collect();
    let mut o = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {pages} >>",
            kids.join(" ")
        )
        .into_bytes(),
    ];
    for k in 0..PHOTOS {
        let mut jpg = std::io::Cursor::new(Vec::new());
        photo(4000, 3000, k as u32)
            .write_to(&mut jpg, image::ImageFormat::Jpeg)
            .expect("jpeg");
        o.push(stream("/Type /XObject /Subtype /Image /Width 4000 /Height 3000 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode", jpg.get_ref()));
    }
    for i in 0..pages {
        o.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /XObject << /I {} 0 R >> >> /Contents {} 0 R >>", 3 + i % PHOTOS, 4 + PHOTOS + 2 * i).into_bytes());
        o.push(stream("", b"q 500 0 0 375 47 400 cm /I Do Q"));
    }
    pdf(&o)
}

fn open(h: &mut H, p: &Path) {
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: p.to_path_buf(),
        new_tab: true,
        line: None,
    });
}

fn until(h: &mut H, what: &str, mut done: impl FnMut(&mut H) -> bool) -> (f64, f64) {
    let (t, mut longest) = (Instant::now(), Duration::ZERO);
    loop {
        longest = longest.max(frame(h, vec![]));
        if done(h) {
            return (ms(t.elapsed()), ms(longest));
        }
        assert!(t.elapsed().as_secs() < 120, "{what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn rest(h: &mut H) -> (f64, f64) {
    let t = Instant::now();
    let mut busy = t;
    let (_, longest) = until(h, "pdf at rest", |h| {
        if h.state_mut().app().state.ui.pdf_preview.in_flight() > 0 {
            busy = Instant::now();
        }
        busy.elapsed() > Duration::from_millis(200)
    });
    (ms(busy - t), longest)
}

fn tab(h: &mut H) -> u64 {
    let st = &h.state_mut().app().state;
    st.tabs.active_tab().expect("tab").id
}

fn textures_mb(h: &H) -> f64 {
    let m = h.ctx.tex_manager();
    let m = m.read();
    let bytes: usize = m
        .allocated()
        .map(|(_, t)| t.resolution[0] * t.resolution[1] * t.bytes_per_pixel)
        .sum();
    bytes as f64 / 1048576.0
}

fn painted(h: &mut H) -> usize {
    let ctx = h.ctx.clone();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            Pos2::ZERO,
            egui::vec2(1100.0, 720.0),
        )),
        max_texture_side: Some(16_384),
        ..Default::default()
    };
    let slot = h.state_mut();
    let mut out = ctx.run_ui(input, |ui| slot.app().frame(ui));
    out.textures_delta.clear();
    let mut seen: Vec<_> = ctx
        .tessellate(out.shapes, out.pixels_per_point)
        .into_iter()
        .filter_map(|c| match c.primitive {
            egui::epaint::Primitive::Mesh(m) => Some(m.texture_id),
            _ => None,
        })
        .filter(|t| *t != egui::TextureId::default())
        .collect();
    seen.sort_unstable();
    seen.dedup();
    seen.len()
}

fn wheel(dy: f32, modifiers: Modifiers) -> Event {
    Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, dy),
        modifiers,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
    }
}

fn started(fx: &Fx) -> H {
    let mut h = harness(fx.opts(vec![fx.notes()]));
    painted(&mut h);
    until(&mut h, "start", |h| {
        !h.state_mut().app().state.indexer.status().scanning
    });
    h
}

fn view(h: &mut H, p: &Path, page: f32, zoom: PdfZoom, thumbs: bool) {
    let id = tab(h);
    let at = PdfView {
        zoom,
        page,
        invert: false,
        x: 0.0,
    };
    let ui = &mut h.state_mut().app().state.ui;
    ui.pdf_preview.adopt(id, p, at, thumbs);
}

#[test]
fn pdf_view() {
    let fx = Fx::new();
    let files = [
        ("small", text_pdf(3)),
        ("600 pages", text_pdf(600)),
        ("40 photos of 12 MP", photo_pdf(40)),
    ]
    .map(|(name, bytes)| {
        let p = fx.notes().join(format!("{name}.pdf"));
        std::fs::write(&p, bytes).expect("write");
        (name, p)
    });
    let mut h = started(&fx);
    for (name, p) in &files {
        let before = status_mb("RssAnon:");
        open(&mut h, p);
        let known = until(&mut h, "pages known", |h| {
            h.state_mut()
                .app()
                .state
                .ui
                .pdf_preview
                .page_count(p)
                .is_some()
        });
        let first = until(&mut h, "first page", |h| {
            h.state_mut()
                .app()
                .state
                .ui
                .pdf_preview
                .cached_page_textures(p)
                > 0
        });
        let all = rest(&mut h);
        eprintln!(
            "PDF {name}: layout after {:.1} ms, first page {:.1} ms later, all at rest {:.1} ms later; longest frame {:.2} ms",
            known.0,
            first.0,
            all.0,
            known.1.max(first.1).max(all.1)
        );

        let c = Pos2::new(700.0, 400.0);
        frame(&mut h, vec![Event::PointerMoved(c)]);
        let mut v = Vec::new();
        for _ in 0..200 {
            v.push(frame(&mut h, vec![wheel(-400.0, Modifiers::NONE)]));
            std::thread::sleep(Duration::from_millis(8));
        }
        let still = rest(&mut h);
        eprintln!(
            "PDF {name}: wheel frames {}; pages there {:.1} ms after the stop",
            stats(v),
            still.0
        );

        view(&mut h, p, 1.0, PdfZoom::FitWidth, false);
        let jump = rest(&mut h);
        let mut v = Vec::new();
        for _ in 0..30 {
            v.push(frame(&mut h, vec![Event::Zoom(1.05)]));
            std::thread::sleep(Duration::from_millis(8));
        }
        let sharp = rest(&mut h);
        eprintln!(
            "PDF {name}: back to page 2 {:.1} ms; zoom frames {}, sharp after {:.1} ms (longest {:.2})",
            jump.0,
            stats(v),
            sharp.0,
            sharp.1
        );
        view(&mut h, p, 1.0, PdfZoom::Scale(4.0), false);
        let sharp = rest(&mut h);
        let mut longest = 0.0f64;
        for page in 1..40 {
            view(&mut h, p, page as f32, PdfZoom::Scale(4.0), false);
            longest = longest.max(rest(&mut h).1);
        }
        eprintln!(
            "PDF {name}: 400% sharp after {:.1} ms; 40 pages seen: textures {:.0} MB, longest frame {longest:.2} ms",
            sharp.0,
            textures_mb(&h)
        );
        view(&mut h, p, 1.0, PdfZoom::FitWidth, true);
        let first = until(&mut h, "a frame", |_| true);
        let thumbs = rest(&mut h);
        eprintln!(
            "PDF {name}: thumbnails {:.1} ms, longest frame {:.2} ms",
            thumbs.0,
            thumbs.1.max(first.1)
        );
        let id = tab(&mut h);
        h.state_mut().app().state.find_request = true;
        frame(&mut h, vec![]);
        frame(&mut h, vec![]);
        frame(&mut h, vec![Event::Text("lorem".into())]);
        let found = |h: &mut H| {
            let ui = &h.state_mut().app().state.ui;
            ui.pdf_preview.tab_find_state(id).expect("find open")
        };
        let first = until(&mut h, "first match or end", |h| {
            let f = found(h);
            f.1 > 0 || !f.2
        });
        let all = until(&mut h, "search done", |h| !found(h).2);
        let n = found(&mut h).1;
        let mut v = Vec::new();
        for _ in 0..60 {
            v.push(frame(&mut h, vec![]));
        }
        frame(&mut h, vec![Event::Text(" ipsum".into())]);
        let again = until(&mut h, "second search", |h| !found(h).2);
        eprintln!(
            "PDF {name}: search first {:.1} ms, all {n} after {:.1} ms, longest frame {:.2} ms, idle {}, a longer word {:.1} ms (longest {:.2})",
            first.0,
            first.0 + all.0,
            first.1.max(all.1),
            stats(v),
            again.0,
            again.1
        );
        rest(&mut h);
        eprintln!(
            "PDF {name}: memory {before:.0} -> {:.0} MB, textures {:.0} MB",
            status_mb("RssAnon:"),
            textures_mb(&h)
        );
    }
    let mut v = Vec::new();
    for k in 0..60 {
        h.state_mut()
            .app()
            .state
            .commands
            .push(Command::ActivateTab(k % 3));
        v.push(frame(&mut h, vec![]));
        v.push(frame(&mut h, vec![]));
        std::thread::sleep(Duration::from_millis(3));
    }
    eprintln!("PDF switching three tabs: {}", stats(v));
    let before = (status_mb("RssAnon:"), textures_mb(&h));
    for (_, p) in &files {
        let st = &mut h.state_mut().app().state;
        st.commands.push(Command::CloseTabByPath {
            path: p.clone(),
            discard: true,
        });
        frame(&mut h, vec![]);
    }
    for _ in 0..30 {
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    eprintln!(
        "PDF closed: memory {:.0} -> {:.0} MB, textures {:.0} -> {:.0} MB",
        before.0,
        status_mb("RssAnon:"),
        before.1,
        textures_mb(&h)
    );
}

#[test]
fn pictures() {
    let fx = Fx::new();
    let dir = fx.notes().join("pics");
    std::fs::create_dir_all(&dir).expect("dir");
    let small: Vec<Vec<u8>> = (0..6)
        .map(|k| {
            let mut jpg = std::io::Cursor::new(Vec::new());
            photo(1600, 1200, k)
                .write_to(&mut jpg, image::ImageFormat::Jpeg)
                .expect("jpeg");
            jpg.into_inner()
        })
        .collect();
    let mut note = String::new();
    for k in 0..300 {
        std::fs::write(dir.join(format!("p{k}.jpg")), &small[k % 6]).expect("write");
        note += &format!("## Picture {k}\n\n![[pics/p{k}.jpg]]\n\nSome text.\n\n");
    }
    let huge = dir.join("huge.jpg");
    photo(12_000, 9000, 1).save(&huge).expect("huge");
    let huge_png = dir.join("huge.png");
    photo(12_000, 9000, 2).save(&huge_png).expect("huge");
    let bad = dir.join("bad.jpg");
    std::fs::write(&bad, &small[0][..small[0].len() / 2]).expect("bad");
    let empty = dir.join("empty.png");
    std::fs::write(&empty, b"").expect("empty");
    let many = fx.notes().join("Many.md");
    std::fs::write(&many, note).expect("note");
    let big = fx.notes().join("Big.md");
    std::fs::write(&big, "# Big\n\n![[pics/huge.jpg]]\n").expect("note");
    let mut h = started(&fx);
    let shown = |h: &mut H| {
        let st = &mut h.state_mut().app().state;
        iron_sheets::perf::collect_inflight(st);
        (st.perf.inflight.iter()).all(|(k, n)| *k != "image/mermaid decodes" || *n == 0)
    };
    for mode in [ViewMode::Preview, ViewMode::Live] {
        let before = status_mb("RssAnon:");
        open(&mut h, &many);
        h.state_mut()
            .app()
            .state
            .commands
            .push(Command::SetViewMode(mode));
        let opened = until(&mut h, "note", |h| {
            h.state_mut()
                .app()
                .state
                .tabs
                .active_tab()
                .is_some_and(|t| t.path == many)
        });
        for _ in 0..3 {
            frame(&mut h, vec![]);
        }
        let first = until(&mut h, "pictures", shown);
        frame(&mut h, vec![Event::PointerMoved(Pos2::new(700.0, 400.0))]);
        let mut v = Vec::new();
        for _ in 0..200 {
            v.push(frame(&mut h, vec![wheel(-600.0, Modifiers::NONE)]));
            std::thread::sleep(Duration::from_millis(8));
        }
        let (t, mut most, mut seen) = (Instant::now(), 0, 0.0);
        let still = until(&mut h, "pictures", |h| {
            let n = painted(h);
            if n > most {
                (most, seen) = (n, ms(t.elapsed()));
            }
            shown(h)
        });
        eprintln!(
            "PICTURES 300 in a note, {mode:?}: open frame {:.2} ms, shown {:.1} ms; wheel {}; the {most} in view {seen:.1} ms after the stop, all {:.1} ms; memory {before:.0} -> {:.0} MB, textures {:.0} MB",
            opened.1,
            first.0,
            stats(v),
            still.0,
            status_mb("RssAnon:"),
            textures_mb(&h)
        );
    }
    let before = status_mb("RssAnon:");
    open(&mut h, &big);
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(ViewMode::Preview));
    for _ in 0..4 {
        frame(&mut h, vec![]);
    }
    let t = until(&mut h, "huge in a note", shown);
    eprintln!(
        "PICTURE 12000x9000 jpeg in a note: {:.1} ms, longest frame {:.2} ms, memory {before:.0} -> {:.0} MB, peak {:.0} MB",
        t.0,
        t.1,
        status_mb("RssAnon:"),
        status_mb("VmHWM:")
    );
    let camera = dir.join("camera.jpg");
    photo(6000, 4000, 3).save(&camera).expect("camera");
    for p in [&camera, &huge, &huge_png, &bad, &empty] {
        open(&mut h, p);
        let (mut busy, mut seen) = (Instant::now(), None);
        let (t0, held) = (Instant::now(), textures_mb(&h));
        let t = until(&mut h, "tab", |h| {
            let ui = &h.state_mut().app().state.ui;
            if ui.image_preview.in_flight() > 0 {
                busy = Instant::now();
            }
            if textures_mb(h) > held {
                seen.get_or_insert(ms(t0.elapsed()));
            }
            busy.elapsed() > Duration::from_millis(100)
        });
        frame(&mut h, vec![]);
        let mut v = Vec::new();
        for k in 0..60 {
            let e = if k < 30 {
                Event::Zoom(1.1)
            } else {
                wheel(-60.0, Modifiers::NONE)
            };
            v.push(frame(
                &mut h,
                vec![Event::PointerMoved(Pos2::new(700.0, 400.0)), e],
            ));
        }
        eprintln!(
            "PICTURE tab {}: seen after {:.0} ms, all {:.1} ms, longest frame {:.2} ms; zoom {}; memory {:.0} MB, peak {:.0} MB, textures {:.0} MB",
            p.file_name().unwrap().display(),
            seen.unwrap_or(f64::NAN),
            t.0 - 100.0,
            t.1,
            stats(v),
            status_mb("RssAnon:"),
            status_mb("VmHWM:"),
            textures_mb(&h)
        );
    }
    let st = &mut h.state_mut().app().state;
    let ids = st.tabs.tabs.iter().map(|t| t.id).collect();
    st.commands.push(Command::CloseTabs(ids));

    for _ in 0..40 {
        frame(&mut h, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    eprintln!(
        "PICTURES closed: memory {:.0} MB, textures {:.0} MB",
        status_mb("RssAnon:"),
        textures_mb(&h)
    );
}

fn typeset(h: &mut H, p: &Path) -> u64 {
    h.state_mut().app().state.config.md_preview_engine = MdPreviewEngine::Typst;
    until(h, "typeset", |h| {
        let st = &h.state_mut().app().state;
        let tab = st.tabs.active_tab().filter(|t| t.path == p);
        let doc = tab.and_then(|t| st.ui.typst_preview.doc_id(t.id));
        doc.is_some_and(|d| st.typst.document(d).is_some_and(|s| s.ok))
    });
    tab(h)
}

fn export(h: &mut H, id: u64, out: PathBuf) {
    let pages = None;
    let format = match out.extension().and_then(|e| e.to_str()) {
        Some("pdf") => ExportFormat::Pdf {
            standard: None,
            pages,
        },
        Some("png") => ExportFormat::Png { ppi: 144.0, pages },
        Some("svg") => ExportFormat::Svg {
            merged: false,
            pages,
        },
        Some("html") => ExportFormat::Html,
        Some("md") => ExportFormat::Markdown,
        _ => ExportFormat::Text,
    };
    let p = &h.state_mut().app().state.ui.typst_preview;
    p.export(id, out, format);
    frame(h, vec![]);
}

#[test]
fn exports() {
    let fx = Fx::new();
    std::fs::copy(fx.journal().join("picture.png"), fx.notes().join("pic.png")).expect("copy");
    let outs = fx.dir.path().join("out");
    std::fs::create_dir_all(&outs).expect("dir");
    let section = "Some *text* with $a^2 + b^2$ and `code`.\n\n- one\n- two\n\n| a | b |\n|-|-|\n| 1 | 2 |\n\n![[pic.png]]\n\n";
    let notes: Vec<(&str, PathBuf)> = [("small", 3), ("large", 700)]
        .into_iter()
        .map(|(name, n)| {
            let p = fx.notes().join(format!("{name}.md"));
            let text: String = (0..n)
                .map(|k| format!("## Part {k}\n\n{section}"))
                .collect();
            std::fs::write(&p, text).expect("note");
            (name, p)
        })
        .collect();
    let mut h = started(&fx);
    for (name, p) in &notes {
        open(&mut h, p);
        h.state_mut()
            .app()
            .state
            .commands
            .push(Command::SetViewMode(ViewMode::Preview));
        let id = typeset(&mut h, p);
        for ext in ["pdf", "html", "md", "txt", "svg", "png"] {
            let out = outs.join(format!("{name}.{ext}"));
            export(&mut h, id, out);
            let t = until(&mut h, "export", |h| {
                !h.state_mut().app().state.ui.typst_preview.exporting(id)
            });
            let said = h
                .state_mut()
                .app()
                .state
                .status
                .current()
                .map(|m| m.text.clone());
            eprintln!(
                "EXPORT {name} {ext}: {:.1} ms, longest frame {:.2} ms, memory {:.0} MB: {said:?}",
                t.0,
                t.1,
                status_mb("RssAnon:")
            );
        }
    }
}

#[test]
fn odd_files() {
    let fx = Fx::new();
    let n = fx.notes();
    let svg: String = (0..20_000)
        .map(|k| {
            format!(
                "<circle cx='{}' cy='{}' r='3' fill='#{:06x}'/>",
                k % 997,
                k % 701,
                k * 37
            )
        })
        .collect();
    let svg =
        format!("<svg xmlns='http://www.w3.org/2000/svg' width='1000' height='700'>{svg}</svg>");
    std::fs::write(n.join("many.svg"), svg).expect("svg");
    let mut gif = image::codecs::gif::GifEncoder::new(
        std::fs::File::create(n.join("move.gif")).expect("gif"),
    );
    for k in 0..60 {
        let img = image::DynamicImage::ImageRgb8(photo(800, 600, k)).into_rgba8();
        gif.encode_frame(image::Frame::new(img)).expect("frame");
    }
    drop(gif);
    std::fs::write(n.join("empty.pdf"), b"").expect("pdf");
    let whole = text_pdf(50);
    std::fs::write(n.join("half.pdf"), &whole[..whole.len() / 2]).expect("pdf");
    let mut h = started(&fx);
    for name in ["empty.pdf", "half.pdf", "many.svg", "move.gif"] {
        let p = n.join(name);
        let before = textures_mb(&h);
        open(&mut h, &p);
        let t = until(&mut h, name, |h| {
            iron_sheets::perf::collect_inflight(&mut h.state_mut().app().state);
            let st = &h.state_mut().app().state;
            st.tabs.active_tab().is_some_and(|t| t.path == p)
                && st.perf.inflight.iter().all(|(_, n)| *n == 0)
                && (name.ends_with("pdf") || textures_mb(h) > before)
        });
        let v = (0..120)
            .map(|_| {
                std::thread::sleep(Duration::from_millis(5));
                frame(&mut h, vec![])
            })
            .collect();
        eprintln!(
            "ODD {name}: {:.1} ms, longest frame {:.2} ms; frames after {}; textures {:.0} MB",
            t.0,
            t.1,
            stats(v),
            textures_mb(&h)
        );
    }
    let note = n.join("gone.md");
    std::fs::write(&note, "# Gone\n\n![[nowhere.png]]\n").expect("note");
    open(&mut h, &note);
    let id = typeset(&mut h, &note);
    let is_dir = fx.dir.path().join("folder.pdf");
    std::fs::create_dir_all(&is_dir).expect("dir");
    for out in [
        fx.dir.path().join("gone.pdf"),
        fx.dir.path().join("gone.html"),
        fx.dir.path().join("no such folder").join("a.pdf"),
        is_dir,
    ] {
        export(&mut h, id, out);
        until(&mut h, "export", |h| {
            !h.state_mut().app().state.ui.typst_preview.exporting(id)
        });
        frame(&mut h, vec![]);
        let said = h
            .state_mut()
            .app()
            .state
            .status
            .current()
            .map(|m| m.text.clone());
        eprintln!("ODD export: {said:?}");
    }
}
