use crate::preview::markdown::images::{ImageCache, ImgInfo};
use crate::state::AppState;
#[cfg(feature = "quotes")]
use egui::{Align, Layout, UiBuilder};
use egui::{Color32, Rect, pos2};
#[cfg(feature = "quotes")]
use iron_sheets_app_core::i18n::tr;
#[cfg(feature = "quotes")]
use iron_sheets_app_core::newtab::{Quote, pick, seed};
use std::path::PathBuf;
#[cfg(feature = "quotes")]
use std::sync::mpsc::Receiver;

#[derive(Default)]
pub struct NewTabUi {
    #[cfg(feature = "quotes")]
    quote: Option<(u64, String, iron_sheets_app_core::i18n::Lang, Option<Quote>)>,
    #[cfg(feature = "quotes")]
    quote_rx: Option<Receiver<(Option<Quote>, Option<String>)>>,
    images: ImageCache,
    image_path: PathBuf,
    image_failed: PathBuf,
}

pub fn show(
    ui: &mut egui::Ui,
    state: &mut AppState,
    #[cfg_attr(not(feature = "quotes"), allow(unused))] tab_id: u64,
) {
    let (image, quotes, file) = {
        let e = state.ui.eff.get(
            &state.config,
            state.settings.theme.as_ref(),
            &state.settings.snippets,
            (state.config_gen, state.settings_gen),
        );
        let abs = |p: &str| {
            if p.trim().is_empty() {
                String::new()
            } else {
                state.dirs.config.join(p.trim()).display().to_string()
            }
        };
        (
            abs(&e.newtab_image),
            e.newtab_quotes,
            abs(&e.newtab_quotes_file),
        )
    };
    let full = ui.max_rect();
    let n = &mut state.ui.newtab;
    if n.image_path.as_os_str() != image.as_str() {
        n.images = ImageCache::default();
        n.image_path = PathBuf::from(&image);
    }
    if !image.is_empty() {
        n.images.poll(ui.ctx());
        let path = n.image_path.clone();
        if let ImgInfo::Failed(e) = n.images.info(&path) {
            if n.image_failed != path {
                n.image_failed = path.clone();
                state
                    .status
                    .error(format!("New-tab background image {image}: {e}"));
            }
        } else if let Some(tex) = state.ui.newtab.images.texture(&path) {
            let [w, h] = tex.resolution();
            let k = (full.width() / w as f32).max(full.height() / h as f32);
            let (fu, fv) = (
                full.width() / (w as f32 * k),
                full.height() / (h as f32 * k),
            );
            let uv = Rect::from_min_max(
                pos2((1.0 - fu) / 2.0, (1.0 - fv) / 2.0),
                pos2((1.0 + fu) / 2.0, (1.0 + fv) / 2.0),
            );
            ui.painter_at(full)
                .image(tex.id(), full, uv, Color32::from_white_alpha(60));
        }
    }
    #[cfg(feature = "quotes")]
    if quotes {
        quote(ui, state, tab_id, file, full);
    }
    #[cfg(not(feature = "quotes"))]
    let _ = (quotes, file);
}

#[cfg(feature = "quotes")]
fn quote(ui: &mut egui::Ui, state: &mut AppState, tab_id: u64, file: String, full: Rect) {
    let n = &mut state.ui.newtab;
    let stale = n.quote.as_ref().is_none_or(|(id, f, l, _)| {
        *id != tab_id || *f != file || *l != iron_sheets_app_core::i18n::current()
    });
    if stale {
        let (tx, rx) = std::sync::mpsc::channel();
        let (ctx, f) = (ui.ctx().clone(), file.clone());
        let _ = std::thread::Builder::new()
            .name("iron-sheets-quote".into())
            .spawn(move || {
                let _ = tx.send(pick(&f, seed()));
                ctx.request_repaint();
            });
        n.quote = Some((tab_id, file, iron_sheets_app_core::i18n::current(), None));
        n.quote_rx = Some(rx);
    }
    match n.quote_rx.as_ref().map(Receiver::try_recv) {
        Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
            n.quote_rx = None;
            state.status.error(tr("The quotes file could not be read"));
        }
        Some(Ok((q, err))) => {
            n.quote_rx = None;
            if let Some((_, _, _, slot)) = &mut n.quote {
                *slot = q;
            }
            if let Some(e) = err {
                state.status.error(e);
            }
        }
        _ => {}
    }
    let Some((_, _, _, Some(q))) = &state.ui.newtab.quote else {
        return;
    };
    let w = (full.width() - 40.0).clamp(0.0, 640.0);
    let area = Rect::from_min_max(
        pos2(full.center().x - w / 2.0, full.bottom() - 120.0),
        pos2(full.center().x + w / 2.0, full.bottom() - 14.0),
    );
    let mut ui = ui.new_child(
        UiBuilder::new()
            .max_rect(area)
            .layout(Layout::bottom_up(Align::Center)),
    );
    if let Some(a) = &q.author {
        ui.label(egui::RichText::new(format!("— {a}")).weak());
    }
    ui.label(egui::RichText::new(&q.text).italics());
}
