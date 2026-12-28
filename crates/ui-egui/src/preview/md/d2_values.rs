use egui::lerp;
use std::fmt::{Display, Formatter, Result as Written};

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
    if s.trim() == "none" {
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
                return Some(share.parse::<f64>().ok()? / 100.0 * area?[k]);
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ease {
    Even,
    Curve([f64; 4]),
    Steps(f64, bool),
}

impl Ease {
    pub const HOLD: Self = Self::Steps(1.0, false);

    pub fn new(s: &str) -> Option<Self> {
        Some(match s.trim() {
            "linear" => Self::Even,
            "ease" => Self::Curve([0.25, 0.1, 0.25, 1.0]),
            "ease-in" => Self::Curve([0.42, 0.0, 1.0, 1.0]),
            "ease-out" => Self::Curve([0.0, 0.0, 0.58, 1.0]),
            "ease-in-out" => Self::Curve([0.42, 0.0, 0.58, 1.0]),
            "step-start" => Self::Steps(1.0, true),
            "step-end" => Self::HOLD,
            s => {
                let (name, args) = call(s)?;
                match (name, &args[..]) {
                    ("cubic-bezier", all) => Self::curve(all)?,
                    ("steps", [n, side @ ..]) => {
                        let start = match side {
                            [] | ["end" | "jump-end"] => false,
                            ["start" | "jump-start"] => true,
                            _ => return None,
                        };
                        Self::Steps(f64::from(n.parse::<u16>().ok()?.max(1)), start)
                    }
                    _ => return None,
                }
            }
        })
    }

    pub fn curve(parts: &[&str]) -> Option<Self> {
        let all: Option<Vec<f64>> = parts.iter().map(|p| p.parse().ok()).collect();
        let all: [f64; 4] = all?.try_into().ok()?;
        let fits = (0.0..=1.0).contains(&all[0]) && (0.0..=1.0).contains(&all[2]);
        (fits && all.iter().all(|v| v.is_finite())).then_some(Self::Curve(all))
    }

    pub fn at(self, p: f64) -> f64 {
        match self {
            Self::Even => p,
            Self::Steps(n, start) => (((p * n).floor() + f64::from(u8::from(start))) / n).min(1.0),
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
