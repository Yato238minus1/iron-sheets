use super::tests::{MS, PIXEL, TOUR, changed, draw, film, ink, job, save, still, texts};
use super::*;
use egui::Vec2;

fn far(a: Color32, b: Color32) -> u8 {
    let d = |a: u8, b: u8| a.abs_diff(b);
    d(a.r(), b.r()).max(d(a.g(), b.g())).max(d(a.b(), b.b()))
}

fn box_of(img: &ColorImage, like: impl Fn(usize) -> bool) -> Rect {
    let w = img.width();
    let px = (0..img.pixels().len()).filter(|i| like(*i));
    px.map(|i| pos2((i % w) as f32, (i / w) as f32))
        .fold(Rect::NOTHING, |r, p| {
            r.union(Rect::from_min_size(p, vec2(1.0, 1.0)))
        })
}

fn red(img: &ColorImage) -> Rect {
    let px = img.pixels();
    box_of(img, |i| {
        px[i].r() > px[i].g().max(px[i].b()).saturating_add(60)
    })
}

fn green(img: &ColorImage) -> Rect {
    let px = img.pixels();
    box_of(img, |i| {
        px[i].g() > px[i].r().max(px[i].b()).saturating_add(60)
    })
}

type Place = fn(&ColorImage) -> Rect;

struct Shots {
    from: ColorImage,
    frames: Vec<ColorImage>,
    to: ColorImage,
}

fn shots(name: &str, src: &str) -> Shots {
    let (r, f) = film(src, false);
    let s = f.stops().to_vec();
    let w = r.image.width() as u32;
    let at = |t: u64| f.paint(t, w).unwrap();
    let frames: Vec<ColorImage> = (1..=9u64).map(|i| at(s[0].end + i * 40 * MS)).collect();
    save(&format!("change-{name}"), &frames[4]);
    Shots {
        from: at(s[0].end - MS),
        frames,
        to: at(s[1].arrive),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Blends,
    Traced,
    Erased,
    Reaches,
    Opens,
    Closes,
    Moves,
    Passes,
    Pops,
    Swaps,
    Rolls,
    Counts,
    Grows,
}

type Change<'a> = (&'a str, &'a str, &'a str, &'a str, Kind);

fn blends(s: &Shots) -> Result<(), String> {
    let (from, mid, to) = (s.from.pixels(), s.frames[4].pixels(), s.to.pixels());
    let (mut inside, mut outside) = (0, 0);
    for i in (0..mid.len()).filter(|i| far(from[*i], to[*i]) > 40) {
        let between = |a: u8, m: u8, b: u8| {
            m >= a.min(b).saturating_sub(3) && m <= a.max(b).saturating_add(3)
        };
        let (a, m, b) = (from[i], mid[i], to[i]);
        let all = between(a.r(), m.r(), b.r())
            && between(a.g(), m.g(), b.g())
            && between(a.b(), m.b(), b.b());
        if all && far(a, m) > 6 && far(m, b) > 6 {
            inside += 1;
        } else {
            outside += 1;
        }
    }
    let ok = inside > 50 && outside * 50 < inside;
    ok.then_some(())
        .ok_or(format!("{inside} blend, {outside} do not"))
}

struct Progress {
    done: f32,
    open: f32,
    seen: Rect,
}

fn progress(base: &ColorImage, frames: &[ColorImage], last: &ColorImage) -> Vec<Progress> {
    let (b, l) = (base.pixels(), last.pixels());
    let new: Vec<usize> = (0..b.len()).filter(|i| far(b[*i], l[*i]) > 90).collect();
    let share = |n: usize| n as f32 / new.len() as f32;
    let at = |f: &ColorImage| {
        let p = f.pixels();
        let done = |i: usize| far(p[i], l[i]) <= 12;
        let open = new
            .iter()
            .filter(|i| !done(**i) && far(p[**i], b[**i]) <= 12);
        Progress {
            done: share(new.iter().filter(|i| done(**i)).count()),
            open: share(open.count()),
            seen: box_of(f, |i| far(b[i], l[i]) > 90 && done(i)),
        }
    };
    frames.iter().map(at).collect()
}

fn traced(base: &ColorImage, frames: &[ColorImage], last: &ColorImage) -> Result<(), String> {
    let all = progress(base, frames, last);
    let onward = all.windows(2).all(|w| {
        let nested = !w[0].seen.is_positive() || w[1].seen.expand(8.0).contains_rect(w[0].seen);
        let whole = w[0].done > 0.95;
        nested && (whole || w[1].done > w[0].done - 0.2 && w[1].open < w[0].open + 0.2)
    });
    let part = || all.iter().filter(|p| p.done > 0.1 && p.open > 0.1);
    let pieces = part().count() >= 2 && part().all(|p| p.done + p.open > 0.75);
    let seen = all.iter().map(|p| (p.done, p.open, p.seen));
    (onward && pieces)
        .then_some(())
        .ok_or_else(|| format!("{:.2?}", seen.collect::<Vec<_>>()))
}

fn fades(s: &Shots) -> Result<(), String> {
    let all = || [&s.from].into_iter().chain(&s.frames).chain([&s.to]);
    let one = |place: Place, rest: &ColorImage, ink: fn(&Color32) -> u8| {
        let most = |f: &ColorImage| f32::from(f.pixels().iter().map(ink).max().unwrap_or(0));
        let seen: Vec<f32> = all().map(|f| most(f) / most(rest).max(1.0)).collect();
        let home = place(rest).expand(2.0);
        let mut places = all().map(place).filter(Rect::is_positive);
        (seen, places.all(|r| home.contains_rect(r)))
    };
    let (old, old_home) = one(red, &s.from, |p| p.r().saturating_sub(p.g().max(p.b())));
    let (new, new_home) = one(green, &s.to, |p| p.g().saturating_sub(p.r().max(p.b())));
    let there = [old[0] > 0.5, new[new.len() - 1] > 0.5];
    let pale = |v: &[f32]| v.iter().any(|a| *a > 0.1 && *a < 0.9);
    let ok = old_home
        && new_home
        && there.contains(&true)
        && [pale(&old), pale(&new)] == there
        && old.windows(2).all(|w| w[1] <= w[0] + 0.02)
        && new.windows(2).all(|w| w[1] >= w[0] - 0.02)
        && old.iter().zip(&new).all(|(a, b)| a.min(*b) < 0.2);
    ok.then_some(())
        .ok_or(format!("{old:.2?} {new:.2?} {old_home} {new_home}"))
}

fn reaches(s: &Shots) -> Result<(), String> {
    let seen: Vec<Rect> = s.frames.iter().chain([&s.to]).map(red).collect();
    let line: Vec<Rect> = seen.iter().copied().filter(Rect::is_positive).collect();
    let same = |a: f32, b: f32| (a - b).abs() < 2.0;
    let start = (line.windows(2)).all(|w| same(w[1].min.x, w[0].min.x))
        || (line.windows(2)).all(|w| same(w[1].min.y, w[0].min.y));
    let long: Vec<f32> = line.iter().map(|r| r.size().max_elem()).collect();
    let onward = long.windows(2).all(|w| w[1] > w[0] - 2.0);
    let end = long.last().copied().unwrap_or_default();
    let part = long.iter().filter(|h| **h > 0.1 * end && **h < 0.9 * end);
    (start && onward && part.count() >= 2 && !red(&s.from).is_positive())
        .then_some(())
        .ok_or(format!("{seen:?}"))
}

fn outlined(s: &Shots) -> Result<(), String> {
    let ink = |f: &ColorImage| -> Vec<bool> {
        let px = f.pixels().iter();
        px.map(|p| p.g() > p.r().max(p.b()).saturating_add(60))
            .collect()
    };
    let last = ink(&s.to);
    let all = last.iter().filter(|p| **p).count() as f32;
    let share = |f: &ColorImage, of: bool| {
        let px = ink(f).into_iter().zip(&last);
        px.filter(|(now, end)| *now && **end == of).count() as f32 / all
    };
    let seen: Vec<f32> = s.frames.iter().map(|f| share(f, true)).collect();
    let part = seen.iter().filter(|p| **p > 0.1 && **p < 0.9).count();
    let ok = all > 200.0
        && share(&s.from, true) == 0.0
        && s.frames.iter().all(|f| share(f, false) < 0.02)
        && seen.windows(2).all(|w| w[1] > w[0] - 0.02)
        && part >= 3;
    ok.then_some(()).ok_or(format!("{all}: {seen:.2?}"))
}

fn pops(frames: &[ColorImage], rest: &ColorImage, place: Place, none: usize) -> Result<(), String> {
    let home = place(rest);
    let seen: Vec<Rect> = frames.iter().map(place).collect();
    let part: Vec<f32> = seen
        .iter()
        .map(|r| {
            if r.is_positive() {
                r.width() / home.width()
            } else {
                0.0
            }
        })
        .collect();
    let there = |r: &&Rect| r.is_positive();
    let still = |r: &Rect| (r.center() - home.center()).length() < 3.0;
    let ok = seen.iter().filter(there).all(still)
        && part[..none].iter().all(|p| *p == 0.0)
        && part.windows(2).all(|w| w[1] > w[0] - 0.02)
        && part.iter().filter(|p| **p > 0.3 && **p < 0.95).count() >= 2;
    ok.then_some(())
        .ok_or(format!("{home:?}: {part:.2?} {seen:?}"))
}

fn come_and_go(s: &Shots) -> Result<(), String> {
    let back: Vec<ColorImage> = s.frames.iter().rev().cloned().collect();
    let comes = || pops(&s.frames, &s.to, green, 4);
    let goes = || pops(&back, &s.from, blue, 2);
    match (green(&s.to).is_positive(), blue(&s.from).is_positive()) {
        (true, true) => comes().and_then(|()| goes()),
        (true, false) => comes(),
        (false, true) => goes(),
        (false, false) => Err("no cell comes or goes".into()),
    }
}

fn opens(base: &ColorImage, frames: &[ColorImage]) -> Result<(), String> {
    let apart = |f: &ColorImage| box_of(f, |i| far(base.pixels()[i], f.pixels()[i]) > 24);
    let seen: Vec<Rect> = frames.iter().map(apart).collect();
    let last = seen[seen.len() - 1];
    let part: Vec<f32> = (seen.iter())
        .map(|r| (r.size() / last.size()).clamp(Vec2::ZERO, Vec2::splat(9.0)))
        .map(Vec2::min_elem)
        .collect();
    let nested = seen
        .windows(2)
        .all(|w| !w[0].is_positive() || w[1].expand(4.0).contains_rect(w[0]));
    let steps = part.windows(2).filter(|w| w[1] > w[0] + 0.05).count();
    let ok = nested && steps >= 3 && part[0] < 0.5;
    ok.then_some(())
        .ok_or(format!("{part:?} of {last:?}: {seen:?}"))
}

fn moves_along(s: &Shots) -> Result<(), String> {
    moves(s, 0)
}

fn moves(s: &Shots, covered: usize) -> Result<(), String> {
    let all = [&s.from].into_iter().chain(&s.frames).chain([&s.to]);
    let mut seen: Vec<Rect> = all.map(red).collect();
    let (from, to, frames) = (seen[0], seen[seen.len() - 1], seen.len());
    seen.retain(|r| r.width() > 0.9 * from.width().min(to.width()));
    if seen.len() + covered < frames {
        return Err(format!("covered in {} frames", frames - seen.len()));
    }
    let ends = |r: Rect| [r.min.x, r.min.y, r.max.x, r.max.y];
    let way: Vec<f32> = (0..4).map(|i| ends(to)[i] - ends(from)[i]).collect();
    let most = (0..4).max_by(|a, b| way[*a].abs().total_cmp(&way[*b].abs()));
    let most = most.unwrap();
    if way[most].is_nan() || way[most].abs() < 12.0 {
        return Err(format!("only {way:?}"));
    }
    let part = |r: &Rect| (ends(*r)[most] - ends(from)[most]) / way[most];
    let parts: Vec<f32> = seen.iter().map(part).collect();
    let straight = seen.iter().zip(&parts).all(|(r, p)| {
        let off = (0..4).map(|i| (ends(*r)[i] - ends(from)[i] - way[i] * p).abs());
        off.fold(0.0, f32::max) < 4.0
    });
    let forward = parts.windows(2).all(|w| w[1] > w[0] - 0.02);
    let between = parts.iter().filter(|p| **p > 0.05 && **p < 0.95).count();
    let ok = straight && forward && between >= 2;
    ok.then_some(()).ok_or(format!("{parts:?}: {seen:?}"))
}

fn swaps(s: &Shots) -> Result<(), String> {
    let side = |r: Rect| if r.is_positive() { r.width() } else { 0.0 };
    let all = || [&s.from].into_iter().chain(&s.frames).chain([&s.to]);
    let old: Vec<f32> = all().map(|f| side(red(f))).collect();
    let new: Vec<f32> = all().map(|f| side(green(f))).collect();
    let place = (red(&s.from).center() - green(&s.to).center()).length();
    let steps = |v: &[f32], full: f32| {
        let part = v.iter().filter(|w| **w > 0.05 * full && **w < 0.95 * full);
        part.count()
    };
    let ok = old.windows(2).all(|w| w[1] <= w[0] + 1.0)
        && new.windows(2).all(|w| w[1] >= w[0] - 1.0)
        && steps(&old, old[0]) >= 2
        && steps(&new, new[new.len() - 1]) >= 2
        && old.iter().zip(&new).all(|(a, b)| *a == 0.0 || *b == 0.0)
        && place < 24.0;
    ok.then_some(()).ok_or(format!("{old:?} {new:?} {place}"))
}

fn rolls(s: &Shots) -> Result<(), String> {
    let home = red(&s.from);
    let seen: Vec<Rect> = s.frames.iter().map(red).collect();
    let still = |r: &Rect| (r.min.x - home.min.x).abs() < 3.0 && r.max.x < home.max.x + 3.0;
    let up = seen.iter().position(|r| r.min.y < home.min.y);
    let below = seen.iter().rposition(|r| r.max.y > home.max.y + 2.0);
    let ok = seen.iter().all(still) && up.is_some() && up < below;
    ok.then_some(()).ok_or(format!("{home:?} {seen:?}"))
}

fn counts(s: &Shots, src: &str) -> Result<(), String> {
    let own = |n: usize| {
        let head = src.split("steps:").next().unwrap();
        let head = head.replace("animate-interval: 1000; animate-duration: 400; ", "");
        draw(&still(&head.replace("n: 0", &format!("n: {n}")))).image
    };
    let near = |a: &ColorImage, b: &ColorImage| {
        let px = a.pixels().iter().zip(b.pixels());
        a.resolution() == b.resolution() && px.filter(|(a, b)| far(**a, **b) > 60).count() == 0
    };
    let all: Vec<ColorImage> = (0..=100).map(own).collect();
    let seen: Vec<Option<usize>> = (s.frames.iter())
        .map(|f| all.iter().position(|n| near(f, n)))
        .collect();
    let numbers: Vec<usize> = seen.iter().flatten().copied().collect();
    let up = numbers.windows(2).all(|w| w[1] > w[0]);
    (numbers.len() == s.frames.len() && up)
        .then_some(())
        .ok_or(format!("{seen:?}"))
}

fn text_grows(s: &Shots) -> Result<(), String> {
    let lit = |p: &Color32| p.r().max(p.g()) > p.b().saturating_add(60);
    let all = || [&s.from].into_iter().chain(&s.frames).chain([&s.to]);
    let tall: Vec<f32> = all()
        .map(|f| box_of(f, |i| lit(&f.pixels()[i])).height())
        .collect();
    let green: Vec<f32> = all()
        .map(|f| f.pixels().iter().filter(|p| lit(p)))
        .map(|lit| lit.map(|p| f32::from(p.g()) / f32::from(p.r().max(p.g()))))
        .map(|share| share.fold(0.0, f32::max))
        .collect();
    let onward = |v: &[f32], by: f32| v.windows(2).all(|w| w[1] >= w[0] - by);
    let steps = |v: &[f32], by: f32| v.windows(2).filter(|w| w[1] > w[0] + by).count();
    let ok = onward(&tall, 1.0) && steps(&tall, 0.5) >= 3 && tall[10] > 1.5 * tall[0];
    (ok && onward(&green, 0.05) && steps(&green, 0.02) >= 3)
        .then_some(())
        .ok_or(format!("{tall:?} {green:?}"))
}

fn glides(&(name, head, first, then, kind): &Change<'_>) -> Result<(), String> {
    let src = format!("{head}{first}steps: {{\n  1: {{\n{then}\n}}\n}}\n");
    let s = shots(name, &src);
    let (n, back) = (s.frames.len(), || s.frames.iter().rev().cloned());
    let result = match kind {
        Kind::Blends => blends(&s),
        Kind::Traced => traced(&s.frames[0], &s.frames[1..], &s.to),
        Kind::Erased => traced(&s.to, &back().collect::<Vec<_>>(), &s.from),
        Kind::Reaches => reaches(&s).and_then(|()| outlined(&s)),
        Kind::Opens => opens(
            &s.from,
            &[&s.frames[..], std::slice::from_ref(&s.to)].concat(),
        ),
        Kind::Closes => opens(&s.to, &back().chain([s.from.clone()]).collect::<Vec<_>>()),
        Kind::Moves => moves_along(&s),
        Kind::Passes => moves(&s, 1),
        Kind::Pops => moves_along(&s).and_then(|()| come_and_go(&s)),
        Kind::Swaps => swaps(&s),
        Kind::Rolls => rolls(&s),
        Kind::Counts => counts(&s, &src),
        Kind::Grows => text_grows(&s),
    };
    rests_as_still(name, &src);
    result.map_err(|e| format!("{name} ({n}): {e}"))
}

type Measure = fn(&ColorImage, &ColorImage) -> f32;

fn yellow(img: &ColorImage, below: f32) -> Rect {
    let px = img.pixels();
    box_of(img, |i| {
        px[i].r().min(px[i].g()) > px[i].b().saturating_add(60) && (i / img.width()) as f32 >= below
    })
}

fn drawn(img: &ColorImage) -> Rect {
    let px = img.pixels();
    box_of(img, |i| far(px[i], Color32::WHITE) > 60)
}

fn sum(img: &ColorImage, within: Rect, f: impl Fn(&Color32) -> u8) -> f32 {
    let at = |i: usize| pos2((i % img.width()) as f32, (i / img.width()) as f32);
    let px = img.pixels().iter().enumerate();
    let px = px.filter(|(i, _)| within.contains(at(*i) + vec2(0.5, 0.5)));
    px.map(|(_, p)| f32::from(f(p))).sum()
}

fn blue(img: &ColorImage) -> Rect {
    let px = img.pixels();
    box_of(img, |i| {
        px[i].b() > px[i].r().max(px[i].g()).saturating_add(150)
    })
}

fn dash_in(line: impl Iterator<Item = Color32>) -> f32 {
    let ink: Vec<bool> = line.map(|p| far(p, Color32::WHITE) > 90).collect();
    let turns = ink.windows(2).filter(|w| w[0] != w[1]).count();
    ink.len() as f32 / turns.max(1) as f32
}

fn grows(name: &str, src: &str, measure: Measure) -> Result<(), String> {
    let s = shots(name, src);
    let mut all = vec![&s.from];
    all.extend([2, 4, 6].map(|i| &s.frames[i]));
    all.push(&s.to);
    let seen: Vec<f32> = all.iter().map(|f| measure(f, &s.from)).collect();
    let way = seen[4] - seen[0];
    let part: Vec<f32> = seen.iter().map(|v| (v - seen[0]) / way).collect();
    let onward = part.windows(2).all(|w| w[1] >= w[0]) && part[2] > part[0];
    rests_as_still(&name.replace(' ', "-"), src);
    (onward && part[2] > 0.1 && part[2] < 0.9)
        .then_some(())
        .ok_or(format!("{name}: {seen:?}"))
}

#[test]
fn every_property_change_between_boards_passes_through_poses_between_them() {
    let changes: [(&str, &str, Option<Measure>); 13] = [
        (
            "opacity",
            "style.opacity: 0.2",
            Some(|i, from| sum(i, blue(from), Color32::r)),
        ),
        (
            "fill",
            "style.fill: red",
            Some(|i, from| sum(i, blue(from), Color32::r)),
        ),
        (
            "stroke",
            "style.stroke: red",
            Some(|i, from| -sum(i, blue(from), Color32::b)),
        ),
        (
            "width",
            "style.stroke-width: 8",
            Some(|i, _| drawn(i).width()),
        ),
        (
            "dash",
            "style.stroke-dash: 5",
            Some(|i, _| {
                let r = blue(i);
                let row = i.pixels().iter().skip(r.min.y as usize * i.width());
                let row = row.skip(r.min.x as usize).take(r.width() as usize);
                dash_in(row.copied())
            }),
        ),
        (
            "radius",
            "style.border-radius: 20",
            Some(|i, _| {
                let r = Rect::from_min_size(drawn(i).min, vec2(12.0, 12.0));
                let inside = box_of(i, |n| {
                    let at = pos2((n % i.width()) as f32, (n / i.width()) as f32);
                    r.contains(at)
                        && at.x - r.min.x == at.y - r.min.y
                        && far(i.pixels()[n], Color32::WHITE) > 60
                });
                inside.min.x - r.min.x
            }),
        ),
        (
            "font colour",
            "style.font-color: red",
            Some(|i, from| -sum(i, blue(from), Color32::g)),
        ),
        (
            "font size",
            "style.font-size: 40",
            Some(|i, _| yellow(i, 0.0).height()),
        ),
        (
            "underline",
            "style.underline: true",
            Some(|i, from| {
                let line = yellow(i, yellow(from, 0.0).max.y);
                if line.is_positive() {
                    line.width()
                } else {
                    0.0
                }
            }),
        ),
        ("size", "width: 200", Some(|i, _| blue(i).width())),
        ("label", "label: Changed", None),
        ("label place", "label.near: bottom-right", None),
        ("shape", "shape: oval", None),
    ];
    let mut wrong = Vec::new();
    for (name, change, measure) in changes {
        let src = format!(
            "{TOUR}a: Aaa {{width: 90; style: {{stroke-width: 2; fill: blue; stroke: blue; font-color: yellow; stroke-dash: 1; border-radius: 0; font-size: 16}}}}\na -> b\nsteps: {{\n  1: {{ a.{change} }}\n}}\n"
        );
        let (r, f) = film(&src, false);
        let s = f.stops().to_vec();
        assert_eq!(s.len(), 2, "{name}");
        let at = |t: u64| f.paint(t, r.image.width() as u32).unwrap();
        let (from, to) = (at(s[0].end - MS), at(s[1].arrive));
        assert!(to == at(s[1].end - 300 * MS), "{name}: rests");
        let jumps = s[1].arrive == s[0].end;
        assert_eq!(jumps, measure.is_none(), "{name}: as in D2");
        let area = changed(&from, &to, r.text.size).expect(name);
        let place = f.text(1).spots[0].rect.expand(12.0);
        if !["size", "font size", "width", "shape"].contains(&name) {
            assert!(place.contains_rect(area), "{name}: {area:?} {place:?}");
        }
        match measure {
            Some(m) => wrong.extend(grows(name, &src, m).err()),
            None => rests_as_still(&name.replace(' ', "-"), &src),
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn what_d2_cannot_animate_changes_at_once() {
    let classes = "classes: {x: {style.fill: red}; y: {style.fill: blue}}\na.class: x\n";
    for (name, first, then) in [
        (
            "arrowhead",
            "a -> b\n",
            "(a -> b)[0].target-arrowhead.shape: diamond",
        ),
        (
            "new-end-label",
            "a -> b\n",
            "(a -> b)[0].target-arrowhead: 1",
        ),
        (
            "end-label-text",
            "a -> b: {target-arrowhead: 1}\n",
            "(a -> b)[0].target-arrowhead: 2",
        ),
        ("class", classes, "a.class: y"),
        ("late-size", "a\n", "a.width: 200"),
    ] {
        let src = format!("{TOUR}{first}steps: {{\n  1: {{ {then} }}\n}}\n");
        let (r, f) = film(&src, false);
        let s = f.stops().to_vec();
        assert_eq!(s[1].arrive, s[0].end, "{name}");
        let at = |t: u64| f.paint(t, r.image.width() as u32).unwrap();
        assert!(at(s[0].end - MS) == at(s[0].arrive), "{name}: rests");
        assert!(at(s[1].arrive) == at(s[1].end - 300 * MS), "{name}: rests");
        assert!(at(s[1].arrive) != at(s[0].arrive), "{name}: changes");
        rests_as_still(name, &src);
    }
}

#[test]
fn new_parts_glide_with_the_same_engines_as_in_d2_0_12() {
    let elk = TOUR.replace("; layout-engine: tala", "");
    let message = "shape: sequence_diagram\na -> b: one\n";
    for (name, first, then, with_elk) in [
        ("line between old", "a -> b\nb -> c\n", "a -> c", false),
        ("lone shape", "a -> b\n", "z", true),
        ("container beside", "a -> b\n", "g: {x; y}", false),
        ("activation bar", message, "a.t -> b.t: two", false),
    ] {
        for (head, wanted) in [(TOUR, true), (&*elk, with_elk)] {
            let src = format!("{head}{first}steps: {{\n  1: {{ {then} }}\n}}\n");
            let (_, f) = film(&src, false);
            let glides = f.stops()[1].arrive > f.stops()[0].end;
            assert_eq!(glides, wanted, "{name}: {head}");
        }
    }
}

#[test]
fn a_connection_changes_its_colour_width_and_text_little_by_little() {
    let changes: [(&str, &str, Measure); 6] = [
        ("line stroke", "stroke: blue", |i, from| {
            -sum(i, red(from), Color32::r)
        }),
        ("line opacity", "opacity: 0.2", |i, from| {
            sum(i, red(from), Color32::g)
        }),
        ("line width", "stroke-width: 8", |i, from| {
            let at = red(from);
            let y = (at.min.y + 8.0) as usize;
            let row = &i.pixels()[y * i.width()..][..i.width()];
            let ink = row.iter().filter(|p| far(**p, Color32::WHITE) > 90);
            ink.count() as f32
        }),
        ("line dash", "stroke-dash: 10", |i, from| {
            let (at, w) = (red(from), i.width());
            let column = i.pixels().iter().skip(at.center().x as usize).step_by(w);
            let line = column.skip(at.min.y as usize).take(at.height() as usize);
            dash_in(line.copied())
        }),
        ("line font size", "font-size: 30", |i, _| green(i).height()),
        ("line font colour", "font-color: blue", |i, from| {
            -sum(i, green(from), Color32::g)
        }),
    ];
    let mut wrong = Vec::new();
    for (name, change, measure) in changes {
        let src = format!(
            "{TOUR}a -> b: go {{style: {{stroke: \"#ff0000\"; stroke-width: 2; stroke-dash: 3; opacity: 1; font-size: 14; font-color: \"#00c000\"}}}}\nsteps: {{\n  1: {{ (a -> b)[0].style.{change} }}\n}}\n"
        );
        wrong.extend(grows(name, &src, measure).err());
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_plain_cross_fade_passes_only_as_a_change_of_colour() {
    let mix = |a: &ColorImage, b: &ColorImage, k: f32| {
        let mut out = a.clone();
        for (p, q) in out.pixels_mut().iter_mut().zip(b.pixels()) {
            *p = p.lerp_to_gamma(*q, k);
        }
        out
    };
    let red = "style: {fill: \"#ff0000\"; stroke: \"#ff0000\"}";
    for (first, then) in [
        (
            format!("a: {{top: 0; left: 0}}\nb: {{top: 0; left: 200; {red}}}\n"),
            "b.top: 150",
        ),
        ("a -> b\n".into(), "b -> c: {style.stroke: \"#ff0000\"}"),
        ("a: Aaa\n".into(), "a.annotation.shape: circle"),
        (
            "t: {shape: sql_table; id: int}\n".into(),
            "t: {mail: string; age: int}",
        ),
        (
            "annotation: One {style.font-color: \"#ff0000\"}\na\n".into(),
            "annotation: Two {style.font-color: \"#00c000\"}",
        ),
        (
            "a -> b\n".into(),
            "box: Box {style.stroke: \"#00c000\"; c: Ccc}",
        ),
        (
            "grid-columns: 2\none; two\n".into(),
            "three: {style: {fill: \"#00c000\"; stroke: \"#00c000\"}}",
        ),
    ] {
        let src = format!("{TOUR}{first}steps: {{\n  1: {{ {then} }}\n}}\n");
        let mut s = shots("cross-fade", &src);
        for (i, f) in s.frames.iter_mut().enumerate() {
            *f = mix(&s.from, &s.to, (i + 1) as f32 / 10.0);
        }
        assert!(blends(&s).is_ok(), "{then}");
        assert!(traced(&s.from, &s.frames, &s.to).is_err(), "{then}");
        assert!(opens(&s.from, &s.frames).is_err(), "{then}");
        let own: fn(&Shots) -> Result<(), String> = if first.starts_with("annotation") {
            fades
        } else {
            outlined
        };
        assert!(own(&s).is_err(), "{then}");
        for (name, check) in [
            ("moves", moves_along as fn(&Shots) -> Result<(), String>),
            ("reaches", reaches),
            ("come and go", come_and_go),
            ("swaps", swaps),
            ("rolls", rolls),
        ] {
            assert!(check(&s).is_err(), "{name}: {then}");
        }
    }
}

#[test]
fn the_other_changes_d2_can_animate_glide_too() {
    let elk = TOUR.replace("; layout-engine: tala", "");
    let sketch = TOUR.replace("animate-interval", "sketch: true; animate-interval");
    let table = "t: {shape: sql_table; id: int; name: string}\n";
    let long = "t: {shape: sql_table; id: int; name: string; mail: string; age: int}\n";
    let sequence = "shape: sequence_diagram\na -> b: one\n";
    let changes: &[Change<'_>] = &[
        (
            "strike",
            TOUR,
            "a: |md\n  one two\n|\n",
            "a: |md\n  one ~~two~~\n|\n",
            Kind::Traced,
        ),
        (
            "strike-plain",
            TOUR,
            "a: one two\n",
            "a: |md\n  one ~~two~~\n|\n",
            Kind::Traced,
        ),
        (
            "gradient",
            TOUR,
            "a: {style.fill: \"linear-gradient(#ff0000, #0000ff)\"}\n",
            "a.style.fill: \"linear-gradient(#00ff00, #ffff00)\"\n",
            Kind::Blends,
        ),
        (
            "pencil",
            &sketch,
            "a: {style.fill: red}\n",
            "a.style.fill: blue\n",
            Kind::Opens,
        ),
        (
            "endpoint-labels",
            TOUR,
            "a -> b: a long way {target-arrowhead: many {style.font-size: 14; style.font-color: \"#ff0000\"}}\n",
            "(a -> b)[0].target-arrowhead.style: {font-size: 28; font-color: \"#00c000\"}\n",
            Kind::Grows,
        ),
        (
            "end-label",
            TOUR,
            "direction: right\na -> b: {source-arrowhead: 1 {style.font-color: \"#ff0000\"}}\n",
            "(a -> b)[0]: {source-arrowhead: null; target-arrowhead: 1 {style.font-color: \"#ff0000\"}}\n",
            Kind::Moves,
        ),
        (
            "shape-fade",
            TOUR,
            "a: {style.opacity: 0}\na -> b\n",
            "a.style.opacity: 1\n",
            Kind::Blends,
        ),
        (
            "connection-fade",
            TOUR,
            "a -> b: go {style.opacity: 0}\n",
            "(a -> b)[0].style.opacity: 1\n",
            Kind::Blends,
        ),
        (
            "place",
            TOUR,
            "a: {top: 0; left: 0}\nb: {top: 0; left: 200; style: {fill: \"#ff0000\"; stroke: \"#ff0000\"}}\n",
            "b.top: 150\n",
            Kind::Moves,
        ),
        (
            "icon-size",
            TOUR,
            &format!("a: {{shape: image; icon: \"{PIXEL}\"; width: 40; height: 40}}\n"),
            "a.width: 90\na.height: 90\n",
            Kind::Moves,
        ),
        (
            "variable",
            TOUR,
            "vars: {w: 80}\na: {width: ${w}; style: {fill: \"#ff0000\"; stroke: \"#ff0000\"}}\n",
            "vars: {w: 200}\n",
            Kind::Moves,
        ),
        (
            "counter",
            TOUR,
            "vars: {n: 0}\na: \"${n} users\" {width: 160; height: 80}\n",
            "vars: {n: 100}\n",
            Kind::Counts,
        ),
        (
            "variable-colour",
            TOUR,
            "vars: {c: red}\na: {style.fill: ${c}}\n",
            "vars: {c: blue}\n",
            Kind::Blends,
        ),
        (
            "class-definition",
            TOUR,
            "classes: {hot: {style.fill: red}}\na: {class: hot}\n",
            "classes.hot.style.fill: blue\n",
            Kind::Blends,
        ),
        (
            "glob",
            TOUR,
            "a\nb\n*.style.fill: red\n",
            "*.style.fill: blue\n",
            Kind::Blends,
        ),
        (
            "background",
            TOUR,
            "style.fill: \"#ffffff\"\na\n",
            "style.fill: \"#ffc0c0\"\n",
            Kind::Blends,
        ),
        (
            "round-size",
            TOUR,
            "a: {shape: circle; width: 80; height: 80; style: {fill: \"#ff0000\"; stroke: \"#ff0000\"}}\n",
            "a.width: 160\na.height: 160\n",
            Kind::Moves,
        ),
        (
            "height",
            TOUR,
            "a: {height: 80; style: {fill: \"#ff0000\"; stroke: \"#ff0000\"}}\n",
            "a.height: 220\n",
            Kind::Moves,
        ),
        (
            "connection-underline",
            TOUR,
            "a -> b: go\n",
            "(a -> b)[0].style.underline: true\n",
            Kind::Traced,
        ),
        (
            "connection-strike",
            TOUR,
            "a -> b: one two\n",
            "(a -> b)[0]: |md\n  one ~~two~~\n|\n",
            Kind::Traced,
        ),
        ("grown", TOUR, "a -> b\n", "b -> c -> d\n", Kind::Traced),
        ("removed", TOUR, "a -> b -> c\n", "c: null\n", Kind::Erased),
        ("leaf-elk", &elk, "a -> b\n", "b -> c\n", Kind::Traced),
        (
            "leaf-elk-removed",
            &elk,
            "a -> b -> c\n",
            "c: null\n",
            Kind::Erased,
        ),
        (
            "container",
            TOUR,
            "a -> b\n",
            "box: Box {style.stroke: \"#00c000\"; c: Ccc}\nb -> box.c: {style.stroke: \"#ff0000\"}\n",
            Kind::Reaches,
        ),
        (
            "table-rows",
            TOUR,
            table,
            "t: {mail: string; age: int}\n",
            Kind::Opens,
        ),
        (
            "table-rows-removed",
            TOUR,
            long,
            "t: {mail: null; age: null}\n",
            Kind::Closes,
        ),
        ("message", TOUR, sequence, "b -> a: two\n", Kind::Traced),
        (
            "grid",
            &elk,
            "g: {grid-columns: 3; one; two; three: {style: {fill: \"#ff0000\"; stroke: \"#ff0000\"}}}\n",
            "g.grid-columns: 1\n",
            Kind::Moves,
        ),
        (
            "grid-rows",
            &elk,
            "g: {grid-rows: 1; one; two; three: {style: {fill: \"#ff0000\"; stroke: \"#ff0000\"}}}\n",
            "g.grid-rows: 3\n",
            Kind::Moves,
        ),
        (
            "grid-map",
            &elk,
            "layout: grid {map: | a b |}\na; b: {style: {fill: \"#ff0000\"; stroke: \"#ff0000\"}}\n",
            "layout.map: | b a |\n",
            Kind::Passes,
        ),
        (
            "grid-map-span",
            &elk,
            "layout: grid {map: |\na a b\nc d b\n|}\na; b; c; d: {style: {fill: \"#ff0000\"; stroke: \"#ff0000\"}}\n",
            "layout.map: |\nd a a\nd b c\n|\n",
            Kind::Passes,
        ),
        (
            "layout-grid-to-cycle",
            &elk,
            "layout: grid {rows: 1}\na; b; c; d: {style: {fill: \"#ff0000\"; stroke: \"#ff0000\"}}\n",
            "layout: cycle\n",
            Kind::Moves,
        ),
        (
            "layout-cycle-to-grid",
            &elk,
            "layout: cycle\na; b; c; d: {style: {fill: \"#ff0000\"; stroke: \"#ff0000\"}}\n",
            "layout: grid {columns: 1}\n",
            Kind::Moves,
        ),
        (
            "layout-grid-to-hierarchy",
            &elk,
            "layout: grid {columns: 1}\na; b; c; d: {style: {fill: \"#ff0000\"; stroke: \"#ff0000\"}}\n",
            "layout: hierarchical\n",
            Kind::Moves,
        ),
        (
            "layout-hierarchy-to-cycle",
            &elk,
            "a -> b -> c: go\nc: {style: {fill: \"#ff0000\"; stroke: \"#ff0000\"}}\n",
            "layout: cycle\n",
            Kind::Moves,
        ),
        (
            "layout-inside",
            &elk,
            "x -> box\nbox: Box {a; b; c: {style: {fill: \"#ff0000\"; stroke: \"#ff0000\"}}; layout: grid {rows: 1}}\n",
            "box.layout: cycle\n",
            Kind::Moves,
        ),
        (
            "grid-again",
            &elk,
            "g: {grid-columns: 3; one: {style: {fill: \"#ff0000\"; stroke: \"#ff0000\"}}; two.style.opacity: 0; three.style.opacity: 0}\n",
            "g.one: null\ng.one: {style: {fill: \"#ff0000\"; stroke: \"#ff0000\"}}\n",
            Kind::Moves,
        ),
        (
            "grid-new",
            &elk,
            "grid-columns: 2\none; two: {style: {fill: \"#ff0000\"; stroke: \"#ff0000\"}}\n",
            "three: {style: {fill: \"#00c000\"; stroke: \"#00c000\"}}\n",
            Kind::Pops,
        ),
        (
            "grid-band",
            &elk,
            "g: {grid-columns: 2; grid-gap: 0; one; two; three: {style: {fill: \"#ff0000\"; stroke: \"#ff0000\"}}; four}\n",
            "g: {five: {style: {fill: \"#00c000\"; stroke: \"#00c000\"}}; six}\n",
            Kind::Pops,
        ),
        (
            "grid-swap",
            &elk,
            "g: {grid-columns: 3; one; two; three: {style: {fill: \"#ff0000\"; stroke: \"#ff0000\"}}}\n",
            "g: {three: null; tall: {style: {fill: \"#00c000\"; stroke: \"#00c000\"}}}\n",
            Kind::Swaps,
        ),
        (
            "grid-handoff",
            &elk,
            "g: {grid-columns: 3; one: node-1; two: node-2; three: node-3; *.style: {font: mono; font-color: \"#ff0000\"}}\n",
            "g: {three: null; four: node-4 {style: {font: mono; font-color: \"#ff0000\"}}}\n",
            Kind::Rolls,
        ),
        (
            "grid-in-and-out",
            &elk,
            "g: {grid-columns: 3; one; two: {style: {fill: \"#0000ff\"; stroke: \"#0000ff\"}}; three: {style: {fill: \"#ff0000\"; stroke: \"#ff0000\"}}; four}\n",
            "g: {two: null; five: {style: {fill: \"#00c000\"; stroke: \"#00c000\"}}}\n",
            Kind::Pops,
        ),
        (
            "grid-gap",
            &elk,
            "g: {grid-columns: 2; grid-gap: 0; one; two; three; four: {style: {fill: \"#ff0000\"; stroke: \"#ff0000\"}}}\n",
            "g.grid-gap: 60\n",
            Kind::Moves,
        ),
        (
            "annotation",
            TOUR,
            "a: Aaa\na -> b\n",
            "a.annotation: Look {shape: circle}\n",
            Kind::Traced,
        ),
        (
            "grid-unfold",
            &elk,
            "g: {grid-columns: 2; one: One; two: Two {style: {fill: \"#ff0000\"; stroke: \"#ff0000\"}}}\n",
            "g.one: {grid-columns: 1; x: Xxx; y: Yyy}\n",
            Kind::Moves,
        ),
        (
            "grid-band-closed",
            &elk,
            "g: {grid-columns: 2; grid-gap: 0; one; two; three: {style: {fill: \"#ff0000\"; stroke: \"#ff0000\"}}; four; five: {style: {fill: \"#0000ff\"; stroke: \"#0000ff\"}}; six}\n",
            "g: {five: null; six: null}\n",
            Kind::Pops,
        ),
        (
            "wrapped",
            TOUR,
            "a: {style: {fill: \"#ff0000\"; stroke: \"#ff0000\"}}\na -> b\n",
            "a: null\nbox: Box {a: {style: {fill: \"#ff0000\"; stroke: \"#ff0000\"}}}\nbox.a -> b\n",
            Kind::Moves,
        ),
        (
            "moved-over",
            TOUR,
            "x: {p: {style: {fill: \"#ff0000\"; stroke: \"#ff0000\"}}; q}\ny: {r; s}\nx.p -> y.r\n",
            "x.p: null\ny.p: {style: {fill: \"#ff0000\"; stroke: \"#ff0000\"}}\ny.p -> y.r\n",
            Kind::Moves,
        ),
    ];
    let failed: Vec<String> = changes.iter().filter_map(|c| glides(c).err()).collect();
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn a_scenario_grows_out_of_its_base_and_layers_do_not() {
    let classes = "classes: {cold: {style.fill: blue}; hot: {style.fill: red}}\n";
    let colored = format!("{classes}a: Aaa {{class: cold}}\n");
    for (name, first, then, kind) in [
        ("grown", "a -> b\n", "b -> c -> d", Kind::Traced),
        ("class", &*colored, "a.class: hot", Kind::Blends),
    ] {
        let src = format!("{TOUR}{first}scenarios: {{\n  s: {{ {then} }}\n}}\n");
        let name = format!("scenario-{name}");
        let s = shots(&name, &src);
        let done = match kind {
            Kind::Traced => traced(&s.frames[0], &s.frames[1..], &s.to),
            _ => blends(&s),
        };
        assert_eq!(done, Ok(()), "{name}");
        rests_as_still(&name, &src);
    }
    let src = format!("{TOUR}a -> b\nlayers: {{\n  s: {{ b -> c -> d }}\n}}\n");
    let s = film(&src, false).1.stops().to_vec();
    assert_eq!(s[1].arrive, s[0].end, "a layer is another drawing");
}

#[test]
fn boards_with_fixed_places_share_their_coordinates_as_in_d2_0_12() {
    let paint = |c: &str| format!("style: {{fill: \"{c}\"; stroke: \"{c}\"}}");
    let (stays, moves) = (paint("#00c000"), paint("#ff0000"));
    let boards = |a: &str, b: &str| {
        format!(
            "a: {{top: 0; left: 0; {stays}}}\nb: {{top: 0; left: 200; {moves}}}\n{a}: {{1: {{{b}}}}}\n"
        )
    };
    let again = format!("a: {{top: 0; left: 0; {stays}}}; b: {{top: 150; left: 200; {moves}}}");
    for (name, src, stays, from, to) in [
        (
            "steps",
            boards("steps", "b.top: 150"),
            [16.0; 2],
            16.0,
            166.0,
        ),
        (
            "scenarios",
            boards("scenarios", "b.top: 150"),
            [16.0; 2],
            16.0,
            166.0,
        ),
        (
            "grows",
            boards("steps", "b.height: 260"),
            [16.0; 2],
            16.0,
            16.0,
        ),
        (
            "beside a free one",
            boards("steps", "b.top: 150; c"),
            [16.0; 2],
            16.0,
            166.0,
        ),
        (
            "with ports",
            boards("steps", "b.top: 150; a.p: {shape: port}; a.p -> b"),
            [16.0; 2],
            16.0,
            166.0,
        ),
        (
            "layers",
            boards("layers", &again),
            [91.0, 16.0],
            91.0,
            166.0,
        ),
    ] {
        let (r, f) = film(&format!("{TOUR}{src}"), false);
        let k = r.image.width() as f32 / r.dims[0] as f32;
        let stops = f.stops().to_vec();
        let at = |t: u64| f.paint(t, r.image.width() as u32).unwrap();
        let off = |rect: Rect, y: f32| (rect.min.y / k - y).abs();
        for i in 0..=10 {
            let img = at(stops[0].end + i * 40 * MS);
            assert!(
                off(green(&img), stays[1]) < 1.5,
                "{name} {i}: {:?}",
                green(&img)
            );
        }
        let (first, last) = (at(stops[0].end - MS), at(stops[1].arrive));
        assert!(
            off(green(&first), stays[0]) < 1.5,
            "{name}: {:?}",
            green(&first)
        );
        assert!(off(red(&first), from) < 1.5, "{name}: {:?}", red(&first));
        assert!(off(red(&last), to) < 1.5, "{name}: {:?}", red(&last));
    }
    let other = "a: {top: 0; left: 0}\nsteps: {1: {a: null; z: {top: 100; left: 200; width: 200; height: 300}}}\n";
    let (r, _) = film(&format!("{TOUR}{other}"), false);
    assert_eq!(r.dims, [434, 434], "the canvas holds both places");
    let joined = format!(
        "{TOUR}g: {{top: 0; left: 0; grid-rows: 1; {stays}; a; b}}\nx: {{top: 300; left: 0}}\nsteps: {{\n  1: {{ x.top: 200 }}\n  2: {{ g.c }}\n}}\n"
    );
    let (r, f) = film(&joined, false);
    let k = r.image.width() as f32 / r.dims[0] as f32;
    for t in (0..f.period()).step_by(40 * MS as usize) {
        let at = green(&f.paint(t, r.image.width() as u32).unwrap());
        assert!((at.min.y / k - 16.0).abs() < 1.5, "{t}: {at:?}");
    }
    let inside = format!(
        "{TOUR}box: {{{stays}; a: {{top: 0; left: 0}}}}\nsteps: {{\n  1: {{ box.b: {{top: 300; left: 0}} }}\n}}\n"
    );
    let (r, f) = film(&inside, false);
    let first = f.paint(0, r.image.width() as u32).unwrap();
    let middle = first.height() as f32 / 2.0;
    let at = green(&first);
    assert!(at.height() < middle, "{at:?}");
    assert!((at.center().y - middle).abs() < 2.0, "centred: {at:?}");
}

#[test]
fn an_end_label_glides_along_its_line_from_one_arrowhead_to_the_other() {
    for change in ["b.style.fill: blue", "a.width: 160"] {
        let src = format!(
            "{TOUR}direction: right\na -> b: {{source-arrowhead: 1 {{style.font-color: red}}}}\nsteps: {{\n  1: {{\n    (a -> b)[0]: {{source-arrowhead: null; target-arrowhead: 1 {{style.font-color: red}}}}\n    {change}\n  }}\n}}\n"
        );
        let (r, f) = film(&src, false);
        let s = f.stops().to_vec();
        let red = |t: u64| {
            let label = red(&f.paint(t, r.image.width() as u32).unwrap());
            assert!(label.is_positive(), "{change}: no label at {t}");
            label.center().x
        };
        let at: Vec<f32> = (0..=20).map(|i| red(s[0].end + i * 20 * MS)).collect();
        let (from, to) = (red(s[0].end - MS), red(s[1].arrive));
        let way = to - from;
        assert!(way > 40.0, "{change}: {from} {to}");
        assert!((at[0] - from).abs() < 1.5 && (at[20] - to).abs() < 1.5);
        assert!(((at[10] - from) / way - 0.5).abs() < 0.12, "{at:?}");
        assert!((0.04..0.16).contains(&((at[5] - from) / way)), "{at:?}");
        for w in at.windows(2) {
            assert!(w[1] - w[0] > -1.5 && w[1] - w[0] < 0.25 * way, "{at:?}");
        }
        assert_eq!(f.next_change(s[0].end + 10 * MS), 0, "it is moving");
        assert!(f.next_change(s[1].arrive) > 100 * MS, "and rests");
    }
}

#[test]
fn a_label_beside_a_moving_icon_glides_to_the_other_side_too() {
    let slow = TOUR.replace("400", "2000");
    for icon in [
        "",
        "; icon: {shape: circle; style.animated: true; style.fill: \"#00a000\"}",
    ] {
        let src = format!(
            "{slow}a: {{top: 0; left: 0}}\nb: {{top: 0; left: 200}}\na -> b: red one {{style.font-color: \"#ff0000\"{icon}}}\nsteps: {{\n  1: {{ b.top: 200 }}\n}}\n"
        );
        shots("label-and-icon", &src);
        let (r, f) = film(&src, false);
        let s = f.stops().to_vec();
        let at = |t: u64| red(&f.paint(t, r.image.width() as u32).unwrap()).center();
        let time = s[1].arrive - s[0].end;
        let seen: Vec<Pos2> = (0..=120).map(|i| at(s[0].end + time * i / 120)).collect();
        let steps: Vec<f32> = seen.windows(2).map(|w| w[0].distance(w[1])).collect();
        let (way, most) = (
            steps.iter().sum::<f32>(),
            steps.iter().copied().fold(0.0, f32::max),
        );
        assert!(way > 50.0 && most < 0.04 * way, "{icon}: {most} of {way}");
    }
}

#[test]
fn swapped_end_labels_keep_their_own_colours_on_the_way() {
    let one = "1 {style.font-color: \"#ff0000\"}";
    let two = "2 {style.font-color: \"#00a000\"}";
    let src = format!(
        "{TOUR}direction: right\na -> b: {{source-arrowhead: {one}; target-arrowhead: {two}}}\nsteps: {{\n  1: {{ (a -> b)[0]: {{source-arrowhead: {two}; target-arrowhead: {one}}} }}\n}}\n"
    );
    let s = shots("labels-crossing", &src);
    let seen = |f: &ColorImage| [red(f), green(f)];
    let (from, to) = (seen(&s.from), seen(&s.to));
    let meet = 4;
    for (i, f) in s.frames.iter().enumerate().filter(|(i, _)| *i != meet) {
        let now = seen(f);
        for n in 0..2 {
            assert!(now[n].is_positive(), "{n} lost its colour at {i}: {now:?}");
            let off = now[n].size() - from[n].size();
            assert!(off.abs().max_elem() < 3.0, "{n} at {i}: {from:?} {now:?}");
        }
    }
    let ink = |p: &Color32| far(*p, Color32::WHITE) > 90;
    let line = box_of(&s.from, |i| ink(&s.from.pixels()[i])).center().y;
    let now = seen(&s.frames[meet]);
    assert!(now.iter().all(Rect::is_positive), "one is gone: {now:?}");
    let over = now.map(|r| r.max.y < line).iter().filter(|o| **o).count();
    let under = now.map(|r| r.min.y > line).iter().filter(|u| **u).count();
    assert_eq!((over, under), (1, 1), "both on one side of {line}: {now:?}");
    let near = [meet - 1, meet + 1].map(|i| seen(&s.frames[i]));
    let half = [0, 1].map(|n| (near[0][n].center().x + near[1][n].center().x) / 2.0);
    let way = [0, 1].map(|n| to[n].center().x - from[n].center().x);
    let done = [0, 1].map(|n| (half[n] - from[n].center().x) / way[n]);
    assert!(way[0] > 30.0 && way[1] < -30.0, "{from:?} {to:?}");
    assert!(done.iter().all(|d| (d - 0.5).abs() < 0.1), "{done:?}");
}

#[test]
fn a_label_that_changes_ends_wears_its_new_look_from_the_start() {
    let one = "many {style: {fill: \"#ff0000\"; stroke: \"#ff0000\"; font-color: \"#ff0000\"}}";
    let two = "many {style: {fill: \"#00c000\"; stroke: \"#00c000\"; font-color: \"#00c000\"; font-size: 28}}";
    let src = format!(
        "{TOUR}direction: right\na -> b: a long way {{source-arrowhead: {one}}}\nsteps: {{\n  1: {{ (a -> b)[0]: {{source-arrowhead: null; target-arrowhead: {two}}} }}\n}}\n"
    );
    let s = shots("pill-new-look", &src);
    let to = green(&s.to);
    for (i, f) in s.frames.iter().enumerate() {
        assert!(!red(f).is_positive(), "{i}: the old look is still there");
        let off = green(f).size() - to.size();
        assert!(off.abs().max_elem() < 3.0, "{i}: {:?} {to:?}", green(f));
    }
}

#[test]
fn every_annotation_is_drawn_stroke_by_stroke() {
    let marks = [
        "circle",
        "box",
        "underline",
        "brace",
        "cross",
        "highlight",
        "arrow",
        "lasso",
    ];
    let mut wrong = Vec::new();
    for (mark, on) in marks
        .map(|m| (m, "a"))
        .into_iter()
        .chain([("trace", "(a -> b)[0]")])
    {
        let src = format!(
            "{TOUR}a: Aaa\na -> b: go\nsteps: {{\n  1: {{ {on}.annotation: {{shape: {mark}}} }}\n}}\n"
        );
        let s = shots(&format!("mark-{mark}"), &src);
        let done = traced(&s.from, &s.frames, &s.to);
        wrong.extend(done.err().map(|e| format!("{mark}: {e}")));
        rests_as_still(&format!("mark-{mark}"), &src);
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn notes_captions_and_shared_loops_are_drawn_and_erased() {
    let plain = "a: Aaa\na -> b: go\n";
    let marked = "a: Aaa {annotation.shape: circle}\na -> b\n";
    let captioned = "annotation: One {style.font-color: \"#ff0000\"}\na: Aaa\na -> b\n";
    let mut wrong = Vec::new();
    for (name, first, then) in [
        (
            "note",
            plain,
            "a.annotation: Look {shape: box; near: center-left; style: {stroke: green; font-color: green}}",
        ),
        (
            "note-on-connection",
            plain,
            "(a -> b)[0].annotation: slow {shape: trace}",
        ),
        ("erased", marked, "a.annotation: null"),
        ("other-mark", marked, "a.annotation.shape: cross"),
        (
            "caption",
            plain,
            "annotation: Look here {style.font-color: \"#00c000\"}",
        ),
        (
            "caption-changed",
            captioned,
            "annotation: Two words {style.font-color: \"#00c000\"}",
        ),
        ("caption-gone", captioned, "annotation: null"),
        (
            "shared-loop",
            "classes: {hot: {annotation.shape: lasso}}\na -> b\nc\n",
            "a.class: hot\n    b.class: hot",
        ),
    ] {
        let src = format!("{TOUR}{first}steps: {{\n  1: {{\n    {then}\n  }}\n}}\n");
        let s = shots(&format!("mark-{name}"), &src);
        let done = if name.starts_with("caption") {
            fades(&s)
        } else {
            traced(&s.from, &s.frames, &s.to)
        };
        wrong.extend(done.err().map(|e| format!("{name}: {e}")));
        rests_as_still(&format!("mark-{name}"), &src);
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_caption_has_its_shapes_marked_in_the_order_it_names_them() {
    let src = format!(
        "{TOUR}a -> b -> c\nsteps: {{\n  1: {{ annotation: first [the last](c) then [the first](a) }}\n}}\n"
    );
    let (r, f) = film(&src, false);
    let s = f.stops().to_vec();
    let text = f.text(1);
    let marks = |t: u64| {
        let img = f.paint(t, r.image.width() as u32).unwrap();
        [0, 1, 2].map(|i| ink(&img, r.text.size, text.spots[i].rect.expand(8.0)))
    };
    let (none, half, full) = (
        marks(s[0].end - MS),
        marks(s[0].end + 100 * MS),
        marks(s[1].arrive),
    );
    assert!(half[2] > none[2] && half[0] == none[0], "{none:?} {half:?}");
    assert!(full[0] > none[0] && full[2] > half[2], "{half:?} {full:?}");
    assert!(
        half[1] == none[1] && full[1] == none[1],
        "{none:?} {half:?} {full:?}"
    );
    rests_as_still("mark-order", &src);
}

fn placed(img: &ColorImage, shift: Vec2, on: &ColorImage) -> Vec<Color32> {
    let bg = on.pixels()[0];
    let (w, h) = (on.width() as i32, on.height() as i32);
    let by = shift.round();
    let at = |i: i32| {
        let (x, y) = (i % w - by.x as i32, i / w - by.y as i32);
        let inside = x >= 0 && y >= 0 && x < img.width() as i32 && y < img.height() as i32;
        inside.then(|| img.pixels()[y as usize * img.width() + x as usize])
    };
    (0..w * h).map(|i| at(i).unwrap_or(bg)).collect()
}

pub(super) fn rests_as_still(name: &str, src: &str) {
    let (r, f) = film(src, false);
    let k = r.image.width() as f32 / r.text.size[0];
    let mut before: Option<Rendered> = None;
    for (i, s) in f.stops().iter().enumerate() {
        let mut j = still(src);
        j.board.clone_from(&s.path);
        let one = draw(&j);
        let all = f.paint(s.arrive, r.image.width() as u32).unwrap();
        save(&format!("rest-{name}-{i}"), &all);
        let t = f.text(i);
        let sorted = |t: &DiagramText| {
            let mut v: Vec<String> = texts(t).into_iter().map(String::from).collect();
            v.sort();
            v
        };
        assert_eq!(sorted(&t), sorted(&one.text), "{name} {}", s.path);
        for (a, b) in t.spots.iter().zip(&one.text.spots) {
            let off = a.rect.size() - b.rect.size();
            assert!(off.length() < 0.01, "{name}: {off}");
        }
        let apart = |r: &Rendered| {
            let shift = (t.spots[0].rect.min - r.text.spots[0].rect.min) * k;
            let still = placed(&r.image, shift, &all);
            let far = all.pixels().iter().zip(still).map(|(a, b)| far(*a, b));
            let far: Vec<u8> = far.collect();
            let much = far.iter().filter(|d| **d > 90).count() as f32;
            let sum: u64 = far.iter().map(|d| u64::from(*d)).sum();
            (much / far.len() as f32, sum)
        };
        let (share, own) = apart(&one);
        assert!(share < 0.01, "{name} {}: {share} of the pixels", s.path);
        if let Some(old) = &before {
            let (_, other) = apart(old);
            assert!(own * 2 < other, "{name} {}: {own} {other}", s.path);
        }
        before = Some(one);
    }
}

#[test]
fn dashes_and_animated_shapes_run_on_from_board_to_board_and_into_the_next_round() {
    let head = "vars: {d2-config: {animate-interval: 1230; animate-duration: 0; layout-engine: tala}}\ndirection: right\n";
    let at = "{top: 0; left: 0}";
    for (name, first, off) in [
        (
            "line",
            format!("a: Aaa {at}\nb: Bbb {{top: 0; left: 400}}\na -> b: {{style.animated: true}}"),
            260,
        ),
        (
            "shape",
            "a: Aaa {top: 0; left: 0; width: 200; height: 80; style.animated: true}".into(),
            500,
        ),
    ] {
        let src = format!(
            "{head}{first}\nc: Ccc {{top: 300; left: 0; width: 460; height: 60}}\nsteps: {{\n  1: {{ c.style.fill: red }}\n  2: {{ c.style.fill: blue }}\n}}\n"
        );
        let (r, f) = film(&src, false);
        let w = r.image.width() as u32;
        let differ = |a: u64, b: u64| {
            let (a, b) = (f.paint(a, w).unwrap(), f.paint(b, w).unwrap());
            let above = a.pixels().len() / 2;
            let pairs = a.pixels()[..above].iter().zip(&b.pixels()[..above]);
            pairs
                .filter(|(a, b)| a.r().abs_diff(b.r()) > 24 || a.b().abs_diff(b.b()) > 24)
                .count()
        };
        assert_eq!(f.stops().len(), 3, "{name}");
        for (i, s) in f.stops().iter().enumerate() {
            let next = f.stops().get(i + 1).map_or(0, |n| n.arrive);
            let step = differ(s.end - 2 * MS, next);
            let far = differ(s.end - off * MS, next);
            assert!(step * 4 < far, "{name} after {i}: {step} of {far}");
        }
    }
}

#[test]
fn what_the_layout_engine_cannot_do_is_said_under_the_picture() {
    let near = "a; b: {near: a}";
    let sized = "box: {width: 400; a; b}";
    let own = "box: {a}\nbox -> box.a";
    let fixed = "a: {top: 30; left: 40}; b";
    for (engine, src, want) in [
        ("dagre", near, "b is to stand near"),
        ("elk", near, "b is to stand near"),
        ("tala", near, ""),
        ("dagre", sized, "box holds other shapes"),
        ("elk", sized, ""),
        ("dagre", own, "(box -> box.a)[0] joins"),
        ("dagre", "box: {a}\nbox -> box", "(box -> box)[0] joins"),
        ("elk", own, ""),
        ("elk", fixed, "a has a fixed place"),
        ("tala", fixed, ""),
        (
            "dagre",
            "a; b: {near: top-center}; g: {grid-rows: 1; width: 400; c}",
            "",
        ),
        (
            "dagre",
            "s: {shape: sequence_diagram; a -> a; a.x -> a}",
            "",
        ),
        ("dagre", "g: {layout: grid; width: 400; c; d}\na -> a", ""),
        ("dagre", "a: {p: {shape: port}}\na.p -> b", ""),
        ("dagre", "layers: {x: {a; b: {near: a}}}", ""),
    ] {
        let src = format!("vars: {{d2-config: {{layout-engine: {engine}}}}}\n{src}\n");
        let note = draw(&job(&src)).text.note.clone().unwrap_or_default();
        let fits = if want.is_empty() {
            note.is_empty()
        } else {
            note.starts_with(want)
        };
        assert!(fits, "{engine}: {src}: {note:?}");
    }
}
