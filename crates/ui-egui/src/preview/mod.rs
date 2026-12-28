#[cfg(any(feature = "excalidraw", feature = "svg"))]
pub mod excalidraw;
pub mod markdown;
pub mod popup;
pub mod typst;

#[cfg(any(feature = "excalidraw", feature = "svg"))]
pub use excalidraw::ExcalidrawPreview;

use crate::state::AppState;
use crate::tiles::{self, Tiled};
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_core::FileKind;
use std::path::PathBuf;

const MAX_PIXELS: f64 = 16.0 * 1024.0 * 1024.0;

const KEEP_BYTES: usize = 192 << 20;

pub trait Held: Default {
    fn bytes(&self) -> usize;
    fn free(&mut self) {
        *self = Self::default();
    }
}

struct Kept<T> {
    viewport: egui::ViewportId,
    pass: u64,
    used: std::time::Instant,
    value: T,
}

impl<T> Kept<T> {
    fn shown(&self, ctx: &egui::Context) -> bool {
        let now = ctx.cumulative_pass_nr_for(self.viewport);
        now > 0 && self.pass + 1 >= now
    }
}

pub struct PerTab<T, K = u64>(rustc_hash::FxHashMap<K, Kept<T>>);

impl<T, K> Default for PerTab<T, K> {
    fn default() -> Self {
        Self(Default::default())
    }
}

impl<T: Held, K: std::hash::Hash + Eq> PerTab<T, K> {
    pub fn take(&mut self, key: &K) -> T {
        self.0.remove(key).map_or_else(T::default, |e| e.value)
    }

    pub fn put(&mut self, ctx: &egui::Context, key: K, value: T) {
        let kept = Kept {
            viewport: ctx.viewport_id(),
            pass: ctx.cumulative_pass_nr(),
            used: std::time::Instant::now(),
            value,
        };
        self.0.insert(key, kept);
        self.fit(ctx, KEEP_BYTES);
    }

    pub fn retain(&mut self, wanted: impl Fn(&K) -> bool) {
        self.0.retain(|k, _| wanted(k));
    }

    fn fit(&mut self, ctx: &egui::Context, limit: usize) {
        let mut hidden = Vec::new();
        let mut held = 0;
        for e in self.0.values_mut() {
            let bytes = e.value.bytes();
            held += bytes;
            if e.shown(ctx) {
                continue;
            }
            if bytes == 0 {
                e.value.free();
            } else {
                hidden.push((bytes, e));
            }
        }
        hidden.sort_by_key(|(_, e)| e.used);
        for (bytes, e) in hidden {
            if held <= limit {
                break;
            }
            e.value.free();
            held -= bytes;
        }
    }

    fn values(&self) -> impl Iterator<Item = &T> {
        self.0.values().map(|e| &e.value)
    }
}

impl PerTab<ImagePreview, PathBuf> {
    pub fn in_flight(&self) -> usize {
        self.values().map(ImagePreview::in_flight).sum()
    }

    pub fn size_of(&self, key: &std::path::Path) -> Option<[usize; 2]> {
        self.0.get(key)?.value.dims
    }

    pub fn texture_sizes(&self) -> Vec<[usize; 2]> {
        self.values()
            .filter_map(|p| p.texture.as_ref())
            .flat_map(|t| t.parts.iter().map(|(_, h)| h.resolution()))
            .collect()
    }
}

type Decoded = (Tiled<egui::ColorImage>, [usize; 2]);

#[derive(Default)]
pub struct ImagePreview {
    version: Option<(u64, Option<std::time::SystemTime>)>,
    texture: Option<Tiled<egui::TextureHandle>>,
    dims: Option<[usize; 2]>,
    rx: Option<crossbeam_channel::Receiver<Result<Decoded, String>>>,
    error: Option<String>,
}

impl Held for ImagePreview {
    fn bytes(&self) -> usize {
        self.texture.as_ref().map_or(0, Tiled::bytes)
    }
}

impl ImagePreview {
    pub fn in_flight(&self) -> usize {
        usize::from(
            self.rx
                .as_ref()
                .is_some_and(crossbeam_channel::Receiver::is_empty),
        )
    }

    fn start_load(&mut self, ctx: &egui::Context, path: &std::path::Path) {
        self.texture = None;
        self.dims = None;
        self.error = None;
        let (tx, rx) = crossbeam_channel::unbounded();
        self.rx = Some(rx);
        let side = ctx.input(|i| i.max_texture_side);
        let (p, ctx) = (path.to_path_buf(), ctx.clone());
        let spawned = std::thread::Builder::new()
            .name("iron-sheets-img".into())
            .spawn(move || {
                let r = crate::preview::markdown::images::open(&p)
                    .map_err(|e| e.to_string())
                    .map(|img| {
                        let dims = [img.width() as usize, img.height() as usize];
                        let k = (MAX_PIXELS / (f64::from(img.width()) * f64::from(img.height())))
                            .sqrt();
                        let img = if k < 1.0 {
                            let (w, h) = (f64::from(img.width()) * k, f64::from(img.height()) * k);
                            img.resize(w as u32, h as u32, image::imageops::FilterType::Triangle)
                        } else {
                            img
                        };
                        let rgba = img.to_rgba8();
                        drop(img);
                        let size = [rgba.width() as usize, rgba.height() as usize];
                        let ci = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                        drop(rgba);
                        (tiles::split(ci, side), dims)
                    });
                let _ = tx.send(r);
                crate::platform_egui::wake_root(&ctx);
            });
        if let Err(e) = spawned {
            self.rx = None;
            self.error = Some(fill(
                tr("Cannot start image decoder: {error}"),
                &[("error", &e.to_string())],
            ));
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.rx else { return };
        match rx.try_recv() {
            Ok(Ok((img, dims))) => {
                self.texture = Some(img.load(ctx, "image_preview", Default::default()));
                self.dims = Some(dims);
                self.rx = None;
            }
            Ok(Err(e)) => {
                self.error = Some(e);
                self.rx = None;
            }
            Err(crossbeam_channel::TryRecvError::Disconnected) => {
                self.error = Some(tr("Image decoding failed unexpectedly").into());
                self.rx = None;
            }
            Err(crossbeam_channel::TryRecvError::Empty) => {}
        }
    }
}

pub fn show(ui: &mut egui::Ui, state: &mut AppState, tab_index: usize) {
    let Some(tab) = state.tabs.tabs.get(tab_index) else {
        return;
    };
    let path = tab.path.clone();
    let kind = state
        .docs
        .get(&path)
        .map_or_else(|| FileKind::from_path(&path), |d| d.kind);
    #[cfg(all(feature = "typst", feature = "pdf", feature = "pdf-view"))]
    if kind == FileKind::Markdown
        && state.config.md_preview_engine == iron_sheets_core::config::MdPreviewEngine::Typst
    {
        let mut p = std::mem::take(&mut state.ui.typst_preview);
        p.show(ui, state, tab_index);
        state.ui.typst_preview = p;
        return;
    }
    match kind {
        FileKind::Markdown | FileKind::Document => {
            let mut feats = std::mem::take(&mut state.ui.editor_features);
            let find = feats.preview_find(ui, state, tab_index);
            state.ui.editor_features = feats;
            let mut p = std::mem::take(&mut state.ui.md_preview);
            p.find = find;
            p.show(ui, state, tab_index);
            state.ui.md_preview = p;
        }
        FileKind::Typst => {
            let mut p = std::mem::take(&mut state.ui.typst_preview);
            p.show(ui, state, tab_index);
            state.ui.typst_preview = p;
        }
        FileKind::Image => {
            let tab = state.tabs.tabs.get(tab_index).map(|t| t.id);
            show_image_file(ui, state, &path, tab);
        }
        #[cfg(feature = "pdf-view")]
        FileKind::Pdf => {
            let mut p = std::mem::take(&mut state.ui.pdf_preview);
            p.show(ui, state, tab_index);
            state.ui.pdf_preview = p;
        }
        #[cfg(not(feature = "pdf-view"))]
        FileKind::Pdf => {}
        #[cfg(feature = "excalidraw")]
        FileKind::Excalidraw => {
            let mut p = std::mem::take(&mut state.ui.excalidraw_preview);
            p.show(ui, state, tab_index);
            state.ui.excalidraw_preview = p;
        }
        #[cfg(not(feature = "excalidraw"))]
        FileKind::Excalidraw => {}
        #[cfg(feature = "svg")]
        FileKind::Svg => {
            let mut p = std::mem::take(&mut state.ui.excalidraw_preview);
            p.show(ui, state, tab_index);
            state.ui.excalidraw_preview = p;
        }
        #[cfg(not(feature = "svg"))]
        FileKind::Svg => {}
        FileKind::Html => {
            let mut p = std::mem::take(&mut state.ui.md_preview);
            p.show_html(ui, state, tab_index);
            state.ui.md_preview = p;
        }
        FileKind::D2 => {
            let mut p = std::mem::take(&mut state.ui.md_preview);
            p.show_d2(ui, state, tab_index);
            state.ui.md_preview = p;
        }
        #[cfg(feature = "office")]
        FileKind::Sheet => {
            let mut p = std::mem::take(&mut state.ui.sheets);
            p.show(ui, state, tab_index);
            state.ui.sheets = p;
        }
        #[cfg(not(feature = "office"))]
        FileKind::Sheet => {}
        FileKind::Other => {}
    }
}

pub(crate) fn show_image_file(
    ui: &mut egui::Ui,
    state: &mut AppState,
    path: &std::path::Path,
    tab: Option<u64>,
) {
    let version = state
        .docs
        .get(path)
        .map_or((0, None), |d| match d.disk_mtime {
            Some(m) => (0, Some(m)),
            None => (d.version, None),
        });
    let mut p = state.ui.image_preview.take(&path.to_path_buf());
    let mut view = tab
        .and_then(|id| state.tabs.tabs.iter().find(|t| t.id == id))
        .map(|t| {
            t.image.map_or_else(crate::viewer::View::default, |v| {
                crate::viewer::View::restored(v.zoom, v.pan)
            })
        });
    show_image(
        ui,
        &mut p,
        path,
        version,
        state.config.animations,
        view.as_mut(),
    );
    state.ui.image_preview.put(ui.ctx(), path.to_path_buf(), p);
    if let Some(v) = view
        && let Some(t) = state.tabs.tabs.iter_mut().find(|t| Some(t.id) == tab)
    {
        let image =
            (v != crate::viewer::View::default() && v.zoom.is_finite() && v.pan.is_finite())
                .then_some(iron_sheets_core::workspace::ImageView {
                    zoom: v.zoom,
                    pan: [v.pan.x, v.pan.y],
                });
        t.image = image;
    }
}

fn show_image(
    ui: &mut egui::Ui,
    st: &mut ImagePreview,
    path: &std::path::Path,
    version: (u64, Option<std::time::SystemTime>),
    animations: bool,
    view: Option<&mut crate::viewer::View>,
) {
    if st.version != Some(version) {
        st.version = Some(version);
        st.start_load(ui.ctx(), path);
    }
    st.poll(ui.ctx());
    if let Some(e) = &st.error {
        let msg = fill(tr("Cannot show image: {error}"), &[("error", &e.clone())]);
        ui.vertical_centered(|ui| {
            ui.add_space(24.0);
            ui.colored_label(ui.visuals().error_fg_color, msg);
            ui.add_space(8.0);
            if ui.button(tr("Retry")).clicked() {
                st.start_load(ui.ctx(), path);
            }
        });
    } else if let Some(tex) = &st.texture {
        let sz = egui::vec2(tex.size[0] as f32, tex.size[1] as f32);
        if let Some(view) = view {
            crate::viewer::body(ui, view, sz, 1.0, &|_| true, |ui, r, _| {
                tex.paint(ui.painter(), r);
            });
            return;
        }
        let (area, _) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
        let scale = (area.width() / sz.x)
            .min(area.height() / sz.y)
            .clamp(0.01, 1.0);
        tex.paint(
            ui.painter(),
            egui::Rect::from_center_size(area.center(), sz * scale),
        );
    } else {
        let pulse = ui.style().animation_time > 0.0 && animations;
        let fill = crate::skeleton::fill(ui, pulse);
        crate::skeleton::image_box(
            ui,
            ui.available_rect_before_wrap(),
            fill,
            ui.visuals().widgets.noninteractive.bg_stroke,
            crate::theme::tokens::RADIUS,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disconnected_channel_sets_error_and_clears_rx() {
        let ctx = egui::Context::default();
        let (tx, rx) = crossbeam_channel::unbounded();
        let mut st = ImagePreview {
            version: Some((1, None)),
            rx: Some(rx),
            ..Default::default()
        };
        assert_eq!(st.in_flight(), 1);
        drop(tx);
        st.poll(&ctx);
        assert!(st.rx.is_none());
        assert_eq!(st.in_flight(), 0);
        assert!(
            st.error
                .as_deref()
                .is_some_and(|e| e.contains("failed unexpectedly"))
        );
    }

    #[test]
    fn ok_and_err_results_clear_rx() {
        let ctx = egui::Context::default();
        let (tx, rx) = crossbeam_channel::unbounded();
        let mut st = ImagePreview {
            version: Some((1, None)),
            rx: Some(rx),
            ..Default::default()
        };
        tx.send(Err("corrupt".into())).unwrap();
        st.poll(&ctx);
        assert!(st.rx.is_none() && st.in_flight() == 0);
        assert_eq!(st.error.as_deref(), Some("corrupt"));

        let (tx, rx) = crossbeam_channel::unbounded();
        let mut st = ImagePreview {
            version: Some((1, None)),
            rx: Some(rx),
            ..Default::default()
        };
        tx.send(Ok((
            tiles::split(egui::ColorImage::example(), 4096),
            [1, 1],
        )))
        .unwrap();
        st.poll(&ctx);
        assert!(st.rx.is_none() && st.in_flight() == 0);
        assert!(st.texture.is_some() && st.error.is_none());
    }
}

#[cfg(test)]
mod per_tab_tests {
    use super::{Held, PerTab};

    impl Held for u32 {
        fn bytes(&self) -> usize {
            *self as usize
        }
    }

    fn pass(ctx: &egui::Context, id: egui::ViewportId, show: bool, f: impl FnOnce(&egui::Context)) {
        let input = egui::RawInput {
            viewport_id: id,
            viewports: std::iter::once((id, egui::ViewportInfo::default())).collect(),
            ..Default::default()
        };
        let win = egui::ViewportId::from_hash_of("win");
        let mut f = Some(f);
        let mut out = ctx.run_ui(input, |ui| {
            if let Some(f) = f.take() {
                f(ui.ctx());
            }
            if show {
                ui.ctx()
                    .show_viewport_deferred(win, egui::ViewportBuilder::default(), |_, _| {});
            }
        });
        out.textures_delta.clear();
    }

    #[test]
    fn an_entry_a_window_shows_is_not_freed_by_the_main_window() {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let (root, win) = (
            egui::ViewportId::ROOT,
            egui::ViewportId::from_hash_of("win"),
        );
        let mut cache: PerTab<u32> = PerTab::default();
        pass(&ctx, root, true, |c| cache.put(c, 1, 10));
        pass(&ctx, win, false, |c| cache.put(c, 2, 20));
        for _ in 0..5 {
            pass(&ctx, root, true, |c| cache.fit(c, 20));
        }
        assert_eq!((cache.take(&1), cache.take(&2)), (0, 20));
        pass(&ctx, root, false, |c| cache.put(c, 3, 10));
        cache.retain(|k| *k != 3);
        assert_eq!(cache.take(&3), 0, "an entry nobody wants goes");
    }

    #[test]
    fn hidden_entries_over_the_byte_limit_go_oldest_first() {
        let ctx = egui::Context::default();
        let root = egui::ViewportId::ROOT;
        let mut cache: PerTab<u32> = PerTab::default();
        for k in 1..=4 {
            pass(&ctx, root, false, |c| cache.put(c, k, 10));
            pass(&ctx, root, false, |_| {});
        }
        pass(&ctx, root, false, |c| {
            cache.put(c, 1, 10);
            cache.fit(c, 20);
        });
        let left: Vec<u32> = (1..=4).map(|k| cache.take(&k)).collect();
        assert_eq!(left, [10, 0, 0, 10], "the shown and the newest stay");
    }
}
