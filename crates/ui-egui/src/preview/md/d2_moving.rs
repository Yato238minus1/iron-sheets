use super::d2_film::film;
use super::d2_images::png;
use d2_rs_core::CancellationToken;
use d2_rs_scene::Asset;
use image::codecs::gif::GifDecoder;
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::metadata::{LoopCount, Orientation};
use image::{
    AnimationDecoder, DynamicImage, Frames, ImageDecoder, ImageFormat, Limits, guess_format,
};
use parking_lot::Mutex;
use std::hash::BuildHasher;
use std::io::Cursor;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

const MAX_FRAMES: usize = 2000;
const MAX_CANVAS: u64 = 4 << 20;
const MAX_ALLOC: u64 = 128 << 20;
const MAX_TIME: Duration = Duration::from_secs(if cfg!(test) { 60 } else { 2 });
const MAX_BYTES: usize = 48 << 20;
const NS_PER_MS: u64 = 1_000_000;
const HURRIED: u64 = 10 * NS_PER_MS;
const USUAL: u64 = 100 * NS_PER_MS;
pub(super) const FORGET: Duration = Duration::from_secs(60);
pub(super) const GIF_LOOPS: [&[u8]; 2] = [b"NETSCAPE2.0", b"ANIMEXTS1.0"];

pub struct Moving {
    pub frames: Vec<Vec<u8>>,
    pub size: [u32; 2],
    pub ends: Vec<u64>,
    pub turns: Option<u64>,
    pub lead: u64,
    pub still: Option<Asset>,
}

impl Moving {
    pub fn at(&self, time: u64) -> (usize, Option<u64>) {
        let turn = self.turn();
        if self.turns.is_some_and(|n| time / turn.max(1) >= n) {
            return (self.ends.len() - 1, None);
        }
        let time = if time < turn {
            time
        } else {
            self.lead + time.saturating_sub(self.lead) % turn.saturating_sub(self.lead).max(1)
        };
        let i = self.ends.partition_point(|end| *end <= time);
        let i = i.min(self.ends.len() - 1);
        (i, Some(self.ends[i].saturating_sub(time)))
    }

    pub fn turn(&self) -> u64 {
        self.ends[self.ends.len() - 1]
    }

    pub fn at_rest(&self) -> usize {
        self.still.as_ref().map_or(0, |_| self.frames.len())
    }

    pub fn weight(&self) -> usize {
        self.frames.iter().map(Vec::len).sum()
    }

    pub fn first(&self) -> &[u8] {
        &self.frames[0]
    }

    pub fn asset(&self, frame: usize) -> Asset {
        if let Some(still) = self.still.as_ref().filter(|_| frame == self.frames.len()) {
            return still.clone();
        }
        let [w, h] = self.size.map(i64::from);
        Asset::RasterAsset {
            mime_type: "image/png".into(),
            data: self.frames[frame].clone(),
            pixel_width: w,
            pixel_height: h,
            decoded_bytes: w * h * 4,
        }
    }
}

pub struct Budget {
    pub until: Instant,
    pub bytes: usize,
    cancel: CancellationToken,
}

impl Budget {
    pub fn new(cancel: &CancellationToken) -> Self {
        Budget {
            until: Instant::now() + MAX_TIME,
            bytes: MAX_BYTES,
            cancel: cancel.clone(),
        }
    }

    pub fn left(&self) -> Duration {
        self.until.saturating_duration_since(Instant::now())
    }

    pub fn goes_on(&self) -> bool {
        !self.left().is_zero() && self.cancel.error().is_none()
    }
}

struct Reel<'a> {
    frames: Frames<'a>,
    turns: Option<u64>,
}

fn reel<'a>((w, h): (u32, u32), d: impl AnimationDecoder<'a>) -> Option<Reel<'a>> {
    let turns = match d.loop_count() {
        LoopCount::Infinite => None,
        LoopCount::Finite(n) => Some(u64::from(n.get())),
    };
    let fits = (1..=MAX_CANVAS).contains(&(u64::from(w) * u64::from(h)));
    fits.then(|| Reel {
        frames: d.into_frames(),
        turns,
    })
}

pub(super) fn gif_turns(data: &[u8]) -> Option<u64> {
    let found = data.windows(11).position(|w| GIF_LOOPS.contains(&w));
    match found.and_then(|at| data.get(at + 11..at + 15)) {
        Some([3, 1, 0, 0]) => None,
        Some([3, 1, low, high]) => Some(u64::from(u16::from_le_bytes([*low, *high])) + 1),
        _ => Some(1),
    }
}

fn opened(data: &[u8]) -> Option<(Reel<'_>, Orientation)> {
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_ALLOC);
    let read = Cursor::new(data);
    match guess_format(data).ok()? {
        ImageFormat::Gif => {
            let mut d = GifDecoder::new(read).ok()?;
            d.set_limits(limits).ok()?;
            let mut reel = reel(d.dimensions(), d)?;
            reel.turns = gif_turns(data);
            Some((reel, Orientation::NoTransforms))
        }
        ImageFormat::Png => {
            let mut d = PngDecoder::with_limits(read, limits).ok()?;
            if !d.is_apng().ok()? {
                return None;
            }
            let turn = d.orientation().ok()?;
            Some((reel(d.dimensions(), d.apng().ok()?)?, turn))
        }
        ImageFormat::WebP => {
            let d = WebPDecoder::new(read).ok()?;
            if !d.has_animation() {
                return None;
            }
            Some((reel(d.dimensions(), d)?, Orientation::NoTransforms))
        }
        _ => None,
    }
}

fn decoded(data: &[u8], side: f64, budget: &Budget) -> Option<Moving> {
    if !budget.goes_on() {
        return None;
    }
    if guess_format(data).is_err() {
        let film = || film(data, side, budget);
        return catch_unwind(AssertUnwindSafe(film)).ok().flatten();
    }
    let (Reel { frames, turns }, turn) = opened(data)?;
    let mut out = Moving {
        frames: Vec::new(),
        size: [0; 2],
        ends: Vec::new(),
        turns,
        lead: 0,
        still: None,
    };
    let (mut end, mut bytes) = (0, 0);
    for f in frames.map_while(Result::ok) {
        let (n, d) = f.delay().numer_denom_ms();
        let shown = u64::from(n) * NS_PER_MS / u64::from(d.max(1));
        end += if shown <= HURRIED { USUAL } else { shown };
        let mut img = DynamicImage::ImageRgba8(f.into_buffer());
        img.apply_orientation(turn);
        let (w, h) = (f64::from(img.width()), f64::from(img.height()));
        if w * h > side * side {
            let most = (w.max(h) * side / (w * h).sqrt()) as u32;
            img = img.thumbnail(most, most);
        }
        let data = png(&img)?;
        bytes += data.len();
        if bytes > budget.bytes || out.ends.len() == MAX_FRAMES || !budget.goes_on() {
            return None;
        }
        out.size = [img.width(), img.height()];
        out.frames.push(data);
        out.ends.push(end);
    }
    (out.ends.len() > 1).then_some(out)
}

type Known = (u64, Result<Weak<Moving>, Instant>);

pub fn moving(data: &[u8], side: f64, budget: &mut Budget) -> Option<Arc<Moving>> {
    static KNOWN: Mutex<Vec<Known>> = Mutex::new(Vec::new());
    let key = rustc_hash::FxBuildHasher.hash_one((data, side.to_bits()));
    let mut all = KNOWN.lock();
    all.retain(|(_, m)| match m {
        Ok(m) => m.strong_count() > 0,
        Err(since) => since.elapsed() < FORGET,
    });
    let known = all.iter().find(|(k, _)| *k == key).map(|(_, m)| m.clone());
    drop(all);
    let known = match known {
        Some(Err(_)) => return None,
        Some(Ok(m)) => m.upgrade(),
        None => None,
    };
    let found = match known {
        Some(m) => m,
        None => {
            let whole = budget.bytes == MAX_BYTES && budget.left() > MAX_TIME / 2;
            let made = decoded(data, side, budget).map(Arc::new);
            let entry = made.as_ref().map(Arc::downgrade).ok_or_else(Instant::now);
            if entry.is_ok() || (whole && budget.cancel.error().is_none()) {
                KNOWN.lock().push((key, entry));
            }
            made?
        }
    };
    budget.bytes = budget.bytes.checked_sub(found.weight())?;
    Some(found)
}
