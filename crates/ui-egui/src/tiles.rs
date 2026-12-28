use egui::{Color32, ColorImage, Context, Painter, Rect, TextureHandle, TextureOptions, pos2};

pub(crate) const ZOOM_SIDE: u32 = 16384;
pub(crate) const ZOOM_PIXELS: f32 = 16.0 * 1024.0 * 1024.0;

#[derive(Clone)]
pub struct Tiled<T> {
    pub size: [usize; 2],
    pub parts: Vec<([usize; 4], T)>,
}

impl Tiled<TextureHandle> {
    pub fn bytes(&self) -> usize {
        self.size[0] * self.size[1] * 4
    }
}

pub fn grid(w: usize, h: usize, side: usize) -> Vec<[usize; 4]> {
    let side = side.max(1);
    (0..h)
        .step_by(side)
        .flat_map(|y| {
            (0..w)
                .step_by(side)
                .map(move |x| [x, y, side.min(w - x), side.min(h - y)])
        })
        .collect()
}

pub fn zoom_bucket(need_px: f32, dims: [f32; 2]) -> u32 {
    let [w, h] = dims.map(|v| v.max(1.0));
    let side = ZOOM_SIDE as f32;
    let max_w = (ZOOM_PIXELS * w / h)
        .sqrt()
        .min(side)
        .min(side * w / h)
        .ceil() as u32;
    (need_px.ceil() as u32)
        .next_power_of_two()
        .min(max_w.max(1).next_power_of_two())
}

pub fn cut(
    img: ColorImage,
    at: [usize; 2],
    tiles: impl IntoIterator<Item = [usize; 4]>,
) -> Vec<(usize, [usize; 2], ColorImage)> {
    let [w, h] = img.resolution();
    let hits: Vec<_> = tiles
        .into_iter()
        .enumerate()
        .filter_map(|(i, [tx, ty, tw, th])| {
            let (x0, y0) = (at[0].max(tx), at[1].max(ty));
            let (x1, y1) = ((at[0] + w).min(tx + tw), (at[1] + h).min(ty + th));
            (x0 < x1 && y0 < y1).then(|| {
                (
                    i,
                    [x0 - tx, y0 - ty],
                    [x0 - at[0], y0 - at[1], x1 - x0, y1 - y0],
                )
            })
        })
        .collect();
    if let [(i, pos, r)] = hits[..]
        && r == [0, 0, w, h]
    {
        return vec![(i, pos, img)];
    }
    hits.into_iter()
        .map(|(i, pos, [x, y, cw, ch])| {
            let mut px = Vec::with_capacity(cw * ch);
            for r in y..y + ch {
                px.extend_from_slice(&img.pixels()[r * w + x..r * w + x + cw]);
            }
            (i, pos, ColorImage::new([cw, ch], px))
        })
        .collect()
}

pub fn split(img: ColorImage, side: usize) -> Tiled<ColorImage> {
    let size = img.resolution();
    let rects = grid(size[0], size[1], side);
    let parts = cut(img, [0, 0], rects.iter().copied())
        .into_iter()
        .map(|(i, _, part)| (rects[i], part))
        .collect();
    Tiled { size, parts }
}

impl Tiled<TextureHandle> {
    pub fn whole(t: TextureHandle) -> Self {
        let [w, h] = t.resolution();
        Tiled {
            size: [w, h],
            parts: vec![([0, 0, w, h], t)],
        }
    }
}

impl<T> Tiled<T> {
    pub fn layout(&self, rect: Rect) -> impl Iterator<Item = (Rect, &T)> {
        let [w, h] = self.size.map(|v| v.max(1) as f32);
        self.parts.iter().map(move |([x, y, tw, th], t)| {
            let at =
                |px: usize, py: usize| rect.lerp_inside(egui::vec2(px as f32 / w, py as f32 / h));
            (Rect::from_min_max(at(*x, *y), at(x + tw, y + th)), t)
        })
    }
}

impl Tiled<ColorImage> {
    pub fn load(self, ctx: &Context, name: &str, opts: TextureOptions) -> Tiled<TextureHandle> {
        Tiled {
            size: self.size,
            parts: self
                .parts
                .into_iter()
                .map(|(r, img)| {
                    let name = format!("{name}-{}-{}", r[0], r[1]);
                    (r, ctx.load_texture(name, img, opts))
                })
                .collect(),
        }
    }
}

impl Tiled<TextureHandle> {
    pub fn paint(&self, painter: &Painter, rect: Rect) {
        self.paint_tinted(painter, rect, Color32::WHITE);
    }

    pub fn paint_tinted(&self, painter: &Painter, rect: Rect, tint: Color32) {
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        for (r, t) in self.layout(rect) {
            painter.image(t.id(), r, uv, tint);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn img(w: usize, h: usize) -> ColorImage {
        let px = (0..w * h)
            .map(|i| Color32::from_rgba_premultiplied((i % w) as u8, (i / w) as u8, 7, 255))
            .collect();
        ColorImage::new([w, h], px)
    }

    #[test]
    fn grid_covers_odd_sizes_and_one_pixel_edges() {
        assert_eq!(grid(4097, 1, 4096), vec![[0, 0, 4096, 1], [4096, 0, 1, 1]]);
        assert_eq!(grid(4096, 4096, 4096), vec![[0, 0, 4096, 4096]]);
        assert_eq!(
            grid(5, 3, 2),
            vec![
                [0, 0, 2, 2],
                [2, 0, 2, 2],
                [4, 0, 1, 2],
                [0, 2, 2, 1],
                [2, 2, 2, 1],
                [4, 2, 1, 1]
            ]
        );
        assert!(grid(0, 10, 4).is_empty());
        assert_eq!(grid(3, 1, 0).len(), 3);
    }

    #[test]
    fn split_keeps_a_small_image_whole_and_tiles_a_large_one_pixel_exact() {
        let one = split(img(10, 4), 16);
        assert_eq!(one.parts.len(), 1);
        assert_eq!(one.parts[0].0, [0, 0, 10, 4]);
        assert_eq!(one.parts[0].1.pixels(), img(10, 4).pixels());

        let src = img(5, 3);
        let t = split(src.clone(), 2);
        assert_eq!(t.size, [5, 3]);
        assert_eq!(t.parts.len(), 6);
        for ([x, y, w, h], part) in &t.parts {
            assert_eq!(part.resolution(), [*w, *h]);
            for r in 0..*h {
                for c in 0..*w {
                    assert_eq!(part.pixels()[r * w + c], src.pixels()[(y + r) * 5 + x + c]);
                }
            }
        }
    }

    #[test]
    fn a_patch_inside_one_tile_is_moved_to_its_tile_local_position() {
        let tiles = grid(8, 8, 4);
        let out = cut(img(2, 2), [5, 1], tiles);
        assert_eq!(out.len(), 1);
        assert_eq!((out[0].0, out[0].1), (1, [1, 1]));
        assert_eq!(out[0].2.pixels(), img(2, 2).pixels());
    }

    #[test]
    fn a_patch_across_tile_borders_is_split_by_tile() {
        let tiles = grid(8, 8, 4);
        let patch = img(3, 3);
        let out = cut(patch.clone(), [3, 3], tiles);
        let got: Vec<_> = out
            .iter()
            .map(|(i, p, c)| (*i, *p, c.resolution()))
            .collect();
        assert_eq!(
            got,
            vec![
                (0, [3, 3], [1, 1]),
                (1, [0, 3], [2, 1]),
                (2, [3, 0], [1, 2]),
                (3, [0, 0], [2, 2])
            ]
        );
        assert_eq!(out[3].2.pixels()[0], patch.pixels()[3 + 1]);
        assert_eq!(out[1].2.pixels(), patch.pixels()[1..3].to_vec());
    }

    #[test]
    fn a_patch_reaching_past_the_last_tile_is_clipped() {
        let tiles = grid(5, 5, 4);
        let out = cut(img(3, 1), [4, 4], tiles.iter().copied());
        assert_eq!(out.len(), 1);
        assert_eq!(
            (out[0].0, out[0].1, out[0].2.resolution()),
            (3, [0, 0], [1, 1])
        );
        assert!(cut(img(2, 2), [9, 9], tiles).is_empty());
    }

    #[test]
    fn zoom_buckets_stop_where_the_render_stops_growing() {
        assert_eq!(zoom_bucket(4096.0, [100.0, 100.0]), 4096);
        assert_eq!(zoom_bucket(8192.0, [100.0, 100.0]), 4096);
        assert_eq!(zoom_bucket(16384.0, [100.0, 100.0]), 4096);
        assert_eq!(zoom_bucket(3000.0, [100.0, 100.0]), 4096);
        assert_eq!(zoom_bucket(600.0, [100.0, 100.0]), 1024);
        assert_eq!(zoom_bucket(16384.0, [800.0, 100.0]), 16384);
        assert_eq!(zoom_bucket(1e6, [100.0, 0.0]), 16384);
        assert_eq!(zoom_bucket(1e6, [1.0, 1000.0]), 32);
    }

    #[test]
    fn layout_maps_tiles_to_matching_screen_rects() {
        let t = Tiled {
            size: [5000, 300],
            parts: grid(5000, 300, 4096).into_iter().map(|r| (r, ())).collect(),
        };
        let rects: Vec<Rect> = t
            .layout(Rect::from_min_size(pos2(10.0, 20.0), [500.0, 30.0].into()))
            .map(|(r, ())| r)
            .collect();
        assert_eq!(rects.len(), 2);
        assert_eq!(
            (rects[0].min, rects[1].max),
            (pos2(10.0, 20.0), pos2(510.0, 50.0))
        );
        assert!(
            (rects[0].max.x - 419.6).abs() < 1e-3 && rects[1].min == pos2(rects[0].max.x, 20.0)
        );
    }

    #[test]
    #[ignore = "perf measurement"]
    fn split_8000x6000() {
        for _ in 0..5 {
            let rgba = vec![90u8; 8000 * 6000 * 4];
            let t = std::time::Instant::now();
            let ci = ColorImage::from_rgba_unmultiplied([8000, 6000], &rgba);
            let t_ci = t.elapsed();
            let t = std::time::Instant::now();
            let tiled = split(ci, 4096);
            eprintln!(
                "8000x6000: rgba->ColorImage {t_ci:?}, split into {} tiles {:?}",
                tiled.parts.len(),
                t.elapsed()
            );
        }
    }
}
