use calamine::{ExcelDateTime, ExcelDateTimeType};
use std::fmt::Write;

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Lit(char),
    Digit(char),
    Point,
    Exp(bool),
    Date(char, usize),
    Elapsed(char, usize),
    AmPm(bool),
    General,
}

#[derive(Debug, Default, Clone)]
struct Section {
    toks: Vec<Tok>,
    group: bool,
    percent: i32,
    thousands: i32,
}

#[derive(Debug, Default, Clone)]
pub struct Format(Vec<Section>);

const LAST_DAY: f64 = 2_958_466.0;

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

fn sections(code: &str) -> Option<Vec<Section>> {
    let mut out = vec![Section::default()];
    let mut it = code.chars().peekable();
    while let Some(c) = it.next() {
        let s = out.last_mut()?;
        let low = c.to_ascii_lowercase();
        match low {
            ';' => out.push(Section::default()),
            '"' => s
                .toks
                .extend(it.by_ref().take_while(|c| *c != '"').map(Tok::Lit)),
            '\\' => s.toks.extend(it.next().map(Tok::Lit)),
            '_' => {
                it.next();
                s.toks.push(Tok::Lit(' '));
            }
            '*' => {
                it.next();
            }
            '[' => {
                let inner: String = it.by_ref().take_while(|c| *c != ']').collect();
                if let Some(sym) = inner.strip_prefix('$') {
                    let sym = sym.split('-').next().unwrap_or_default();
                    s.toks.extend(sym.chars().map(Tok::Lit));
                } else if inner.starts_with(['<', '>', '=']) {
                    return None;
                } else if let Some(u @ ('h' | 'm' | 's')) =
                    inner.chars().next().map(|c| c.to_ascii_lowercase())
                    && inner.chars().all(|c| c.eq_ignore_ascii_case(&u))
                {
                    s.toks.push(Tok::Elapsed(u, inner.len()));
                }
            }
            '0' | '#' | '?' => s.toks.push(Tok::Digit(c)),
            '.' => s.toks.push(Tok::Point),
            ',' => {
                if matches!(it.peek(), Some('0' | '#' | '?')) {
                    s.group = true;
                } else if matches!(s.toks.last(), Some(Tok::Digit(_) | Tok::Point))
                    || s.thousands > 0
                {
                    s.thousands += 1;
                } else {
                    s.toks.push(Tok::Lit(','));
                }
            }
            '%' => {
                s.percent += 1;
                s.toks.push(Tok::Lit('%'));
            }
            'e' if matches!(it.peek(), Some('+' | '-')) => {
                s.toks.push(Tok::Exp(it.next() == Some('+')));
            }
            '@' => s.toks.push(Tok::General),
            'g' if s.toks.is_empty() => {
                let word: String = it.by_ref().take(6).collect();
                if !word.eq_ignore_ascii_case("eneral") {
                    return None;
                }
                s.toks.push(Tok::General);
            }
            'a' => {
                let rest: String = it.clone().take(4).collect();
                let long = rest.eq_ignore_ascii_case("m/pm");
                if !long && !rest.to_ascii_lowercase().starts_with("/p") {
                    return None;
                }
                it.nth(if long { 3 } else { 1 });
                s.toks.push(Tok::AmPm(long));
            }
            'y' | 'm' | 'd' | 'h' | 's' => {
                let mut n = 1;
                while it.next_if(|x| x.eq_ignore_ascii_case(&c)).is_some() {
                    n += 1;
                }
                s.toks.push(Tok::Date(low, n));
            }
            '/' if s.toks.iter().any(|t| matches!(t, Tok::Digit(_))) => return None,
            _ => s.toks.push(Tok::Lit(c)),
        }
    }
    Some(out)
}

fn name_minutes(toks: &mut [Tok]) {
    let at: Vec<usize> = (0..toks.len())
        .filter(|i| matches!(toks[*i], Tok::Date(..) | Tok::Elapsed(..)))
        .collect();
    let unit = |t: &Tok| match t {
        Tok::Date(c, _) | Tok::Elapsed(c, _) => *c,
        _ => ' ',
    };
    for (k, &i) in at.iter().enumerate() {
        if let Tok::Date('m', n @ 1..=2) = toks[i] {
            let after = k > 0 && unit(&toks[at[k - 1]]) == 'h';
            let before = at.get(k + 1).is_some_and(|j| unit(&toks[*j]) == 's');
            if after || before {
                toks[i] = Tok::Date('i', n);
            }
        }
    }
}

pub fn general(v: f64) -> String {
    let a = v.abs();
    if a != 0.0 && !(1e-9..1e11).contains(&a) {
        let s = format!("{v:.5e}");
        let Some((m, e)) = s.split_once('e') else {
            return s;
        };
        let m = m.trim_end_matches('0').trim_end_matches('.');
        let (sign, e) = e.strip_prefix('-').map_or(('+', e), |e| ('-', e));
        return format!("{m}E{sign}{e:0>2}");
    }
    let whole = if a < 1.0 { 1 } else { a.log10() as usize + 1 };
    let s = format!("{v:.*}", 10usize.saturating_sub(whole));
    if s.contains('.') {
        let s = s.trim_end_matches('0').trim_end_matches('.');
        if s == "-0" { "0" } else { s }.to_string()
    } else {
        s
    }
}

impl Format {
    pub fn parse(code: &str) -> Format {
        let code = match code {
            "mm-dd-yy" => "yyyy-mm-dd",
            "m/d/yy h:mm" => "yyyy-mm-dd hh:mm",
            c if c.len() > 255 => "",
            c => c,
        };
        let mut s = sections(code).unwrap_or_default();
        for s in &mut s {
            name_minutes(&mut s.toks);
        }
        Format(s)
    }

    pub fn show(&self, v: f64, is_1904: bool) -> String {
        let (s, own_sign) = match self.0.as_slice() {
            [_, neg, ..] if v < 0.0 => (neg, true),
            [_, _, zero, ..] if v == 0.0 => (zero, true),
            [first, ..] => (first, false),
            [] => return general(v),
        };
        let dated = s
            .toks
            .iter()
            .any(|t| matches!(t, Tok::Date(..) | Tok::Elapsed(..)));
        let plain = |t: &Tok| matches!(t, Tok::General);
        if self.0.len() == 1 && s.toks.is_empty() || !v.is_finite() {
            return general(v);
        }
        if s.toks.iter().any(plain) {
            let shown = general(if own_sign { v.abs() } else { v });
            return fill(&s.toks, &shown);
        }
        if dated {
            return if !(0.0..LAST_DAY).contains(&v) {
                general(v)
            } else {
                date(&s.toks, v, is_1904)
            };
        }
        let mut x = v.abs() * 100f64.powi(s.percent) / 1000f64.powi(s.thousands);
        if x.fract() != 0.0 {
            x += x * 4.0 * f64::EPSILON;
        }
        let (text, zero) = digits(s, x);
        let sign = if v < 0.0 && !own_sign && !zero {
            "-"
        } else {
            ""
        };
        format!("{sign}{text}").trim().to_string()
    }
}

fn fill(toks: &[Tok], shown: &str) -> String {
    let mut out = String::new();
    for t in toks {
        match t {
            Tok::Lit(c) => out.push(*c),
            Tok::General => out.push_str(shown),
            _ => {}
        }
    }
    out
}

fn digits(s: &Section, v: f64) -> (String, bool) {
    let toks = &s.toks;
    let is_digit = |t: &&Tok| matches!(t, Tok::Digit(_));
    let exp = toks.iter().position(|t| matches!(t, Tok::Exp(_)));
    let mantissa = &toks[..exp.unwrap_or(toks.len())];
    let point = mantissa.iter().position(|t| *t == Tok::Point);
    let (int, frac) = mantissa.split_at(point.unwrap_or(mantissa.len()));
    let dec = frac.iter().filter(is_digit).count().min(30);
    let (num, power) = if exp.is_some() {
        let step = int.iter().filter(is_digit).count().max(1);
        let s = format!("{v:e}");
        let power = s.split_once('e').and_then(|(_, e)| e.parse::<i32>().ok());
        let grid = step as i32;
        let power = power.unwrap_or(0).div_euclid(grid) * grid;
        let at = |power: i32| format!("{:.dec$}", v / 10f64.powi(power));
        let m = at(power);
        if m.find('.').unwrap_or(m.len()) > step {
            (at(power + grid), power + grid)
        } else {
            (m, power)
        }
    } else {
        (format!("{v:.dec$}"), 0)
    };
    let zero = !num.bytes().any(|b| matches!(b, b'1'..=b'9'));
    let (whole, part) = num.split_once('.').unwrap_or((&num, ""));
    let whole = if whole == "0" { "" } else { whole };
    let mut back = String::new();
    let mut left = whole.chars().rev().peekable();
    let mut places = int.iter().filter(is_digit).count();
    let mut n = 0;
    let mut put = |back: &mut String, c: char| {
        if s.group && n > 0 && n % 3 == 0 {
            back.push(',');
        }
        n += 1;
        back.push(c);
    };
    for t in int.iter().rev() {
        match t {
            Tok::Digit(d) => {
                places -= 1;
                match left.next() {
                    Some(c) => put(&mut back, c),
                    None if *d == '0' => put(&mut back, '0'),
                    None => {}
                }
                if places == 0 {
                    for c in left.by_ref() {
                        put(&mut back, c);
                    }
                }
            }
            Tok::Lit(c) => back.push(*c),
            _ => {}
        }
    }
    let mut out: String = back.chars().rev().collect();
    let places = frac.iter().filter(is_digit);
    let fixed = places
        .collect::<Vec<_>>()
        .iter()
        .rposition(|t| **t == Tok::Digit('0'));
    let fixed = fixed.map_or(0, |i| i + 1);
    let shown = part.trim_end_matches('0').len().max(fixed.min(part.len()));
    let mut part = part[..shown].chars();
    for t in frac {
        match t {
            Tok::Point => out.push('.'),
            Tok::Digit(_) => out.extend(part.next()),
            Tok::Lit(c) => out.push(*c),
            _ => {}
        }
    }
    if let Some(at) = exp {
        let plus = toks[at] == Tok::Exp(true);
        let width = toks[at..].iter().filter(is_digit).count();
        let sign = if power < 0 {
            "-"
        } else if plus {
            "+"
        } else {
            ""
        };
        let _ = write!(out, "E{sign}{:0width$}", power.abs());
        out.extend(toks[at..].iter().filter_map(|t| match t {
            Tok::Lit(c) => Some(*c),
            _ => None,
        }));
    }
    (out, zero)
}

fn date(toks: &[Tok], v: f64, is_1904: bool) -> String {
    let t = ExcelDateTime::new(v, ExcelDateTimeType::DateTime, is_1904);
    let (y, mo, d, h, mi, s, ms) = t.to_ymd_hms_milli();
    let half = toks.iter().any(|t| matches!(t, Tok::AmPm(_)));
    let serial = v.floor() as i64 + if is_1904 { 1462 } else { 0 };
    let weekday = DAYS[(serial + 6).rem_euclid(7) as usize];
    let month = MONTHS[usize::from(mo.clamp(1, 12)) - 1];
    let secs = (v * 86_400.0).round() as i64;
    let mut out = String::new();
    let mut frac = format!("{ms:03}").into_bytes().into_iter();
    for t in toks {
        let _ = match *t {
            Tok::Lit(c) => write!(out, "{c}"),
            Tok::Point => write!(out, "."),
            Tok::Digit(_) => write!(out, "{}", char::from(frac.next().unwrap_or(b'0'))),
            Tok::Date('y', n) if n < 3 => write!(out, "{:02}", y % 100),
            Tok::Date('y', _) => write!(out, "{y:04}"),
            Tok::Date('m', 3) => write!(out, "{}", &month[..3]),
            Tok::Date('m', 5) => write!(out, "{}", &month[..1]),
            Tok::Date('m', n) if n > 3 => write!(out, "{month}"),
            Tok::Date('m', n) => write!(out, "{mo:0n$}"),
            Tok::Date('d', 3) => write!(out, "{}", &weekday[..3]),
            Tok::Date('d', n) if n > 3 => write!(out, "{weekday}"),
            Tok::Date('d', n) => write!(out, "{d:0n$}"),
            Tok::Date('h', n) => {
                let n = n.min(2);
                let h = if half { (h + 11) % 12 + 1 } else { h };
                write!(out, "{h:0n$}")
            }
            Tok::Date('i', n) => write!(out, "{mi:0n$}"),
            Tok::Date(_, n) => write!(out, "{s:00$}", n.min(2)),
            Tok::Elapsed(u, n) => {
                let n = n.min(20);
                let x = secs
                    / [("h", 3600), ("m", 60)]
                        .iter()
                        .find(|x| x.0.starts_with(u))
                        .map_or(1, |x| x.1);
                write!(out, "{x:0n$}")
            }
            Tok::AmPm(true) => write!(out, "{}", if h < 12 { "AM" } else { "PM" }),
            Tok::AmPm(false) => write!(out, "{}", if h < 12 { "A" } else { "P" }),
            Tok::Exp(_) | Tok::General => Ok(()),
        };
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_look_like_in_the_spreadsheet() {
        for (code, v, want) in [
            ("General", 42.0, "42"),
            ("General", 0.1 + 0.2, "0.3"),
            ("General", 1.0 / 3.0, "0.333333333"),
            ("General", -1234.5, "-1234.5"),
            ("General", 123_456_789_012.0, "1.23457E+11"),
            ("General", 0.0, "0"),
            ("", 7.25, "7.25"),
            ("0", 2.5, "3"),
            ("0.00", 1.005, "1.01"),
            ("0.00", -3.14559, "-3.15"),
            ("0.00", -0.001, "0.00"),
            ("#,##0", 1_234_567.0, "1,234,567"),
            ("#,##0.00", 0.5, "0.50"),
            ("#.##", 0.5, ".5"),
            ("0.0##", 2.0, "2.0"),
            ("0.0##", 2.345, "2.345"),
            ("0%", 0.256, "26%"),
            ("0.0%", 0.256, "25.6%"),
            ("0.00E+00", 12345.0, "1.23E+04"),
            ("0.00E+00", 0.00012, "1.20E-04"),
            ("#,##0 ;(#,##0)", -1500.0, "(1,500)"),
            (
                "_($* #,##0.00_);_($* (#,##0.00);_($* \"-\"??_);_(@_)",
                0.0,
                "$-",
            ),
            ("#,##0.00 [$€-407]", 1234.5, "1,234.50 €"),
            ("[Red]0.0", 3.0, "3.0"),
            ("0.0,,\"M\"", 12_300_000.0, "12.3M"),
            ("000-00-0000", 123_456_789.0, "123-45-6789"),
            ("0.00\" kg\"", 3.0, "3.00 kg"),
            ("# ?/?", 0.5, "0.5"),
            ("[>100]0;0.0", 5.25, "5.25"),
            ("General\" pcs\"", 5.0, "5 pcs"),
            ("@", 42.0, "42"),
            ("@", -1.5, "-1.5"),
            ("\"@\"0", 3.0, "@3"),
            ("0", -2.0, "-2"),
            ("#,##0", 0.0, "0"),
            ("0.00%", 0.12345, "12.35%"),
            ("# ?/?", 3.0, "3"),
            ("# ??/??", 1.25, "1.25"),
            ("#,##0 ;[Red](#,##0)", -1500.0, "(1,500)"),
            ("#,##0.00;(#,##0.00)", -0.5, "(0.50)"),
            ("#,##0.00;[Red](#,##0.00)", 1500.0, "1,500.00"),
            (
                "_(* #,##0_);_(* (#,##0);_(* \"-\"_);_(@_)",
                -1234.0,
                "(1,234)",
            ),
            (
                "_(* #,##0.00_);_(* (#,##0.00);_(* \"-\"??_);_(@_)",
                1234.5,
                "1,234.50",
            ),
            (
                "_(* #,##0.00_);_(* (#,##0.00);_(* \"-\"??_);_(@_)",
                0.0,
                "-",
            ),
            (
                "_($* #,##0.00_);_($* (#,##0.00);_($* \"-\"??_);_(@_)",
                1234.5,
                "$1,234.50",
            ),
            (
                "_-* #,##0.00\\ \"€\"_-;\\-* #,##0.00\\ \"€\"_-;_-* \"-\"??\\ \"€\"_-;_-@_-",
                -1234.5,
                "-1,234.50 €",
            ),
            ("##0.0E+0", 12345.0, "12.3E+3"),
            ("0.0E+0", 9.99, "1.0E+1"),
            ("[$€-407] #,##0.00", 5.0, "€ 5.00"),
            ("[Red][<0]0;0", 5.0, "5"),
            ("0;-0;;@", 0.0, ""),
        ] {
            assert_eq!(Format::parse(code).show(v, false), want, "{code} {v}");
        }
    }

    #[test]
    fn dates_and_times_follow_their_format() {
        let v = 45_943.541;
        for (code, v, want) in [
            ("yyyy-mm-dd", v, "2025-10-13"),
            ("mm-dd-yy", v, "2025-10-13"),
            ("dd.mm.yyyy hh:mm", v, "13.10.2025 12:59"),
            ("d-mmm-yy", v, "13-Oct-25"),
            ("dddd, d. mmmm yyyy", v, "Monday, 13. October 2025"),
            ("[$-409]h:mm:ss AM/PM", v, "12:59:02 PM"),
            ("h:mm AM/PM", 0.01, "12:14 AM"),
            ("mm:ss.0", v, "59:02.4"),
            ("[h]:mm:ss", 1.5, "36:00:00"),
            ("[h]:mm", 1.5, "36:00"),
            ("[mm]:ss", 0.5, "720:00"),
            ("mm:ss", v, "59:02"),
            ("mmss.0", v, "5902.4"),
            ("d-mmm", v, "13-Oct"),
            ("mmm-yy", v, "Oct-25"),
            ("h:mm", v, "12:59"),
            ("h:mm:ss", v, "12:59:02"),
            ("m/d/yy h:mm", v, "2025-10-13 12:59"),
            ("yyyy-mm-dd", -1.0, "-1"),
        ] {
            assert_eq!(Format::parse(code).show(v, false), want, "{code}");
        }
        assert_eq!(Format::parse("yyyy-mm-dd").show(0.0, true), "1904-01-01");
    }

    #[test]
    fn strange_formats_never_panic() {
        for code in [
            "[",
            "\"",
            "\\",
            "_",
            "*",
            ";;;;",
            "E+",
            "a",
            "g",
            ".",
            "0.0.0",
            "%%%",
            "yyyyyyyyyyyy",
            "é;ü",
            ",,,",
            "[h",
            "0E+0E+0",
            "s.000000",
        ] {
            for v in [0.0, -1.5, 1e300, f64::NAN, f64::INFINITY, 1e-300, 3e6] {
                let _ = Format::parse(code).show(v, false);
            }
        }
    }
}
