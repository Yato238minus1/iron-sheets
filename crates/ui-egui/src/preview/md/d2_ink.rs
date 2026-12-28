use d2_rs_scene::{
    AspectAlign, AspectFit, AspectRatio, BlendMode, Node, Nrgba, Paint, PatternPaint, Primitive,
};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;
use std::sync::Arc;

const CLASS: &str = "pattern-ink-";
const FIT: &str = "image-fit-";
const BOARD: &str = "root:";
const TILE: u32 = 15;
const STEPS: [u32; 3] = [2, 7, 12];

pub type Ink = [u8; 4];
type Tiles = HashMap<(bool, Ink), Arc<Node>>;

pub fn class([r, g, b, a]: Ink) -> String {
    format!("{CLASS}{r:02x}{g:02x}{b:02x}{a:02x}")
}

fn ink(class: &str) -> Option<Ink> {
    let hex = class.strip_prefix(CLASS).filter(|h| h.len() == 8)?;
    u32::from_str_radix(hex, 16).ok().map(u32::to_be_bytes)
}

pub fn of(classes: Option<&Vec<String>>) -> Option<Ink> {
    classes?.iter().find_map(|c| ink(c))
}

pub fn fit(shape: &Value) -> Option<String> {
    let text = |k: &str| shape[k].as_str().filter(|t| !t.is_empty());
    let (fit, place) = (text("imageFit"), text("imagePosition"));
    fit.or(place)?;
    let place = place.and_then(|p| p.split_once('-'));
    let align = match place.unwrap_or_default().0 {
        "top" => 1,
        "bottom" => 7,
        _ => 4,
    } + match place.unwrap_or_default().1 {
        "left" => 0,
        "right" => 2,
        _ => 1,
    };
    let (align, fit) = match fit.unwrap_or_default() {
        "fill" => (0, 0),
        "cover" => (align, 1),
        "none" => (align, 2),
        "scale-down" => (align, 3),
        _ => (align, 0),
    };
    Some(format!("{FIT}{align}-{fit}"))
}

fn aspect(classes: Option<&Vec<String>>) -> Option<AspectRatio> {
    let known = classes?.iter().find_map(|c| c.strip_prefix(FIT))?;
    let (align, fit) = known.split_once('-')?;
    Some(AspectRatio {
        align: AspectAlign(align.parse().ok()?),
        fit: AspectFit(fit.parse().ok()?),
    })
}

fn fitted(n: &mut Node, aspect: AspectRatio) {
    if let Some(Primitive::Image(i)) = &mut n.primitive {
        i.aspect = aspect;
    }
    for child in n.children.iter_mut().flatten() {
        fitted(child, aspect);
    }
}

const WASH: &str = ":label-fill";
const WASH_GROWTH: [f64; 2] = [1.0, -1.0];
const WASH_RADIUS: f64 = 4.0;

pub fn wash_radius(theme: Option<i64>) -> f64 {
    let square = d2_rs_core::theme::palette(theme.unwrap_or(0))
        .is_some_and(|p| p.special_rules.no_corner_radius);
    if square { 0.0 } else { WASH_RADIUS }
}

pub fn wash(n: &mut Node, radius: f64) {
    if let Some(Primitive::Rect(r)) = &mut n.primitive
        && n.id.ends_with(WASH)
    {
        let [x, y] = WASH_GROWTH;
        (r.r#box.x, r.r#box.width) = (r.r#box.x - x, r.r#box.width + 2.0 * x);
        (r.r#box.y, r.r#box.height) = (r.r#box.y - y, r.r#box.height + 2.0 * y);
        (r.radius_x, r.radius_y) = (radius, radius);
    }
    for child in n.children.iter_mut().flatten() {
        wash(child, radius);
    }
}

pub fn washed(svg: &str, radius: f64) -> String {
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    while let Some(at) = rest.find("<rect ") {
        let end = rest[at..].find('>').map_or(rest.len(), |e| at + e + 1);
        let (rect, then) = (&rest[at..end], &rest[end..]);
        out.push_str(&rest[..at]);
        let caption = !rect.contains(" style=") && !rect.contains(" stroke");
        let caption = caption && ["<text ", "<a "].iter().any(|t| then.starts_with(t));
        let own = caption.then(|| grown(rect, radius)).flatten();
        out.push_str(own.as_deref().unwrap_or(rect));
        rest = then;
    }
    out.push_str(rest);
    out
}

fn grown(rect: &str, radius: f64) -> Option<String> {
    let [x, y] = WASH_GROWTH;
    let mut out = rect.to_owned();
    for (name, by) in [
        ("x", -x),
        ("y", -y),
        ("width", 2.0 * x),
        ("height", 2.0 * y),
        ("rx", 0.0),
    ] {
        let from = out.find(&format!(" {name}=\""))? + name.len() + 3;
        let to = from + out[from..].find('"')?;
        let old: f64 = out[from..to].parse().ok()?;
        let new = if name == "rx" { radius } else { old + by };
        out.replace_range(from..to, &new.to_string());
    }
    Some(out)
}

pub fn wanted(classes: Option<&Vec<String>>) -> bool {
    of(classes).is_some() || aspect(classes).is_some()
}

pub fn paint(root: &mut Node, board: Option<Ink>) {
    walk(root, (None, board), &mut Tiles::new());
}

fn walk(n: &mut Node, (above, board): (Option<Ink>, Option<Ink>), tiles: &mut Tiles) {
    if let Some(aspect) = aspect(n.classes.as_ref()) {
        fitted(n, aspect);
    }
    let whole = || board.filter(|_| n.id.starts_with(BOARD));
    let color = of(n.classes.as_ref()).or(above).or_else(whole);
    if let Some(color) = color
        && let Some((dots, p)) = pattern(n)
    {
        let tile = tiles.entry((dots, color));
        p.root = p
            .root
            .as_deref()
            .map(|old| tile.or_insert_with(|| tinted(old, color)).clone());
        n.blend = BlendMode::NORMAL;
    }
    for child in n.children.iter_mut().flatten() {
        walk(child, (color, board), tiles);
    }
}

fn pattern(n: &mut Node) -> Option<(bool, &mut PatternPaint)> {
    let fill = match n.primitive.as_mut()? {
        Primitive::Rect(p) => &mut p.fill,
        Primitive::Ellipse(p) => &mut p.fill,
        Primitive::Path(p) => &mut p.fill,
        _ => return None,
    };
    let Some(Paint::PatternPaint(p)) = fill else {
        return None;
    };
    let name = p.root.as_ref()?.id.as_str();
    let dots = name.ends_with(":dots:tile");
    (dots || name.ends_with(":lines:tile")).then_some((dots, p))
}

fn tinted(old: &Node, [r, g, b, a]: Ink) -> Arc<Node> {
    let mut tile = old.clone();
    tile.opacity = 1.0;
    tile.blend = BlendMode::NORMAL;
    for part in tile.children.iter_mut().flatten() {
        if let Some(Primitive::Rect(mark)) = &mut part.primitive {
            mark.fill = Some(Paint::solid(Nrgba::new(r, g, b, a)));
        }
    }
    Arc::new(tile)
}

pub fn rules(svg: &str, boards: &[Option<Ink>]) -> String {
    let found = svg.match_indices(CLASS).filter_map(|(at, _)| {
        let end = at + CLASS.len() + 8;
        ink(svg.get(at..end)?)
    });
    let found: BTreeSet<Ink> = found.chain(boards.iter().copied().flatten()).collect();
    let (mut defs, mut css) = (String::new(), String::new());
    for color in found {
        let (class, [r, g, b, a]) = (class(color), color);
        for (kind, wide) in [("dots", 1), ("lines", TILE)] {
            let _ = write!(
                defs,
                r#"<pattern id="{kind}-{class}" width="{TILE}" height="{TILE}" patternUnits="userSpaceOnUse">"#
            );
            for y in STEPS {
                for x in STEPS.iter().take(if wide == 1 { 3 } else { 1 }) {
                    let x = if wide == 1 { *x } else { 0 };
                    let _ = write!(
                        defs,
                        r##"<rect x="{x}" y="{y}" width="{wide}" height="1" fill="#{r:02x}{g:02x}{b:02x}" fill-opacity="{:.3}"/>"##,
                        f64::from(a) / 255.0
                    );
                }
            }
            defs.push_str("</pattern>");
            let mut places = vec![format!(".{class} ")];
            for (i, _) in boards.iter().enumerate().filter(|b| *b.1 == Some(color)) {
                places.push(match boards.len() {
                    1 => ".d2-svg>".to_owned(),
                    _ => format!(".d2-svg>g:nth-of-type({})>", i + 1),
                });
            }
            for place in places {
                let _ = write!(
                    css,
                    "{place}.{kind}-overlay{{fill:url(#{kind}-{class});mix-blend-mode:normal}}"
                );
            }
        }
    }
    match css.is_empty() {
        true => css,
        false => format!("<defs>{defs}</defs><style type=\"text/css\">{css}</style>"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_box_behind_a_caption_is_reshaped() {
        let shape = r#"<rect x="1" y="1" width="9" height="9" rx="10" stroke="B1" style="stroke-width:1;"/><text x="1">a</text>"#;
        let wash = r#"<rect x="5.5" y="7" width="50" height="23" rx="10" fill="red"/><text x="9">go</text>"#;
        let want = r#"<rect x="4.5" y="8" width="52" height="21" rx="4" fill="red"/><text x="9">go</text>"#;
        let got = washed(&format!("{shape}{wash}"), WASH_RADIUS);
        assert_eq!(got, format!("{shape}{want}"));
        assert!(washed(wash, 0.0).contains(r#"rx="0""#));
        assert_eq!(washed("<svg><rect x=", 0.0), "<svg><rect x=");
    }
}
