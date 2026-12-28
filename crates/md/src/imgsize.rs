use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Width {
    Px(u32),
    Percent(u32),
    Auto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ImageSize {
    pub width: Width,
    pub height: Option<u32>,
}

impl ImageSize {
    pub fn html(width: Option<&str>, height: Option<&str>) -> Option<ImageSize> {
        let height = height.and_then(html_px);
        let percent = |v: &str| {
            let n = v.trim().strip_suffix('%')?.trim_end().parse::<f32>().ok()?;
            (n >= 1.0).then(|| Width::Percent(n.round().min(100.0) as u32))
        };
        let width = width.and_then(|v| html_px(v).map(Width::Px).or_else(|| percent(v)));
        Some(ImageSize {
            width: width.or(height.map(|_| Width::Auto))?,
            height,
        })
    }

    pub fn text(&self) -> Option<String> {
        let Width::Px(w) = self.width else {
            return None;
        };
        Some(match self.height {
            Some(h) => format!("{w}x{h}"),
            None => w.to_string(),
        })
    }
}

pub const MAX_PX: u32 = 16384;

pub fn parse(s: &str) -> Option<ImageSize> {
    let num = |t: &str| {
        (!t.is_empty() && t.bytes().all(|c| c.is_ascii_digit()))
            .then(|| t.parse::<u64>().unwrap_or(u64::MAX).min(u64::from(MAX_PX)) as u32)
            .filter(|n| *n > 0)
    };
    let s = s.trim();
    match s.split_once('x') {
        Some((w, h)) => Some(ImageSize {
            width: Width::Px(num(w)?),
            height: Some(num(h)?),
        }),
        None => Some(ImageSize {
            width: Width::Px(num(s)?),
            height: None,
        }),
    }
}

pub struct Split {
    pub alt: Range<usize>,
    pub size: Option<(Range<usize>, ImageSize)>,
}

pub fn split(alt: &str, wiki: bool) -> Split {
    let trim = |r: Range<usize>| {
        let t = &alt[r.clone()];
        let start = r.start + (t.len() - t.trim_start().len());
        start..start + t.trim().len()
    };
    let (kept, cand) = match alt.rfind('|') {
        Some(bar) => (0..bar, bar + 1..alt.len()),
        None if wiki => (0..0, 0..alt.len()),
        None => {
            return Split {
                alt: 0..alt.len(),
                size: None,
            };
        }
    };
    let cand = trim(cand);
    match parse(&alt[cand.clone()]) {
        Some(s) => Split {
            alt: trim(kept),
            size: Some((cand, s)),
        },
        None => Split {
            alt: 0..alt.len(),
            size: None,
        },
    }
}

pub fn strip(alt: &str, wiki: bool) -> (String, Option<ImageSize>) {
    let s = split(alt, wiki);
    (alt[s.alt].to_owned(), s.size.map(|(_, z)| z))
}

pub fn html_px(v: &str) -> Option<u32> {
    let v = v.trim();
    let v = v.strip_suffix("px").unwrap_or(v).trim_end();
    v.parse::<f32>()
        .ok()
        .filter(|n| *n >= 1.0)
        .map(|n| n.round().min(MAX_PX as f32) as u32)
}

pub fn resize(text: &str, alt: Range<usize>, wiki: bool, w: u32, h: u32) -> (Range<usize>, String) {
    let alt = alt.start.min(text.len())..alt.end.min(text.len());
    let had_height = text
        .get(alt.clone())
        .and_then(|a| split(a, wiki).size)
        .is_some_and(|(_, s)| s.height.is_some());
    let size = ImageSize {
        width: Width::Px(w.max(1)),
        height: had_height.then_some(h.max(1)),
    };
    let new = size.text().unwrap_or_default();
    match text.get(alt.clone()).map(|a| split(a, wiki).size) {
        Some(Some((r, _))) => (alt.start + r.start..alt.start + r.end, new),
        _ => (alt.end..alt.end, format!("|{new}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sz(width: u32, height: Option<u32>) -> Option<ImageSize> {
        Some(ImageSize {
            width: Width::Px(width),
            height,
        })
    }

    #[test]
    fn sizes_parse_as_width_or_width_x_height() {
        assert_eq!(parse("300"), sz(300, None));
        assert_eq!(parse(" 300x200 "), sz(300, Some(200)));
        for bad in [
            "", "x", "0", "300x", "x200", "3o0", "-3", "300x0", "1.5", "300px",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_last_bar_part_is_the_size() {
        assert_eq!(strip("300", true), (String::new(), sz(300, None)));
        assert_eq!(strip("300", false), ("300".into(), None));
        assert_eq!(
            strip("a cat|300x200", false),
            ("a cat".into(), sz(300, Some(200)))
        );
        assert_eq!(strip("|120", false), (String::new(), sz(120, None)));
        assert_eq!(
            strip("caption|300", true),
            ("caption".into(), sz(300, None))
        );
        assert_eq!(strip("a|b", false), ("a|b".into(), None));
        assert_eq!(strip("caption", true), ("caption".into(), None));
    }

    #[test]
    fn huge_sizes_are_clamped() {
        assert_eq!(parse("99999999999"), sz(MAX_PX, None));
        assert_eq!(parse("20000x5"), sz(MAX_PX, Some(5)));
        assert_eq!(html_px("1e30"), Some(MAX_PX));
    }

    #[test]
    fn html_widths_accept_px() {
        assert_eq!(html_px("300"), Some(300));
        assert_eq!(html_px("300px"), Some(300));
        assert_eq!(html_px("50%"), None);
        assert_eq!(html_px("auto"), None);
    }

    #[test]
    fn edits_replace_or_append_the_size() {
        let apply = |t: &str, alt: Range<usize>, wiki, (w, h)| {
            let (r, new) = resize(t, alt, wiki, w, h);
            let mut t = t.to_owned();
            t.replace_range(r, &new);
            t
        };
        let w = |w| (w, 120);
        assert_eq!(apply("![[a.png]]", 8..8, true, w(240)), "![[a.png|240]]");
        assert_eq!(
            apply("![[a.png|300]]", 9..12, true, w(240)),
            "![[a.png|240]]"
        );
        assert_eq!(
            apply("![[a.png|cap]]", 9..12, true, w(240)),
            "![[a.png|cap|240]]"
        );
        assert_eq!(
            apply("![cat](a.png)", 2..5, false, w(240)),
            "![cat|240](a.png)"
        );
        assert_eq!(
            apply("![cat|300x200](a.png)", 2..13, false, w(240)),
            "![cat|240x120](a.png)"
        );
        assert_eq!(apply("![](a.png)", 2..2, false, w(90)), "![|90](a.png)");
    }
}
