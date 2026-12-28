use iron_sheets_core::FileKind;
use iron_sheets_core::links::{Heading, scan_markdown, scan_typst};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const RESCAN_MIN: Duration = Duration::from_millis(150);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refresh {
    Ready,
    Wait(Duration),
}

#[derive(Default)]
pub struct OutlineModel {
    key: Option<(PathBuf, u64)>,
    headings: Vec<Heading>,
    line_starts: Vec<usize>,
    scanned_at: Option<Instant>,
}

fn line_starts(text: &str) -> Vec<usize> {
    let mut v = vec![0];
    v.extend(
        text.bytes()
            .enumerate()
            .filter(|(_, b)| *b == b'\n')
            .map(|(i, _)| i + 1),
    );
    v
}

impl OutlineModel {
    pub fn clear(&mut self) {
        self.key = None;
    }

    pub fn update(
        &mut self,
        path: &Path,
        version: u64,
        kind: FileKind,
        text: &str,
        now: Instant,
    ) -> Refresh {
        if self
            .key
            .as_ref()
            .is_some_and(|k| k.0 == path && k.1 == version)
        {
            return Refresh::Ready;
        }
        let same_path = self.key.as_ref().is_some_and(|k| k.0 == path);
        if same_path {
            if let Some(t) = self.scanned_at {
                let el = now.saturating_duration_since(t);
                if el < RESCAN_MIN {
                    return Refresh::Wait(RESCAN_MIN);
                }
            }
        }
        let scan = match kind {
            FileKind::Typst => scan_typst(text),
            #[cfg(feature = "d2")]
            FileKind::D2 => iron_sheets_core::links::NoteScan {
                headings: crate::d2::outline(text),
                ..Default::default()
            },
            FileKind::Image | FileKind::Pdf | FileKind::Svg | FileKind::Html | FileKind::Sheet => {
                Default::default()
            }
            FileKind::Excalidraw if !FileKind::is_excalidraw_md(path) => Default::default(),
            _ => scan_markdown(text),
        };
        self.headings = scan.headings;
        self.line_starts = line_starts(text);
        self.key = Some((path.to_path_buf(), version));
        self.scanned_at = Some(now);
        Refresh::Ready
    }

    pub fn headings(&self) -> &[Heading] {
        &self.headings
    }

    pub fn line_of(&self, byte: usize) -> u32 {
        self.line_starts
            .partition_point(|&s| s <= byte)
            .saturating_sub(1) as u32
    }

    pub fn current(&self, cursor_start: Option<usize>) -> Option<usize> {
        let line = self.line_of(cursor_start?);
        self.headings.iter().rposition(|h| h.line <= line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "# One\n\ntext\n\n## Two\n\nmore\n\n### Three\n";

    #[test]
    fn headings_and_cursor() {
        let mut m = OutlineModel::default();
        let t0 = Instant::now();
        assert_eq!(
            m.update(Path::new("a.md"), 1, FileKind::Markdown, DOC, t0),
            Refresh::Ready
        );
        let h: Vec<(u8, &str, u32)> = m
            .headings()
            .iter()
            .map(|h| (h.level, h.text.as_str(), h.line))
            .collect();
        assert_eq!(h, vec![(1, "One", 0), (2, "Two", 4), (3, "Three", 8)]);
        assert_eq!(m.current(None), None);
        assert_eq!(m.current(Some(0)), Some(0));
        assert_eq!(m.current(Some(DOC.find("more").unwrap())), Some(1));
        assert_eq!(m.current(Some(DOC.len())), Some(2));
    }

    #[test]
    fn text_before_first_heading_has_no_current() {
        let mut m = OutlineModel::default();
        m.update(
            Path::new("a.md"),
            1,
            FileKind::Markdown,
            "intro\n\n# H\n",
            Instant::now(),
        );
        assert_eq!(m.current(Some(2)), None);
        assert_eq!(m.current(Some(8)), Some(0));
    }

    #[test]
    fn typst_headings() {
        let mut m = OutlineModel::default();
        m.update(
            Path::new("a.typ"),
            1,
            FileKind::Typst,
            "= Title\n\n== Sub\n",
            Instant::now(),
        );
        assert_eq!(m.headings().len(), 2);
        assert_eq!(m.headings()[1].level, 2);
    }

    #[test]
    fn rescan_is_throttled_per_path_and_cached_per_version() {
        let mut m = OutlineModel::default();
        let t0 = Instant::now();
        m.update(Path::new("a.md"), 1, FileKind::Markdown, "# A\n", t0);
        assert_eq!(
            m.update(Path::new("a.md"), 1, FileKind::Markdown, "# A\n", t0),
            Refresh::Ready
        );
        assert_eq!(
            m.update(
                Path::new("a.md"),
                2,
                FileKind::Markdown,
                "# B\n",
                t0 + Duration::from_millis(10)
            ),
            Refresh::Wait(RESCAN_MIN)
        );
        assert_eq!(m.headings()[0].text, "A");
        assert_eq!(
            m.update(
                Path::new("a.md"),
                2,
                FileKind::Markdown,
                "# B\n",
                t0 + RESCAN_MIN
            ),
            Refresh::Ready
        );
        assert_eq!(m.headings()[0].text, "B");
        assert_eq!(
            m.update(
                Path::new("b.md"),
                1,
                FileKind::Markdown,
                "# C\n",
                t0 + RESCAN_MIN
            ),
            Refresh::Ready
        );
        assert_eq!(m.headings()[0].text, "C");
    }

    #[test]
    fn clear_forces_a_scan() {
        let mut m = OutlineModel::default();
        let t0 = Instant::now();
        m.update(Path::new("a.md"), 1, FileKind::Markdown, "# A\n", t0);
        m.clear();
        assert_eq!(
            m.update(Path::new("a.md"), 2, FileKind::Markdown, "# B\n", t0),
            Refresh::Ready
        );
        assert_eq!(m.headings()[0].text, "B");
    }
}
