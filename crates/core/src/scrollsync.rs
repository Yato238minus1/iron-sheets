use std::sync::Arc;

pub trait LineSource: Send + Sync {
    fn lines(&self) -> usize;
    fn y_of_line(&self, line: usize) -> f32;
    fn line_at_y(&self, y: f32) -> usize;
}

#[derive(Debug, Clone)]
pub struct LineTops(pub Arc<Vec<f32>>);

impl LineSource for LineTops {
    fn lines(&self) -> usize {
        self.0.len()
    }
    fn y_of_line(&self, line: usize) -> f32 {
        self.0[line.min(self.0.len().saturating_sub(1))]
    }
    fn line_at_y(&self, y: f32) -> usize {
        self.0.partition_point(|&top| top < y)
    }
}

#[derive(Clone, Default)]
pub struct ScrollMap {
    pts: Vec<(f32, f32)>,
    lines: Option<Arc<dyn LineSource>>,
}

impl std::fmt::Debug for ScrollMap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScrollMap")
            .field("pts", &self.pts)
            .field("lines", &self.lines.as_ref().map(|l| l.lines()))
            .finish()
    }
}

impl ScrollMap {
    pub fn from_points(mut points: Vec<(f32, f32)>) -> Self {
        points.retain(|(l, y)| l.is_finite() && y.is_finite());
        points.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut max_y = f32::NEG_INFINITY;
        for p in points.iter_mut() {
            max_y = max_y.max(p.1);
            p.1 = max_y;
        }
        ScrollMap {
            pts: points,
            lines: None,
        }
    }

    pub fn from_lines(lines: Arc<dyn LineSource>) -> Self {
        ScrollMap {
            pts: Vec::new(),
            lines: Some(lines),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.pts.is_empty() && self.lines.is_none()
    }

    pub fn y_for_line(&self, line: f32) -> f32 {
        if let Some(src) = &self.lines {
            return self.y_for_line_from(src.as_ref(), line);
        }
        let (Some(first), Some(last)) = (self.pts.first(), self.pts.last()) else {
            return 0.0;
        };
        if line.is_nan() || line <= first.0 {
            return first.1;
        }
        if line >= last.0 {
            return last.1;
        }
        let idx = self.pts.partition_point(|p| p.0 <= line);
        let (p0, p1) = (self.pts[idx - 1], self.pts[idx]);
        p0.1 + (line - p0.0) / (p1.0 - p0.0) * (p1.1 - p0.1)
    }

    fn y_for_line_from(&self, src: &dyn LineSource, line: f32) -> f32 {
        let n = src.lines();
        if n == 0 {
            return 0.0;
        }
        if line.is_nan() || line <= 0.0 {
            return src.y_of_line(0);
        }
        if line >= (n - 1) as f32 {
            return src.y_of_line(n - 1);
        }
        let a = line.floor();
        let (y0, y1) = (src.y_of_line(a as usize), src.y_of_line(a as usize + 1));
        y0 + (line - a) * (y1 - y0)
    }

    fn line_for_y_from(&self, src: &dyn LineSource, y: f32) -> f32 {
        let n = src.lines();
        let last = (n.saturating_sub(1)) as f32;
        if n == 0 || y.is_nan() || y <= src.y_of_line(0) {
            return 0.0;
        }
        if y >= src.y_of_line(n - 1) {
            return last;
        }
        let i = src.line_at_y(y).clamp(1, n - 1);
        let (y0, y1) = (src.y_of_line(i - 1), src.y_of_line(i));
        if y1 <= y0 {
            (i - 1) as f32
        } else {
            (i - 1) as f32 + (y - y0) / (y1 - y0)
        }
    }

    pub fn line_for_y(&self, y: f32) -> f32 {
        if let Some(src) = &self.lines {
            return self.line_for_y_from(src.as_ref(), y);
        }
        let (Some(first), Some(last)) = (self.pts.first(), self.pts.last()) else {
            return 0.0;
        };
        if y.is_nan() || y <= first.1 {
            return first.0;
        }
        if y >= last.1 {
            return last.0;
        }
        let idx = self.pts.partition_point(|p| p.1 < y);
        let (p0, p1) = (self.pts[idx - 1], self.pts[idx]);
        p0.0 + (y - p0.1) / (p1.1 - p0.1) * (p1.0 - p0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lazy_source_answers_like_the_point_list() {
        let tops: Vec<f32> = (0..=40)
            .scan(0.0, |y, l| {
                let top = *y;
                *y += if l == 7 { 180.0 } else { 18.0 };
                Some(top)
            })
            .collect();
        let pts = ScrollMap::from_points(
            tops.iter()
                .enumerate()
                .map(|(l, &y)| (l as f32, y))
                .collect(),
        );
        let lazy = ScrollMap::from_lines(Arc::new(LineTops(Arc::new(tops))));
        assert!(!lazy.is_empty());
        assert_eq!(
            format!("{lazy:?}"),
            "ScrollMap { pts: [], lines: Some(41) }"
        );
        let mut y = -10.0;
        while y <= 800.0 {
            let (a, b) = (pts.line_for_y(y), lazy.line_for_y(y));
            assert!((a - b).abs() < 1e-4, "y {y}: {a} vs {b}");
            y += 7.0;
        }
        let mut l = -2.0f32;
        while l <= 45.0 {
            let (a, b) = (pts.y_for_line(l), lazy.y_for_line(l));
            assert!((a - b).abs() < 1e-4, "line {l}: {a} vs {b}");
            l += 0.37;
        }
        assert_eq!(
            (lazy.y_for_line(f32::NAN), lazy.line_for_y(f32::NAN)),
            (0.0, 0.0)
        );
        let none = ScrollMap::from_lines(Arc::new(LineTops(Arc::new(Vec::new()))));
        assert!(!none.is_empty() && none.y_for_line(3.0) == 0.0 && none.line_for_y(30.0) == 0.0);
        assert_eq!(
            lazy.y_for_line(7.5),
            216.0,
            "half way down the tall line 7 (126 + 90)"
        );
    }

    #[test]
    fn empty_and_single() {
        let m = ScrollMap::from_points(vec![]);
        assert!(m.is_empty());
        assert_eq!((m.y_for_line(5.0), m.line_for_y(5.0)), (0.0, 0.0));
        let m = ScrollMap::from_points(vec![(3.0, 40.0)]);
        assert_eq!(
            (
                m.y_for_line(0.0),
                m.y_for_line(9.0),
                m.line_for_y(0.0),
                m.line_for_y(99.0)
            ),
            (40.0, 40.0, 3.0, 3.0)
        );
    }

    #[test]
    fn interpolation_and_clamp() {
        let m = ScrollMap::from_points(vec![
            (10.0, 100.0),
            (0.0, 0.0),
            (20.0, 400.0),
            (f32::NAN, 1.0),
        ]);
        assert_eq!(m.y_for_line(5.0), 50.0);
        assert_eq!(m.y_for_line(15.0), 250.0);
        assert_eq!(m.y_for_line(-3.0), 0.0);
        assert_eq!(m.y_for_line(99.0), 400.0);
        assert_eq!(m.line_for_y(250.0), 15.0);
        assert_eq!(m.line_for_y(1e9), 20.0);
    }

    #[test]
    fn non_decreasing_forced_and_inverse() {
        let m = ScrollMap::from_points(vec![
            (0.0, 0.0),
            (1.0, 50.0),
            (2.0, 30.0),
            (3.0, 30.0),
            (4.0, 80.0),
            (4.0, 90.0),
        ]);
        let mut prev = -1.0;
        for i in 0..=400 {
            let l = i as f32 * 0.01;
            let y = m.y_for_line(l);
            assert!(y >= prev);
            prev = y;
        }
        for l in [0.2f32, 0.9, 3.5, 3.9] {
            let y = m.y_for_line(l);
            assert!((m.line_for_y(y) - l).abs() < 1e-3, "{l}");
        }
        for y in [10.0f32, 49.0, 60.0, 79.0] {
            assert!((m.y_for_line(m.line_for_y(y)) - y).abs() < 1e-3, "{y}");
        }
    }
}
