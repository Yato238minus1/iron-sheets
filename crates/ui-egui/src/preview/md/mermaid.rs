use egui::ColorImage;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct Job {
    pub source: String,
    pub dark: bool,
    pub w_pts: f32,
    pub ppp: f32,
    pub px_w: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    Url(String),
    Note(String),
}

#[derive(Clone, Debug)]
pub struct Label {
    pub rect: egui::Rect,
    pub text: String,
    pub size: f32,
    pub link: Option<Link>,
    pub shape: Option<egui::Rect>,
    pub node: Option<String>,
}

#[derive(Debug)]
pub struct DiagramText {
    pub size: [f32; 2],
    pub labels: Vec<Label>,
    pub edges: Vec<Edge>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub points: Vec<egui::Pos2>,
}

#[derive(Debug)]
pub struct Rendered {
    pub dims: [u32; 2],
    pub image: ColorImage,
    pub text: Arc<DiagramText>,
}

#[derive(Debug)]
pub struct Fail {
    pub msg: String,
    pub transient: bool,
}

pub(super) fn fail(msg: impl ToString) -> Fail {
    Fail {
        msg: msg.to_string(),
        transient: false,
    }
}

#[cfg(feature = "mermaid")]
pub use super::mermaid_render::render;
#[cfg(not(feature = "mermaid"))]
pub fn render(_: &Job) -> Result<Rendered, Fail> {
    Err(fail(iron_sheets_app_core::i18n::tr(
        "Mermaid is not built in (cargo feature `mermaid`)",
    )))
}

const BASE_FONT: f32 = 15.0;

pub fn scale(font_size: f32) -> f32 {
    (font_size / BASE_FONT).clamp(0.4, 4.0)
}

pub fn job(src: &str, dark: bool, w: f32, ppp: f32, scale: f32) -> (PathBuf, Job) {
    use std::hash::BuildHasher;
    let bucket = (w / 64.0).ceil() * 64.0;
    let key = rustc_hash::FxBuildHasher.hash_one((
        src,
        dark,
        bucket as u32,
        ppp.to_bits(),
        scale.to_bits(),
    ));
    let job = Job {
        source: src.to_string(),
        dark,
        w_pts: bucket / scale,
        ppp: ppp * scale,
        px_w: None,
    };
    (PathBuf::from(format!("mermaid:{key:x}")), job)
}

pub fn shown_size([iw, ih]: [u32; 2], w: f32, scale: f32) -> egui::Vec2 {
    let (iw, ih) = (iw.max(1) as f32, ih as f32);
    let k = (w / iw).min(scale);
    egui::vec2(iw * k, ih * k)
}

pub fn short(e: &str) -> String {
    let l = e.lines().find(|l| !l.trim().is_empty()).unwrap_or(e).trim();
    if l.chars().count() > 70 {
        l.chars().take(70).collect::<String>() + "..."
    } else {
        l.to_string()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn diagrams_grow_with_the_font_but_fit_the_column() {
        let s = super::scale(30.0);
        assert_eq!(
            super::shown_size([100, 50], 1000.0, s),
            egui::vec2(200.0, 100.0)
        );
        assert_eq!(
            super::shown_size([100, 50], 150.0, s),
            egui::vec2(150.0, 75.0)
        );
        assert_eq!(
            super::shown_size([100, 50], 1000.0, super::scale(15.0)),
            egui::vec2(100.0, 50.0)
        );
        let (a, ja) = super::job("graph TD", true, 600.0, 2.0, 1.0);
        let (b, jb) = super::job("graph TD", true, 600.0, 2.0, s);
        assert_ne!(a, b);
        assert_eq!(
            (ja.w_pts * ja.ppp, jb.w_pts * jb.ppp),
            (640.0 * 2.0, 640.0 * 2.0)
        );
    }
}
