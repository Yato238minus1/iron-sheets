use super::d2_ink;
use super::d2_picture::{self, text};
use super::d2_play::{DASHES_PER_TURN, Player, progress_colors};
use super::d2_render::{Boards, Drawing, Files, View, compile};
use super::d2_tags::points;
use super::mermaid::Link;
use super::play::{MAX_FRAME_PIXELS, frame_width};
use d2_rs_core::{CancellationToken, Point, Rect, Size};
use d2_rs_export::ascii_target::render_with_nested_bounds;
use d2_rs_export::{
    DocumentLinkMetadata, DocumentLinkRegion, ImageGifEncoder, encode_still_board_png,
    gif_median_cut_palette,
};
use d2_rs_render::SvgPlaybackOptions;
use d2_rs_render::target::TargetDiagram;
use d2_rs_scene::{AnimationProperty, Node};
use iron_sheets_app_core::child::{Limits, run};
use iron_sheets_app_core::d2::own::Defaults;
use iron_sheets_app_core::i18n::tr;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

const FPS: u64 = 30;
const CHANGE_FPS: u64 = 50;
const VIDEO_FPS: u64 = 60;
const SECOND: u64 = 1_000_000_000;
const TEXT_CELL: [f64; 2] = [9.75, 18.0];
const TEXT_STEPS: [f64; 2] = [4.0, 1.0];
const MAX_TEXT_CELLS: f64 = 16e6;
const MAX_NAMED: usize = 8;
const MAX_BOARD_BYTES: usize = 80;
const SHORTEST_VIDEO: u64 = 4 * SECOND;
const LONGEST_FILM: u64 = 10 * 60 * SECOND;
const HUNDREDTH: u64 = SECOND / 100;
const TURN_SAMPLES: u64 = 24;
const PALETTE_PIXELS: usize = 8_000_000;
const DISPOSE_KEEP: u8 = 1;
const MAX_SIDE: f64 = 16_000.0;
const MAX_PIXELS: f64 = 64e6;
const VIDEO_SIDE: usize = 2160;
const VIDEO_TIME: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    #[default]
    Svg,
    Png,
    Gif,
    Pdf,
    Pptx,
    Text,
    Mp4,
    Webm,
}

impl Format {
    pub const ALL: [Format; 8] = [
        Format::Svg,
        Format::Png,
        Format::Gif,
        Format::Pdf,
        Format::Pptx,
        Format::Text,
        Format::Mp4,
        Format::Webm,
    ];

    pub fn extension(self) -> &'static str {
        match self {
            Format::Svg => "svg",
            Format::Png => "png",
            Format::Gif => "gif",
            Format::Pdf => "pdf",
            Format::Pptx => "pptx",
            Format::Text => "txt",
            Format::Mp4 => "mp4",
            Format::Webm => "webm",
        }
    }

    fn lists_tooltips(self) -> bool {
        matches!(self, Format::Png | Format::Gif | Format::Pdf | Format::Pptx)
    }

    pub fn is_video(self) -> bool {
        matches!(self, Format::Mp4 | Format::Webm)
    }
}

pub struct Request {
    pub source: String,
    pub files: Arc<dyn Files>,
    pub format: Format,
    pub defaults: Defaults,
    pub out: PathBuf,
    pub ffmpeg: Option<PathBuf>,
    pub cancel: CancellationToken,
}

#[derive(Debug)]
pub struct Exported {
    pub files: Vec<PathBuf>,
    pub note: Option<String>,
}

struct Page {
    path: String,
    drawing: Drawing,
}

fn drawing(r: &Request, board: &str, moving: bool, boards: Boards) -> Result<Drawing, String> {
    let view = View {
        board,
        moving,
        boards,
        poses: Some(0),
        words: r.format == Format::Text,
        defaults: r.defaults,
        file: true,
        ..Default::default()
    };
    Ok(ready(r, compile(&r.source, view, &r.files, &r.cancel)?))
}

fn ready(r: &Request, mut d: Drawing) -> Drawing {
    d.options.center = d.center;
    d.options.scale = d.scale;
    d.options.force_appendix |= r.format.lists_tooltips();
    if !d.names.is_empty() {
        d.names.insert(0, String::new());
    }
    d
}

fn pages(r: &Request, moving: bool) -> Result<Vec<Page>, String> {
    let first = drawing(r, "", moving, Boards::One)?;
    if first.names.len() < 2 {
        return Ok(vec![Page {
            path: String::new(),
            drawing: first,
        }]);
    }
    drawing(r, "", false, Boards::All)?
        .boards
        .into_iter()
        .filter(|b| b.drawn)
        .map(|b| {
            Ok(Page {
                drawing: drawing(r, &b.path, moving, Boards::One)?,
                path: b.path,
            })
        })
        .collect()
}

fn width(content: [f64; 2], scale: f64) -> u32 {
    let [w, h] = content.map(|v| v.max(1.0));
    let fit = (MAX_SIDE / w.max(h)).min((MAX_PIXELS / (w * h)).sqrt());
    (w * scale.min(fit)).round().max(1.0) as u32
}

struct Raster {
    png: Vec<u8>,
    links: Vec<DocumentLinkMetadata>,
}

fn raster(
    page: &Page,
    scale: f64,
    known: &[String],
    cancel: &CancellationToken,
) -> Result<Raster, String> {
    let d = &page.drawing;
    let names: Arc<[String]> = d.names.clone().into();
    let boards: HashSet<&str> = names.iter().map(String::as_str).collect();
    let player = Player::new(d, cancel)?;
    let size = player.size();
    let f = player.paint(
        player.stops.first().map_or(0, |s| s.arrive),
        width(size, scale),
    )?;
    let k = f.size[0] as f64 / size[0] / 2.0;
    let own = [size[0] as f32, size[1] as f32];
    let found = d.boards.first().and_then(|b| {
        player.with_board(0, |doc, at| {
            text(b, (&names, &boards), (doc, at), (own, 1.0), d.center)
        })
    });
    let links = found
        .iter()
        .flat_map(|t| &t.spots)
        .filter_map(|s| {
            let (href, board_target) = match s.link.as_ref()? {
                Link::Url(u) => (u.clone(), false),
                Link::Board(b) => (id(b), known.contains(b)),
                Link::Note(..) => return None,
            };
            let board = matches!(s.link, Some(Link::Board(_)));
            (board == board_target).then(|| DocumentLinkMetadata {
                region: DocumentLinkRegion {
                    href,
                    rect: Rect {
                        origin: Point {
                            x: f64::from(s.rect.min.x) * k,
                            y: f64::from(s.rect.min.y) * k,
                        },
                        size: Size {
                            width: f64::from(s.rect.width()) * k,
                            height: f64::from(s.rect.height()) * k,
                        },
                    },
                },
                tooltip: s.tip.clone(),
                board_target,
            })
        })
        .collect();
    Ok(Raster {
        png: encode_still_board_png(f.size[0] as u32, f.size[1] as u32, &f.rgba),
        links,
    })
}

fn id(board: &str) -> String {
    match board {
        "" => "root".into(),
        b => format!("root.{b}"),
    }
}

fn paged(r: &Request) -> Result<Vec<u8>, String> {
    let pages = pages(r, false)?;
    let known: Vec<String> = pages.iter().map(|p| p.path.clone()).collect();
    let (mut pngs, mut links, mut ids) = (vec![], vec![], vec![]);
    for p in &pages {
        let shot = raster(p, 2.0, &known, &r.cancel)?;
        pngs.push(shot.png);
        links.push(shot.links);
        ids.push(vec![id(&p.path)]);
        stopped(r)?;
    }
    let theme = pages.first().and_then(|p| p.drawing.options.theme_id);
    if r.format == Format::Pdf {
        d2_rs_export::package_pdf_pages_with_navigation_metadata_for_theme(
            &pngs,
            &links,
            &ids,
            &ids,
            false,
            theme,
            &[],
        )
    } else {
        d2_rs_export::package_pptx_slides_with_navigation_metadata(&pngs, &ids, &ids, &links, false)
    }
    .map_err(|e| e.to_string())
}

fn stopped(r: &Request) -> Result<(), String> {
    r.cancel.error().map_or(Ok(()), |e| Err(e.to_string()))
}

fn file_for(out: &Path, i: usize, board: &str) -> PathBuf {
    if i == 0 {
        return out.to_path_buf();
    }
    let part = |s: Option<&std::ffi::OsStr>| s.unwrap_or_default().to_string_lossy().into_owned();
    let mut left = MAX_BOARD_BYTES;
    let board: String = board
        .chars()
        .map(|c| match c {
            '.' | '-' | '_' => c,
            c if c.is_alphanumeric() => c,
            _ => '_',
        })
        .map_while(|c| {
            left = left.checked_sub(c.len_utf8())?;
            Some(c)
        })
        .collect();
    let (stem, ext) = (part(out.file_stem()), part(out.extension()));
    out.with_file_name(format!("{stem}-{}-{board}.{ext}", i + 1))
}

fn files_for(out: &Path, pages: &[Page]) -> Vec<PathBuf> {
    let all = |out: &Path| -> Vec<PathBuf> {
        let each = pages.iter().enumerate();
        each.map(|(i, p)| file_for(out, i, &p.path)).collect()
    };
    let taken = |f: &PathBuf| std::fs::symlink_metadata(f).is_ok();
    let files = all(out);
    if !files.iter().skip(1).any(taken) {
        return files;
    }
    let part = |s: Option<&std::ffi::OsStr>| s.unwrap_or_default().to_string_lossy().into_owned();
    let (stem, ext) = (part(out.file_stem()), part(out.extension()));
    let mut others = (1..=u32::MAX).map(|n| all(&out.with_file_name(format!("{stem} {n}.{ext}"))));
    let free = others.find(|files| !files.iter().any(taken));
    free.unwrap_or(files)
}

fn clear(paint: &str) -> bool {
    let hex = paint.strip_prefix('#').unwrap_or_default();
    hex.len() == 8 && hex.bytes().all(|c| c.is_ascii_hexdigit())
}

fn opaque(
    v: &mut Value,
    free: &mut impl Iterator<Item = String>,
    stand_ins: &mut BTreeMap<String, String>,
) {
    match v {
        Value::String(s) if clear(s) => {
            let known = stand_ins.entry(std::mem::take(s));
            s.clone_from(known.or_insert_with(|| free.next().unwrap_or_default()));
        }
        Value::Array(all) => all.iter_mut().for_each(|v| opaque(v, free, stand_ins)),
        Value::Object(all) => all.values_mut().for_each(|v| opaque(v, free, stand_ins)),
        _ => {}
    }
}

fn see_through(svg: String, stand_ins: &BTreeMap<String, String>) -> String {
    let svg = svg.replacen("<svg ", "<svg xml:space=\"preserve\" ", 1);
    stand_ins.iter().fold(svg, |svg, (paint, stand_in)| {
        let (color, alpha) = paint.split_at(7);
        let alpha = f64::from(u8::from_str_radix(alpha, 16).unwrap_or(255)) / 255.0;
        let svg = ["fill", "stroke"].iter().fold(svg, |svg, part| {
            svg.replace(
                &format!(" {part}=\"{stand_in}\""),
                &format!(" {part}=\"{color}\" {part}-opacity=\"{alpha:.3}\""),
            )
        });
        svg.replace(stand_in, paint)
    })
}

fn svg(d: &Drawing) -> Result<String, String> {
    let tour = d.tour.as_ref().filter(|_| d.playing);
    let playback = tour.map(|t| SvgPlaybackOptions {
        show_progress: t.progress,
        progress_color: t.progress_color.clone().unwrap_or_default(),
        layer_duration_ms: None,
    });
    let mut options = d.options.clone();
    let pictures = d.pictures.iter();
    let pictures = pictures.map(|(k, p)| (k.clone(), p.resource.data.to_vec()));
    options.asset_data.extend(pictures);
    let mut tree = serde_json::to_value(&d.tree).map_err(|e| e.to_string())?;
    let mut stand_ins = BTreeMap::new();
    let own = tree.to_string().to_lowercase();
    let own = own
        .match_indices('#')
        .filter_map(|(i, _)| own.get(i..i + 7));
    let own: HashSet<&str> = own.collect();
    let mut free = (0xf0_f0f1u32..).map(|c| format!("#{c:06x}"));
    let mut free = free.by_ref().filter(|c| !own.contains(c.as_str()));
    opaque(&mut tree, &mut free, &mut stand_ins);
    let json = serde_json::to_vec(&tree).map_err(|e| e.to_string())?;
    let tree = TargetDiagram::decode_json(&json).map_err(|e| e.to_string())?;
    let svg = tree.ok_or("no board")?.render_wasm_svg_with_playback(
        &options,
        d.sketch,
        false,
        tour.map_or(0, |t| u64::try_from(t.interval_ms).unwrap_or(0)),
        tour.is_some(),
        playback.as_ref().map(|p| (p, &[][..])),
    )?;
    let svg = String::from_utf8(svg).map_err(|e| e.to_string())?;
    let svg = see_through(svg, &stand_ins);
    let mut svg = d2_ink::washed(&svg, d2_ink::wash_radius(d.options.theme_id));
    if let Some(end) = svg.rfind("</svg>") {
        let shown = d.boards.iter().filter(|b| b.drawn);
        let inks = shown.map(|b| d2_ink::of(b.diagram.root.classes.as_ref()));
        let rules = d2_ink::rules(&svg, &inks.collect::<Vec<_>>());
        svg.insert_str(end, &rules);
    }
    named(&mut svg, &d.about);
    Ok(svg)
}

fn named(svg: &mut String, about: &[Option<String>; 2]) {
    let Some((open, close)) = svg.find("<svg").and_then(|open| {
        let close = open + svg.get(open..)?.find('>')?;
        Some((open + "<svg".len(), close + 1))
    }) else {
        return;
    };
    let (mut parts, mut ids) = (String::new(), Vec::new());
    for (tag, text) in ["title", "desc"].iter().zip(about) {
        if let Some(text) = text {
            parts += &format!("<{tag} id=\"d2-{tag}\">");
            let wrong = |c: char| {
                let kept = matches!(c, '\t' | '\n' | '\r');
                (c.is_control() && !kept) || matches!(c, '\u{fffe}' | '\u{ffff}')
            };
            let text = text.replace(wrong, "\u{fffd}");
            iron_sheets_md::to_html::escape(&text, &mut parts);
            parts += &format!("</{tag}>");
            ids.push(format!("d2-{tag}"));
        }
    }
    if !ids.is_empty() {
        svg.insert_str(close, &parts);
        let ids = ids.join(" ");
        svg.insert_str(open, &format!(" role=\"img\" aria-labelledby=\"{ids}\""));
    }
}

fn each_spot(board: &mut Value, mut change: impl FnMut(&mut Value)) {
    for (key, part) in [("shapes", "pos"), ("connections", "route")] {
        let all = board.get_mut(key).and_then(Value::as_array_mut);
        for spot in all.into_iter().flatten().filter_map(|s| s.get_mut(part)) {
            match spot {
                Value::Array(route) => route.iter_mut().for_each(&mut change),
                pos => change(pos),
            }
        }
    }
}

fn in_words(d: &Drawing) -> Result<(String, Vec<String>), String> {
    let mut v = serde_json::to_value(&d.tree).map_err(|e| e.to_string())?;
    let mut short = Vec::new();
    if let Some(lines) = v["connections"].as_array_mut() {
        lines.retain(|c| {
            let cell = |p: &Point| [p.x / TEXT_CELL[0], p.y / TEXT_CELL[1]].map(f64::round);
            let cells = points(c).iter().map(cell).collect::<Vec<_>>();
            let steps = cells.windows(2).map(|w| {
                let [x, y] = [0, 1].map(|i| (w[0][i] - w[1][i]).abs());
                x.max(y)
            });
            let seen = steps.sum::<f64>() >= 2.0;
            if !seen {
                let name = |k: &str| c[k].as_str().unwrap_or_default().to_owned();
                short.push(format!("{} -> {}", name("src"), name("dst")));
            }
            seen
        });
    }
    let list = |key: &str| v[key].as_array().into_iter().flatten();
    let chars = |l: &Value| l.as_str().unwrap_or_default().chars().count() as f64;
    let labels = list("connections").flat_map(|c| {
        [
            &c["label"],
            &c["srcLabel"]["label"],
            &c["dstLabel"]["label"],
        ]
    });
    let room = [labels.map(chars).fold(0.0, f64::max), 2.0];
    let words = list("shapes")
        .map(|s| chars(&s["label"]))
        .fold(0.0, f64::max);
    let largest = ["width", "height"].map(|side| {
        let all = list("shapes").filter_map(|s| s[side].as_f64());
        all.fold(0.0, f64::max)
    });
    let mut cells = 1.0;
    for (i, axis) in ["x", "y"].into_iter().enumerate() {
        let (mut least, mut most) = (0.0f64, 0.0f64);
        each_spot(&mut v, |p| {
            let at = p[axis].as_f64().unwrap_or(0.0);
            (least, most) = (least.min(at), most.max(at));
        });
        cells *= (most - least + largest[i]) / TEXT_CELL[i] + 2.0 * room[i] + words;
        let step = TEXT_CELL[i] * TEXT_STEPS[i];
        let by = ((room[i] * TEXT_CELL[i] - least) / step).ceil() * step;
        each_spot(&mut v, |p| {
            p[axis] = match p[axis].as_i64() {
                Some(n) => (n + by as i64).into(),
                None => (p[axis].as_f64().unwrap_or(0.0) + by).into(),
            }
        });
    }
    if cells > MAX_TEXT_CELLS {
        return Err(tr("Too large to be drawn as text").into());
    }
    let json = serde_json::to_vec(&v).map_err(|e| e.to_string())?;
    let tree = TargetDiagram::decode_json(&json).map_err(|e| e.to_string())?;
    let tree = tree.ok_or("no board")?;
    let text = render_with_nested_bounds(&tree, "extended", None, Some([0.0; 4]))?;
    Ok((text, short))
}

type Written = Vec<(PathBuf, Vec<u8>)>;

fn stills(r: &Request) -> Result<(Written, Option<String>), String> {
    if r.format == Format::Svg {
        let (d, note) = played(r, Boards::Auto)?;
        if d.playing {
            return Ok((vec![(r.out.clone(), svg(&d)?.into_bytes())], note));
        }
    }
    let pages = pages(r, r.format == Format::Svg)?;
    let files = files_for(&r.out, &pages);
    let mut out = Vec::with_capacity(pages.len());
    let mut short = Vec::new();
    for (p, file) in pages.iter().zip(&files) {
        let d = &p.drawing;
        let bytes = match r.format {
            Format::Svg => {
                let mut s = svg(d)?;
                for (to, name) in pages.iter().zip(&files) {
                    let name = name.file_name().unwrap_or_default().to_string_lossy();
                    let url: String = name.chars().map(url_char).collect();
                    s = s.replace(
                        &format!("href=\"{}\"", attribute(&id(&to.path))),
                        &format!("href=\"{url}\""),
                    );
                }
                s.into_bytes()
            }
            Format::Text => {
                let (text, lost) = in_words(d)?;
                short.extend(lost);
                text.into()
            }
            _ => raster(p, 2.0 * d.scale.unwrap_or(1.0), &[], &r.cancel)?.png,
        };
        out.push((file.clone(), bytes));
        stopped(r)?;
    }
    short.truncate(MAX_NAMED);
    let note = (!short.is_empty()).then(|| {
        let note = tr("Too short to be seen as text: {lines}");
        note.replace("{lines}", &short.join(", "))
    });
    Ok((out, note))
}

fn attribute(text: &str) -> String {
    let text = text.replace('&', "&amp;").replace('<', "&lt;");
    text.replace('>', "&gt;").replace('"', "&#34;")
}

fn url_char(c: char) -> String {
    match c {
        '%' | ' ' | '"' | '<' | '>' | '&' | '#' | '?' => format!("%{:02X}", c as u32),
        c => c.to_string(),
    }
}

type Film = (Drawing, Option<String>);

fn played(r: &Request, boards: Boards) -> Result<Film, String> {
    let view = View {
        moving: true,
        file: true,
        boards,
        defaults: r.defaults,
        ..Default::default()
    };
    let ((d, _), note) = d2_picture::film(&r.source, view, &r.files, (&r.cancel, &r.cancel))?;
    match note {
        Some(note) if !d.playing => Err(note),
        note => Ok((ready(r, d), note)),
    }
}

fn film(r: &Request) -> Result<Film, String> {
    let (d, note) = played(r, Boards::Auto)?;
    if d.names.len() > 1 && !d.playing {
        played(r, Boards::All)
    } else {
        Ok((d, note))
    }
}

fn longest_loop(n: &Node, out: &mut u64) {
    for t in n.animations.iter().flatten().filter(|t| t.repeat) {
        let turns = match t.property {
            AnimationProperty::STROKE_DASH_OFFSET => DASHES_PER_TURN,
            _ => 1,
        };
        *out = (*out).max(u64::try_from(t.duration).unwrap_or(0) / turns);
    }
    for child in n.children.iter().flatten() {
        longest_loop(child, out);
    }
}

fn nearest(colors: &[[u8; 4]], c: [u8; 4]) -> u8 {
    let far = |p: &[u8; 4]| -> i32 {
        let each = p.iter().zip(c).take(3);
        each.map(|(a, b)| (i32::from(*a) - i32::from(b)).pow(2))
            .sum()
    };
    let best = colors.iter().enumerate().min_by_key(|(_, p)| far(p));
    best.map_or(0, |(i, _)| i as u8)
}

fn changed(old: &[u8], new: &[u8], width: usize) -> Option<[usize; 4]> {
    let mut area: Option<[usize; 4]> = None;
    let rows = old.chunks_exact(width).zip(new.chunks_exact(width));
    for (y, (a, b)) in rows.enumerate().filter(|(_, (a, b))| a != b) {
        let differs = |x: &usize| a[*x] != b[*x];
        let left = (0..width).find(differs).unwrap_or(0);
        let right = (0..width).rfind(differs).unwrap_or(0) + 1;
        let [l, t, r, _] = area.unwrap_or([left, y, right, y]);
        area = Some([l.min(left), t, r.max(right), y + 1]);
    }
    area
}

fn gif(r: &Request) -> Result<(Vec<u8>, Option<String>), String> {
    let (d, note) = film(r)?;
    let reel = Reel::new(
        &d,
        &r.cancel,
        d.scale.unwrap_or(1.0),
        MAX_SIDE as usize,
        None,
    )?;
    let [width, height] = reel.size;
    let colors = gif_median_cut_palette(&reel.sampled(PALETTE_PIXELS)?);
    let fail = |e: io::Error| e.to_string();
    let mut out = ImageGifEncoder::new(Vec::new(), width, height, &colors, 2, 0).map_err(fail)?;
    let mut known = HashMap::new();
    let mut last = ([0; 4], nearest(&colors, [0; 4]));
    let (mut shown, mut next) = (Vec::new(), Vec::new());
    let mut held: Option<(u64, [usize; 4], Vec<u8>)> = None;
    let hundredths = |frame: u64| reel.at(frame) / HUNDREDTH;
    let mut write = |held: Option<(u64, [usize; 4], Vec<u8>)>, until: u64| {
        let Some((since, [l, t, r, b], pixels)) = held else {
            return Ok(());
        };
        let delay = hundredths(until) - hundredths(since);
        let delay = u16::try_from(delay).unwrap_or(u16::MAX);
        out.write_frame(l, t, r - l, b - t, delay, DISPOSE_KEEP, &pixels)
    };
    reel.play(|i, rgba| {
        next.clear();
        next.extend(rgba.as_chunks::<4>().0.iter().map(|&c| {
            if c != last.0 {
                let near = known.entry(c).or_insert_with(|| nearest(&colors, c));
                last = (c, *near);
            }
            last.1
        }));
        let area = match shown.is_empty() {
            true => Some([0, 0, width, height]),
            false => changed(&shown, &next, width),
        };
        if let Some([l, t, r, b]) = area {
            let rows = next.chunks_exact(width).take(b).skip(t);
            let patch = rows.flat_map(|row| &row[l..r]).copied().collect();
            write(held.replace((i, [l, t, r, b], patch)), i)?;
            std::mem::swap(&mut shown, &mut next);
        }
        Ok(())
    })
    .and_then(|()| write(held.take(), reel.frames))
    .map_err(fail)?;
    Ok((out.finish().map_err(fail)?, note))
}

struct Reel {
    player: Player,
    cancel: CancellationToken,
    width: u32,
    size: [usize; 2],
    line: usize,
    colors: [[u8; 4]; 2],
    frames: u64,
    length: u64,
}

impl Reel {
    fn new(
        d: &Drawing,
        cancel: &CancellationToken,
        scale: f64,
        side: usize,
        rate: Option<u64>,
    ) -> Result<Reel, String> {
        let player = Player::new(d, cancel)?;
        let content = player.size();
        let wanted = (content[0] * scale) as f32;
        let shown = content.map(|v| v as f32);
        let width = frame_width(wanted, shown, side, MAX_FRAME_PIXELS);
        let width = (width / 2 * 2).max(2);
        let first = player.paint(0, width)?;
        let tour = d.tour.as_ref().filter(|t| d.playing && t.progress);
        let line = tour.map_or(0, |_| {
            d2_rs_export::progress_line_height(width, first.size[1] as u32) as usize
        });
        let length = if player.stops.len() > 1 {
            player.period
        } else {
            let mut length = 0;
            player.with_board(0, |doc, _| {
                let root = doc.root.iter();
                root.for_each(|n| longest_loop(n, &mut length));
            });
            length = length.max(player.longest_turn().min(LONGEST_FILM));
            if length > 0 { length } else { SECOND }
        };
        let fps = match rate {
            Some(rate) => rate,
            None if player.stops.len() > 1 && line == 0 => CHANGE_FPS,
            None => FPS,
        };
        let frames = (length * fps).div_ceil(SECOND).max(1);
        if length > LONGEST_FILM {
            return Err(tr("The animation would be longer than 10 minutes").into());
        }
        Ok(Reel {
            colors: progress_colors(
                player.footer(),
                tour.and_then(|t| t.progress_color.as_deref()),
            ),
            size: [first.size[0], (first.size[1] + line).div_ceil(2) * 2],
            player,
            cancel: cancel.clone(),
            width,
            line,
            frames,
            length,
        })
    }

    fn at(&self, frame: u64) -> u64 {
        frame * self.length / self.frames
    }

    fn paint(&self, at: u64) -> Result<Vec<u8>, String> {
        if let Some(e) = self.cancel.error() {
            return Err(e.to_string());
        }
        Ok(self.player.paint(at.max(1), self.width)?.rgba)
    }

    fn sampled(&self, most: usize) -> Result<Vec<u8>, String> {
        let stops = &self.player.stops;
        let more = if self.player.longest_turn() > 0 {
            TURN_SAMPLES
        } else {
            0
        };
        let within = (0..more).map(|i| i * self.length / more);
        let times: Vec<u64> = stops.iter().map(|s| s.arrive).chain(within).collect();
        let step = (times.len() * self.size[0] * self.size[1]).div_ceil(most);
        let mut out = Vec::new();
        for at in times {
            let rgba = self.paint(at)?;
            out.extend(rgba.as_chunks::<4>().0.iter().step_by(step).flatten());
        }
        out.extend(self.colors.as_flattened());
        Ok(out)
    }

    fn play(&self, mut show: impl FnMut(u64, &[u8]) -> io::Result<()>) -> io::Result<()> {
        let footer = self.player.footer();
        let (mut rgba, mut until, mut picture) = (Vec::new(), 0, 0);
        for i in 0..self.frames {
            let at = self.at(i);
            if at >= until {
                rgba = self.paint(at).map_err(io::Error::other)?;
                until = at.saturating_add(self.player.next_change(at));
                picture = rgba.len();
            }
            rgba.truncate(picture);
            let done = (self.size[0] as u64 * (i + 1) / self.frames) as usize;
            let row: Vec<u8> = (0..self.size[0])
                .flat_map(|x| match self.line {
                    0 => footer,
                    _ => self.colors[usize::from(x >= done)],
                })
                .collect();
            for _ in picture / (self.size[0] * 4)..self.size[1] {
                rgba.extend_from_slice(&row);
            }
            show(i, &rgba)?;
        }
        Ok(())
    }
}

struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn video(r: &Request) -> Result<Option<String>, String> {
    let ffmpeg = r
        .ffmpeg
        .as_deref()
        .ok_or_else(|| tr("ffmpeg was not found on PATH").to_string())?;
    let (d, note) = film(r)?;
    let mut reel = Reel::new(&d, &r.cancel, 2.0, VIDEO_SIDE, Some(VIDEO_FPS))?;
    if reel.player.stops.len() < 2 {
        let turns = SHORTEST_VIDEO.div_ceil(reel.length);
        (reel.frames, reel.length) = (reel.frames * turns, reel.length * turns);
    }
    let ext = r.format.extension();
    let temp = Temp(r.out.with_file_name(format!(
        ".{}.{}.tmp.{ext}",
        r.out.file_name().unwrap_or_default().to_string_lossy(),
        std::process::id()
    )));
    let codec: &[&str] = if r.format == Format::Mp4 {
        &["libx264", "-crf", "18", "-movflags", "+faststart"]
    } else {
        &[
            "libvpx-vp9",
            "-b:v",
            "0",
            "-crf",
            "36",
            "-deadline",
            "good",
            "-cpu-used",
            "4",
        ]
    };
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-s"])
        .arg(format!("{}x{}", reel.size[0], reel.size[1]))
        .args(["-r", &VIDEO_FPS.to_string(), "-i", "pipe:0", "-an", "-c:v"])
        .args(codec)
        .args([
            "-vf",
            "scale=out_range=limited:out_color_matrix=bt709,format=yuv420p",
        ])
        .args(["-colorspace", "bt709", "-color_range", "tv"])
        .arg(std::path::absolute(&temp.0).map_err(|e| e.to_string())?);
    let limits = Limits {
        timeout: VIDEO_TIME,
        output: 1 << 16,
    };
    run(
        &mut cmd,
        limits,
        || r.cancel.error().is_some(),
        move |w| reel.play(|_, rgba| w.write_all(rgba)),
    )?;
    std::fs::rename(&temp.0, &r.out).map_err(|e| e.to_string())?;
    Ok(note)
}

pub fn export(r: &Request) -> Result<Exported, String> {
    let one = |bytes| vec![(r.out.clone(), bytes)];
    let (files, note) = match r.format {
        Format::Mp4 | Format::Webm => {
            let note = video(r)?;
            let files = vec![r.out.clone()];
            return Ok(Exported { files, note });
        }
        Format::Gif => gif(r).map(|(bytes, note)| (one(bytes), note))?,
        Format::Pdf | Format::Pptx => (one(paged(r)?), None),
        Format::Svg | Format::Png | Format::Text => stills(r)?,
    };
    stopped(r)?;
    for (path, bytes) in &files {
        iron_sheets_core::textio::atomic_write(path, bytes)
            .map_err(|e| format!("{e}: {}", path.display()))?;
    }
    let files = files.into_iter().map(|f| f.0).collect();
    Ok(Exported { files, note })
}

#[cfg(test)]
#[path = "d2_export_tests.rs"]
mod tests;
