use crate::i18n::{fill, tr};
use d2_rs_core::ast::keywords::is_reserved_keyword;
use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::num::{IntErrorKind, ParseIntError};

pub const MARK: usize = 7_130_000_000_000;
pub(super) const GAP: f64 = 40.0;
pub const CYCLE_PADDING: [f64; 2] = [41.0, 21.0];
const RIM_SPACE: f64 = 56.0;
const SPOKE: f64 = 72.0;
pub const TOP: f64 = -FRAC_PI_2;
const HEAD: f64 = 7.0;
const LINES_APART: f64 = 18.0;
const LINE_LABEL: f64 = 10.0;
const LINE_ENDS: f64 = 20.0;
const GRID_LINE: f64 = 16.0;
const GRID_LABEL: f64 = 15.0;
const GRID_APART: f64 = 30.0;
const GRID_SPREAD: f64 = 0.7;
const LABEL_GAP: [f64; 2] = [34.0, 40.0];
const LABELS_GAP: [f64; 2] = [45.0, 40.0];
const LOOP: f64 = 24.0;
const LONG_LOOP: f64 = 33.0;
const LOOP_STEP: f64 = 18.0;
const LOOP_OVERLAP: f64 = 3.8;
const ARROW_SPACE: f64 = 32.0;
const LABEL_SPACE: f64 = 16.0;
const ROUNDING: f64 = 1e-6;
const MAX_SPACE: i64 = 999_999;
const MAX_TRACKS: usize = 10_000;
const MAX_CELLS: usize = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Track {
    Auto,
    Equal,
    Fit,
    Share(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Cycle {
        center: Option<String>,
        start: Option<f64>,
        order: Vec<String>,
    },
    Grid {
        map: Vec<Vec<Option<String>>>,
        rows: Option<usize>,
        columns: Option<usize>,
        by_row: bool,
        widths: Vec<Track>,
        heights: Vec<Track>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Arrange {
    pub shape: Shape,
    pub gap: [f64; 2],
    pub padding: [f64; 2],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Child {
    pub name: String,
    pub size: [f64; 2],
    pub border: f64,
    pub fit: [bool; 2],
}

pub type Pull = (usize, f64);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Link {
    pub ends: [usize; 2],
    pub arrows: f64,
    pub label: [f64; 2],
    pub end_labels: [f64; 2],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ring {
    pub center: [f64; 2],
    pub radius: f64,
    pub order: Vec<usize>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Placed {
    pub rects: Vec<[f64; 4]>,
    pub size: [f64; 2],
    pub ring: Option<Ring>,
}

pub(super) fn whole(name: &str, v: &str) -> Result<i64, String> {
    v.parse().map_err(|e: ParseIntError| {
        let why = match e.kind() {
            IntErrorKind::PosOverflow | IntErrorKind::NegOverflow => "value out of range",
            _ => "invalid syntax",
        };
        format!("non-integer {name} \"{v}\": strconv.Atoi: parsing \"{v}\": {why}")
    })
}

pub(super) fn space(name: &str, v: &str) -> Result<f64, String> {
    match whole(name, v)? {
        n if n < 0 => Err(format!("{name} must be a non-negative integer: \"{v}\"")),
        n => Ok(n.min(MAX_SPACE) as f64),
    }
}

fn count(name: &str, v: &str) -> Result<usize, String> {
    match whole(name, v)? {
        n if n <= 0 => Err(format!("{name} must be a positive integer: \"{v}\"")),
        n if n > MAX_TRACKS as i64 => {
            Err(format!("{name} {n} exceeds the maximum of {MAX_TRACKS}"))
        }
        n => Ok(n as usize),
    }
}

fn tracks(name: &str, v: &str) -> Result<Vec<Track>, String> {
    let text = v.to_ascii_lowercase();
    let words: Vec<&str> = text.split_whitespace().collect();
    match words[..] {
        ["auto"] => return Ok(vec![Track::Auto]),
        ["equal"] => return Ok(vec![Track::Equal]),
        ["fit"] => return Ok(vec![Track::Fit]),
        [] => return Err(no_tracks(name)),
        [one] if one.parse::<i64>().is_ok() => return Err(no_tracks(name)),
        _ if words.len() > MAX_TRACKS => {
            return Err(format!(
                "{name} {} exceeds the maximum of {MAX_TRACKS}",
                words.len()
            ));
        }
        _ => {}
    }
    let one = |(i, t): (usize, &&str)| match t.parse::<i32>() {
        _ if *t == "fit" => Ok(Track::Fit),
        Ok(n) if n > 0 => Ok(Track::Share(n.unsigned_abs())),
        _ => Err(format!(
            "layout.{name} entry {} must be a positive integer or fit, got \"{t}\"",
            i + 1
        )),
    };
    words.iter().enumerate().map(one).collect()
}

fn no_tracks(name: &str) -> String {
    let single = if name == "widths" { "columns" } else { "rows" };
    format!(
        "layout.{name} expects auto, equal, fit or a space-separated list. Use {single} for a single count"
    )
}

fn cells(row: usize, text: &str) -> Result<Vec<Option<String>>, String> {
    let mut out = Vec::new();
    let mut rest = text.trim_start();
    while let Some(first) = rest.chars().next() {
        let wrong = |why: &str| {
            let column = out.len() + 1;
            Err(format!("grid-map row {row}, column {column}: {why}"))
        };
        if matches!(first, '"' | '\'') {
            let Some((name, after)) = rest[1..].split_once(first) else {
                return wrong("unterminated quoted name");
            };
            out.push(Some(name.to_owned()));
            rest = after.trim_start();
            continue;
        }
        let (name, after) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        if !name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
        {
            return wrong(&format!(
                "expected a simple cell name or _ for an empty cell, got \"{name}\""
            ));
        }
        if is_reserved_keyword(&name.to_lowercase()) || name.eq_ignore_ascii_case("layout") {
            return wrong(&format!("reserved name \"{name}\" must be quoted"));
        }
        out.push((name != "_").then(|| name.to_owned()));
        rest = after.trim_start();
    }
    Ok(out)
}

pub(super) fn map_rows(v: &str) -> Result<Vec<Vec<Option<String>>>, String> {
    let mut rows: Vec<Vec<Option<String>>> = Vec::new();
    let mut size = 0;
    for line in v.lines().filter(|l| !l.trim().is_empty()) {
        let row = cells(rows.len() + 1, line)?;
        let (wide, own) = (rows.first().map_or(row.len(), Vec::len), row.len());
        if own != wide {
            let row = rows.len() + 1;
            return Err(format!(
                "grid-map row {row} has a different length (expected {wide}, got {own})"
            ));
        }
        size += own;
        rows.push(row);
        if wide > MAX_TRACKS || rows.len() > MAX_TRACKS || size > MAX_CELLS {
            return Err(tr("the maps of all layouts together are too large").to_owned());
        }
    }
    if spans(&rows)?.is_empty() {
        return Err("grid-map must contain at least one named cell".to_owned());
    }
    Ok(rows)
}

type Area = [usize; 4];

type Spans<'a> = Result<Vec<(&'a str, Area)>, String>;

fn spans(map: &[Vec<Option<String>>]) -> Spans<'_> {
    let mut found = std::collections::HashMap::new();
    let mut out: Vec<(&str, Area, usize)> = Vec::new();
    for (r, row) in map.iter().enumerate() {
        for (c, name) in row.iter().enumerate() {
            let Some(name) = name else { continue };
            let i = *found.entry(name.to_lowercase()).or_insert_with(|| {
                out.push((name, [r, c, r + 1, c + 1], 0));
                out.len() - 1
            });
            let (_, a, n) = &mut out[i];
            *a = [a[0].min(r), a[1].min(c), a[2].max(r + 1), a[3].max(c + 1)];
            *n += 1;
        }
    }
    out.into_iter()
        .map(|(n, a, count)| {
            let full = (a[2] - a[0]) * (a[3] - a[1]) == count;
            full.then_some((n, a)).ok_or_else(|| {
                let (row, column) = (a[0] + 1, first_column(map, n, a[0]) + 1);
                format!("grid-map area \"{n}\" must form a single rectangle (row {row}, column {column})")
            })
        })
        .collect()
}

fn first_column(map: &[Vec<Option<String>>], name: &str, row: usize) -> usize {
    let same = |c: &Option<String>| {
        c.as_ref()
            .is_some_and(|c| c.to_lowercase() == name.to_lowercase())
    };
    map[row].iter().position(same).unwrap_or(0)
}

pub(super) enum Fault {
    Key(usize, String),
    Value(usize, String),
}

pub(super) fn read(cycle: bool, list: &[(&str, &str)]) -> Result<Arrange, Fault> {
    let get = |name: &str| list.iter().position(|l| l.0 == name);
    let value = |i: usize| move |why| Fault::Value(i, why);
    let size = |name: &str| {
        let i = get(name);
        i.map(|i| space(name, list[i].1).map_err(value(i)))
            .transpose()
    };
    if cycle {
        let center = get("center").map(|i| match list[i].1 {
            "" => Err(Fault::Key(
                i,
                "cycle layout.center must name a direct child".to_owned(),
            )),
            name => Ok(name.to_owned()),
        });
        let start = get("start").map(|i| match list[i].1.to_ascii_lowercase().as_str() {
            "auto" => Ok(None),
            "top" => Ok(Some(TOP)),
            "right" => Ok(Some(0.0)),
            "bottom" => Ok(Some(FRAC_PI_2)),
            "left" => Ok(Some(PI)),
            _ => Err(Fault::Value(
                i,
                "layout.start must be auto or top or right or bottom or left".to_owned(),
            )),
        });
        return Ok(Arrange {
            shape: Shape::Cycle {
                center: center.transpose()?,
                start: start.transpose()?.flatten(),
                order: Vec::new(),
            },
            gap: [GAP; 2],
            padding: CYCLE_PADDING,
        });
    }
    let map = get("map").map(|i| {
        if get("rows").or(get("columns")).is_some() {
            let why = "layout.map cannot be combined with rows, columns or grid-map";
            return Err(Fault::Key(i, why.to_owned()));
        }
        map_rows(list[i].1).map_err(value(i))
    });
    let map = map.transpose()?.unwrap_or_default();
    let number = |name: &str| {
        let i = get(name);
        i.map(|i| count(name, list[i].1).map_err(value(i)))
            .transpose()
    };
    let (rows, columns) = (number("rows")?, number("columns")?);
    let flow = get("flow").map(|i| match list[i].1.to_ascii_lowercase().as_str() {
        _ if !map.is_empty() => Err(Fault::Key(
            i,
            "layout.flow cannot be combined with a grid map. The map determines placement."
                .to_owned(),
        )),
        "row" => Ok(true),
        "column" => Ok(false),
        _ => Err(Fault::Value(
            i,
            "layout.flow must be row or column".to_owned(),
        )),
    });
    let lines = |name: &str, count: Option<usize>| {
        let Some(i) = get(name) else {
            return Ok(vec![Track::Auto]);
        };
        let all = tracks(name, list[i].1).map_err(value(i))?;
        match count.filter(|n| all.len() > 1 && *n != all.len()) {
            Some(n) => {
                let what = if name == "widths" { "columns" } else { "rows" };
                let own = all.len();
                Err(Fault::Value(
                    i,
                    format!(
                        "layout.{name} has {own} entries for {n} {what}. Specify one entry per track"
                    ),
                ))
            }
            None => Ok(all),
        }
    };
    let wide = map.first().map(Vec::len);
    let (high, wide) = (wide.map(|_| map.len()).or(rows), wide.or(columns));
    let both = size("gap")?.unwrap_or(GAP);
    let gap = [
        size("horizontal-gap")?.unwrap_or(both),
        size("vertical-gap")?.unwrap_or(both),
    ];
    let padding = get("padding").map(|i| {
        let own = space("padding", list[i].1);
        own.map_err(|_| {
            Fault::Value(
                i,
                "layout.padding must be a non-negative integer".to_owned(),
            )
        })
    });
    Ok(Arrange {
        shape: Shape::Grid {
            by_row: flow.transpose()?.unwrap_or(true),
            widths: lines("widths", wide)?,
            heights: lines("heights", high)?,
            map,
            rows,
            columns,
        },
        gap,
        padding: padding.transpose()?.map_or(gap, |p| [p; 2]),
    })
}

pub fn nearly_square(n: usize) -> [usize; 2] {
    let side = (1..=n).find(|s| s * s >= n).unwrap_or(1);
    [n.div_ceil(side).max(1), side]
}

pub fn fitting(children: &[Child], room: [f64; 2]) -> [usize; 2] {
    let over = |columns: usize| {
        let (mut wide, mut high) = (vec![0.0f64; columns], 0.0);
        for row in children.chunks(columns) {
            high += row.iter().map(|c| c.size[1]).fold(0.0, f64::max);
            for (w, c) in wide.iter_mut().zip(row) {
                *w = w.max(c.size[0]);
            }
        }
        (wide.iter().sum::<f64>() - room[0]).max(0.0) + (high - room[1]).max(0.0)
    };
    let all = (1..=children.len()).map(|columns| (columns, over(columns)));
    let best = all.min_by(|a, b| a.1.total_cmp(&b.1));
    let columns = best.map_or(1, |b| b.0);
    [children.len().div_ceil(columns).max(1), columns]
}

struct Needs<'a> {
    spans: &'a [(usize, usize, f64)],
    gaps: &'a [f64],
    least: f64,
}

fn share(total: f64, parts: impl Iterator<Item = u32> + Clone) -> impl Iterator<Item = f64> {
    let all: f64 = parts.clone().map(f64::from).sum();
    parts.scan(0.0, move |before, p| {
        let from = (total * *before / all).round();
        *before += f64::from(p);
        Some((total * *before / all).round() - from)
    })
}

fn track_sizes(tracks: &[Track], needs: &Needs<'_>) -> Vec<f64> {
    let weight = |i: usize| match tracks[i] {
        Track::Share(w) => w,
        _ => 0,
    };
    let mut t = vec![0.0; tracks.len()];
    let mut order: Vec<_> = needs.spans.to_vec();
    order.sort_by_key(|(a, b, _)| b - a);
    let missing = |t: &[f64], (a, b, need): (usize, usize, f64)| {
        need - t[a..b].iter().sum::<f64>() - needs.gaps[a..b - 1].iter().sum::<f64>()
    };
    for &(a, b, need) in &order {
        let more = missing(&t, (a, b, need));
        if more > 0.0 && (a..b).all(|i| weight(i) == 0) {
            let parts = share(more.ceil(), (a..b).map(|_| 1));
            (a..b).zip(parts).for_each(|(i, by)| t[i] += by);
        }
    }
    let all = |f: fn(Track) -> u32| tracks.iter().map(move |t| f(*t));
    let gaps: f64 = needs.gaps[..tracks.len().saturating_sub(1)].iter().sum();
    let left = needs.least - gaps - t.iter().sum::<f64>();
    let weights: f64 = (0..tracks.len()).map(|i| f64::from(weight(i))).sum();
    if weights > 0.0 {
        let mut total = left.max(0.0);
        for &(a, b, need) in &order {
            let own: f64 = (a..b).map(|i| f64::from(weight(i))).sum();
            if own > 0.0 {
                total = total.max((missing(&t, (a, b, need)) * weights / own).ceil());
            }
        }
        for w in (0..tracks.len()).map(weight).filter(|w| *w > 0) {
            total = total.max((weights / f64::from(w)).ceil());
        }
        let parts = share(
            total,
            all(|t| match t {
                Track::Share(w) => w,
                _ => 0,
            }),
        );
        t.iter_mut().zip(parts).for_each(|(t, by)| *t += by);
    } else if left > 0.0 && tracks.contains(&Track::Auto) {
        let parts = share(left, all(|t| u32::from(t == Track::Auto)));
        t.iter_mut().zip(parts).for_each(|(t, by)| *t += by);
    }
    t
}

fn reach(size: [f64; 2]) -> f64 {
    size[0].hypot(size[1]) / 2.0
}

impl Arrange {
    pub fn place(
        &self,
        children: &[Child],
        links: &[Link],
        pulls: &[Pull],
        least: [f64; 2],
    ) -> Result<Placed, String> {
        let mut p = match &self.shape {
            Shape::Cycle { center, start, .. } => {
                cycle(children, links, pulls, (center.as_deref(), *start))
            }
            Shape::Grid { .. } => self.grid(children, links, least)?,
        };
        let shift = [0, 1].map(|k| ((least[k] - p.size[k]) / 2.0).max(0.0).round());
        for r in &mut p.rects {
            r[0] += shift[0];
            r[1] += shift[1];
        }
        for (k, by) in shift.into_iter().enumerate() {
            p.size[k] = p.size[k].max(least[k]);
            if let Some(r) = &mut p.ring {
                r.center[k] += by;
            }
        }
        Ok(p)
    }

    fn grid(&self, children: &[Child], links: &[Link], least: [f64; 2]) -> Result<Placed, String> {
        let Shape::Grid {
            map,
            rows,
            columns,
            by_row,
            widths,
            heights,
        } = &self.shape
        else {
            return Ok(Placed::default());
        };
        let n = children.len().max(1);
        let mut areas: Vec<Option<Area>> = vec![None; children.len()];
        let gone = |name: &str| {
            fill(
                tr("the map of a grid does not fit: {name}"),
                &[("name", name)],
            )
        };
        let at: HashMap<String, usize> = children
            .iter()
            .enumerate()
            .map(|(i, c)| (c.name.to_lowercase(), i))
            .collect();
        for (name, area) in spans(map).unwrap_or_default() {
            let i = at.get(&name.to_lowercase());
            areas[*i.ok_or_else(|| gone(name))?] = Some(area);
        }
        let listed = |t: &[Track]| Some(t.len()).filter(|n| *n > 1);
        let rows = rows.or_else(|| listed(heights));
        let columns = columns.or_else(|| listed(widths));
        let [rows, columns] = match (rows, columns) {
            _ if !map.is_empty() => [map.len(), map[0].len()],
            (None, None) => nearly_square(n),
            (Some(r), None) => [r, n.div_ceil(r)],
            (None, Some(c)) => [n.div_ceil(c), c],
            (Some(r), Some(c)) if r * c >= n => [r, c],
            (Some(_), Some(c)) if *by_row => [n.div_ceil(c), c],
            (Some(r), Some(_)) => [r, n.div_ceil(r)],
        };
        if map.is_empty() {
            for (i, a) in areas.iter_mut().enumerate() {
                let (r, c) = if *by_row {
                    (i / columns, i % columns)
                } else {
                    (i % rows, i / rows)
                };
                *a = Some([r, c, r + 1, c + 1]);
            }
        } else if let Some(i) = areas.iter().position(Option::is_none) {
            return Err(gone(&children[i].name));
        }
        let areas: Vec<Area> = areas.into_iter().flatten().collect();
        let mut sizes: Vec<[f64; 2]> = children.iter().map(|c| c.size).collect();
        let mut gaps = [vec![self.gap[0]; columns], vec![self.gap[1]; rows]];
        for ([a, b], (count, label)) in pairs(links) {
            let side = |i: usize, k: usize| (areas[i][1 - k], areas[i][3 - k]);
            for k in [0, 1] {
                let (over, under) = (side(a, 1 - k), side(b, 1 - k));
                if over.0 >= under.1 || under.0 >= over.1 {
                    continue;
                }
                let (first, next) = (side(a, k).min(side(b, k)), side(a, k).max(side(b, k)));
                if first.1 == next.0 && label[k] > 0.0 {
                    let gap = &mut gaps[k][first.1 - 1];
                    let room = if count > 1 { LABELS_GAP } else { LABEL_GAP };
                    *gap = gap.max(label[k] + room[k]);
                }
                if count > 1 {
                    let one = match label[1 - k] {
                        l if l > 0.0 => GRID_LINE.max(l + GRID_LABEL),
                        _ => GRID_LINE,
                    };
                    for i in [a, b] {
                        sizes[i][1 - k] = sizes[i][1 - k].max(count as f64 * one);
                    }
                }
            }
        }
        let axis = |k: usize, count: usize, given: &[Track]| {
            let given = match given {
                [Track::Equal] => vec![Track::Share(1); count],
                [t @ (Track::Auto | Track::Fit)] => vec![*t; count],
                many => {
                    let mut all = many.to_vec();
                    all.resize(count, Track::Auto);
                    all
                }
            };
            let side = |a: &Area| (a[1 - k], a[3 - k]);
            let spans: Vec<_> = areas
                .iter()
                .zip(&sizes)
                .map(|(a, size)| (side(a).0, side(a).1, size[k]))
                .collect();
            track_sizes(
                &given,
                &Needs {
                    spans: &spans,
                    gaps: &gaps[k],
                    least: least[k],
                },
            )
        };
        let w = axis(0, columns, widths);
        let h = axis(1, rows, heights);
        let before = |t: &[f64], gaps: &[f64]| -> Vec<f64> {
            let mut at = 0.0;
            let mut out = vec![0.0];
            out.extend(t.iter().zip(gaps).map(|(t, gap)| {
                at += t + gap;
                at
            }));
            out
        };
        let (x, y) = (before(&w, &gaps[0]), before(&h, &gaps[1]));
        let rects = areas
            .iter()
            .zip(children.iter().zip(&sizes))
            .map(|(a, (c, size))| {
                let cell = [
                    x[a[1]],
                    y[a[0]],
                    x[a[3]] - x[a[1]] - gaps[0][a[3] - 1],
                    y[a[2]] - y[a[0]] - gaps[1][a[2] - 1],
                ];
                let mut r = cell;
                for k in [0, 1] {
                    if c.fit[k] && size[k] < cell[k + 2] {
                        r[k] += ((cell[k + 2] - size[k]) / 2.0).round();
                        r[k + 2] = size[k];
                    }
                }
                r
            })
            .collect();
        Ok(Placed {
            rects,
            size: [
                x[columns] - gaps[0][columns - 1],
                y[rows] - gaps[1][rows - 1],
            ],
            ring: None,
        })
    }
}

pub fn lanes(high: f64) -> f64 {
    match high {
        h if h > 0.0 => LINES_APART.max(h + LINE_LABEL),
        _ => LINES_APART,
    }
}

pub fn grid_lanes(count: usize, label: f64, side: f64) -> f64 {
    let n = count.max(2) as f64;
    let room = match label > 0.0 {
        true => side / n,
        false => GRID_SPREAD * side / (n - 1.0),
    };
    room.min(GRID_APART.max(label + GRID_LABEL - 1.0))
}

pub fn loop_radius(label: [f64; 2], nth: usize) -> f64 {
    let own = if label[0] > 2.0 * LOOP {
        LONG_LOOP
    } else {
        LOOP
    };
    own + LOOP_STEP * nth as f64
}

pub fn loop_middle(size: [f64; 2], [x, y]: [f64; 2], radius: f64) -> [f64; 2] {
    let out = |half: f64, by: f64| match by.abs() {
        by if by > ROUNDING => half / by,
        _ => f64::INFINITY,
    };
    let border = out(size[0] / 2.0, x).min(out(size[1] / 2.0, y));
    let away = border + radius - LOOP_OVERLAP;
    [x * away, y * away]
}

fn first_angle(pulls: &[Pull], order: &[usize], step: f64) -> f64 {
    let mut sum = [0.0; 2];
    for (child, side) in pulls {
        let to = match order.iter().position(|o| o == child) {
            Some(k) => side - k as f64 * step,
            None => {
                let off = (side + step / 2.0 - TOP).rem_euclid(step);
                TOP + if off > step / 2.0 + ROUNDING {
                    off - step
                } else {
                    off
                }
            }
        };
        sum = [sum[0] + to.cos(), sum[1] + to.sin()];
    }
    match sum[0].hypot(sum[1]) {
        l if l > ROUNDING => sum[1].atan2(sum[0]),
        _ => TOP,
    }
}

fn sweeps(links: &[Link], order: &[usize]) -> Vec<(usize, usize)> {
    let n = order.len();
    let place = |i: usize| order.iter().position(|o| *o == i);
    let one = |l: &Link| {
        let (a, b) = (place(l.ends[0])?, place(l.ends[1])?);
        match () {
            () if n > 1 && (a + 1) % n == b => Some(a),
            () if n > 1 && (b + 1) % n == a => Some(b),
            () => None,
        }
    };
    let mut all: Vec<usize> = links.iter().filter_map(one).collect();
    all.sort_unstable();
    let counted = all.chunk_by(|a, b| a == b);
    counted.map(|c| (c[0], c.len())).collect()
}

fn cycle(
    children: &[Child],
    links: &[Link],
    pulls: &[Pull],
    (center, start): (Option<&str>, Option<f64>),
) -> Placed {
    let hub = center.and_then(|name| {
        let named = |c: &Child| c.name.to_lowercase() == name.to_lowercase();
        children.iter().position(named)
    });
    let order: Vec<usize> = (0..children.len()).filter(|i| Some(*i) != hub).collect();
    let n = order.len();
    let step = TAU / n.max(1) as f64;
    let sizes = widened(children, links);
    let extent = |i: usize| reach(sizes[i]) + children[i].border / 2.0;
    let space = |l: &Link| {
        let pills = l.end_labels.iter().filter(|w| **w > 0.0);
        let label = match reach(l.label) * 2.0 {
            d if d > 0.0 => d + LABEL_SPACE,
            _ => 0.0,
        };
        l.arrows + ARROW_SPACE + label + pills.map(|w| w + LABEL_SPACE).sum::<f64>()
    };
    let half = 2.0 * (step / 2.0).sin();
    let mut radius = 0.0_f64;
    if n > 1 {
        for (k, i) in order.iter().enumerate() {
            let both = extent(*i) + extent(order[(k + 1) % n]);
            radius = radius.max((both + RIM_SPACE) / half);
        }
    }
    for l in links.iter().filter(|l| l.ends[0] != l.ends[1]) {
        let both = extent(l.ends[0]) + extent(l.ends[1]);
        radius = radius.max(match hub.is_some_and(|h| l.ends.contains(&h)) {
            true => both + space(l).max(SPOKE),
            false => (both + space(l).max(RIM_SPACE)) / half,
        });
    }
    if let Some(h) = hub {
        let largest = order.iter().map(|i| extent(*i)).fold(0.0, f64::max);
        radius = radius.max(largest + extent(h) + SPOKE);
    }
    let radius = if n > 0 {
        (radius - ROUNDING).ceil()
    } else {
        0.0
    };
    let turned = start.is_none() && !pulls.is_empty();
    let start = start.unwrap_or_else(|| first_angle(pulls, &order, step));
    let angle = |k: usize| start + step * k as f64;
    let mut middles = vec![[0.0; 2]; children.len()];
    for (k, i) in order.iter().enumerate() {
        middles[*i] = [radius * angle(k).cos(), radius * angle(k).sin()];
    }
    let mut boxes: Vec<[f64; 4]> = Vec::new();
    let mut add = |[x, y]: [f64; 2], [w, h]: [f64; 2]| {
        boxes.push([x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0]);
    };
    let mut loops: HashMap<usize, usize> = HashMap::new();
    for l in links.iter().filter(|l| l.ends[0] == l.ends[1]) {
        let i = l.ends[0];
        let nth = loops.entry(i).or_default();
        let r = loop_radius(l.label, *nth);
        *nth += 1;
        let [x, y] = middles[i];
        let way = match x.hypot(y) {
            d if d > ROUNDING => [x / d, y / d],
            _ => [0.0, -1.0],
        };
        let off = loop_middle(sizes[i], way, r);
        add([x + off[0], y + off[1]], [2.0 * r; 2]);
    }
    let ring = |l: &&Link| l.ends[0] != l.ends[1] && !hub.is_some_and(|h| l.ends.contains(&h));
    let words = links.iter().filter(ring).flat_map(|l| {
        let pills = l.end_labels.map(|w| w / 2.0);
        [reach(l.label), pills[0], pills[1]]
    });
    let words = words.fold(0.0, f64::max);
    if turned || words > 0.0 {
        let own = order.iter().map(|i| extent(*i)).fold(0.0, f64::max);
        let words = if words > 0.0 {
            words + LABEL_SPACE / 2.0
        } else {
            0.0
        };
        add([0.0; 2], [2.0 * (radius + own.max(words)); 2]);
    } else {
        for (k, count) in sweeps(links, &order) {
            let far = radius + (count - 1) as f64 * lanes(0.0) / 2.0;
            for side in 0..4 {
                let a = f64::from(side) * FRAC_PI_2;
                if (a - angle(k)).rem_euclid(TAU) < step {
                    add([far * a.cos(), far * a.sin()], [2.0 * HEAD; 2]);
                }
            }
        }
    }
    for (at, size) in middles.iter().zip(&sizes) {
        add(*at, *size);
    }
    let edge = |k: usize, pick: fn(f64, f64) -> f64| {
        boxes.iter().map(|b| b[k]).reduce(pick).unwrap_or_default()
    };
    let min = [edge(0, f64::min), edge(1, f64::min)].map(f64::round);
    let max = [edge(2, f64::max), edge(3, f64::max)].map(f64::round);
    let rect = |([x, y], [w, h]): (&[f64; 2], &[f64; 2])| {
        let left = (x - w / 2.0 - min[0]).round();
        [left, (y - h / 2.0 - min[1]).round(), *w, *h]
    };
    Placed {
        rects: middles.iter().zip(&sizes).map(rect).collect(),
        size: [max[0] - min[0], max[1] - min[1]],
        ring: (n > 0).then_some(Ring {
            center: min.map(|v| -v),
            radius,
            order,
        }),
    }
}

fn pairs(links: &[Link]) -> HashMap<[usize; 2], (usize, [f64; 2])> {
    let mut out: HashMap<[usize; 2], (usize, [f64; 2])> = HashMap::new();
    for l in links.iter().filter(|l| l.ends[0] != l.ends[1]) {
        let pair = [l.ends[0].min(l.ends[1]), l.ends[0].max(l.ends[1])];
        let (count, label) = out.entry(pair).or_default();
        *count += 1;
        *label = [0, 1].map(|k| label[k].max(l.label[k]));
    }
    out
}

fn widened(children: &[Child], links: &[Link]) -> Vec<[f64; 2]> {
    let mut sizes: Vec<[f64; 2]> = children.iter().map(|c| c.size).collect();
    for (pair, (count, [_, high])) in pairs(links).into_iter().filter(|p| p.1.0 > 1) {
        let least = (count - 1) as f64 * lanes(high) + LINE_ENDS;
        for i in pair {
            sizes[i] = sizes[i].map(|s| s.max(least));
        }
    }
    sizes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::d2::tree::{Map, Val, parse};

    fn options(src: &str) -> Map {
        parse(src)
    }

    fn arrange(cycle: bool, src: &str) -> Result<Arrange, String> {
        let m = options(src);
        let list: Vec<_> = m
            .keys()
            .map(|k| {
                let value = k.value.as_ref().and_then(Val::text);
                (k.path.last().unwrap(), value.unwrap_or_default())
            })
            .collect();
        read(cycle, &list).map_err(|f| match f {
            Fault::Key(i, why) => format!("{} key: {why}", list[i].0),
            Fault::Value(i, why) => format!("{} value: {why}", list[i].0),
        })
    }

    fn children(all: &[(&str, f64, f64)]) -> Vec<Child> {
        let one = |(n, w, h): &(&str, f64, f64)| Child {
            name: (*n).into(),
            size: [*w, *h],
            fit: [false; 2],
            ..Default::default()
        };
        all.iter().map(one).collect()
    }

    fn same(n: usize, w: f64, h: f64) -> Vec<Child> {
        let name = |i: usize| format!("n{i}");
        (0..n)
            .map(|i| Child {
                name: name(i),
                size: [w, h],
                fit: [false; 2],
                ..Default::default()
            })
            .collect()
    }

    fn apart(p: &Placed) {
        for (i, a) in p.rects.iter().enumerate() {
            assert!(a[0] >= -1e-9 && a[1] >= -1e-9, "{p:?}");
            assert!(a[0] + a[2] <= p.size[0] + 1e-9 && a[1] + a[3] <= p.size[1] + 1e-9);
            for b in &p.rects[i + 1..] {
                let beside = a[0] + a[2] <= b[0] || b[0] + b[2] <= a[0];
                let below = a[1] + a[3] <= b[1] || b[1] + b[3] <= a[1];
                assert!(beside || below, "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn a_grid_makes_room_for_the_lines_between_its_shapes_as_d2_does() {
        let line = |label: [f64; 2]| Link {
            ends: [1, 0],
            label,
            ..Default::default()
        };
        let [none, one, wide] = [[0.0; 2], [21.0, 17.0], [74.0, 17.0]];
        for (across, label, n, side, gap) in [
            (true, none, 1, 44.0, 40.0),
            (true, none, 3, 48.0, 40.0),
            (true, none, 5, 80.0, 40.0),
            (true, one, 1, 44.0, 55.0),
            (true, one, 3, 96.0, 66.0),
            (true, one, 5, 160.0, 66.0),
            (true, wide, 1, 44.0, 108.0),
            (false, none, 4, 64.0, 40.0),
            (false, one, 1, 39.0, 57.0),
        ] {
            let g = arrange(false, if across { "columns: 2" } else { "rows: 2" }).unwrap();
            let boxes = same(2, 39.0, 44.0);
            let links = vec![line(label); n];
            let p = g.place(&boxes, &links, &[], [0.0; 2]).unwrap();
            let (k, [a, b]) = (usize::from(!across), [p.rects[0], p.rects[1]]);
            let got = (a[3 - k], b[k] - a[k] - a[k + 2]);
            assert_eq!(got, (side, gap), "{across} {label:?} {n}");
            apart(&p);
        }
    }

    #[test]
    fn rows_and_columns_are_found_that_fit_into_a_size() {
        let c = same(4, 40.0, 20.0);
        assert_eq!(fitting(&c, [160.0, 20.0]), [1, 4]);
        assert_eq!(fitting(&c, [40.0, 80.0]), [4, 1]);
        assert_eq!(fitting(&c, [80.0, 40.0]), [2, 2]);
        assert_eq!(fitting(&c, [10.0, 80.0]), [4, 1]);
        assert_eq!(fitting(&[], [10.0; 2]), [1, 1]);
    }

    #[test]
    fn a_cycle_goes_round_clockwise_from_its_start() {
        let c = same(4, 40.0, 20.0);
        for (start, first) in [
            ("top", 0),
            ("auto", 0),
            ("left", 1),
            ("bottom", 2),
            ("right", 3),
        ] {
            let p = arrange(true, &format!("start: {start}")).unwrap();
            let p = p.place(&c, &[], &[], [0.0; 2]).unwrap();
            apart(&p);
            let at = |k: usize| p.rects[(first + k) % 4];
            assert_eq!(at(0)[1], 0.0, "{start}: {p:?}");
            assert!(at(1)[0] > at(0)[0] && at(2)[1] > at(1)[1] && at(3)[0] == 0.0);
        }
        let e = arrange(true, "start: 45").unwrap_err();
        assert!(e.starts_with("start value: layout.start must be"), "{e}");
    }

    #[test]
    fn the_radius_follows_neighbours_chords_and_spokes() {
        let r = |src: &str, n: usize, links: &[Link]| {
            let p = arrange(true, src).unwrap();
            let p = p.place(&same(n, 60.0, 80.0), links, &[], [0.0; 2]).unwrap();
            apart(&p);
            p.ring.unwrap().radius
        };
        let link = |a: usize, b: usize| Link {
            ends: [a, b],
            ..Default::default()
        };
        assert_eq!(r("", 2, &[]), 78.0);
        assert_eq!(r("", 6, &[]), 156.0);
        assert_eq!(r("", 6, &[link(0, 1), link(5, 0)]), 156.0);
        assert_eq!(r("", 6, &[link(0, 3)]), 156.0);
        assert_eq!(r("", 12, &[]), 302.0);
        assert_eq!(r("", 12, &[link(0, 2)]), 302.0);
        assert_eq!(r("center: n0", 4, &[]), 172.0);
        let long = Link {
            ends: [1, 0],
            arrows: 10.0,
            label: [30.0, 40.0],
            end_labels: [20.0, 0.0],
        };
        assert_eq!(
            r("center: n0", 4, &[long]),
            100.0 + 10.0 + 32.0 + 66.0 + 36.0
        );
        let on_the_ring = [Link {
            ends: [0, 1],
            ..long
        }];
        assert_eq!(r("", 2, &on_the_ring), 122.0);
    }

    #[test]
    fn a_centre_stands_in_the_middle_and_nothing_overlaps() {
        for n in 0..12_u32 {
            let c: Vec<Child> = (0..n)
                .map(|i| Child {
                    name: format!("n{i}"),
                    size: [30.0 + 25.0 * f64::from(i), 90.0 - 7.0 * f64::from(i)],
                    fit: [false; 2],
                    ..Default::default()
                })
                .collect();
            apart(
                &arrange(true, "")
                    .unwrap()
                    .place(&c, &[], &[], [0.0; 2])
                    .unwrap(),
            );
            if n > 0 {
                let p = arrange(true, "center: N0").unwrap();
                let p = p.place(&c, &[], &[], [900.0; 2]).unwrap();
                apart(&p);
                if let Some(r) = &p.ring {
                    let c = [p.rects[0][0] + 15.0, p.rects[0][1] + 45.0];
                    assert!((c[0] - r.center[0]).abs() < 1.0 && (c[1] - r.center[1]).abs() < 1.0);
                }
            }
        }
    }

    #[test]
    fn a_cycle_measures_like_the_original() {
        let sized = |w: f64, h: f64, border: f64| Child {
            size: [w, h],
            border,
            ..Default::default()
        };
        let line = |a: usize, b: usize| Link {
            ends: [a, b],
            arrows: 10.0,
            ..Default::default()
        };
        let free = arrange(true, "").unwrap();
        let round = |n: usize| -> Vec<Link> { (0..n).map(|i| line(i, (i + 1) % n)).collect() };
        let size = |n: usize, links: &[Link], pulls: &[Pull]| {
            let c = vec![sized(39.0, 44.0, 1.5); n];
            free.place(&c, links, pulls, [0.0; 2]).unwrap().size
        };
        assert_eq!(size(2, &round(2), &[]), [132.0, 162.0]);
        assert_eq!(size(2, &[], &[]), [39.0, 162.0]);
        assert_eq!(size(3, &round(3), &[])[1], 165.0);
        assert_eq!(size(3, &round(3), &[(0, TOP)]), [196.0; 2]);
        assert_eq!(size(4, &round(4), &[(0, TOP)]), [226.0; 2]);
        let big = |border: f64, l: Link| {
            let c = [sized(300.0, 400.0, border), sized(300.0, 400.0, 1.5)];
            free.place(&c, &[l], &[], [0.0; 2])
                .unwrap()
                .ring
                .unwrap()
                .radius
        };
        let word = |w: f64, pills: [f64; 2]| Link {
            label: [w, if w > 0.0 { 17.0 } else { 0.0 }],
            end_labels: pills,
            ..line(0, 1)
        };
        for (border, line, radius) in [
            (1.5, word(0.0, [0.0; 2]), 279.0),
            (10.0, word(0.0, [0.0; 2]), 281.0),
            (1.5, word(3.0, [0.0; 2]), 289.0),
            (1.5, word(14.0, [0.0; 2]), 291.0),
            (1.5, word(107.0, [0.0; 2]), 334.0),
            (1.5, word(0.0, [0.0, 44.0]), 302.0),
            (1.5, word(0.0, [44.0; 2]), 332.0),
            (1.5, word(14.0, [44.0, 0.0]), 321.0),
        ] {
            assert_eq!(big(border, line), radius, "{line:?}");
        }
    }

    #[test]
    fn a_cycle_turns_towards_its_partners() {
        let c = same(4, 39.0, 44.0);
        let first = |src: &str, pulls: &[Pull]| {
            let p = arrange(true, src).unwrap();
            let p = p.place(&c, &[], pulls, [0.0; 2]).unwrap();
            let ring = p.ring.unwrap();
            let r = p.rects[ring.order[0]];
            let [x, y] = ring.center;
            let a = (r[1] + 22.0 - y).atan2(r[0] + 19.5 - x);
            a.to_degrees().round()
        };
        let (left, down) = (PI, FRAC_PI_2);
        for (src, pulls, angle) in [
            ("", &[(0, TOP)][..], -90.0),
            ("", &[(0, down)], 90.0),
            ("", &[(0, TOP), (0, down)], -90.0),
            ("", &[(0, TOP), (1, TOP)], -135.0),
            ("", &[(0, TOP), (0, TOP), (1, down)], -63.0),
            ("start: top", &[(0, down)], -90.0),
        ] {
            assert!((first(src, pulls) - angle).abs() < 2.0, "{src} {pulls:?}");
        }
        let hub = first("center: n0", &[(0, left)]);
        assert!(
            (hub + 60.0).abs() < 2.0 || (hub + 120.0).abs() < 2.0,
            "{hub}"
        );
    }

    #[test]
    fn a_line_to_itself_needs_room_in_a_cycle() {
        let c = same(3, 39.0, 44.0);
        let own = |to: usize| Link {
            ends: [to, to],
            ..Default::default()
        };
        let free = arrange(true, "").unwrap();
        let high = |l: &[Link]| free.place(&c, l, &[], [0.0; 2]).unwrap().size[1];
        assert_eq!(high(&[own(0)]) - high(&[]), 44.0);
        assert!(high(&[own(0), own(0)]) > high(&[own(0)]) + 30.0);
        assert_eq!(loop_radius([20.0, 17.0], 0), 24.0);
        assert_eq!(loop_radius([80.0, 17.0], 1), 51.0);
        let middle = loop_middle([39.0, 44.0], [0.0, -1.0], 24.0);
        assert!((middle[1] + 42.2).abs() < 1e-9);
    }

    #[test]
    fn the_words_of_the_original_are_used() {
        for (src, says) in [
            (
                "rows: two",
                "rows value: non-integer rows \"two\": strconv.Atoi: parsing \"two\": invalid syntax",
            ),
            (
                "columns: -2",
                "columns value: columns must be a positive integer: \"-2\"",
            ),
            (
                "columns: 100000",
                "columns value: columns 100000 exceeds the maximum of 10000",
            ),
            (
                "gap: 2.5",
                "gap value: non-integer gap \"2.5\": strconv.Atoi: parsing \"2.5\": invalid syntax",
            ),
            (
                "gap: 99999999999999999999",
                "gap value: non-integer gap \"99999999999999999999\": strconv.Atoi: parsing \"99999999999999999999\": value out of range",
            ),
            (
                "gap: -4",
                "gap value: gap must be a non-negative integer: \"-4\"",
            ),
            (
                "padding: x",
                "padding value: layout.padding must be a non-negative integer",
            ),
            ("flow: up", "flow value: layout.flow must be row or column"),
            (
                "columns: 2; widths: 0 1",
                "widths value: layout.widths entry 1 must be a positive integer or fit, got \"0\"",
            ),
            (
                "columns: 3; widths: 1 2",
                "widths value: layout.widths has 2 entries for 3 columns. Specify one entry per track",
            ),
            (
                "columns: 2; widths: 3",
                "widths value: layout.widths expects auto, equal, fit or a space-separated list. Use columns for a single count",
            ),
            (
                "rows: 2; map: |\n a\n|",
                "map key: layout.map cannot be combined with rows, columns or grid-map",
            ),
            (
                "flow: row; map: |\n a\n|",
                "flow key: layout.flow cannot be combined with a grid map. The map determines placement.",
            ),
            (
                "map: |\n _ _\n|",
                "map value: grid-map must contain at least one named cell",
            ),
            (
                "map: |\n a .\n|",
                "map value: grid-map row 1, column 2: expected a simple cell name or _ for an empty cell, got \".\"",
            ),
            (
                "map: |\n a b\n b a\n|",
                "map value: grid-map area \"a\" must form a single rectangle (row 1, column 1)",
            ),
            (
                "map: |\n \"a b\n|",
                "map value: grid-map row 1, column 1: unterminated quoted name",
            ),
            (
                "map: |\n a style\n|",
                "map value: grid-map row 1, column 2: reserved name \"style\" must be quoted",
            ),
            (
                "map: |\n a b\n a\n|",
                "map value: grid-map row 2 has a different length (expected 2, got 1)",
            ),
        ] {
            assert_eq!(arrange(false, src).unwrap_err(), says, "{src}");
        }
        for fine in [
            "gap: 200000",
            "gap: +5",
            "widths: FIT 1000000",
            "widths: 1 2",
        ] {
            assert!(arrange(false, fine).is_ok(), "{fine}");
        }
    }

    const MAP: &str = "map: |\n  a a b\n  c _ b\n|\nhorizontal-gap: 10\nvertical-gap: 20";

    #[test]
    fn a_map_spans_cells_and_keeps_empty_ones() {
        let g = arrange(false, MAP).unwrap();
        assert_eq!((g.gap, g.padding), ([10.0, 20.0], [10.0, 20.0]));
        let c = children(&[("a", 130.0, 30.0), ("B", 50.0, 100.0), ("c", 40.0, 30.0)]);
        let p = g.place(&c, &[], &[], [0.0; 2]).unwrap();
        apart(&p);
        assert_eq!(p.rects[0][2], 130.0);
        assert_eq!(p.rects[1][3], 100.0);
        assert_eq!(p.rects[2], [0.0, p.rects[0][3] + 20.0, 80.0, p.rects[2][3]]);
        assert_eq!(p.size, [190.0, 100.0]);
        let e = g.place(&c[..2], &[], &[], [0.0; 2]);
        assert!(e.unwrap_err().ends_with(": c"));
        let more = children(&[
            ("a", 1.0, 1.0),
            ("b", 1.0, 1.0),
            ("c", 1.0, 1.0),
            ("d", 1.0, 1.0),
        ]);
        let e = g.place(&more, &[], &[], [0.0; 2]);
        assert!(e.unwrap_err().ends_with(": d"));
        let named = arrange(false, "map: |\n  \"my box\" '_' _\n|").unwrap();
        let Shape::Grid { map, .. } = named.shape else {
            panic!()
        };
        assert_eq!(map, [[Some("my box".into()), Some("_".into()), None]]);
    }

    #[test]
    fn rows_columns_and_flow_order_the_children() {
        let order = |src: &str, n: usize| {
            let p = arrange(false, src).unwrap();
            let p = p.place(&same(n, 10.0, 10.0), &[], &[], [0.0; 2]).unwrap();
            apart(&p);
            let at = |r: &[f64; 4]| [(r[1] / 50.0) as usize, (r[0] / 50.0) as usize];
            p.rects.iter().map(at).collect::<Vec<_>>()
        };
        assert_eq!(order("", 5), [[0, 0], [0, 1], [0, 2], [1, 0], [1, 1]]);
        assert_eq!(order("columns: 2", 3), [[0, 0], [0, 1], [1, 0]]);
        assert_eq!(order("rows: 2", 3), [[0, 0], [0, 1], [1, 0]]);
        assert_eq!(order("rows: 2; flow: column", 3), [[0, 0], [1, 0], [0, 1]]);
        assert_eq!(order("rows: 1; columns: 2", 3), [[0, 0], [0, 1], [1, 0]]);
        assert_eq!(
            order("rows: 2; columns: 1; flow: column", 3),
            [[0, 0], [1, 0], [0, 1]]
        );
    }

    #[test]
    fn widths_fit_share_or_stretch() {
        let c = children(&[("a", 35.0, 10.0), ("b", 20.0, 10.0), ("c", 25.0, 10.0)]);
        let widths = |src: &str, least: f64| {
            let p = arrange(false, &format!("rows: 1; gap: 10; {src}")).unwrap();
            let p = p.place(&c, &[], &[], [least, 0.0]).unwrap();
            apart(&p);
            [p.rects[0][2], p.rects[1][2], p.rects[2][2], p.size[0]]
        };
        assert_eq!(widths("", 0.0), [35.0, 20.0, 25.0, 100.0]);
        assert_eq!(widths("", 130.0), [45.0, 30.0, 35.0, 130.0]);
        assert_eq!(widths("widths: equal", 0.0), [35.0, 35.0, 35.0, 125.0]);
        assert_eq!(widths("widths: fit", 130.0), [35.0, 20.0, 25.0, 130.0]);
        assert_eq!(widths("widths: fit 2 1", 0.0), [35.0, 50.0, 25.0, 130.0]);
        assert_eq!(widths("widths: fit 2 1", 205.0), [35.0, 100.0, 50.0, 205.0]);
        assert_eq!(widths("widths: 1 1 2", 0.0), [35.0, 35.0, 70.0, 160.0]);
    }

    #[test]
    fn a_fitted_child_keeps_its_size_in_the_middle_of_its_cell() {
        let mut c = children(&[("a", 100.0, 60.0), ("b", 20.0, 10.0), ("c", 20.0, 80.0)]);
        c[1].fit = [true, false];
        c[2].fit = [true, true];
        let p = arrange(false, "columns: 1; gap: 0").unwrap();
        let p = p.place(&c, &[], &[], [0.0; 2]).unwrap();
        assert_eq!(p.rects[1], [40.0, 60.0, 20.0, 10.0]);
        assert_eq!(p.rects[2], [40.0, 70.0, 20.0, 80.0]);
    }
}
