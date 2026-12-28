use super::d2_film::{HORIZON, Key, MAX_WEIGHT, Track, read};
use super::d2_motion::Motion;
use super::d2_values::{Ease, Value, clock, transform};
use resvg::usvg::roxmltree::{Node, NodeId};
use std::collections::BTreeSet;

const LATEST: i64 = HORIZON as i64 * 1000;
const MAX_STARTS: usize = 2000;
const MAX_ROUND: usize = 64;

struct Begin {
    after: Option<(String, bool)>,
    offset: i64,
}

#[derive(PartialEq)]
enum Again {
    Always,
    Idle,
    Never,
}

pub struct Smil {
    pub track: Track,
    id: Option<String>,
    begins: Vec<Begin>,
    ends: Vec<i64>,
    most: f64,
    again: Again,
    starts: Vec<(i64, i64)>,
}

fn time(s: &str) -> Option<f64> {
    if s.contains(':') {
        let part = |all: Option<f64>, p: &str| Some(all? * 60.0 + p.parse::<f64>().ok()?);
        return Some(s.split(':').fold(Some(0.0), part)? * 1000.0);
    }
    for (unit, ms) in [("min", 60_000.0), ("h", 3_600_000.0)] {
        if let Some(n) = s.strip_suffix(unit) {
            return Some(n.parse::<f64>().ok()? * ms);
        }
    }
    clock(s).or_else(|| Some(s.parse::<f64>().ok()? * 1000.0))
}

fn begin(s: &str) -> Option<Begin> {
    let s: String = s.split_whitespace().collect();
    let sync = [".begin", ".end"].map(|k| s.split_once(k));
    let (after, offset) = match sync {
        [Some((id, rest)), _] => (Some((id.to_owned(), false)), rest),
        [_, Some((id, rest))] => (Some((id.to_owned(), true)), rest),
        _ => (None, &*s),
    };
    let ms = match offset.strip_prefix('+').unwrap_or(offset) {
        "" => 0.0,
        o => match o.strip_prefix('-') {
            Some(o) => -time(o)?,
            None => time(o)?,
        },
    };
    Some(Begin {
        after,
        offset: (ms * 1000.0) as i64,
    })
}

impl Smil {
    pub fn new(
        n: Node<'_, '_>,
        node: NodeId,
        path: Option<Option<Node<'_, '_>>>,
        base: &dyn Fn(&str) -> Option<String>,
    ) -> Option<Option<Self>> {
        let kind = n.tag_name().name();
        let own = |k: &str| n.attribute(k).map(str::trim);
        let plain = |c: u8| c.is_ascii_alphanumeric() || c == b'-';
        let (name, motion) = match kind {
            "animateMotion" => {
                let Some(motion) = Motion::new(n, path)? else {
                    return Some(None);
                };
                ("motion", Some(motion))
            }
            _ => (own("attributeName")?, None),
        };
        name.bytes().all(plain).then_some(())?;
        let mut ends = Vec::new();
        let said = own("end").unwrap_or_default().split(';');
        for end in said.filter(|e| !e.trim().is_empty()) {
            ends.push(match begin(end) {
                Some(Begin { after: Some(_), .. }) => return Some(None),
                Some(one) => one.offset,
                None => i64::MAX,
            });
        }
        let again = match own("restart") {
            Some("never") => Again::Never,
            Some("whenNotActive") => Again::Idle,
            _ => Again::Always,
        };
        let begins = own("begin").filter(|b| !b.is_empty()).unwrap_or("0");
        let begins = begins.split(';').filter(|b| !b.trim().is_empty());
        let begins: Vec<Begin> = begins.filter_map(begin).collect();
        let endless = |k: &str| own(k) == Some("indefinite");
        let span = own("dur").and_then(time).filter(|d| *d > 0.0);
        let span = span.unwrap_or(f64::INFINITY);
        let count = match (own("repeatCount"), own("repeatDur")) {
            _ if endless("repeatCount") || endless("repeatDur") => f64::INFINITY,
            (None, Some(_)) if span.is_infinite() => return Some(None),
            (Some(c), _) => c.parse().unwrap_or(1.0),
            (None, Some(d)) => time(d).map_or(1.0, |d| d / span),
            _ => 1.0,
        };
        let kind_of = own("type").unwrap_or("translate");
        let known = ["translate", "scale", "rotate", "skewX", "skewY"].contains(&kind_of);
        (known || kind != "animateTransform").then_some(())?;
        let text = |v: &str| match kind {
            "animateTransform" => transform(&format!("{kind_of}({v})"), None),
            _ => Some(v.to_owned()),
        };
        let one = |v: &str| Some(read(name, &text(v)?));
        let end = |k: &str| own(k).map_or(Some(None), |v| Some(Some(one(v)?)));
        let (from, to, by) = (end("from")?, end("to")?, end("by")?);
        let (mut sum, mut on) = (own("additive") == Some("sum"), false);
        let values: Vec<Value> = match (own("values"), from, to, by) {
            _ if let Some((_, stops)) = &motion => {
                sum |= path.is_none()
                    && ["path", "values", "from", "to"]
                        .iter()
                        .all(|k| own(k).is_none());
                match own("keyPoints") {
                    Some(all) => {
                        let all = all.split(';').map(str::trim).filter(|v| !v.is_empty());
                        all.map(Value::new).collect()
                    }
                    None if own("values").is_some()
                        && own("calcMode").is_some_and(|m| m != "paced") =>
                    {
                        stops.iter().map(|s| Value::new(&s.to_string())).collect()
                    }
                    None => vec![Value::new("0"), Value::new("1")],
                }
            }
            _ if kind == "set" => vec![one(own("to")?)?],
            (Some(all), ..) => {
                let all = all.split(';').map(str::trim).filter(|v| !v.is_empty());
                all.map(one).collect::<Option<_>>()?
            }
            (_, Some(from), Some(to), _) => vec![from, to],
            (_, None, Some(to), _) if kind == "animate" => {
                (sum, on) = (false, true);
                let Some(base) = base(name) else {
                    return Some(None);
                };
                vec![read(name, &base), to]
            }
            (_, Some(from), None, Some(by)) if kind == "animate" => {
                vec![from.clone(), from.plus(&by)]
            }
            (_, None, None, Some(by)) if kind == "animate" => {
                sum = true;
                vec![by.zero(), by]
            }
            (_, None, None, None) => return None,
            _ => return Some(None),
        };
        (!values.is_empty()).then_some(())?;
        let numbers = |k: &str| {
            let all = own(k)?.split(';').map(str::trim).filter(|v| !v.is_empty());
            Some(all.collect::<Vec<_>>())
        };
        let steps = values.windows(2).any(|w| !w[0].alike(&w[1]));
        let mode = match own("calcMode").unwrap_or("linear") {
            "discrete" => "discrete",
            _ if steps || kind == "set" => "discrete",
            mode => mode,
        };
        let parts = if mode == "discrete" {
            values.len()
        } else {
            values.len() - 1
        };
        let paced = (mode == "paced" && motion.is_none()).then(|| {
            let mut gone = vec![0.0];
            for w in values.windows(2) {
                gone.push(gone[gone.len() - 1] + w[0].apart(&w[1]));
            }
            gone
        });
        let paced = paced.filter(|gone| gone[gone.len() - 1] > 0.0);
        let times: Vec<f64> = match numbers("keyTimes") {
            _ if let Some(gone) = paced => {
                let all = gone[gone.len() - 1];
                gone.iter().map(|g| g / all).collect()
            }
            Some(t) => t.iter().map(|t| t.parse().ok()).collect::<Option<_>>()?,
            None => (0..values.len())
                .map(|i| i as f64 / parts.max(1) as f64)
                .collect(),
        };
        let rising = times.windows(2).all(|w| w[0] <= w[1]);
        (times.len() == values.len() && times[0] == 0.0 && rising).then_some(())?;
        let curves = match mode {
            "spline" => numbers("keySplines")?,
            _ => Vec::new(),
        };
        let ease = |i: usize| match mode {
            "discrete" => Some(Ease::HOLD),
            "spline" if i < parts => {
                let c = curves.get(i)?.split([' ', ',', '\n', '\t']);
                Ease::curve(&c.filter(|p| !p.is_empty()).collect::<Vec<_>>())
            }
            _ => Some(Ease::Even),
        };
        let keys = values.into_iter().zip(times).enumerate();
        let keys = keys.map(|(i, (value, at))| {
            let ease = ease(i)?;
            Some(Key { at, value, ease })
        });
        let mut keys: Vec<Key> = keys.collect::<Option<_>>()?;
        let (mut span, mut count) = (span, count);
        if own("accumulate") == Some("sum") && !on && kind != "set" && count > 1.0 {
            let last = keys[keys.len() - 1].value.clone();
            let turns = match count.is_finite() {
                true => Some(count.ceil() as usize),
                false => last.turns_to_close(),
            };
            let weight: usize = keys.iter().map(Key::weight).sum();
            let fits = |n: &usize| n.saturating_mul(weight) <= MAX_WEIGHT;
            let Some(turns) = turns.filter(|n| motion.is_none() && !steps && fits(n)) else {
                return Some(None);
            };
            let all = (0..turns).flat_map(|turn| {
                keys.iter().map({
                    let last = &last;
                    move |k| Key {
                        at: (turn as f64 + k.at) / turns as f64,
                        value: k.value.turned(turn, last),
                        ease: k.ease.clone(),
                    }
                })
            });
            keys = all.collect();
            (span, count) = (span * turns as f64, count / turns as f64);
        }
        let most = own("max").filter(|m| *m != "indefinite").and_then(time);
        Some(Some(Self {
            id: own("id").map(str::to_owned),
            begins,
            ends,
            most: most.filter(|m| *m > 0.0).unwrap_or(f64::INFINITY),
            again,
            starts: Vec::new(),
            track: Track {
                node,
                name: name.to_owned(),
                keys,
                css: false,
                sum,
                on,
                motion: motion.map(|m| m.0),
                span,
                count,
                back: [false; 2],
                fill: [false, own("fill") == Some("freeze")],
                starts: Vec::new(),
                speed: 1.0,
            },
        }))
    }

    pub fn waits_for(&self, ids: &BTreeSet<&str>) -> bool {
        let mut after = self.begins.iter().filter_map(|b| b.after.as_ref());
        after.any(|a| ids.contains(&*a.0))
    }

    fn long(&self, t: i64) -> Option<i64> {
        let running = |s: &(i64, i64)| s.0.saturating_add(s.1) > t;
        let again = match self.again {
            Again::Always => true,
            Again::Idle => !self.starts.last().is_some_and(running),
            Again::Never => self.starts.is_empty(),
        };
        let cut = match self.ends.iter().copied().filter(|e| *e > t).min() {
            Some(i64::MAX) => i64::MAX,
            Some(end) => end.saturating_sub(t),
            None if self.ends.is_empty() => i64::MAX,
            None => return None,
        };
        let own = (self.track.span * self.track.count).min(self.most) * 1000.0;
        again.then(|| cut.min(own as i64))
    }
}

pub fn resolve(all: &mut [Smil]) -> Option<Option<f64>> {
    let begins: usize = all.iter().map(|s| s.begins.len()).sum();
    (begins <= MAX_STARTS).then_some(())?;
    let first = all.iter().enumerate().flat_map(|(i, s)| {
        let plain = s.begins.iter().filter(|b| b.after.is_none());
        plain.map(move |b| (b.offset, i))
    });
    let mut next: BTreeSet<(i64, usize)> = first.collect();
    let (mut count, mut open) = (0, false);
    while let Some((t, i)) = next.pop_first() {
        if t > LATEST {
            open = true;
            break;
        }
        count += 1;
        (count <= MAX_STARTS).then_some(())?;
        let Some(long) = all[i].long(t) else { continue };
        all[i].starts.push((t, long));
        for (j, other) in all.iter().enumerate() {
            for b in &other.begins {
                let Some((id, end)) = &b.after else { continue };
                if Some(id) == all[i].id.as_ref() && (!end || long < i64::MAX) {
                    let from = if *end { t.saturating_add(long) } else { t };
                    next.insert((from.saturating_add(b.offset).max(t), j));
                }
            }
        }
    }
    for s in all.iter_mut() {
        s.starts.dedup();
        let ms = |t: i64| match t {
            i64::MAX => f64::INFINITY,
            t => t as f64 / 1000.0,
        };
        s.track.starts = s.starts.iter().map(|s| (ms(s.0), ms(s.1))).collect();
    }
    if !open {
        return Some(None);
    }
    let busy = &all.iter().max_by_key(|s| s.starts.len())?.starts;
    let last = busy.last()?.0;
    let round = busy
        .iter()
        .rev()
        .skip(1)
        .take(MAX_ROUND)
        .map(|s| last.saturating_sub(s.0));
    let again = |p: i64| {
        all.iter().all(|s| {
            let has = |t: i64| s.starts.binary_search_by_key(&t, |s| s.0).is_ok();
            let mut later = s.starts.iter().map(|s| s.0).filter(|t| *t >= p);
            later.all(|t| (t + p > LATEST || has(t + p)) && (t < 2 * p || has(t - p)))
        })
    };
    let mut fits = round.filter(|p| *p > 0 && *p <= LATEST / 2 && again(*p));
    Some(Some(fits.next()? as f64 / 1000.0))
}
