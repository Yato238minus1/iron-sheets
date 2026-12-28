use super::d2_layers::{Levels, levels};
use super::d2_moving::{Budget, Moving, moving};
use super::d2_render::{Files, MAX_PICTURE_BYTES};
use super::d2_scene::imported;
use super::d2_sheet::crowded;
use super::mermaid_render::usvg_options;
use super::svgfonts;
use d2_rs_core::CancellationToken;
use d2_rs_scene::{Asset, AssetId};
use d2_rs_scenebuild::{
    ImageAssetLimits, ImageKind, ImageResource, RasterImageResolver, UnrestrictedImageFiles,
};
use d2_rs_target::{Diagram, Url};
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader, RgbaImage};
use resvg::{tiny_skia, usvg};
use std::collections::{BTreeMap, HashMap};
use std::io::Cursor;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

const MAX_PICTURES: usize = 256;
const MAX_PIXELS: f64 = (8 << 20) as f64;
const MAX_SOURCE_BYTES: i64 = 256 << 20;
const MAX_SIDE: f64 = 2048.0;
const ICON: f64 = 64.0;
const SHARPNESS: f64 = 4.0;
const MAX_MOVING_SIDE: f64 = 1024.0;
const SVG: &str = "image/svg+xml";
const PNG: &str = "image/png";

pub struct Picture {
    pub resource: ImageResource,
    pub stand_in: ImageResource,
    pub id: AssetId,
    pub asset: Asset,
    pub levels: Option<Arc<Levels>>,
    pub moving: Option<Arc<Moving>>,
}

pub type Pictures = HashMap<String, Arc<Picture>>;

pub fn collect(d: &Diagram, out: &mut BTreeMap<String, f64>) {
    let legend = d.legend.iter();
    let shapes = d
        .shapes()
        .iter()
        .chain(legend.clone().flat_map(|l| l.shapes.iter().flatten()));
    let edges = d
        .connections()
        .iter()
        .chain(legend.flat_map(|l| l.connections.iter().flatten()));
    let shapes = shapes.map(|s| {
        let side = if s.type_ == "image" {
            s.width.max(s.height) as f64
        } else {
            ICON
        };
        (&s.icon, side)
    });
    for (icon, side) in shapes.chain(edges.map(|c| (&c.icon, ICON))) {
        let source = icon.as_ref().map(Url::string).unwrap_or_default();
        if !source.is_empty() {
            let most = out.entry(source).or_default();
            *most = most.max(side);
        }
    }
}

pub fn load(
    wanted: &BTreeMap<String, f64>,
    files: &dyn Files,
    known: Option<&Pictures>,
    motion: Option<&CancellationToken>,
) -> Result<Pictures, String> {
    let most = MAX_PICTURE_BYTES as i64;
    let limits = ImageAssetLimits {
        max_fetched_bytes: most,
        max_encoded_bytes: most,
        max_decompressed_bytes: most,
        max_svg_bytes: most,
        max_decoded_width: 32768,
        max_decoded_height: 32768,
        max_decoded_pixels: MAX_SOURCE_BYTES / 4,
        max_assets: MAX_PICTURES as i64,
        max_cumulative_encoded_bytes: most,
        max_cumulative_decoded_bytes: i64::MAX,
    };
    let reader = Arc::new(UnrestrictedImageFiles::new());
    let checked = RasterImageResolver::new(std::path::Path::new("."), limits, reader)
        .map_err(|e| e.message)?;
    let share = MAX_PIXELS / wanted.len().clamp(1, MAX_PICTURES) as f64;
    let mut left = 4 * MAX_PIXELS as i64;
    let mut out = Pictures::new();
    let mut budget = motion.map(Budget::new);
    for (source, side) in wanted.iter().take(MAX_PICTURES) {
        let picture = known.and_then(|k| k.get(source)).cloned().or_else(|| {
            let data = if source.starts_with("data:") {
                Vec::new()
            } else {
                files.picture(source)?
            };
            let own = checked.resolve_acquired(source, &data);
            let own = own.map_or_else(|_| resource(SVG, data, [0, 0]), |r| r.resource);
            if own.decoded_bytes > MAX_SOURCE_BYTES {
                return None;
            }
            let side = (side * SHARPNESS).clamp(ICON, MAX_SIDE).min(share.sqrt());
            let films = budget.as_mut();
            let film = films.and_then(|b| moving(&own.data, half(side), b));
            film.and_then(|m| played(&own, m))
                .or_else(|| fitted(own, side))
                .map(Arc::new)
        });
        let Some(p) = picture.filter(|p| p.resource.decoded_bytes <= left) else {
            continue;
        };
        left -= p.resource.decoded_bytes;
        out.insert(source.clone(), p);
    }
    Ok(out)
}

fn half(side: f64) -> f64 {
    (side / 2.0).clamp(ICON, MAX_MOVING_SIDE)
}

fn played(own: &ImageResource, film: Arc<Moving>) -> Option<Picture> {
    let first = resource(PNG, film.first().to_vec(), film.size);
    let asset = film.asset(film.at_rest());
    Some(Picture {
        resource: ImageResource {
            decoded_bytes: first.decoded_bytes,
            ..own.clone()
        },
        levels: None,
        moving: Some(film),
        asset,
        ..picture(first, None)?
    })
}

pub fn at_rest(svg: &str, side: f64) -> Option<Asset> {
    let own = resource(SVG, svg.into(), [0, 0]);
    Some(fitted(own, side * 2.0)?.asset)
}

fn fitted(own: ImageResource, side: f64) -> Option<Picture> {
    if own.kind == ImageKind::Svg {
        if crowded(&own.data) {
            return None;
        }
        return picture(own.clone(), None).or_else(move || {
            let options = usvg_options(svgfonts::fonts());
            let tree = usvg::Tree::from_data(&own.data, &options).ok()?;
            let shown = picture(resource(SVG, simpler(&tree), [0, 0]), None)
                .or_else(|| bitmap(drawn(&tree, side)?.into()))?;
            Some(Picture {
                resource: own,
                ..shown
            })
        });
    }
    let small = own.decoded_bytes as f64 <= side * side * 4.0;
    let Some((img, turned)) = decoded(&own.data) else {
        return picture(own, None);
    };
    let first = (small && !turned).then(|| picture(own.clone(), Some(&img)));
    first
        .flatten()
        .or_else(|| {
            let (w, h) = (f64::from(img.width()), f64::from(img.height()));
            let most = w.max(h) * (side / (w * h).sqrt()).min(1.0);
            bitmap(img.thumbnail(most as u32, most as u32))
        })
        .or_else(|| (!small).then(|| picture(own, Some(&img))).flatten())
}

fn bitmap(img: DynamicImage) -> Option<Picture> {
    let img = if img.color().has_alpha() {
        DynamicImage::ImageRgba8(img.into_rgba8())
    } else {
        DynamicImage::ImageRgb8(img.into_rgb8())
    };
    picture(
        resource(PNG, png(&img)?, [img.width(), img.height()]),
        Some(&img),
    )
}

pub fn png(img: &DynamicImage) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    let encoder =
        PngEncoder::new_with_quality(&mut data, CompressionType::Fast, FilterType::Adaptive);
    img.write_with_encoder(encoder).ok()?;
    Some(data)
}

fn picture(own: ImageResource, img: Option<&DynamicImage>) -> Option<Picture> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let (_, asset) = imported(own.clone(), true)?;
    let name = NEXT.fetch_add(1, Ordering::Relaxed).to_le_bytes();
    let stand_in = resource(PNG, name.to_vec(), [1, 1]);
    let (id, _) = imported(stand_in.clone(), false)?;
    Some(Picture {
        levels: img.map(|i| Arc::new(levels(i.to_rgba8()))),
        moving: None,
        resource: own,
        stand_in,
        id,
        asset,
    })
}

fn resource(mime: &str, data: Vec<u8>, [w, h]: [u32; 2]) -> ImageResource {
    let (w, h) = (i64::from(w), i64::from(h));
    ImageResource {
        kind: if mime == SVG {
            ImageKind::Svg
        } else {
            ImageKind::Raster
        },
        mime_type: mime.into(),
        decoded_bytes: (w * h * 4).max(data.len() as i64),
        data: data.into(),
        pixel_width: w,
        pixel_height: h,
    }
}

fn decoded(data: &[u8]) -> Option<(DynamicImage, bool)> {
    let reader = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()?;
    let mut decoder = reader.into_decoder().ok()?;
    if decoder.total_bytes() > MAX_SOURCE_BYTES as u64 {
        return None;
    }
    let turn = decoder.orientation().ok()?;
    let mut img = DynamicImage::from_decoder(decoder).ok()?;
    img.apply_orientation(turn);
    Some((img, turn != Orientation::NoTransforms))
}

fn simpler(tree: &usvg::Tree) -> Vec<u8> {
    let svg = tree.to_string(&usvg::WriteOptions {
        coordinates_precision: 4,
        indent: usvg::Indent::None,
        ..Default::default()
    });
    let mut parts = svg.split(" result=\"");
    let first = parts.next().unwrap_or_default().to_owned();
    let rest = parts.filter_map(|p| Some(p.split_once('"')?.1));
    (first + &rest.collect::<String>()).into_bytes()
}

pub fn drawn(tree: &usvg::Tree, side: f64) -> Option<RgbaImage> {
    let (w, h) = (tree.size().width(), tree.size().height());
    let k = side as f32 / w.max(h);
    let at = |v: f32| ((v * k).round() as u32).max(1);
    let mut pixels = tiny_skia::Pixmap::new(at(w), at(h))?;
    let scale = tiny_skia::Transform::from_scale(k, k);
    resvg::render(tree, scale, &mut pixels.as_mut());
    let (w, h) = (pixels.width(), pixels.height());
    RgbaImage::from_raw(w, h, pixels.take_demultiplied())
}
