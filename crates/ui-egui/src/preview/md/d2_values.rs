use egui::lerp;
use std::fmt::{Display, Formatter, Result as Written};
use std::rc::Rc;

const MAX_CALCS: usize = 32;
const MAX_POINTS: usize = 256;
const COMMANDS: &str = "MmLlHhVvCcSsQqTtZz";

#[derive(Clone, Debug, PartialEq)]
pub struct Value {
    text: Vec<String>,
    nums: Vec<f64>,
}

impl Value {
    pub fn new(s: &str) -> Self {
        let mut out = Self {
            text: vec![String::new()],
            nums: Vec::new(),
        };
        let mut rest = s;
        let fixed = s.contains(['#', '"']);
        while let Some(c) = rest.chars().next() {
            let long = if fixed { 0 } else { number(rest) };
            if let Some(n) = rest[..long].parse().ok().filter(|n: &f64| n.is_finite()) {
                out.nums.push(n);
                out.text.push(String::new());
                rest = &rest[long..];
                rest = rest.strip_prefix("px").unwrap_or(rest);
            } else if let Some(last) = out.text.last_mut() {
                let long = long.max(c.len_utf8());
                last.push_str(&rest[..long]);
                rest = &rest[long..];
            }
        }
        for t in &mut out.text {
            if !t.is_empty() && t.chars().all(|c| c == ',' || c.is_whitespace()) {
                " ".clone_into(t);
            }
            let tight: String = t.split([' ', ',', '\n', '\t', '\r']).collect();
            if !tight.is_empty() && tight.chars().all(|c| COMMANDS.contains(c)) {
                *t = tight;
            }
        }
        out
    }

    pub fn plain(s: &str) -> Self {
        Self {
            text: vec![s.to_owned()],
            nums: Vec::new(),
        }
    }

    pub fn color(c: [u8; 4]) -> Self {
        let [r, g, b, a] = c.map(f64::from);
        Self {
            text: ["rgba(", ",", ",", ",", ")"].map(str::to_owned).into(),
            nums: vec![r, g, b, a / 255.0],
        }
    }

    pub fn weight(&self) -> usize {
        let text = self.text.iter().map(|t| t.len() + size_of::<String>());
        text.sum::<usize>() + self.nums.len() * size_of::<f64>()
    }

    pub fn alike(&self, other: &Self) -> bool {
        self.text == other.text
    }

    pub fn first(&self) -> Option<f64> {
        self.nums.first().copied()
    }

    pub fn unit(&self) -> Option<&str> {
        match (&self.text[..], self.nums.len()) {
            ([before, unit], 1) if before.is_empty() => Some(unit),
            _ => None,
        }
    }

    pub fn in_unit(&mut self, unit: &str) {
        if self.unit() == Some("") && self.nums[0] == 0.0 {
            unit.clone_into(&mut self.text[1]);
        }
    }

    pub fn times(&self, by: f64) -> Self {
        self.with(self, |a, _| a * by)
    }

    pub fn zero(&self) -> Self {
        self.with(self, |_, _| 0.0)
    }

    fn with(&self, other: &Self, f: impl Fn(f64, f64) -> f64) -> Self {
        let nums = self.nums.iter().zip(&other.nums);
        Self {
            text: self.text.clone(),
            nums: nums.map(|(a, b)| f(*a, *b)).collect(),
        }
    }

    pub fn mix(&self, to: &Self, p: f64) -> Self {
        match self.alike(to) {
            true if self.text[0] == "rgba(" && self.nums.len() == 4 => {
                let all = [self.nums[3] * (1.0 - p), to.nums[3] * p];
                let alpha = all[0] + all[1];
                let part = if alpha > 0.0 { all[1] / alpha } else { p };
                let mut out = self.with(to, |a, b| lerp(a..=b, part));
                out.nums[3] = alpha;
                out
            }
            true => self.with(to, |a, b| lerp(a..=b, p)),
            false => if p < 0.5 { self } else { to }.clone(),
        }
    }

    pub fn apart(&self, other: &Self) -> f64 {
        let nums = self.nums.iter().zip(&other.nums);
        nums.map(|(a, b)| (a - b).powi(2)).sum::<f64>().sqrt()
    }

    pub fn turned(&self, turns: usize, by: &Self) -> Self {
        self.with(by, |a, b| a + turns as f64 * b)
    }

    pub fn turns_to_close(&self) -> Option<usize> {
        let angle = self.nums.first()?;
        let rest = self.nums[1..].iter().all(|n| *n == 0.0);
        let whole = |n: &usize| (angle * *n as f64 / 360.0).fract() == 0.0;
        (self.text[0] == "rotate(" && rest).then(|| (1..=360).find(whole))?
    }

    pub fn plus(&self, more: &Self) -> Self {
        if more.text[0].ends_with('(') && !more.text[0].starts_with("rgba") {
            Self::new(&format!("{self} {more}"))
        } else if self.alike(more) {
            self.with(more, |a, b| a + b)
        } else {
            more.clone()
        }
    }
}

impl Display for Value {
    fn fmt(&self, f: &mut Formatter<'_>) -> Written {
        f.write_str(&self.text[0])?;
        for (i, (n, after)) in self.nums.iter().zip(&self.text[1..]).enumerate() {
            let color = i < 3 && self.text[0] == "rgba(";
            let fine = if color { 1.0 } else { 1e4 };
            let gap = if i > 0 && self.text[i].is_empty() {
                " "
            } else {
                ""
            };
            write!(f, "{gap}{}{after}", (n * fine).round() / fine)?;
        }
        Ok(())
    }
}

fn number(s: &str) -> usize {
    let digits = |s: &str| s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let sign = usize::from(s.starts_with(['-', '+']));
    let whole = digits(&s[sign..]);
    let mut end = sign + whole;
    let part = s[end..].strip_prefix('.').map_or(0, digits);
    if whole + part == 0 {
        return 0;
    }
    if part > 0 {
        end += 1 + part;
    }
    let power = s[end..].strip_prefix(['e', 'E']).map_or(0, |p| {
        let sign = usize::from(p.starts_with(['-', '+']));
        let long = digits(&p[sign..]);
        if long > 0 { 1 + sign + long } else { 0 }
    });
    end + power
}

pub fn split(s: &str, at: impl Fn(char) -> bool) -> Vec<&str> {
    let mut depth = 0;
    let parts = s.split(|c| {
        depth += i32::from(c == '(') - i32::from(c == ')');
        depth == 0 && at(c)
    });
    parts.map(str::trim).filter(|p| !p.is_empty()).collect()
}

struct Sum<'a>(&'a str);

impl<'a> Sum<'a> {
    fn sign(&mut self, wanted: [char; 2]) -> Option<char> {
        let found = self.0.trim_start().chars().next();
        let found = found.filter(|c| wanted.contains(c))?;
        self.0 = &self.0.trim_start()[1..];
        Some(found)
    }

    fn sum(&mut self, deep: usize) -> Option<(f64, &'a str)> {
        let mut all = self.product(deep)?;
        while let Some(c) = self.sign(['+', '-']) {
            let more = self.product(deep)?;
            (all.1 == more.1).then_some(())?;
            all.0 += if c == '+' { more.0 } else { -more.0 };
        }
        Some(all)
    }

    fn product(&mut self, deep: usize) -> Option<(f64, &'a str)> {
        let mut all = self.one(deep)?;
        while let Some(c) = self.sign(['*', '/']) {
            let by = self.one(deep)?;
            all = match (c, all.1, by.1) {
                ('*', "", unit) | ('*', unit, "") => (all.0 * by.0, unit),
                ('/', unit, "") if by.0 != 0.0 => (all.0 / by.0, unit),
                _ => return None,
            };
        }
        Some(all)
    }

    fn one(&mut self, deep: usize) -> Option<(f64, &'a str)> {
        if self.sign(['(', '(']).is_some() {
            let inner = self.sum(deep.checked_sub(1)?)?;
            self.sign([')', ')'])?;
            return Some(inner);
        }
        self.0 = self.0.trim_start();
        let (n, rest) = self.0.split_at(number(self.0));
        let unit = |c: char| c.is_ascii_alphabetic() || c == '%';
        let end = rest.find(|c| !unit(c)).unwrap_or(rest.len());
        let (unit, rest) = rest.split_at(end);
        self.0 = rest;
        let n: f64 = n.parse().ok()?;
        Some(if unit == "s" {
            (n * 1000.0, "ms")
        } else {
            (n, unit)
        })
    }
}

pub fn worked_out(s: &str) -> Option<String> {
    let mut out = s.to_owned();
    for _ in 0..MAX_CALCS {
        let Some(at) = out.rfind("calc(") else {
            return Some(out);
        };
        let mut sum = Sum(&out[at + 5..]);
        let (n, unit) = sum.sum(MAX_CALCS)?;
        sum.sign([')', ')'])?;
        out = format!("{}{n}{unit}{}", &out[..at], sum.0);
    }
    None
}

pub fn filters(s: &str, ink: &str) -> Option<String> {
    let parts = split(s, char::is_whitespace).into_iter().map(|part| {
        let Some(inner) = part.strip_prefix("drop-shadow(") else {
            return Some(part.to_owned());
        };
        let words = split(inner.strip_suffix(')')?, char::is_whitespace);
        let color = |w: &&str| {
            let own = w.eq_ignore_ascii_case("currentcolor");
            d2_rs_math::svg_color::parse_rgba(if own { ink } else { w })
        };
        let (colors, sizes): (Vec<_>, Vec<_>) = words.iter().partition(|w| color(w).is_some());
        let color = color(colors.first().map_or(&"currentcolor", |w| w)).unwrap_or([0, 0, 0, 255]);
        let soft = sizes.get(2).map_or("0", |s| s);
        let [x, y] = [sizes.first()?, sizes.get(1)?];
        Some(format!(
            "drop-shadow({x} {y} {soft} {})",
            Value::color(color)
        ))
    });
    Some(parts.collect::<Option<Vec<_>>>()?.join(" "))
}

pub fn unfiltered(s: &str) -> String {
    let parts = split(s, char::is_whitespace).into_iter().map(|part| {
        let name = part.split('(').next().unwrap_or_default();
        match name {
            "drop-shadow" => {
                let color = part.find("rgba(").map_or("", |at| &part[at..]);
                let ink = color.rsplit_once(',').map_or("", |c| c.0);
                format!("drop-shadow(0 0 0 {ink},0))")
            }
            "brightness" | "contrast" | "opacity" | "saturate" if part.contains('%') => {
                format!("{name}(100%)")
            }
            "brightness" | "contrast" | "opacity" | "saturate" => format!("{name}(1)"),
            _ => {
                let unit = part.trim_end_matches(')').trim_start_matches(|c| c != '(');
                let unit = unit.trim_start_matches(|c: char| !c.is_ascii_alphabetic() && c != '%');
                format!("{name}(0{unit})")
            }
        }
    });
    parts.collect::<Vec<_>>().join(" ")
}

fn swapped(s: &str, name: &str, by: impl Fn(&str) -> Option<String>) -> String {
    let mut parts = s.split(name);
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let new = part
            .split_once(')')
            .and_then(|(args, rest)| Some((by(args)?, rest)));
        match new {
            Some((new, rest)) => out.extend([&*new, rest]),
            None => out.extend([name, part]),
        }
    }
    out
}

pub fn shaded(s: &str) -> String {
    swapped(s, "rgba(", |args| {
        let color = d2_rs_math::svg_color::parse_rgba(&format!("rgba({args})"));
        let [r, g, b, a] = color.unwrap_or([0; 4]);
        Some(format!("#{r:02x}{g:02x}{b:02x}{a:02x}"))
    })
}

pub fn flat(s: &str) -> String {
    swapped(s, "rotate", |args| {
        let (axis, angle) = args.split_once('(')?;
        let angle: f64 = angle.trim().parse().unwrap_or(0.0);
        let seen = (angle.to_radians().cos() * 1e4).round() / 1e4;
        match axis {
            "X" => Some(format!("scale(1 {seen})")),
            "Y" => Some(format!("scale({seen} 1)")),
            _ => None,
        }
    })
}

pub fn clock(s: &str) -> Option<f64> {
    let (n, unit) = match s.strip_suffix("ms") {
        Some(n) => (n, 1.0),
        None => (s.strip_suffix('s')?, 1000.0),
    };
    let ms = n.trim().parse::<f64>().ok()? * unit;
    ms.is_finite().then_some(ms)
}

fn call(s: &str) -> Option<(&str, Vec<&str>)> {
    let (name, args) = s.strip_suffix(')')?.split_once('(')?;
    let args = args.split(|c: char| c == ',' || c.is_whitespace());
    Some((name.trim(), args.filter(|a| !a.is_empty()).collect()))
}

pub fn transform(s: &str, area: Option<[f64; 2]>) -> Option<String> {
    if ["none", "initial", "unset"].contains(&s.trim()) {
        return Some(String::new());
    }
    let mut out = Vec::new();
    for part in s.split_inclusive(')').filter(|p| !p.trim().is_empty()) {
        let (name, args) = call(part.trim_matches([' ', ',', '\n', '\t', '\r']))?;
        let unit = |k: usize, a: &str| {
            let units = [
                ("deg", 1.0),
                ("grad", 0.9),
                ("rad", 180.0 / std::f64::consts::PI),
                ("turn", 360.0),
                ("px", 1.0),
            ];
            if let Some(share) = a.strip_suffix('%') {
                let whole = if name.starts_with("scale") {
                    1.0
                } else {
                    area?[k]
                };
                return Some(share.parse::<f64>().ok()? / 100.0 * whole);
            }
            let found = units
                .iter()
                .find_map(|(u, by)| Some((a.strip_suffix(u)?, by)));
            let (n, by) = found.unwrap_or((a, &1.0));
            Some(n.parse::<f64>().ok().filter(|n| n.is_finite())? * by)
        };
        let axis = usize::from(name.ends_with('Y'));
        let n = |k: usize, or: f64| {
            args.get(k)
                .map_or(Some(or), |a| unit(k.max(axis).min(1), a))
        };
        let first = n(0, 0.0)?;
        out.push(match name {
            "translate" | "translate3d" => format!("translate({first} {})", n(1, 0.0)?),
            "translateX" => format!("translate({first} 0)"),
            "translateY" => format!("translate(0 {first})"),
            "scale" | "scale3d" => format!("scale({first} {})", n(1, first)?),
            "scaleX" => format!("scale({first} 1)"),
            "scaleY" => format!("scale(1 {first})"),
            "translateZ" | "scaleZ" | "perspective" => continue,
            "rotateX" | "rotateY" => format!("{name}({first})"),
            "rotate3d" => match [n(0, 0.0)?, n(1, 0.0)?, n(2, 0.0)?] {
                [x, 0.0, 0.0] if x > 0.0 => format!("rotateX({})", n(3, 0.0)?),
                [0.0, y, 0.0] if y > 0.0 => format!("rotateY({})", n(3, 0.0)?),
                [0.0, 0.0, z] if z > 0.0 => format!("rotate({} 0 0)", n(3, 0.0)?),
                _ => return None,
            },
            "rotate" | "rotateZ" => format!("rotate({first} {} {})", n(1, 0.0)?, n(2, 0.0)?),
            "skewX" | "skewY" => format!("{name}({first})"),
            "matrix" if args.len() == 6 => {
                let all: Option<Vec<f64>> = (0..6).map(|k| n(k, 0.0)).collect();
                format!(
                    "matrix({})",
                    all?.iter().map(|n| format!("{n} ")).collect::<String>()
                )
            }
            _ => return None,
        });
    }
    Some(out.join(" "))
}

pub fn filled(shape: &str, longest: &str) -> String {
    let [mut own, all] = [shape, longest].map(|s| split(s, char::is_whitespace));
    let same = |(a, b): (&&str, &&str)| a.split('(').next() == b.split('(').next();
    if !own.iter().zip(&all).all(same) {
        return shape.to_owned();
    }
    let still = |part: &&str| match call(part) {
        Some(("scale", _)) => "scale(1 1)".to_owned(),
        Some(("rotate", a)) if a.len() == 3 => format!("rotate(0 {} {})", a[1], a[2]),
        Some(("translate", _)) => "translate(0 0)".to_owned(),
        Some((name, a)) if a.len() == 1 => format!("{name}(0)"),
        _ => "matrix(1 0 0 1 0 0 )".to_owned(),
    };
    let rest: Vec<String> = all.iter().skip(own.len()).map(still).collect();
    own.extend(rest.iter().map(String::as_str));
    own.join(" ")
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ease {
    Even,
    Curve([f64; 4]),
    Steps(f64, f64, f64),
    Points(Rc<[[f64; 2]]>),
}

impl Ease {
    pub const HOLD: Self = Self::Steps(1.0, 0.0, 1.0);

    pub fn new(s: &str) -> Option<Self> {
        Some(match s.trim() {
            "linear" => Self::Even,
            "ease" => Self::Curve([0.25, 0.1, 0.25, 1.0]),
            "ease-in" => Self::Curve([0.42, 0.0, 1.0, 1.0]),
            "ease-out" => Self::Curve([0.0, 0.0, 0.58, 1.0]),
            "ease-in-out" => Self::Curve([0.42, 0.0, 0.58, 1.0]),
            "step-start" => Self::Steps(1.0, 1.0, 1.0),
            "step-end" => Self::HOLD,
            s if s.starts_with("linear(") => Self::points(s)?,
            s => {
                let (name, args) = call(s)?;
                match (name, &args[..]) {
                    ("cubic-bezier", all) => Self::curve(all)?,
                    ("steps", [n, side @ ..]) => {
                        let n = f64::from(n.parse::<u16>().ok()?.max(1));
                        let (first, parts) = match side {
                            [] | ["end" | "jump-end"] => (0.0, n),
                            ["start" | "jump-start"] => (1.0, n),
                            ["jump-none"] if n > 1.0 => (0.0, n - 1.0),
                            ["jump-both"] => (1.0, n + 1.0),
                            _ => return None,
                        };
                        Self::Steps(n, first, parts)
                    }
                    _ => return None,
                }
            }
        })
    }

    fn points(s: &str) -> Option<Self> {
        let all = s.strip_prefix("linear(")?.strip_suffix(')')?.split(',');
        let mut known: Vec<(Option<f64>, f64)> = Vec::new();
        for one in all {
            let share = |w: &str| Some(w.strip_suffix('%')?.parse::<f64>().ok()? / 100.0);
            let words = one.split_whitespace();
            let (places, values): (Vec<_>, Vec<_>) = words.partition(|w| w.ends_with('%'));
            let [value] = values[..] else { return None };
            let value: f64 = value.parse().ok().filter(|v: &f64| v.is_finite())?;
            let places: Vec<f64> = places.into_iter().map(share).collect::<Option<_>>()?;
            if places.is_empty() {
                known.push((None, value));
            }
            known.extend(places.into_iter().map(|at| (Some(at), value)));
            (known.len() <= MAX_POINTS).then_some(())?;
        }
        (known.len() > 1).then_some(())?;
        known.first_mut()?.0.get_or_insert(0.0);
        known.last_mut()?.0.get_or_insert(1.0);
        let mut out: Vec<[f64; 2]> = Vec::with_capacity(known.len());
        for (i, (at, value)) in known.iter().enumerate() {
            let before = out.last().map_or(f64::MIN, |p| p[0]);
            let at = at.or_else(|| {
                let next = known[i..].iter().position(|p| p.0.is_some())?;
                let to = known[i + next].0?;
                Some(before + (to - before) / (next + 1) as f64)
            })?;
            out.push([at.max(before), *value]);
        }
        Some(Self::Points(out.into()))
    }

    pub fn curve(parts: &[&str]) -> Option<Self> {
        let all: Option<Vec<f64>> = parts.iter().map(|p| p.parse().ok()).collect();
        let all: [f64; 4] = all?.try_into().ok()?;
        let fits = (0.0..=1.0).contains(&all[0]) && (0.0..=1.0).contains(&all[2]);
        (fits && all.iter().all(|v| v.is_finite())).then_some(Self::Curve(all))
    }

    pub fn at(&self, p: f64) -> f64 {
        match *self {
            Self::Even => p,
            Self::Points(ref all) => {
                let next = all.partition_point(|a| a[0] <= p).clamp(1, all.len() - 1);
                let ([x1, y1], [x2, y2]) = (all[next - 1], all[next]);
                let along = if x2 > x1 { (p - x1) / (x2 - x1) } else { 1.0 };
                y1 + (y2 - y1) * along.clamp(0.0, 1.0)
            }
            Self::Steps(n, first, parts) => (((p * n).floor() + first) / parts).min(1.0),
            Self::Curve([x1, y1, x2, y2]) => {
                let on = |a: f64, b: f64, t: f64| {
                    let s = 1.0 - t;
                    3.0 * s * s * t * a + 3.0 * s * t * t * b + t * t * t
                };
                let (mut low, mut high) = (0.0, 1.0);
                for _ in 0..30 {
                    let mid = (low + high) / 2.0;
                    if on(x1, x2, mid) < p {
                        low = mid;
                    } else {
                        high = mid;
                    }
                }
                on(y1, y2, high)
            }
        }
    }
}
