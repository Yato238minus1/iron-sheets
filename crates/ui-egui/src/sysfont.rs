use parking_lot::Mutex;
use std::sync::Arc;

pub type Missing = Arc<Mutex<Vec<&'static str>>>;

#[cfg(any(test, feature = "system-fonts"))]
mod lazy {
    use super::Missing;
    use egui::{FallbackRequest, FontFamily, FontInsert, FontProvider};
    use parking_lot::Mutex;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    };
    use unicode_script::{Script, UnicodeScript};

    pub fn has_colour_tables(font: &[u8], index: u32) -> bool {
        let be32 = |at: usize| {
            font.get(at..at + 4)
                .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize)
        };
        let base = if font.starts_with(b"ttcf") {
            match (be32(8), be32(12 + 4 * index as usize)) {
                (Some(n), Some(b)) if (index as usize) < n => b,
                _ => return false,
            }
        } else {
            0
        };
        let n = font
            .get(base + 4..base + 6)
            .map_or(0, |b| u16::from_be_bytes([b[0], b[1]]) as usize);
        (0..n).any(|i| {
            let at = base + 12 + 16 * i;
            matches!(
                font.get(at..at + 4),
                Some(b"COLR" | b"CBDT" | b"sbix" | b"SVG ")
            )
        })
    }

    pub struct Starter<P> {
        pub make: fn() -> P,
        pub started: AtomicBool,
        pub ctx: egui::Context,
        pub missing: Missing,
    }

    impl<P: FontProvider + 'static> FontProvider for Starter<P> {
        fn font_for(&self, _: &FallbackRequest<'_>) -> Option<FontInsert> {
            if self.started.swap(true, Relaxed) {
                return None;
            }
            let (make, ctx, missing) = (self.make, self.ctx.clone(), self.missing.clone());
            let _ = std::thread::Builder::new()
                .name("system-fonts".into())
                .spawn(move || {
                    let inner = make();
                    for cluster in ["a", "\u{1F680}"] {
                        inner.font_for(&FallbackRequest {
                            cluster,
                            family: &FontFamily::Proportional,
                        });
                    }
                    ctx.add_font_provider(Arc::new(Ready {
                        inner,
                        seen: Mutex::default(),
                        missing,
                    }));
                });
            None
        }
    }

    pub struct Ready<P> {
        pub inner: P,
        pub seen: Mutex<Vec<Script>>,
        pub missing: Missing,
    }

    impl<P: FontProvider> FontProvider for Ready<P> {
        fn font_for(&self, request: &FallbackRequest<'_>) -> Option<FontInsert> {
            let c = request.cluster.chars().next()?;
            let found = self
                .inner
                .font_for(request)
                .filter(|f| !has_colour_tables(f.data.bytes(), f.data.index));
            let script = c.script();
            if found.is_none()
                && !matches!(script, Script::Common | Script::Inherited | Script::Unknown)
            {
                let mut seen = self.seen.lock();
                if !seen.contains(&script) {
                    seen.push(script);
                    self.missing.lock().push(script.full_name());
                }
            }
            found
        }
    }
}

pub fn install(ctx: &egui::Context) -> Missing {
    let missing = Missing::default();
    #[cfg(feature = "system-fonts")]
    ctx.add_font_provider(Arc::new(lazy::Starter {
        make: egui_system_font_provider::SystemFontProvider::new,
        started: Default::default(),
        ctx: ctx.clone(),
        missing: missing.clone(),
    }));
    #[cfg(not(feature = "system-fonts"))]
    let _ = ctx;
    missing
}

#[cfg(test)]
mod tests {
    use super::lazy::Starter;
    use super::*;
    use egui::{FallbackRequest, FontInsert, FontProvider};
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    use std::time::{Duration, Instant};

    static HITS: AtomicUsize = AtomicUsize::new(0);
    struct Slow;
    impl FontProvider for Slow {
        fn font_for(&self, r: &FallbackRequest<'_>) -> Option<FontInsert> {
            if r.cluster == "日" {
                HITS.fetch_add(1, Relaxed);
            }
            None
        }
    }

    fn starter_ctx() -> (egui::Context, Arc<Starter<Slow>>) {
        let ctx = egui::Context::default();
        let starter = Arc::new(Starter {
            make: || {
                std::thread::sleep(Duration::from_millis(200));
                Slow
            },
            started: Default::default(),
            ctx: ctx.clone(),
            missing: Missing::default(),
        });
        ctx.add_font_provider(starter.clone());
        (ctx, starter)
    }

    fn layout(ctx: &egui::Context, text: &str) {
        let mut out = ctx.run_ui(Default::default(), |ui| {
            ui.label(text);
        });
        out.textures_delta.clear();
    }

    #[test]
    fn latin_does_not_start_the_provider() {
        let (ctx, starter) = starter_ctx();
        layout(&ctx, "plain text, 123 \u{201C}");
        assert!(!starter.started.load(Relaxed));
    }

    fn sfnt(tags: &[&[u8; 4]]) -> Vec<u8> {
        let mut f = vec![0, 1, 0, 0, 0, tags.len() as u8, 0, 0, 0, 0, 0, 0];
        for t in tags {
            f.extend_from_slice(*t);
            f.extend_from_slice(&[0; 12]);
        }
        f
    }

    #[test]
    fn colour_tables_tell_emoji_fonts_from_symbol_fonts() {
        use super::lazy::has_colour_tables;
        assert!(!has_colour_tables(&sfnt(&[b"cmap", b"glyf"]), 0));
        for colour in [b"COLR", b"CBDT", b"sbix", b"SVG "] {
            assert!(has_colour_tables(&sfnt(&[b"cmap", colour]), 0));
        }
        let (mono, emoji) = (sfnt(&[b"glyf"]), sfnt(&[b"CBDT"]));
        let mut ttc = b"ttcf\0\x01\0\0\0\0\0\x02".to_vec();
        ttc.extend_from_slice(&20u32.to_be_bytes());
        ttc.extend_from_slice(&(20 + mono.len() as u32).to_be_bytes());
        ttc.extend_from_slice(&mono);
        ttc.extend_from_slice(&emoji);
        assert!(!has_colour_tables(&ttc, 0));
        assert!(has_colour_tables(&ttc, 1));
        assert!(!has_colour_tables(&ttc, 7), "an index past the collection");
        assert!(!has_colour_tables(b"junk", 0));
        assert!(!has_colour_tables(&[], 0));
    }

    #[test]
    fn first_uncovered_char_does_not_wait_and_the_next_layout_sees_the_provider() {
        let (ctx, starter) = starter_ctx();
        let hits = &HITS;
        let t = Instant::now();
        layout(
            &ctx,
            "日本語 \u{0627}\u{0644}\u{0639}\u{0631}\u{0628}\u{064A}\u{0629}",
        );
        assert!(
            t.elapsed() < Duration::from_millis(150),
            "layout waited for the provider: {:?}",
            t.elapsed()
        );
        assert!(starter.started.load(Relaxed));
        assert_eq!(hits.load(Relaxed), 0);
        let t = Instant::now();
        while hits.load(Relaxed) == 0 && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
            layout(
                &ctx,
                "日本語 \u{0627}\u{0644}\u{0639}\u{0631}\u{0628}\u{064A}\u{0629}",
            );
        }
        assert_eq!(
            hits.load(Relaxed),
            1,
            "egui did not ask the ready provider (stale 'no font' cache)"
        );
        layout(&ctx, "日本語");
        assert_eq!(hits.load(Relaxed), 1, "negative answer asked again");
        assert_eq!(*starter.missing.lock(), ["Han", "Arabic"]);
    }

    #[cfg(feature = "system-fonts")]
    #[test]
    fn system_fonts_cover_cjk_and_arabic() {
        let ctx = egui::Context::default();
        let missing = install(&ctx);
        let font_id = egui::FontId::proportional(14.0);
        layout(&ctx, "日\u{0639}");
        let t = Instant::now();
        let has = |c: char| {
            let mut has = false;
            let mut out = ctx.run_ui(Default::default(), |ui| {
                ui.fonts_mut(|f| has = f.has_glyph(&font_id, c))
            });
            out.textures_delta.clear();
            has
        };
        while !(has('日') && has('\u{0639}')) && t.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(20));
        }
        for (c, script) in [('日', "Han"), ('\u{0639}', "Arabic")] {
            if missing.lock().contains(&script) {
                eprintln!("skipped {script}: no system font installed");
            } else {
                assert!(has(c), "{script} has a font but no glyph");
            }
        }
    }

    #[cfg(feature = "system-fonts")]
    #[test]
    #[ignore = "prints timings, depends on the installed fonts"]
    fn first_use_cost() {
        let ctx = egui::Context::default();
        install(&ctx);
        let text = "日本語のテキスト 100 KB".repeat(4000);
        for text in ["warm up", "日", &text] {
            let t = Instant::now();
            layout(&ctx, text);
            eprintln!(
                "{} bytes, first layout: {:.1} ms",
                text.len(),
                t.elapsed().as_secs_f32() * 1e3
            );
        }
        std::thread::sleep(Duration::from_secs(1));
        let t = Instant::now();
        layout(&ctx, &text);
        eprintln!(
            "relayout after ready: {:.1} ms",
            t.elapsed().as_secs_f32() * 1e3
        );
        let t = Instant::now();
        layout(&ctx, &text);
        eprintln!("again (cached): {:.1} ms", t.elapsed().as_secs_f32() * 1e3);
        let font_id = egui::FontId::proportional(14.0);
        for c in [
            '\u{1F600}',
            '\u{1F680}',
            '\u{1F6F8}',
            '\u{1F951}',
            '\u{1FAE0}',
            '\u{2714}',
            '\u{2192}',
            '\u{265E}',
        ] {
            let t = Instant::now();
            layout(&ctx, &c.to_string());
            let ms = t.elapsed().as_secs_f32() * 1e3;
            let mut has = false;
            let mut out = ctx.run_ui(Default::default(), |ui| {
                ui.fonts_mut(|f| has = f.has_glyph(&font_id, c))
            });
            out.textures_delta.clear();
            eprintln!("{c:?} after ready: {ms:.1} ms, glyph: {has}");
        }
    }
}
