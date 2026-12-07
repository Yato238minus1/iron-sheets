use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

const ELLIPSIS: &str = "…";

fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 && name[i..].chars().count() <= 8 => name.split_at(i),
        _ => (name, ""),
    }
}

pub fn elide_middle(
    name: &str,
    max_w: f32,
    at: f32,
    measure: impl Fn(&str) -> f32,
) -> Cow<'_, str> {
    if measure(name) <= max_w {
        return Cow::Borrowed(name);
    }
    let (stem, ext) = split_ext(name);
    let offs: Vec<usize> = stem
        .char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(stem.len()))
        .collect();
    let n = offs.len() - 1;
    let build = |k: usize| -> String {
        let h = ((k as f32 * at.clamp(0.0, 1.0)) as usize).min(k);
        let t = k - h;
        let mut s = String::with_capacity(stem.len() + ext.len() + ELLIPSIS.len());
        s.push_str(&stem[..offs[h]]);
        s.push_str(ELLIPSIS);
        s.push_str(&stem[offs[n - t]..]);
        s.push_str(ext);
        s
    };
    let (mut lo, mut hi) = (0usize, n.saturating_sub(1));
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if measure(&build(mid)) <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    Cow::Owned(build(lo))
}

pub fn elide_end(text: &str, max_w: f32, measure: impl Fn(&str) -> f32) -> String {
    if measure(text) <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let cand: String = chars[..mid].iter().collect::<String>() + "…";
        if measure(&cand) <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().collect::<String>() + "…"
}

#[derive(Default)]
struct Cache {
    generation: u64,
    map: HashMap<(u64, u32, u32), Rc<str>>,
}

thread_local! {
    static CACHE: RefCell<Cache> = RefCell::new(Cache::default());
}

fn stable_hash(name: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in name.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

#[derive(Default)]
struct Galleys {
    key: (u64, u32),
    map: HashMap<(u64, u32), Arc<egui::Galley>>,
}

thread_local! {
    static GALLEYS: RefCell<Galleys> = RefCell::new(Galleys::default());
}

pub fn title_galley(
    painter: &egui::Painter,
    name: &str,
    max_w: f32,
    font_gen: u64,
    font: &egui::FontId,
) -> Arc<egui::Galley> {
    let bucket = (max_w / 4.0).floor().max(0.0) as u32;
    let key = (stable_hash(name), bucket);
    let gen_key = (font_gen, painter.pixels_per_point().to_bits());
    let hit = GALLEYS.with(|g| {
        let mut g = g.borrow_mut();
        if g.key != gen_key || g.map.len() > 2048 {
            g.map.clear();
            g.key = gen_key;
        }
        g.map.get(&key).cloned()
    });
    hit.unwrap_or_else(|| {
        let layout = |s: &str| {
            painter.layout_no_wrap(s.to_string(), font.clone(), egui::Color32::PLACEHOLDER)
        };
        let shown = elide_middle(name, bucket as f32 * 4.0, 0.5, |s| layout(s).size().x);
        let galley = layout(&shown);
        GALLEYS.with(|g| g.borrow_mut().map.insert(key, galley.clone()));
        galley
    })
}

pub fn elide_cached(
    name: &str,
    max_w: f32,
    at: f32,
    font_gen: u64,
    measure: impl Fn(&str) -> f32,
) -> Rc<str> {
    let bucket = (max_w / 4.0).floor().max(0.0) as u32;
    let w = bucket as f32 * 4.0;
    let key = (stable_hash(name), bucket, at.to_bits());
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.generation != font_gen || c.map.len() > 8192 {
            c.map.clear();
            c.generation = font_gen;
        }
        if let Some(r) = c.map.get(&key) {
            return r.clone();
        }
        let r: Rc<str> = Rc::from(elide_middle(name, w, at, measure).as_ref());
        c.map.insert(key, r.clone());
        r
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(s: &str) -> f32 {
        s.chars().count() as f32
    }

    #[test]
    fn fits_unchanged() {
        assert_eq!(elide_middle("note.md", 7.0, 0.5, m), "note.md");
        assert!(matches!(
            elide_middle("note.md", 20.0, 0.5, m),
            Cow::Borrowed(_)
        ));
    }

    #[test]
    fn keeps_extension_and_splits_the_stem() {
        assert_eq!(elide_middle("looooong.md", 9.0, 0.5, m), "lo…ong.md");
        assert_eq!(elide_middle("looooong.md", 8.0, 0.5, m), "lo…ng.md");
        assert_eq!(elide_middle("abcdefghijkl.md", 8.0, 0.5, m), "ab…kl.md");
    }

    #[test]
    fn ellipsis_sits_at_the_given_fraction() {
        assert_eq!(
            elide_middle("abcdefghijkl.md", 11.0, 0.75, m),
            "abcde…kl.md"
        );
        assert_eq!(elide_middle("abcdefghijkl.md", 7.0, 0.0, m), "…jkl.md");
        assert_eq!(elide_middle("abcdefghijkl.md", 7.0, 1.0, m), "abc….md");
    }

    #[test]
    fn longest_result_that_fits() {
        for w in 4..=16 {
            let r = elide_middle("abcdefghijklmn.md", w as f32, 0.5, m);
            assert_eq!(m(&r), w as f32, "{r} at {w}");
            assert!(r.ends_with(".md") && r.contains('…'));
        }
    }

    #[test]
    fn too_narrow_gives_the_minimum() {
        assert_eq!(elide_middle("looooong.md", 1.0, 0.5, m), "….md");
    }

    #[test]
    fn no_extension_and_dotfiles() {
        assert_eq!(elide_middle("abcdefghij", 6.0, 0.5, m), "ab…hij");
        let r = elide_middle(".gitignore-long-name", 8.0, 0.5, m);
        assert!(r.starts_with('.') && r.contains('…') && m(&r) <= 8.0);
        let r = elide_middle("archive.verylongext", 10.0, 0.5, m);
        assert!(r.contains('…') && m(&r) <= 10.0 && !r.ends_with(".verylongext"));
    }

    #[test]
    fn works_on_char_boundaries() {
        assert_eq!(
            elide_middle("日本語のとても長いファイル名.md", 8.0, 0.5, m),
            "日本…ル名.md"
        );
        for name in [
            "日本語のとても長いファイル名.md",
            "ünïcödé-nämé-lóng.md",
            "🦀🦀🦀🦀🦀🦀🦀🦀🦀🦀.typ",
            "a\u{301}b\u{301}c\u{301}d\u{301}e\u{301}f.md",
        ] {
            for w in 0..=20 {
                let r = elide_middle(name, w as f32, 0.5, m);
                if m(name) > w as f32 {
                    assert!(r.contains('…'), "{r}");
                    assert!(m(&r) <= (w as f32).max(m("….md")) + 1.0);
                }
            }
        }
    }

    #[test]
    fn uses_log_n_measurements() {
        let name = format!("{}.md", "x".repeat(5000));
        let calls = std::cell::Cell::new(0);
        let r = elide_middle(&name, 40.0, 0.5, |s| {
            calls.set(calls.get() + 1);
            m(s)
        });
        assert!(m(&r) <= 40.0 && m(&r) >= 39.0);
        assert!(calls.get() < 30, "{} measurements", calls.get());
    }

    #[test]
    fn cache_hits_measure_nothing() {
        let calls = std::cell::Cell::new(0);
        let meas = |s: &str| {
            calls.set(calls.get() + 1);
            m(s)
        };
        let a = elide_cached("looooooooooong.md", 41.0, 0.5, 1, meas);
        let n = calls.get();
        assert!(n > 0);
        let b = elide_cached("looooooooooong.md", 42.5, 0.5, 1, meas);
        assert_eq!(calls.get(), n, "same 4 px bucket: no measuring");
        assert!(Rc::ptr_eq(&a, &b));
        let _ = elide_cached("looooooooooong.md", 41.0, 0.5, 2, meas);
        assert!(calls.get() > n, "a new font generation measures again");
        let n = calls.get();
        let c = elide_cached("looooooooooong.md", 41.0, 0.75, 2, meas);
        assert!(calls.get() > n, "a new ellipsis position measures again");
        assert!(!Rc::ptr_eq(&a, &c));
    }

    #[test]
    fn title_galley_is_reused_and_fits() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let font = egui::FontId::proportional(13.0);
            let name = "a-rather-long-note-file-name-number-07-with-a-long-tail-2024.md";
            let a = title_galley(ui.painter(), name, 120.0, 1, &font);
            let b = title_galley(ui.painter(), name, 121.0, 1, &font);
            assert!(Arc::ptr_eq(&a, &b), "same bucket: same galley");
            assert!(
                a.size().x <= 120.0 && a.text().contains('…') && a.text().ends_with(".md"),
                "{}",
                a.text()
            );
            title_galley(ui.painter(), name, 120.0, 2, &font);
            assert_eq!(GALLEYS.with(|g| g.borrow().map.len()), 1);
        });
        out.textures_delta.clear();
    }

    #[test]
    fn elide_end_fits_the_width() {
        let m = |t: &str| t.chars().count() as f32 * 10.0;
        assert_eq!(elide_end("short", 100.0, m), "short");
        let e = elide_end("a very long workspace name", 100.0, m);
        assert!(e.ends_with('…') && m(&e) <= 100.0, "{e}");
        assert_eq!(e, "a very lo…");
        assert_eq!(elide_end("abc", 5.0, m), "…");
    }
}
