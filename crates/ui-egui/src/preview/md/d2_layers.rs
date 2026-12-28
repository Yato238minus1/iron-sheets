use d2_rs_raster::SceneDocument;
use d2_rs_scene::{
    AspectAlign, AspectFit, AssetId, BlendMode, Bounds, Box as Area, Matrix, Node, Primitive,
    primitive_bounds,
};
use image::RgbaImage;
use std::collections::HashMap;
use std::sync::Arc;

const SHADOW: f64 = 24.0;

pub type Levels = Vec<RgbaImage>;
pub type Bitmaps = HashMap<AssetId, Arc<Levels>>;

pub struct Lifted {
    pub asset: AssetId,
    pub at: Area,
}

pub struct Layers {
    pub below: usize,
    pub lifted: Vec<Lifted>,
}

pub fn levels(mut img: RgbaImage) -> Levels {
    for p in img.pixels_mut() {
        let a = u32::from(p.0[3]);
        for c in &mut p.0[..3] {
            *c = ((u32::from(*c) * a + 127) / 255) as u8;
        }
    }
    let mut out = vec![img];
    while let Some(l) = out.last().filter(|l| l.width().min(l.height()) > 64) {
        let half = image::imageops::thumbnail(l, l.width() / 2, l.height() / 2);
        out.push(half);
    }
    out
}

fn bounds(n: &Node, m: Matrix) -> Result<Bounds, String> {
    let m = m.mul(n.transform);
    let own = primitive_bounds(n.primitive.as_ref(), m)?;
    let all = n
        .children()
        .iter()
        .try_fold(own, |b, c| Ok::<_, String>(b.union(bounds(c, m)?)))?;
    let more = if n.filters.is_some() { SHADOW } else { 0.0 };
    Ok(all.expand(more, more))
}

fn covers(n: &Node, m: Matrix, at: &[Lifted]) -> bool {
    bounds(n, m).map_or(true, |b| {
        at.iter().any(|l| l.at.bounds().intersect(b).valid)
    })
}

fn moves(n: &Node) -> bool {
    let mask = n.mask.as_ref().and_then(|m| m.root.as_ref());
    n.animations.as_ref().is_some_and(|a| !a.is_empty())
        || mask.is_some_and(|r| moves(r))
        || n.children().iter().any(moves)
}

fn plain(n: &Node) -> bool {
    n.opacity == 1.0
        && n.blend == BlendMode::NORMAL
        && n.clip.is_none()
        && n.mask.is_none()
        && n.filters.is_none()
        && n.transform.b == 0.0
        && n.transform.c == 0.0
}

fn lift(shape: &mut Node, bitmaps: &Bitmaps, out: &mut Vec<Lifted>) {
    if !plain(shape) {
        return;
    }
    let m = shape.transform;
    let parts = shape.children.as_deref_mut().unwrap_or_default();
    for i in 0..parts.len() {
        let n = &parts[i];
        let Some(Primitive::Image(p)) = n.primitive.as_ref().filter(|_| plain(n)) else {
            continue;
        };
        let whole = p.aspect.align == AspectAlign::X_MID_Y_MID && p.aspect.fit == AspectFit::MEET;
        let Some(size) = bitmaps
            .get(&p.asset)
            .filter(|_| whole)
            .map(|l| l[0].dimensions())
        else {
            continue;
        };
        let area = p.r#box.bounds().transform(m.mul(n.transform)).to_box();
        let (w, h) = (f64::from(size.0), f64::from(size.1));
        let k = (area.width / w).min(area.height / h);
        let lifted = Lifted {
            asset: p.asset.clone(),
            at: Area {
                x: area.x + (area.width - w * k) / 2.0,
                y: area.y + (area.height - h * k) / 2.0,
                width: w * k,
                height: h * k,
            },
        };
        let at = std::slice::from_ref(&lifted);
        if !parts[i + 1..].iter().any(|later| covers(later, m, at)) {
            parts[i].primitive = None;
            out.push(lifted);
        }
    }
}

pub fn layers(document: &mut SceneDocument, bitmaps: &Bitmaps) -> Option<Layers> {
    let root = document.root.as_deref_mut().filter(|r| plain(r))?;
    if root.transform != Matrix::identity() {
        return None;
    }
    let (mut below, mut lifted) = (0, Vec::new());
    for c in root.children.iter_mut().flatten() {
        if moves(c) || covers(c, Matrix::identity(), &lifted) {
            break;
        }
        lift(c, bitmaps, &mut lifted);
        below += 1;
    }
    (!lifted.is_empty()).then_some(Layers { below, lifted })
}

pub fn shows(n: &Node, asset: &AssetId) -> bool {
    matches!(&n.primitive, Some(Primitive::Image(p)) if p.asset == *asset)
        || n.children().iter().any(|c| shows(c, asset))
}

pub fn part<R>(
    document: &mut SceneDocument,
    (below, above): (usize, bool),
    paint: impl FnOnce(&mut SceneDocument) -> R,
) -> R {
    let children = |d: &mut SceneDocument, to: Vec<Node>| {
        let root = d.root.as_deref_mut();
        root.and_then(|r| r.children.replace(to))
            .unwrap_or_default()
    };
    let mut first = children(document, Vec::new());
    let mut rest = first.split_off(below.min(first.len()));
    let shown = std::mem::take(if above { &mut rest } else { &mut first });
    children(document, shown);
    let r = paint(document);
    let shown = children(document, Vec::new());
    *(if above { &mut rest } else { &mut first }) = shown;
    first.append(&mut rest);
    children(document, first);
    r
}

struct Texel {
    from: [usize; 2],
    weight: u32,
    cover: u32,
}

fn along(at: f64, length: f64, end: u32, n: u32) -> (usize, Vec<Texel>) {
    let last = f64::from(n) - 1.0;
    let first = at.floor().max(0.0);
    let texels = (first as u32..(at + length).ceil().clamp(0.0, f64::from(end)) as u32)
        .map(|p| {
            let p = f64::from(p);
            let cover = ((p + 1.0).min(at + length) - p.max(at)).clamp(0.0, 1.0);
            let u = ((p + 0.5 - at) / length * f64::from(n) - 0.5).clamp(0.0, last);
            Texel {
                from: [u as usize, (u + 1.0).min(last) as usize],
                weight: (u.fract() * 256.0) as u32,
                cover: (cover * 256.0).round() as u32,
            }
        })
        .collect();
    (first as usize, texels)
}

pub fn draw(canvas: &mut [u8], size: [u32; 2], levels: &Levels, [x, y, w, h]: [f64; 4]) {
    let sharp = |l: &&RgbaImage| f64::from(l.width()) >= w && f64::from(l.height()) >= h;
    let Some(img) = levels.iter().rev().find(sharp).or(levels.first()) else {
        return;
    };
    let (left, columns) = along(x, w, size[0], img.width());
    let (top, rows) = along(y, h, size[1], img.height());
    let (stride, texels) = (img.width() as usize * 4, img.as_raw());
    for (row, v) in rows.iter().enumerate() {
        let to = ((top + row) * size[0] as usize + left) * 4;
        let Some(out) = canvas.get_mut(to..to + columns.len() * 4) else {
            return;
        };
        let lines = v.from.map(|y| &texels[y * stride..][..stride]);
        for (px, u) in out.as_chunks_mut::<4>().0.iter_mut().zip(&columns) {
            let cover = u.cover * v.cover;
            let color: [u32; 4] = std::array::from_fn(|c| {
                let line = |l: &[u8]| {
                    let [a, b] = u.from.map(|x| u32::from(l[x * 4 + c]));
                    a * (256 - u.weight) + b * u.weight
                };
                let mixed = line(lines[0]) * (256 - v.weight) + line(lines[1]) * v.weight;
                (mixed >> 16) * cover
            });
            let hidden = 255 * 65536 - color[3];
            for (p, c) in px.iter_mut().zip(color) {
                *p = ((u64::from(c) * 255 + u64::from(*p) * u64::from(hidden) + 8_355_840)
                    / 16_711_680) as u8;
            }
        }
    }
}

pub fn mix(canvas: &mut [u8], layer: &[u8], opacity: f64) {
    let k = (opacity.clamp(0.0, 1.0) * 256.0).round() as u32;
    for (a, b) in canvas.iter_mut().zip(layer) {
        *a = ((u32::from(*a) * (256 - k) + u32::from(*b) * k + 128) >> 8) as u8;
    }
}
