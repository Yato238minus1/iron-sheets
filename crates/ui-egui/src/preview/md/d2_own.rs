use super::mermaid::{DiagramText, Extras, Job, Rendered};
use super::play::{Film, Open, Stop, Way};
use d2_rs_core::CancellationToken;
use egui::{Color32, ColorImage};
use iron_sheets_app_core::d2::own::{Program, Wish, installed};
use iron_sheets_app_core::i18n::{fill, tr};
use std::io::Cursor;
use std::sync::Arc;

const NS_PER_MS: u64 = 1_000_000;
const MAX_FRAME_BYTES: usize = 256 << 20;
const MAX_SIDE: u32 = 16_000;
const PNG_SCALE: f32 = 2.0;

struct Reel {
    frames: Vec<(u64, ColorImage)>,
    stops: [Stop; 1],
    text: Arc<DiagramText>,
}

impl Reel {
    fn index(&self, at: u64) -> usize {
        let at = at % self.period();
        let ended = self.frames.partition_point(|f| f.0 <= at);
        ended.min(self.frames.len() - 1)
    }
}

impl Film for Reel {
    fn period(&self) -> u64 {
        self.frames.last().map_or(1, |f| f.0).max(1)
    }

    fn stops(&self) -> &[Stop] {
        &self.stops
    }

    fn stop_at(&self, _: u64) -> usize {
        0
    }

    fn next_change(&self, at: u64) -> u64 {
        let end = self.frames[self.index(at)].0;
        end.saturating_sub(at % self.period()).max(1)
    }

    fn open(&self, _: usize, _: Open) -> Way {
        Way::new(None, Vec::new(), Vec::new(), 0..self.period())
    }

    fn text(&self, _: usize) -> Arc<DiagramText> {
        self.text.clone()
    }

    fn line(&self) -> Option<[Color32; 2]> {
        None
    }

    fn weight(&self) -> usize {
        self.frames.iter().map(|f| f.1.pixels().len() * 4).sum()
    }

    fn paint(&self, at: u64, _: u32) -> Result<ColorImage, String> {
        Ok(self.frames[self.index(at)].1.clone())
    }
}

fn limits(bytes: usize) -> image::Limits {
    let mut l = image::Limits::default();
    l.max_image_width = Some(MAX_SIDE);
    l.max_image_height = Some(MAX_SIDE);
    l.max_alloc = Some(bytes as u64);
    l
}

fn picture(i: &image::RgbaImage) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw())
}

fn still(bytes: &[u8]) -> Result<ColorImage, String> {
    let mut r = image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Png);
    r.limits(limits(MAX_FRAME_BYTES));
    let i = r.decode().map_err(|e| e.to_string())?;
    Ok(picture(&i.into_rgba8()))
}

fn frames(bytes: &[u8]) -> Result<Vec<(u64, ColorImage)>, String> {
    use image::{AnimationDecoder, ImageDecoder};
    let mut d =
        image::codecs::gif::GifDecoder::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    d.set_limits(limits(MAX_FRAME_BYTES))
        .map_err(|e| e.to_string())?;
    let (mut out, mut end, mut total) = (Vec::new(), 0, 0);
    for f in d.into_frames() {
        let f = f.map_err(|e| e.to_string())?;
        let (ms, by) = f.delay().numer_denom_ms();
        end += (u64::from(ms) * NS_PER_MS / u64::from(by.max(1))).max(10 * NS_PER_MS);
        total += f.buffer().as_raw().len();
        if total > MAX_FRAME_BYTES {
            return Err(tr("the animation is too large").into());
        }
        out.push((end, picture(f.buffer())));
    }
    Ok(out)
}

pub fn render(
    program: &Program,
    job: &Job,
    cancel: &CancellationToken,
    scale: impl Fn([f32; 2]) -> f32,
) -> Result<Rendered, String> {
    let wish = Wish {
        dark: job.dark,
        moving: job.context.motion,
    };
    let bytes = program.draw(&job.source, wish, || cancel.error().is_some())?;
    let (image, frames, k) = if bytes.starts_with(b"GIF8") {
        let f = frames(&bytes)?;
        let first = f.first().map(|f| f.1.clone());
        (first.ok_or("empty animation")?, f, 1.0)
    } else {
        (still(&bytes)?, Vec::new(), PNG_SCALE)
    };
    let size = image.resolution().map(|v| v as f32 / k);
    let text = Arc::new(DiagramText {
        size,
        ..Default::default()
    });
    let film = (job.context.motion && frames.len() > 1).then(|| {
        let end = frames.last().map_or(1, |f| f.0);
        Arc::new(Reel {
            frames,
            stops: [Stop {
                path: String::new(),
                arrive: 0,
                end,
            }],
            text: text.clone(),
        }) as Arc<dyn Film>
    });
    let image = shrunk(image, size[0] * scale(size));
    Ok(Rendered {
        dims: size.map(|v| v.ceil() as u32),
        image,
        text,
        extras: Extras {
            film,
            ..Default::default()
        },
    })
}

fn shrunk(i: ColorImage, width: f32) -> ColorImage {
    let [w, h] = i.resolution();
    let to = (width.ceil().max(1.0) as usize).min(w);
    if to == w {
        return i;
    }
    let tall = ((h * to) as f32 / w as f32).round().max(1.0) as u32;
    let raw = i.pixels().iter().flat_map(Color32::to_array).collect();
    let Some(full) = image::RgbaImage::from_raw(w as u32, h as u32, raw) else {
        return i;
    };
    let filter = image::imageops::FilterType::Triangle;
    let small = image::imageops::resize(&full, to as u32, tall, filter);
    ColorImage::from_rgba_premultiplied([to, tall as usize], small.as_raw())
}

pub fn refused(source: &str) -> bool {
    iron_sheets_app_core::d2::rewrite(source)
        .refused()
        .is_some()
}

pub fn offered(source: &str, error: String) -> String {
    if refused(source) && installed() {
        offer(&error)
    } else {
        error
    }
}

fn offer(error: &str) -> String {
    fill(
        tr("{error}. Your d2 program may draw it: Settings, D2 program"),
        &[("error", error)],
    )
}

#[cfg(all(test, unix))]
#[path = "d2_own_tests.rs"]
mod tests;
