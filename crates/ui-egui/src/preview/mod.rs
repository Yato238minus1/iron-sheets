#[cfg(feature = "excalidraw")]
pub mod excalidraw;
pub mod markdown;
pub mod popup;
pub mod typst;

#[cfg(feature = "excalidraw")]
pub use excalidraw::ExcalidrawPreview;

use crate::state::AppState;
use crate::tiles::{self, Tiled};
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_core::FileKind;
use std::path::PathBuf;

const MAX_PIXELS: f64 = 16.0 * 1024.0 * 1024.0;

pub struct PerTab<T, K = u64>(rustc_hash::FxHashMap<K, (u64, T)>);

impl<T, K> Default for PerTab<T, K> {
    fn default() -> Self {
        Self(Default::default())
    }
}

impl<T: Default, K: std::hash::Hash + Eq> PerTab<T, K> {
    pub fn take(&mut self, key: &K) -> T {
        let latest = self.0.values().map(|e| e.0).max().unwrap_or(0);
        self.0.retain(|_, (seen, _)| *seen + 1 >= latest);
        self.0.remove(key).map_or_else(T::default, |e| e.1)
    }

    pub fn put(&mut self, ctx: &egui::Context, key: K, v: T) {
        let pass = ctx.cumulative_pass_nr_for(egui::ViewportId::ROOT);
        self.0.insert(key, (pass, v));
    }

    fn values(&self) -> impl Iterator<Item = &T> {
        self.0.values().map(|e| &e.1)
    }
}

impl PerTab<ImagePreview, PathBuf> {
    pub fn in_flight(&self) -> usize {
        self.values().map(ImagePreview::in_flight).sum()
    }

    pub fn texture_sizes(&self) -> Vec<[usize; 2]> {
        self.values()
            .filter_map(|p| p.texture.as_ref())
            .flat_map(|t| t.parts.iter().map(|(_, h)| h.resolution()))
            .collect()
    }
}

#[derive(Default)]
pub struct ImagePreview {
    version: Option<(u64, Option<std::time::SystemTime>)>,
    texture: Option<Tiled<egui::TextureHandle>>,
    rx: Option<crossbeam_channel::Receiver<Result<Tiled<egui::ColorImage>, String>>>,
    error: Option<String>,
}

impl ImagePreview {
    pub fn in_flight(&self) -> usize {
        usize::from(self.rx.as_ref().is_some_and(|rx| rx.is_empty()))
    }

    fn start_load(&mut self, ctx: &egui::Context, path: &std::path::Path) {
        self.texture = None;
        self.error = None;
        let (tx, rx) = crossbeam_channel::unbounded();
        self.rx = Some(rx);
        let side = ctx.input(|i| i.max_texture_side);
        let (p, ctx) = (path.to_path_buf(), ctx.clone());
        let spawned = std::thread::Builder::new()
            .name("iron-sheets-img".into())
            .spawn(move || {
                let r = image::open(&p).map_err(|e| e.to_string()).map(|img| {
                    let k = (MAX_PIXELS / (img.width() as f64 * img.height() as f64)).sqrt();
                    let img = if k < 1.0 {
                        let (w, h) = (img.width() as f64 * k, img.height() as f64 * k);
                        img.resize(w as u32, h as u32, image::imageops::FilterType::Triangle)
                    } else {
                        img
                    };
                    let rgba = img.to_rgba8();
                    drop(img);
                    let size = [rgba.width() as usize, rgba.height() as usize];
                    let ci = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                    drop(rgba);
                    tiles::split(ci, side)
                });
                let _ = tx.send(r);
                ctx.request_repaint();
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
            Ok(Ok(img)) => {
                self.texture = Some(img.load(ctx, "image_preview", Default::default()));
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
        FileKind::Markdown => {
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
        FileKind::Image => show_image_file(ui, state, &path),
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
        FileKind::Other => {}
    }
}

pub(crate) fn show_image_file(ui: &mut egui::Ui, state: &mut AppState, path: &std::path::Path) {
    let version = state
        .docs
        .get(path)
        .map_or((0, None), |d| (d.version, d.disk_mtime));
    let mut p = state.ui.image_preview.take(&path.to_path_buf());
    show_image(ui, &mut p, path, version, state.config.animations);
    state.ui.image_preview.put(ui.ctx(), path.to_path_buf(), p);
}

fn show_image(
    ui: &mut egui::Ui,
    st: &mut ImagePreview,
    path: &std::path::Path,
    version: (u64, Option<std::time::SystemTime>),
    animations: bool,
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
        let (area, _) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
        let sz = egui::vec2(tex.size[0] as f32, tex.size[1] as f32);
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
        tx.send(Ok(tiles::split(egui::ColorImage::example(), 4096)))
            .unwrap();
        st.poll(&ctx);
        assert!(st.rx.is_none() && st.in_flight() == 0);
        assert!(st.texture.is_some() && st.error.is_none());
    }
}
