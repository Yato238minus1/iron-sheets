use super::images::ImageCache;
#[cfg(feature = "remote-images")]
use super::images::ImgInfo;
use super::layout::image_size;
use egui::{Rect, Sense, Vec2, vec2};
use iron_sheets_app_core::command::{Command, Consent};
use iron_sheets_app_core::i18n::{fill, tr};
#[cfg(feature = "remote-images")]
use iron_sheets_app_core::remote_images::{RemoteImage, RemoteImages};
#[cfg(feature = "remote-images")]
use iron_sheets_core::{config::AppConfig, paths::AppDirs};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum RemoteLook {
    Image(PathBuf),
    Ask,
    Auto,
    Loading,
    Failed(String),
}

#[derive(Default)]
pub struct Remote {
    #[cfg(feature = "remote-images")]
    images: RemoteImages,
    #[cfg(feature = "remote-images")]
    seen: u64,
    #[cfg(feature = "remote-images")]
    trust: (bool, Vec<String>),
    #[cfg(feature = "remote-images")]
    shared: PathBuf,
    pub rev: u64,
}

impl ImageCache {
    #[cfg(feature = "remote-images")]
    pub(crate) fn sync_remote(
        &mut self,
        images: &RemoteImages,
        config: &AppConfig,
        dirs: &AppDirs,
    ) -> bool {
        let r = &mut self.remote;
        let g = images.generation();
        let same_trust = r.trust.0 == config.trust_remote && r.trust.1 == config.trusted_folders;
        if g == r.seen && same_trust {
            return false;
        }
        if !same_trust {
            r.trust = (config.trust_remote, config.trusted_folders.clone());
            r.shared = dirs.shared_dir();
        }
        let new = images.ready_since(r.seen);
        (r.images, r.seen) = (images.clone(), g);
        r.rev += 1;
        for p in new {
            self.forget(&p);
        }
        true
    }

    #[cfg(feature = "remote-images")]
    pub(crate) fn remote_look(&mut self, url: &str, note: &Path) -> Option<RemoteLook> {
        let url = url.trim();
        if !iron_sheets_app_core::remote_images::is_remote(url) {
            return None;
        }
        let (all, folders) = &self.remote.trust;
        Some(match self.remote.images.get(url) {
            None if iron_sheets_core::config::remote_trusted(
                *all,
                folders,
                &self.remote.shared,
                note,
            ) =>
            {
                RemoteLook::Auto
            }
            None => RemoteLook::Ask,
            Some(RemoteImage::Loading) => RemoteLook::Loading,
            Some(RemoteImage::Failed(e)) => RemoteLook::Failed(e),
            Some(RemoteImage::Ready(p)) => match self.info_from_header(&p) {
                ImgInfo::Failed(e) => RemoteLook::Failed(e),
                ImgInfo::Known([w, h])
                    if u64::from(w) * u64::from(h) > super::images::MAX_FOREIGN_PIXELS =>
                {
                    RemoteLook::Failed(tr("the image has too many pixels").to_string())
                }
                _ => RemoteLook::Image(p),
            },
        })
    }

    #[cfg(not(feature = "remote-images"))]
    pub(crate) fn remote_look(&mut self, _: &str, _: &Path) -> Option<RemoteLook> {
        None
    }

    #[cfg(feature = "d2")]
    pub(crate) fn web_pictures(
        &mut self,
        note: &Path,
    ) -> std::collections::BTreeMap<String, PathBuf> {
        #[cfg(feature = "remote-images")]
        let known = self.remote.images.known();
        #[cfg(not(feature = "remote-images"))]
        let known = Vec::<String>::new();
        let look = |u: String| match self.remote_look(&u, note)? {
            RemoteLook::Image(p) => Some((u, p)),
            _ => None,
        };
        known.into_iter().filter_map(look).collect()
    }
}

impl RemoteLook {
    pub(crate) fn auto_load(&self, url: &str, note: &Path) -> Option<Command> {
        (*self == RemoteLook::Auto).then(|| load(url, note, Consent::Auto))?
    }

    pub(crate) fn clicked(&self, url: &str, note: &Path) -> Option<Command> {
        match self {
            RemoteLook::Ask => load(url, note, Consent::Ask),
            RemoteLook::Failed(_) => load(url, note, Consent::Given),
            _ => None,
        }
    }

    pub(crate) fn inline_text(&self, url: &str, alt: &str) -> String {
        let name = if alt.is_empty() { tr("image") } else { alt };
        let text = match self {
            RemoteLook::Ask => tr("{name} (load from {host})"),
            RemoteLook::Failed(_) => tr("{name} (retry)"),
            _ => tr("{name} (loading)"),
        };
        let host = iron_sheets_md::url_host(url);
        fill(text, &[("name", name), ("host", host)])
    }

    pub(crate) fn line_text(&self, url: &str) -> String {
        let name = url.rsplit('/').next().unwrap_or("");
        self.inline_text(url, &iron_sheets_md::embed::percent_decode(name))
    }

    pub(crate) fn tip(&self, url: &str) -> String {
        match self {
            RemoteLook::Failed(e) => format!("{url}\n{e}"),
            _ => url.to_string(),
        }
    }
}

#[cfg(feature = "remote-images")]
fn load(url: &str, note: &Path, consent: Consent) -> Option<Command> {
    Some(Command::LoadRemoteImage {
        url: url.trim().to_string(),
        from: note.to_path_buf(),
        consent,
    })
}

#[cfg(not(feature = "remote-images"))]
fn load(_: &str, _: &Path, _: Consent) -> Option<Command> {
    None
}

pub(crate) fn box_size(want: Option<iron_sheets_md::ImageSize>, w: f32) -> Vec2 {
    match want {
        Some(_) => image_size([16, 9], want, w),
        None => vec2(w.min(320.0), 120.0),
    }
}

pub(crate) fn line(
    ui: &egui::Ui,
    rect: Rect,
    id: egui::Id,
    (look, url): (&RemoteLook, &str),
    note: &Path,
) -> Option<Command> {
    let font = egui::FontId::new(rect.height() * 0.6, crate::theme::families().preview);
    let color = ui.visuals().hyperlink_color;
    let mut job = egui::text::LayoutJob::simple_singleline(look.line_text(url), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width());
    let g = ui.painter().layout_job(job);
    let at = rect.left_center() - vec2(0.0, g.size().y / 2.0);
    let resp = ui.interact(Rect::from_min_size(at, g.size()), id, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, g.text()));
    ui.painter().galley(at, g, color);
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(look.tip(url));
    match resp.clicked() {
        true => look.clicked(url, note),
        false => look.auto_load(url, note),
    }
}

pub(crate) fn paint(
    ui: &egui::Ui,
    rect: Rect,
    id: egui::Id,
    (look, url, alt): (&RemoteLook, &str, &str),
    note: &Path,
) -> Option<Command> {
    let v = ui.visuals();
    let painter = ui.painter_at(rect);
    painter.rect(
        rect,
        4.0,
        v.faint_bg_color,
        v.widgets.noninteractive.bg_stroke,
        egui::StrokeKind::Inside,
    );
    let host = iron_sheets_md::url_host(url);
    let kind = if alt.is_empty() { tr("Image") } else { alt };
    let (label, action) = match look {
        RemoteLook::Ask => (
            fill(
                tr("{kind} from {host}, not loaded"),
                &[("kind", kind), ("host", host)],
            ),
            Some(tr("Load")),
        ),
        RemoteLook::Failed(e) => (
            fill(tr("Cannot load the image: {error}"), &[("error", e)]),
            Some(tr("Retry")),
        ),
        _ => (
            fill(tr("Loading the image from {host}"), &[("host", host)]),
            None,
        ),
    };
    let font = egui::TextStyle::Body.resolve(ui.style());
    let text = |s: String, w: f32, color| {
        let mut job = egui::text::LayoutJob::simple(s, font.clone(), color, w.max(10.0));
        job.wrap.max_rows = 2;
        job.halign = egui::Align::Center;
        painter.layout_job(job)
    };
    let label_g = text(label.clone(), rect.width() - 16.0, v.weak_text_color());
    let side = ui.spacing().interact_size.y;
    let room = rect.height() >= label_g.size().y + side + 16.0;
    let mut top = rect.center().y - label_g.size().y / 2.0;
    let mut hit = rect;
    if let Some(a) = action {
        let g = text(a.to_string(), rect.width(), v.text_color());
        if room {
            top -= side / 2.0 + 4.0;
            let c = egui::pos2(rect.center().x, top + label_g.size().y + 8.0 + side / 2.0);
            hit = Rect::from_center_size(c, vec2(g.size().x + 24.0, side));
        }
        let resp = ui.interact(hit, id, Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, a));
        let s = ui.style().interact(&resp);
        painter.rect(
            hit,
            s.corner_radius,
            s.weak_bg_fill,
            s.bg_stroke,
            egui::StrokeKind::Inside,
        );
        let at = hit.center() - vec2(0.0, g.size().y / 2.0);
        painter.galley(at, g, s.text_color());
        let resp = resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(format!("{label}\n{url}"));
        if room {
            painter.galley(
                egui::pos2(rect.center().x, top),
                label_g,
                v.weak_text_color(),
            );
        }
        if resp.clicked() {
            return look.clicked(url, note);
        }
        return None;
    }
    painter.galley(
        egui::pos2(rect.center().x, top),
        label_g,
        v.weak_text_color(),
    );
    look.auto_load(url, note)
}

#[cfg(all(test, feature = "remote-images"))]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::time::{Duration, Instant};

    fn png_claiming(w: u32, h: u32) -> Vec<u8> {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(1, 1)
            .write_to(&mut png, image::ImageFormat::Png)
            .expect("png");
        let mut b = png.into_inner();
        b[16..20].copy_from_slice(&w.to_be_bytes());
        b[20..24].copy_from_slice(&h.to_be_bytes());
        let crc = !b[12..29].iter().fold(!0u32, |c, &x| {
            (0..8).fold(c ^ u32::from(x), |c, _| {
                (c >> 1) ^ (0xedb8_8320 & (c & 1).wrapping_neg())
            })
        });
        b[29..33].copy_from_slice(&crc.to_be_bytes());
        b
    }

    fn serve(body: Vec<u8>) -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let base = format!("http://{}", l.local_addr().expect("addr"));
        std::thread::spawn(move || {
            for mut s in l.incoming().flatten() {
                let _ = s.read(&mut [0u8; 4096]);
                let n = body.len();
                let _ = write!(
                    s,
                    "HTTP/1.1 200 OK\r\nContent-Length: {n}\r\nConnection: close\r\n\r\n"
                );
                let _ = s.write_all(&body);
            }
        });
        base
    }

    #[test]
    fn a_huge_image_fails_from_its_header_and_is_never_decoded() {
        let url = format!("{}/p.png", serve(png_claiming(20_000, 20_000)));
        let dir = std::env::temp_dir().join(format!("iron-sheets-huge-{}", std::process::id()));
        let mut caches = vec![dir.clone()];
        if cfg!(unix) {
            caches.push(PathBuf::from(format!("/{}", dir.display())));
        }
        let ctx = egui::Context::default();
        for cache in caches {
            let images = RemoteImages::default();
            let waker: std::sync::Arc<dyn iron_sheets_app_core::platform::Waker> =
                std::sync::Arc::new(crate::platform_egui::EguiWaker(ctx.clone()));
            images.load(&url, &cache, &waker);
            let mut c = ImageCache::default();
            let t = Instant::now();
            let failed = loop {
                c.sync_remote(&images, &AppConfig::default(), &AppDirs::at(&cache));
                c.poll(&ctx);
                match c.remote_look(&url, Path::new("/n.md")) {
                    Some(RemoteLook::Failed(e)) => break e,
                    Some(RemoteLook::Image(p)) => {
                        let _ = c.texture(&p);
                    }
                    _ => {}
                }
                assert_eq!(c.started(), 0, "decoding {}", cache.display());
                assert!(t.elapsed() < Duration::from_secs(10), "timed out");
                std::thread::sleep(Duration::from_millis(1));
            };
            assert!(failed.contains("pixels"), "{}: {failed}", cache.display());
            assert_eq!(c.started(), 0);
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
