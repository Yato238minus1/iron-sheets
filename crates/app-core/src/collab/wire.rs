use super::{CollabError, MAX_UPDATE_BYTES, decode_update};
use crate::i18n::tr;
use std::fmt::Write as _;
use yrs::StickyIndex;
use yrs::updates::decoder::Decode;
use yrs::updates::encoder::Encode;

pub const VERSION: u8 = 3;
pub const MAX_FRAME: usize = MAX_UPDATE_BYTES + 64;
const TICKET_PREFIX: &str = "iron-sheets-share-2-";
const OLD_TICKET_PREFIX: &str = "iron-sheets-share-1-";

const HELLO: u8 = 1;
const SV: u8 = 2;
const UPDATE: u8 = 3;
const REFUSED: u8 = 4;
const PRESENCE: u8 = 5;
const LEFT: u8 = 6;
const FILES: u8 = 7;
pub const MAX_PRESENCE: usize = 1024;
pub const MAX_NAME: usize = 40;
pub const MAX_FILES: usize = 2000;
pub const MAX_REL: usize = 1024;
const NO_ITEM: u32 = u32::MAX;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Presence {
    pub id: u64,
    pub name: String,
    pub color: [u8; 3],
    pub item: Option<u32>,
    pub sel: Option<(StickyIndex, StickyIndex)>,
}

pub fn clean_name(name: &str) -> String {
    let hidden = |c: char| matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}');
    let n: String = name
        .chars()
        .filter(|&c| !c.is_control() && !hidden(c))
        .take(MAX_NAME)
        .collect();
    let n = n.trim();
    if n.is_empty() {
        "Guest".into()
    } else {
        n.into()
    }
}

const PALETTE: [[u8; 3]; 8] = [
    [230, 80, 70],
    [40, 150, 230],
    [60, 175, 90],
    [235, 150, 30],
    [160, 90, 220],
    [20, 170, 170],
    [220, 80, 160],
    [130, 130, 40],
];

pub fn color_of(id: u64) -> [u8; 3] {
    PALETTE[(id.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 61) as usize]
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frame {
    Hello {
        version: u8,
        note: [u8; 16],
        token: [u8; 16],
    },
    Sv(u32, Vec<u8>),
    Update(u32, Vec<u8>),
    Files(Vec<(u32, String)>),
    Refused(String),
    Presence(Presence),
    Left(u64),
}

#[derive(Debug)]
pub enum Incoming {
    Hello {
        version: u8,
        note: [u8; 16],
        token: [u8; 16],
    },
    Sv(u32, Vec<u8>),
    Update(u32, yrs::Update),
    Files(Vec<(u32, String)>),
    Refused(String),
    Presence(Presence),
    Left(u64),
}

fn with_item(item: u32, b: &[u8]) -> std::borrow::Cow<'static, [u8]> {
    [&item.to_le_bytes()[..], b].concat().into()
}

impl Frame {
    pub fn encode(&self) -> Vec<u8> {
        let (kind, payload): (u8, std::borrow::Cow<[u8]>) = match self {
            Frame::Hello {
                version,
                note,
                token,
            } => (HELLO, [&[*version][..], note, token].concat().into()),
            Frame::Sv(i, b) => (SV, with_item(*i, b)),
            Frame::Update(i, b) => (UPDATE, with_item(*i, b)),
            Frame::Files(f) => (FILES, encode_files(f).into()),
            Frame::Refused(r) => (REFUSED, r.as_bytes().into()),
            Frame::Presence(p) => (PRESENCE, encode_presence(p).into()),
            Frame::Left(id) => (LEFT, id.to_le_bytes().to_vec().into()),
        };
        let mut out = Vec::with_capacity(5 + payload.len());
        out.extend_from_slice(&(payload.len() as u32 + 1).to_le_bytes());
        out.push(kind);
        out.extend_from_slice(&payload);
        out
    }
}

pub fn frame_len(head: [u8; 4]) -> Result<usize, String> {
    let n = u32::from_le_bytes(head) as usize;
    if n == 0 || n > MAX_FRAME {
        return Err(format!("bad frame length {n}"));
    }
    Ok(n)
}

fn split_item(p: &[u8]) -> Result<(u32, &[u8]), String> {
    let (i, rest) = p
        .split_first_chunk::<4>()
        .ok_or_else(|| format!("no file id ({} bytes)", p.len()))?;
    Ok((u32::from_le_bytes(*i), rest))
}

pub fn decode(body: &[u8]) -> Result<Incoming, String> {
    let (&kind, p) = body.split_first().ok_or("empty frame")?;
    Ok(match kind {
        HELLO if p.len() == 33 => {
            let mut note = [0; 16];
            let mut token = [0; 16];
            note.copy_from_slice(&p[1..17]);
            token.copy_from_slice(&p[17..33]);
            Incoming::Hello {
                version: p[0],
                note,
                token,
            }
        }
        HELLO => return Err(format!("bad hello ({} bytes)", p.len())),
        SV => {
            let (i, b) = split_item(p)?;
            Incoming::Sv(i, b.to_vec())
        }
        UPDATE => {
            let (i, b) = split_item(p)?;
            Incoming::Update(i, decode_update(b).map_err(|e: CollabError| e.to_string())?)
        }
        FILES => Incoming::Files(decode_files(p)?),
        REFUSED => Incoming::Refused(
            String::from_utf8_lossy(p)
                .chars()
                .filter(|c| !c.is_control())
                .take(200)
                .collect(),
        ),
        PRESENCE => Incoming::Presence(decode_presence(p)?),
        LEFT => Incoming::Left(u64::from_le_bytes(
            p.try_into()
                .map_err(|_| format!("bad left ({} bytes)", p.len()))?,
        )),
        k => return Err(format!("unknown frame kind {k}")),
    })
}

fn encode_files(f: &[(u32, String)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (id, rel) in f.iter().filter(|(_, r)| r.len() <= MAX_REL).take(MAX_FILES) {
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&(rel.len() as u16).to_le_bytes());
        out.extend_from_slice(rel.as_bytes());
    }
    out
}

fn decode_files(mut p: &[u8]) -> Result<Vec<(u32, String)>, String> {
    let bad = || "bad file list".to_string();
    let mut out = Vec::new();
    while !p.is_empty() {
        if out.len() >= MAX_FILES {
            return Err(bad());
        }
        let (id, rest) = p.split_first_chunk::<4>().ok_or_else(bad)?;
        let (n, rest) = rest.split_first_chunk::<2>().ok_or_else(bad)?;
        let n = u16::from_le_bytes(*n) as usize;
        let rel = rest.get(..n).filter(|_| n <= MAX_REL).ok_or_else(bad)?;
        let rel = std::str::from_utf8(rel).map_err(|_| bad())?;
        out.push((u32::from_le_bytes(*id), rel.to_string()));
        p = &rest[n..];
    }
    Ok(out)
}

fn encode_presence(p: &Presence) -> Vec<u8> {
    let name = clean_name(&p.name);
    let mut out = Vec::with_capacity(64);
    out.extend_from_slice(&p.id.to_le_bytes());
    out.extend_from_slice(&p.color);
    out.extend_from_slice(&p.item.unwrap_or(NO_ITEM).to_le_bytes());
    out.push(name.len() as u8);
    out.extend_from_slice(name.as_bytes());
    if let Some((a, h)) = &p.sel {
        let (a, h) = (a.encode_v1(), h.encode_v1());
        if a.len() <= 255 && h.len() <= 255 {
            for b in [a, h] {
                out.push(b.len() as u8);
                out.extend_from_slice(&b);
            }
        }
    }
    out
}

fn decode_presence(p: &[u8]) -> Result<Presence, String> {
    if p.len() > MAX_PRESENCE {
        return Err(format!("presence of {} bytes", p.len()));
    }
    let bad = || "bad presence".to_string();
    let (id, p) = p.split_first_chunk::<8>().ok_or_else(bad)?;
    let (color, p) = p.split_first_chunk::<3>().ok_or_else(bad)?;
    let (item, p) = p.split_first_chunk::<4>().ok_or_else(bad)?;
    let (&n, rest) = p.split_first().ok_or_else(bad)?;
    let name = clean_name(&String::from_utf8_lossy(
        rest.get(..n as usize).ok_or_else(bad)?,
    ));
    let mut rest = &rest[n as usize..];
    let sel = if rest.is_empty() {
        None
    } else {
        Some((take_pos(&mut rest)?, take_pos(&mut rest)?))
    };
    if !rest.is_empty() {
        return Err(bad());
    }
    let item = Some(u32::from_le_bytes(*item)).filter(|&i| i != NO_ITEM);
    Ok(Presence {
        id: u64::from_le_bytes(*id),
        name,
        color: *color,
        item,
        sel: sel.filter(|_| item.is_some()),
    })
}

fn take_pos(rest: &mut &[u8]) -> Result<StickyIndex, String> {
    let bad = || "bad presence".to_string();
    let (&n, r) = rest.split_first().ok_or_else(bad)?;
    let b = r.get(..n as usize).ok_or_else(bad)?;
    *rest = &r[n as usize..];
    std::panic::catch_unwind(|| StickyIndex::decode_v1(b))
        .map_err(|_| bad())?
        .map_err(|_| bad())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ticket {
    pub note: [u8; 16],
    pub token: [u8; 16],
    pub folder: bool,
    pub name: String,
    pub addr: Vec<u8>,
}

impl Ticket {
    pub fn encode(&self) -> String {
        let name = &self.name.as_bytes()[..self.name.len().min(255)];
        let mut b = Vec::with_capacity(35 + name.len() + self.addr.len());
        b.extend_from_slice(&self.note);
        b.extend_from_slice(&self.token);
        b.push(u8::from(self.folder));
        b.push(name.len() as u8);
        b.extend_from_slice(name);
        b.extend_from_slice(&self.addr);
        let mut s = String::from(TICKET_PREFIX);
        for x in b {
            let _ = write!(s, "{x:02x}");
        }
        s
    }

    pub fn parse(s: &str) -> Result<Ticket, String> {
        let s = s.trim();
        if s.starts_with(OLD_TICKET_PREFIX) {
            return Err(tr("the ticket is from an older version of iron sheets").into());
        }
        let hex = s
            .strip_prefix(TICKET_PREFIX)
            .ok_or(tr("not an iron sheets share ticket"))?;
        if hex.len() % 2 != 0 || hex.len() > 8192 {
            return Err(tr("the ticket is cut or damaged").into());
        }
        let b: Vec<u8> = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(hex.get(i..i + 2).unwrap_or("zz"), 16))
            .collect::<Result<_, _>>()
            .map_err(|_| tr("the ticket is damaged"))?;
        let flags = *b.get(32).ok_or(tr("the ticket is cut"))?;
        let n = *b.get(33).ok_or(tr("the ticket is cut"))? as usize;
        if b.len() < 34 + n + 1 || flags > 1 {
            return Err(tr("the ticket is cut").into());
        }
        let mut note = [0; 16];
        let mut token = [0; 16];
        note.copy_from_slice(&b[..16]);
        token.copy_from_slice(&b[16..32]);
        let name = String::from_utf8_lossy(&b[34..34 + n]).into_owned();
        Ok(Ticket {
            note,
            token,
            folder: flags == 1,
            name,
            addr: b[34 + n..].to_vec(),
        })
    }
}

pub fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut b = [0; N];
    getrandom::fill(&mut b).map_err(|e| format!("no random numbers: {e}"))?;
    Ok(b)
}

const TEXT_EXT: &[&str] = &[
    "adoc",
    "asciidoc",
    "bib",
    "cfg",
    "conf",
    "csv",
    "excalidraw",
    "ini",
    "json",
    "log",
    "markdown",
    "md",
    "mdown",
    "org",
    "rst",
    "tex",
    "text",
    "toml",
    "tsv",
    "txt",
    "typ",
    "yaml",
    "yml",
];
pub const MAX_DEPTH: usize = 16;

fn strip_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .filter(|c| !c.is_control() && !r#"/\:*?"<>|"#.contains(*c))
        .collect();
    clean.trim().trim_end_matches('.').trim().to_string()
}

fn split_ext(name: &str) -> (&str, Option<&str>) {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, Some(ext)),
        _ => (name, None),
    }
}

fn safe_stem(stem: &str) -> bool {
    !stem.is_empty()
        && !is_device_name(stem)
        && !stem.starts_with('.')
        && stem.chars().count() <= 100
}

pub fn inert_name(name: &str) -> std::borrow::Cow<'_, str> {
    match split_ext(name).1 {
        Some(e) if !TEXT_EXT.contains(&e.to_ascii_lowercase().as_str()) => {
            format!("{name}.txt").into()
        }
        _ => name.into(),
    }
}

fn create_unique(
    dir: &std::path::Path,
    name: &str,
    fallback: &str,
    make: impl Fn(&std::path::Path) -> std::io::Result<()>,
) -> std::io::Result<std::path::PathBuf> {
    let clean = strip_name(name);
    let file = !fallback.is_empty();
    let full = if !safe_stem(split_ext(&clean).0) {
        if file {
            format!("Shared note.{fallback}")
        } else {
            "Shared folder".into()
        }
    } else if file {
        inert_name(&clean).into_owned()
    } else {
        clean
    };
    let (stem, ext) = if file {
        split_ext(&full)
    } else {
        (full.as_str(), None)
    };
    for i in 1..1000 {
        let base = if i == 1 {
            stem.to_string()
        } else {
            format!("{stem} {i}")
        };
        let p = dir.join(match ext {
            Some(e) => format!("{base}.{e}"),
            None => base,
        });
        match make(&p) {
            Ok(()) => return Ok(p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "no free file name",
    ))
}

fn create_new_file(p: &std::path::Path) -> std::io::Result<()> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(p)
        .map(drop)
}

pub fn create_guest_file(dir: &std::path::Path, name: &str) -> std::io::Result<std::path::PathBuf> {
    create_unique(dir, name, "md", create_new_file)
}

pub fn create_guest_dir(dir: &std::path::Path, name: &str) -> std::io::Result<std::path::PathBuf> {
    create_unique(dir, name, "", |p| std::fs::create_dir(p))
}

pub fn guest_path(root: &std::path::Path, rel: &str) -> Option<std::path::PathBuf> {
    if rel.is_empty() || rel.len() > MAX_REL {
        return None;
    }
    let parts: Vec<&str> = rel.split('/').collect();
    if parts.len() > MAX_DEPTH {
        return None;
    }
    let mut p = root.to_path_buf();
    for (i, part) in parts.iter().enumerate() {
        if strip_name(part) != *part || !safe_stem(split_ext(part).0) || part.len() > 255 {
            return None;
        }
        if i + 1 == parts.len() {
            p.push(&*inert_name(part));
        } else {
            p.push(part);
        }
    }
    Some(p)
}

pub fn rel_of(root: &std::path::Path, path: &std::path::Path) -> Option<String> {
    let parts: Option<Vec<&str>> = path
        .strip_prefix(root)
        .ok()?
        .components()
        .map(|c| match c {
            std::path::Component::Normal(n) => n.to_str(),
            _ => None,
        })
        .collect();
    let rel = parts?.join("/");
    guest_path(root, &rel).map(|_| rel)
}

fn is_device_name(stem: &str) -> bool {
    let base = stem.split('.').next().unwrap_or("").trim().to_lowercase();
    let numbered = |p: &str| {
        base.strip_prefix(p).is_some_and(|d| {
            d.chars().count() == 1 && d.chars().all(|c| c.is_ascii_digit() || "¹²³".contains(c))
        })
    };
    ["con", "prn", "aux", "nul", "conin$", "conout$"].contains(&base.as_str())
        || numbered("com")
        || numbered("lpt")
}

#[derive(Debug, Clone, Copy)]
pub struct Auth {
    pub note: [u8; 16],
    pub token: [u8; 16],
}

pub const HELLO_FRAME: usize = 4 + 1 + 33;

pub fn check_hello(frame: &[u8], auth: &Auth) -> Result<(), &'static str> {
    let ok_head = frame.len() == HELLO_FRAME
        && frame[..4] == (HELLO_FRAME as u32 - 4).to_le_bytes()
        && frame[4] == HELLO;
    if !ok_head {
        return Err("expected a hello");
    }
    if frame[5] != VERSION {
        return Err("another version of iron sheets");
    }
    let want = [auth.note, auth.token].concat();
    if frame[6..]
        .iter()
        .zip(&want)
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        != 0
    {
        return Err("the ticket is not for this note (or sharing was restarted)");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip_and_hostile_bodies_are_errors() {
        let hello = Frame::Hello {
            version: VERSION,
            note: [1; 16],
            token: [2; 16],
        };
        let b = hello.encode();
        let n = frame_len(b[..4].try_into().expect("head")).expect("len");
        assert_eq!(n, b.len() - 4);
        assert!(
            matches!(decode(&b[4..]), Ok(Incoming::Hello { version: VERSION, note, token }) if note == [1; 16] && token == [2; 16])
        );
        let sv = Frame::Sv(7, vec![0]).encode();
        assert!(matches!(decode(&sv[4..]), Ok(Incoming::Sv(7, v)) if v == [0]));
        let r = Frame::Refused("no\u{7}pe".into()).encode();
        assert!(matches!(decode(&r[4..]), Ok(Incoming::Refused(s)) if s == "nope"));
        let l = Frame::Left(7).encode();
        assert!(matches!(decode(&l[4..]), Ok(Incoming::Left(7))));
        let files = vec![(0, "a.md".to_string()), (9, "sub/b.typ".into())];
        let f = Frame::Files(files.clone()).encode();
        assert!(matches!(decode(&f[4..]), Ok(Incoming::Files(g)) if g == files));
        assert!(frame_len(u32::MAX.to_le_bytes()).is_err());
        assert!(frame_len([0; 4]).is_err());
        for body in [
            &[][..],
            &[9, 1, 2],
            &[HELLO, 1],
            &[SV, 1, 2],
            &[UPDATE, 0, 0, 0, 0, 0xff, 0xff, 0xff],
            &[LEFT, 1, 2, 3],
            &[FILES, 0, 0, 0, 0, 5, 0, b'a'],
            &[FILES, 0, 0, 0, 0, 1, 0, 0xff],
            &[FILES, 0, 0],
        ] {
            assert!(decode(body).is_err(), "{body:?}");
        }
    }

    #[test]
    fn presence_with_colour_and_file_round_trips_and_hostile_bodies_are_errors() {
        let mut d = crate::docs::Doc::scratch("héllo");
        d.share().expect("share");
        let (a, h) = (
            d.collab_sticky(1).expect("pos"),
            d.collab_sticky(d.text.len()).expect("end"),
        );
        let p = Presence {
            id: 42,
            name: "Ann\u{7}e".into(),
            color: [1, 200, 30],
            item: Some(3),
            sel: Some((a, h)),
        };
        let b = Frame::Presence(p.clone()).encode();
        let Ok(Incoming::Presence(q)) = decode(&b[4..]) else {
            panic!("presence")
        };
        assert_eq!(
            q,
            Presence {
                name: "Anne".into(),
                ..p
            }
        );
        let none = Frame::Presence(Presence {
            id: 1,
            name: "x".repeat(100),
            color: [0; 3],
            item: None,
            sel: None,
        })
        .encode();
        let Ok(Incoming::Presence(q)) = decode(&none[4..]) else {
            panic!("presence")
        };
        assert_eq!(
            (q.name.chars().count(), q.item, q.sel),
            (MAX_NAME, None, None),
            "names are cut"
        );
        assert_eq!(clean_name(" \u{1b}\n "), "Guest");
        assert_eq!(clean_name("\u{202E}evE\u{200B}\u{FEFF}\u{2066}"), "evE");
        assert_eq!(clean_name("\u{200F}\u{2060}"), "Guest");
        let mut big = vec![PRESENCE];
        big.extend([0; 15]);
        big.push(0);
        big.extend(vec![0; MAX_PRESENCE]);
        let mut trailing = b[4..].to_vec();
        trailing.push(0);
        let mut garbage = vec![PRESENCE];
        garbage.extend([0; 15]);
        garbage.extend([0, 5, 0xff, 0xff, 0xff, 0xff, 0xff, 1, 0]);
        for body in [
            &big[..],
            &trailing,
            &garbage,
            &b[4..12],
            &[PRESENCE, 0, 0, 0, 0, 0, 0, 0, 0, 9],
        ] {
            assert!(decode(body).is_err(), "{body:?}");
        }
    }

    #[test]
    fn tickets_round_trip_and_reject_garbage() {
        let t = Ticket {
            note: [7; 16],
            token: [9; 16],
            folder: false,
            name: "Plan ü.md".into(),
            addr: vec![1, 2, 3],
        };
        assert_eq!(Ticket::parse(&format!("  {}\n", t.encode())), Ok(t.clone()));
        let f = Ticket {
            folder: true,
            ..t.clone()
        };
        assert_eq!(Ticket::parse(&f.encode()), Ok(f));
        let s = t.encode();
        for bad in [
            "",
            "hello",
            &s[..s.len() - 1],
            &s[..TICKET_PREFIX.len() + 40],
            &format!("{TICKET_PREFIX}zz"),
        ] {
            assert!(Ticket::parse(bad).is_err(), "{bad}");
        }
        assert!(
            Ticket::parse(&format!("{OLD_TICKET_PREFIX}00"))
                .is_err_and(|e| e.contains("older version"))
        );
    }

    #[test]
    fn only_the_right_hello_passes() {
        let auth = Auth {
            note: [1; 16],
            token: [2; 16],
        };
        let hello = |v: u8, n: u8, t: u8| {
            Frame::Hello {
                version: v,
                note: [n; 16],
                token: [t; 16],
            }
            .encode()
        };
        assert_eq!(hello(VERSION, 1, 2).len(), HELLO_FRAME);
        assert_eq!(check_hello(&hello(VERSION, 1, 2), &auth), Ok(()));
        assert!(check_hello(&hello(VERSION, 1, 3), &auth).is_err());
        assert!(check_hello(&hello(VERSION, 9, 2), &auth).is_err());
        assert_eq!(
            check_hello(&hello(VERSION + 1, 1, 2), &auth),
            Err("another version of iron sheets")
        );
        let mut sv = Frame::Sv(0, vec![0; 29]).encode();
        assert!(check_hello(&sv, &auth).is_err());
        sv.truncate(10);
        assert!(check_hello(&sv, &auth).is_err());
    }

    #[test]
    fn guest_paths_keep_their_extension_stay_in_the_folder_and_never_overwrite() {
        let dir = tempfile::tempdir().expect("tempdir");
        let d = dir.path();
        for (name, want) in [
            ("Plan.md", "Plan.md"),
            ("../../etc/passwd", "Shared note.md"),
            ("C:\\x\\notes.typ", "Cxnotes.typ"),
            ("CON", "Shared note.md"),
            ("lpt1.md", "Shared note.md"),
            ("nul.md.md", "Shared note.md"),
            ("Com¹.md", "Shared note.md"),
            ("CONOUT$", "Shared note.md"),
            (" aux .txt", "Shared note.md"),
            ("lpt10.md", "lpt10.md"),
            ("console.md", "console.md"),
            ("", "Shared note.md"),
            (".hidden", "Shared note.md"),
            ("draft.txt", "draft.txt"),
            ("main.typ", "main.typ"),
            ("data.csv", "data.csv"),
            ("Makefile", "Makefile"),
            ("run.SH", "run.SH.txt"),
            ("setup.exe", "setup.exe.txt"),
            ("x.settingcontent-ms", "x.settingcontent-ms.txt"),
            ("y.appref-ms", "y.appref-ms.txt"),
            ("page.html", "page.html.txt"),
            ("tool.py", "tool.py.txt"),
            ("pkg.msix", "pkg.msix.txt"),
            ("help.chm", "help.chm.txt"),
            ("Data.JSON", "Data.JSON"),
            ("notes.org", "notes.org"),
            ("v1.2 draft", "v1.2 draft.txt"),
            ("a\u{0}b. ", "ab"),
            ("a€", "a€"),
            ("a€.md", "a€.md"),
        ] {
            let p = create_guest_file(d, name).expect("created");
            assert_eq!(p.parent(), Some(d), "{name}");
            assert_eq!(p.file_name().and_then(|n| n.to_str()), Some(want), "{name}");
            std::fs::remove_file(&p).expect("rm");
        }
        std::fs::write(d.join("Plan.md"), "x").expect("write");
        assert_eq!(
            create_guest_file(d, "Plan.md").expect("created"),
            d.join("Plan 2.md")
        );
        assert_eq!(
            std::fs::read_to_string(d.join("Plan.md")).expect("read"),
            "x",
            "never written into"
        );
        assert_eq!(create_guest_dir(d, "Notes").expect("dir"), d.join("Notes"));
        assert_eq!(
            create_guest_dir(d, "Notes").expect("dir"),
            d.join("Notes 2")
        );
        assert_eq!(
            create_guest_dir(d, "..").expect("dir"),
            d.join("Shared folder")
        );
        assert!(d.join("Notes 2").is_dir());
    }

    #[test]
    fn folder_paths_from_peers_are_checked_part_by_part() {
        let root = std::path::Path::new("root");
        for (rel, want) in [
            ("a.md", Some("a.md")),
            ("sub/deeper/b.typ", Some("sub/deeper/b.typ")),
            ("notes.txt", Some("notes.txt")),
            ("tools/run.sh", Some("tools/run.sh.txt")),
            ("a.b/c.md", Some("a.b/c.md")),
            ("x.library-ms", Some("x.library-ms.txt")),
            ("o.mht", Some("o.mht.txt")),
            ("", None),
            ("/abs.md", None),
            ("../up.md", None),
            ("a/../b.md", None),
            ("./a.md", None),
            ("a//b.md", None),
            ("a\\b.md", None),
            ("C:/x.md", None),
            ("con/x.md", None),
            ("x/NUL.md", None),
            (".git/config", None),
            ("a/.hidden", None),
            ("trail. /x.md", None),
            ("sp /x.md", None),
            ("a\u{0}.md", None),
        ] {
            let got = guest_path(root, rel);
            let want = want.map(|w| w.split('/').fold(root.to_path_buf(), |p, c| p.join(c)));
            assert_eq!(got, want, "{rel:?}");
        }
        assert_eq!(guest_path(root, &"a/".repeat(600)), None, "too long");
        let deep = |n: usize| format!("{}x.md", "d/".repeat(n - 1));
        assert!(guest_path(root, &deep(MAX_DEPTH)).is_some());
        assert_eq!(guest_path(root, &deep(MAX_DEPTH + 1)), None, "too deep");
        let host = std::path::Path::new("host");
        assert_eq!(
            rel_of(host, &host.join("sub").join("x.md")).as_deref(),
            Some("sub/x.md")
        );
        assert_eq!(rel_of(host, &host.join(".git").join("x")), None);
        assert_eq!(rel_of(host, std::path::Path::new("elsewhere/x.md")), None);
    }
}
