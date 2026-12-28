use rustc_hash::FxHashMap;
use std::hash::Hash;
use std::ops::Range;

pub(crate) const MIN_ZOOM: f32 = 0.25;
pub(crate) const MAX_ZOOM: f32 = 4.0;
pub(crate) const PAGE_GAP: f32 = 12.0;
pub(crate) const PAGE_MARGIN: f32 = 16.0;
pub(crate) const BASE_DPI_SCALE: f32 = 96.0 / 72.0;
pub(crate) const THUMB_WIDTH: f32 = 112.0;
pub(crate) const THUMB_STRIP_WIDTH: f32 = 148.0;
pub(crate) const THUMB_GAP: f32 = 8.0;
pub(crate) const THUMB_PAD: f32 = 8.0;
pub(crate) const THUMB_LABEL_H: f32 = 18.0;
pub(crate) const MAX_PAGE_TEXTURES: usize = 32;
pub(crate) const MAX_THUMB_TEXTURES: usize = 64;
pub(crate) const MAX_PAGE_TEXTS: usize = 256;
pub(crate) const ZOOM_DEBOUNCE_MS: u64 = 120;

pub use iron_sheets_core::workspace::PdfZoom as ZoomMode;

pub fn effective_zoom(mode: ZoomMode, pane: egui::Vec2, max_page_pt: [f32; 2]) -> f32 {
    let fit = |pane: f32, page: f32| {
        let avail = (pane - 2.0 * PAGE_MARGIN).max(48.0);
        (avail / (page * BASE_DPI_SCALE).max(1.0)).clamp(MIN_ZOOM, MAX_ZOOM)
    };
    match mode {
        ZoomMode::FitWidth => fit(pane.x, max_page_pt[0]),
        ZoomMode::FitHeight => fit(pane.y, max_page_pt[1]),
        ZoomMode::Scale(z) => z.clamp(MIN_ZOOM, MAX_ZOOM),
    }
}

pub fn zoom_bucket(zoom: f32, ppp: f32) -> u16 {
    let pct = (zoom * ppp * 100.0).clamp(10.0, 1600.0);
    ((pct / 5.0).round() as u16).max(2) * 5
}

pub fn bucket_scale(bucket: u16) -> f32 {
    (f32::from(bucket) / 100.0) * BASE_DPI_SCALE
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageSpan {
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Debug, Default)]
pub struct PageLayout {
    pub pages: Vec<PageSpan>,
    pub total_height: f32,
    pub max_width: f32,
}

pub fn compute_page_layout(page_sizes_pt: &[[f32; 2]], zoom: f32) -> PageLayout {
    if page_sizes_pt.is_empty() {
        return PageLayout {
            pages: Vec::new(),
            total_height: 2.0 * PAGE_MARGIN,
            max_width: 2.0 * PAGE_MARGIN,
        };
    }
    let scale = BASE_DPI_SCALE * zoom.clamp(MIN_ZOOM, MAX_ZOOM);
    let mut pages = Vec::with_capacity(page_sizes_pt.len());
    let mut y = PAGE_MARGIN;
    let mut max_w = 0.0f32;
    for &[w_pt, h_pt] in page_sizes_pt {
        let w = (w_pt.max(1.0) * scale).max(1.0);
        let h = (h_pt.max(1.0) * scale).max(1.0);
        pages.push(PageSpan { y, w, h });
        max_w = max_w.max(w);
        y += h + PAGE_GAP;
    }
    let total_height = (y - PAGE_GAP + PAGE_MARGIN).max(2.0 * PAGE_MARGIN);
    PageLayout {
        pages,
        total_height,
        max_width: max_w + 2.0 * PAGE_MARGIN,
    }
}

pub fn compute_thumb_layout(page_sizes_pt: &[[f32; 2]]) -> PageLayout {
    if page_sizes_pt.is_empty() {
        return PageLayout {
            pages: Vec::new(),
            total_height: 2.0 * THUMB_PAD,
            max_width: THUMB_WIDTH + 2.0 * THUMB_PAD,
        };
    }
    let mut pages = Vec::with_capacity(page_sizes_pt.len());
    let mut y = THUMB_PAD;
    for &[w_pt, h_pt] in page_sizes_pt {
        let aspect = h_pt.max(1.0) / w_pt.max(1.0);
        let h = (THUMB_WIDTH * aspect).clamp(24.0, 260.0);
        pages.push(PageSpan {
            y,
            w: THUMB_WIDTH,
            h,
        });
        y += h + THUMB_LABEL_H + THUMB_GAP;
    }
    let total_height = (y - THUMB_GAP + THUMB_PAD).max(2.0 * THUMB_PAD);
    PageLayout {
        pages,
        total_height,
        max_width: THUMB_WIDTH + 2.0 * THUMB_PAD,
    }
}

pub fn visible_page_range(
    pages: &[PageSpan],
    view_top: f32,
    view_bottom: f32,
    overscan: usize,
) -> Range<usize> {
    if pages.is_empty() || view_bottom <= view_top {
        return 0..0;
    }
    let start = pages.partition_point(|p| p.y + p.h <= view_top);
    let end = pages.partition_point(|p| p.y < view_bottom);
    if start >= end {
        let near = start.min(pages.len().saturating_sub(1));
        return near.saturating_sub(overscan)..(near + 1 + overscan).min(pages.len());
    }
    start.saturating_sub(overscan)..(end + overscan).min(pages.len())
}

pub fn current_page_index(pages: &[PageSpan], view_top: f32, view_bottom: f32) -> usize {
    if pages.is_empty() {
        return 0;
    }
    let vis = visible_page_range(pages, view_top, view_bottom, 0);
    let mut best_idx = vis.start.min(pages.len() - 1);
    let mut best_overlap = -1.0f32;
    for i in vis {
        let p = pages[i];
        let overlap = (p.y + p.h).min(view_bottom) - p.y.max(view_top);
        if overlap > best_overlap {
            best_overlap = overlap;
            best_idx = i;
        }
    }
    best_idx
}

pub fn compute_embed_size(page_size_pt: [f32; 2], height: Option<f32>, max_w: f32) -> [f32; 2] {
    let w_pt = page_size_pt[0].max(1.0);
    let h_pt = page_size_pt[1].max(1.0);
    let aspect = w_pt / h_pt;
    let max_w = max_w.max(48.0);
    let (mut sw, mut sh) = match height {
        Some(h) if h.is_finite() && h > 0.0 => {
            let sh = h.max(24.0);
            (sh * aspect, sh)
        }
        _ => {
            let nat_w = w_pt * BASE_DPI_SCALE;
            let nat_h = h_pt * BASE_DPI_SCALE;
            let k = (max_w / nat_w).min(1.0);
            (nat_w * k, nat_h * k)
        }
    };
    if sw > max_w {
        sh *= max_w / sw;
        sw = max_w;
    }
    [sw.max(1.0), sh.max(1.0)]
}

pub fn page_position(pages: &[PageSpan], y: f32) -> f32 {
    let i = pages
        .partition_point(|p| p.y + p.h <= y)
        .min(pages.len().saturating_sub(1));
    pages.get(i).map_or(0.0, |p| {
        i as f32 + ((y - p.y) / p.h.max(1.0)).clamp(0.0, 0.999)
    })
}

pub fn position_offset(pages: &[PageSpan], pos: f32) -> f32 {
    let i = (pos.max(0.0) as usize).min(pages.len().saturating_sub(1));
    pages
        .get(i)
        .map_or(0.0, |p| p.y + (pos - i as f32).clamp(0.0, 1.0) * p.h)
}

pub fn zoom_anchor(
    sizes: &[[f32; 2]],
    zoom: (f32, f32),
    vp_min: egui::Vec2,
    at: egui::Vec2,
    pane_w: f32,
) -> egui::Vec2 {
    let (a, b) = (
        compute_page_layout(sizes, zoom.0),
        compute_page_layout(sizes, zoom.1),
    );
    let y = position_offset(&b.pages, page_position(&a.pages, vp_min.y + at.y)) - at.y;
    let rel = vp_min.x + at.x - a.max_width.max(pane_w) / 2.0;
    let x = b.max_width.max(pane_w) / 2.0 + rel * zoom.1 / zoom.0.max(1e-3) - at.x;
    egui::vec2(x.max(0.0), y.max(0.0))
}

pub fn page_scroll_offset(pages: &[PageSpan], page_idx: usize, margin: f32) -> f32 {
    pages.get(page_idx).map_or(0.0, |p| (p.y - margin).max(0.0))
}

pub fn match_scroll_offset(
    span: PageSpan,
    rect_pt: [f32; 4],
    page_size_pt: [f32; 2],
    vp_top: f32,
    vp_bottom: f32,
    total_height: f32,
) -> Option<f32> {
    let sy = span.h / page_size_pt[1].max(1.0);
    let y0 = span.y + rect_pt[1] * sy;
    let y1 = span.y + rect_pt[3] * sy;
    let vp_h = (vp_bottom - vp_top).max(1.0);
    let pad = 28.0f32.min(vp_h * 0.2);
    if y0 >= vp_top + pad && y1 <= vp_bottom - pad {
        return None;
    }
    let center = 0.5 * (y0 + y1);
    let max_off = (total_height - vp_h).max(0.0);
    Some((center - vp_h * 0.4).clamp(0.0, max_off))
}

pub struct LruCache<K, V> {
    cap: usize,
    tick: u64,
    map: FxHashMap<K, (u64, V)>,
}

impl<K: Eq + Hash + Clone, V> LruCache<K, V> {
    pub fn new(cap: usize) -> Self {
        Self {
            cap: cap.max(1),
            tick: 0,
            map: FxHashMap::default(),
        }
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub fn contains(&self, key: &K) -> bool {
        self.map.contains_key(key)
    }

    pub fn peek(&self, key: &K) -> Option<&V> {
        self.map.get(key).map(|(_, v)| v)
    }

    pub fn get(&mut self, key: &K) -> Option<&V> {
        self.tick = self.tick.wrapping_add(1);
        let t = self.tick;
        let entry = self.map.get_mut(key)?;
        entry.0 = t;
        Some(&entry.1)
    }

    pub fn peek_iter(&self) -> impl Iterator<Item = (&K, &V)> {
        self.map.iter().map(|(k, (_, v))| (k, v))
    }

    pub fn insert(&mut self, key: K, value: V) -> Option<(K, V)> {
        self.tick = self.tick.wrapping_add(1);
        let t = self.tick;
        if let Some(slot) = self.map.get_mut(&key) {
            *slot = (t, value);
            return None;
        }
        let evicted = if self.map.len() >= self.cap {
            self.map
                .iter()
                .min_by_key(|(_, (used, _))| *used)
                .map(|(k, _)| k.clone())
                .and_then(|victim| self.map.remove(&victim).map(|(_, v)| (victim, v)))
        } else {
            None
        };
        self.map.insert(key, (t, value));
        evicted
    }

    pub fn trim(&mut self, min: usize, limit: usize, weight: impl Fn(&V) -> usize) {
        let mut held: usize = self.map.values().map(|(_, v)| weight(v)).sum();
        while held > limit && self.map.len() > min {
            let oldest = self.map.iter().min_by_key(|(_, (used, _))| *used);
            let Some((_, v)) = oldest
                .map(|(k, _)| k.clone())
                .and_then(|k| self.map.remove(&k))
            else {
                return;
            };
            held -= weight(&v);
        }
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&K) -> bool) {
        self.map.retain(|k, _| keep(k));
    }

    pub fn clear(&mut self) {
        self.map.clear();
        self.tick = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_height_makes_the_tallest_page_fill_the_pane_height() {
        let page = [612.0, 792.0];
        let pane = egui::vec2(2000.0, 800.0);
        let z = effective_zoom(ZoomMode::FitHeight, pane, page);
        let h = page[1] * BASE_DPI_SCALE * z;
        assert!((h - (pane.y - 2.0 * PAGE_MARGIN)).abs() < 0.01, "{h}");
        assert!(z < effective_zoom(ZoomMode::FitWidth, pane, page));
    }

    #[test]
    fn page_position_survives_a_zoom_change() {
        let sizes = vec![[612.0, 792.0]; 50];
        let small = compute_page_layout(&sizes, 0.5);
        let big = compute_page_layout(&sizes, 1.5);
        let y = small.pages[39].y + 0.25 * small.pages[39].h;
        let pos = page_position(&small.pages, y);
        assert!((pos - 39.25).abs() < 1e-3, "{pos}");
        let back = position_offset(&big.pages, pos);
        assert!((back - (big.pages[39].y + 0.25 * big.pages[39].h)).abs() < 0.5);
        assert_eq!(page_position(&[], 10.0), 0.0);
        assert_eq!(position_offset(&[], 3.5), 0.0);
        assert_eq!(
            position_offset(&big.pages, 999.0),
            big.pages[49].y + big.pages[49].h
        );
    }

    #[test]
    fn zoom_bucket_quantization_absorbs_small_jitter() {
        assert_eq!(zoom_bucket(1.0, 1.0), 100);
        assert_eq!(zoom_bucket(1.25, 1.0), 125);
        assert_eq!(zoom_bucket(0.8, 1.0), 80);
        assert_eq!(zoom_bucket(0.99, 1.0), zoom_bucket(1.01, 1.0));
        assert_eq!(zoom_bucket(1.0, 2.0), 200);
    }

    #[test]
    fn virtualized_visible_range_and_current_page_across_1000_pages() {
        let sizes: Vec<[f32; 2]> = (0..1000)
            .map(|i| {
                if i % 3 == 0 {
                    [792.0, 612.0]
                } else {
                    [595.0, 842.0]
                }
            })
            .collect();
        let layout = compute_page_layout(&sizes, 1.0);
        assert_eq!(layout.pages.len(), 1000);
        assert!(layout.total_height > 900_000.0);

        let top_vis = visible_page_range(&layout.pages, 0.0, 700.0, 1);
        assert_eq!(top_vis, 0..2);

        let target = layout.pages[500];
        let mid_top = target.y + 10.0;
        let mid_bottom = mid_top + 600.0;
        let mid_vis = visible_page_range(&layout.pages, mid_top, mid_bottom, 1);
        assert!(mid_vis.contains(&500));
        assert!(mid_vis.len() <= 5);
        assert_eq!(current_page_index(&layout.pages, mid_top, mid_bottom), 500);

        let off = page_scroll_offset(&layout.pages, 500, PAGE_MARGIN);
        assert!((off - (target.y - PAGE_MARGIN)).abs() < 0.01);
    }

    #[test]
    fn lru_cache_evicts_least_recently_used() {
        let mut cache = LruCache::new(3);
        assert!(cache.insert((0, 100), "p0").is_none());
        assert!(cache.insert((1, 100), "p1").is_none());
        assert!(cache.insert((2, 100), "p2").is_none());
        assert_eq!(cache.get(&(0, 100)), Some(&"p0"));
        let evicted = cache.insert((3, 100), "p3");
        assert_eq!(evicted, Some(((1, 100), "p1")));
        assert!(cache.contains(&(0, 100)));
        assert!(!cache.contains(&(1, 100)));
        assert!(cache.contains(&(2, 100)));
        assert!(cache.contains(&(3, 100)));
        assert_eq!(cache.len(), 3);
    }

    #[test]
    fn match_scroll_offset_only_scrolls_when_outside_comfort_zone() {
        let span = PageSpan {
            y: 1200.0,
            w: 612.0,
            h: 792.0,
        };
        assert_eq!(
            match_scroll_offset(
                span,
                [50.0, 200.0, 120.0, 220.0],
                [612.0, 792.0],
                1300.0,
                1900.0,
                4000.0
            ),
            None
        );
        let off = match_scroll_offset(
            span,
            [50.0, 600.0, 120.0, 620.0],
            [612.0, 792.0],
            0.0,
            600.0,
            4000.0,
        )
        .expect("should scroll to offscreen match");
        assert!(off > 1200.0 && off < 1900.0);
    }

    #[test]
    fn compute_embed_size_preserves_aspect_and_respects_height_and_width() {
        let [w, h] = compute_embed_size([612.0, 792.0], Some(240.0), 500.0);
        assert!((h - 240.0).abs() < 0.01);
        assert!((w / h - 612.0 / 792.0).abs() < 0.001);

        let [w2, h2] = compute_embed_size([612.0, 792.0], None, 400.0);
        assert!((w2 - 400.0).abs() < 0.01);
        assert!((w2 / h2 - 612.0 / 792.0).abs() < 0.001);

        let [w3, h3] = compute_embed_size([612.0, 792.0], Some(2000.0), 300.0);
        assert!((w3 - 300.0).abs() < 0.01);
        assert!((w3 / h3 - 612.0 / 792.0).abs() < 0.001);
    }

    #[test]
    fn a_loading_placeholder_has_the_size_of_a_letter_page() {
        let p = super::super::placeholder_size(Some(4000.0), 300.0);
        let [w, h] = compute_embed_size([612.0, 792.0], Some(4000.0), 300.0);
        assert_eq!((p.x, p.y), (w, h));
        assert!(p.y < 400.0, "capped by the width: {p:?}");
    }
}
