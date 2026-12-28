use super::{MAX_UPDATE_BYTES, decode_update};
use crate::i18n::tr;
use yrs::StickyIndex;
use yrs::updates::decoder::Decode;
use yrs::updates::encoder::Encode;

pub const VERSION: u8 = 8;
pub const MAX_FRAME: usize = MAX_UPDATE_BYTES + 512;
const TICKET_PREFIX: &str = "iron-sheets-share-3-";
const HEX_TICKET_PREFIX: &str = "iron-sheets-share-2-";
const OLD_TICKET_PREFIX: &str = "iron-sheets-share-1-";
const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

const HELLO: u8 = 1;
const SV: u8 = 2;
const UPDATE: u8 = 3;
const REFUSED: u8 = 4;
const PRESENCE: u8 = 5;
const LEFT: u8 = 6;
const FILES: u8 = 7;
const ENDED: u8 = 8;
const CHAT: u8 = 9;
const COMMENT: u8 = 10;
const REVERTED: u8 = 11;
const FILE: u8 = 12;
const TOOK: u8 = 13;
pub const MAX_WHAT: usize = 200;
pub const MAX_TARGETS: usize = 32;
pub const MAX_TEXT: usize = 2000;
pub const MAX_RECTS: usize = 64;
const MAX_COORD: f32 = 100_000.0;
pub const MAX_PRESENCE: usize = 1024;
pub const MAX_NAME: usize = 40;
pub const MAX_FILES: usize = 2000;
pub const MAX_REL: usize = 1024;
pub const MAX_BLOB: usize = MAX_UPDATE_BYTES - MAX_REL;
const NO_ITEM: u32 = u32::MAX;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Presence {
    pub id: u64,
    pub name: String,
    pub color: [u8; 3],
    pub item: Option<u32>,
    pub top: Option<u32>,
    pub sel: Option<(StickyIndex, StickyIndex)>,
    pub host: bool,
}

fn hidden(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
}

pub fn clean(text: &str) -> String {
    text.chars()
        .map(|c| {
            if matches!(c, '\u{2028}' | '\u{2029}') {
                '\n'
            } else {
                c
            }
        })
        .filter(|&c| {
            (c == '\n' || !c.is_control())
                && c != '\u{061C}'
                && (!hidden(c) || matches!(c, '\u{200C}' | '\u{200D}'))
        })
        .collect::<String>()
        .trim()
        .to_string()
}

pub fn clean_text(text: &str) -> String {
    let mut t = clean(text);
    if t.len() > MAX_TEXT {
        let mut n = MAX_TEXT;
        while !t.is_char_boundary(n) {
            n -= 1;
        }
        t.truncate(n);
    }
    t
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub from: u64,
    pub name: String,
    pub color: [u8; 3],
    pub at: u64,
    pub text: String,
}

pub type Rects = Vec<(u32, [f32; 4])>;

#[derive(Debug, Clone, PartialEq)]
pub enum Anchor {
    Text(u32, StickyIndex, StickyIndex),
    Pdf([u8; 32], Rects),
}

#[derive(Debug, Clone, PartialEq)]
pub enum CommentOp {
    New(u64, Anchor, Note),
    Reply(u64, Note),
    Resolve(u64),
}

pub fn clean_name(name: &str) -> String {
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

#[derive(Debug, Clone, PartialEq)]
pub enum Frame {
    Hello {
        version: u8,
        note: [u8; 16],
        token: [u8; 16],
        proof: [u8; 32],
    },
    Sv(u32, Vec<u8>),
    Update(u32, u64, Vec<u8>),
    Files(Vec<(u32, String)>),
    File(String, Vec<u8>),
    Refused(String),
    Presence(Presence),
    Left(u64),
    Ended(Option<u32>),
    Chat(Note),
    Comment(CommentOp),
    Reverted(Reverted<Vec<u8>>),
    Took,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reverted<U> {
    pub item: u32,
    pub by: u64,
    pub targets: Vec<u64>,
    pub what: String,
    pub update: U,
}

#[derive(Debug)]
pub enum Incoming {
    Hello {
        version: u8,
        note: [u8; 16],
        token: [u8; 16],
    },
    Sv(u32, Vec<u8>),
    Update(u32, u64, yrs::Update),
    Files(Vec<(u32, String)>),
    File(String, Vec<u8>),
    Refused(String),
    Presence(Presence),
    Left(u64),
    Ended(Option<u32>),
    Chat(Note),
    Comment(CommentOp),
    Reverted(Reverted<yrs::Update>),
    Took,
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
                proof,
            } => (HELLO, [&[*version][..], note, token, proof].concat().into()),
            Frame::Sv(i, b) => (SV, with_item(*i, b)),
            Frame::Update(i, from, b) => (
                UPDATE,
                [&i.to_le_bytes()[..], &from.to_le_bytes(), b]
                    .concat()
                    .into(),
            ),
            Frame::Files(f) => (FILES, encode_files(f).into()),
            Frame::File(rel, b) => (
                FILE,
                [&(rel.len() as u16).to_le_bytes()[..], rel.as_bytes(), b]
                    .concat()
                    .into(),
            ),
            Frame::Took => (TOOK, Vec::new().into()),
            Frame::Refused(r) => (REFUSED, r.as_bytes().into()),
            Frame::Presence(p) => (PRESENCE, encode_presence(p).into()),
            Frame::Left(id) => (LEFT, id.to_le_bytes().to_vec().into()),
            Frame::Ended(None) => (ENDED, Vec::new().into()),
            Frame::Ended(Some(i)) => (ENDED, i.to_le_bytes().to_vec().into()),
            Frame::Chat(n) => (CHAT, encode_note(n).into()),
            Frame::Comment(op) => (COMMENT, encode_comment(op).into()),
            Frame::Reverted(r) => {
                let what = short_what(&r.what);
                let what = what.as_bytes();
                let targets = &r.targets[..r.targets.len().min(MAX_TARGETS)];
                let ids: Vec<u8> = targets.iter().flat_map(|t| t.to_le_bytes()).collect();
                (
                    REVERTED,
                    [
                        &r.item.to_le_bytes()[..],
                        &r.by.to_le_bytes(),
                        &[targets.len() as u8],
                        &ids,
                        &(what.len() as u16).to_le_bytes(),
                        what,
                        &r.update,
                    ]
                    .concat()
                    .into(),
                )
            }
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
        HELLO if p.len() == 65 => {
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
            let mut p = p;
            let i = u32::from_le_bytes(take_n(&mut p)?);
            let from = u64::from_le_bytes(take_n(&mut p)?);
            Incoming::Update(i, from, decode_update(p).map_err(|e| e.to_string())?)
        }
        REVERTED => {
            let mut p = p;
            let item = u32::from_le_bytes(take_n(&mut p)?);
            let by = u64::from_le_bytes(take_n(&mut p)?);
            let k = take_n::<1>(&mut p)?[0] as usize;
            if k == 0 || k > MAX_TARGETS {
                return Err(format!("undo notice for {k} authors"));
            }
            let targets = take(&mut p, k * 8)?
                .as_chunks::<8>()
                .0
                .iter()
                .map(|c| u64::from_le_bytes(*c))
                .collect();
            let n = u16::from_le_bytes(take_n(&mut p)?) as usize;
            if n > MAX_WHAT {
                return Err(format!("undo notice of {n} bytes"));
            }
            let what = short_what(&String::from_utf8_lossy(take(&mut p, n)?));
            Incoming::Reverted(Reverted {
                item,
                by,
                targets,
                what,
                update: decode_update(p).map_err(|e| e.to_string())?,
            })
        }
        FILES => Incoming::Files(decode_files(p)?),
        FILE => {
            let mut p = p;
            let n = u16::from_le_bytes(take_n(&mut p)?) as usize;
            if n > MAX_REL || p.len() > n + MAX_BLOB {
                return Err(format!("bad file ({} bytes)", p.len()));
            }
            let rel = std::str::from_utf8(take(&mut p, n)?).map_err(|e| e.to_string())?;
            Incoming::File(rel.to_string(), p.to_vec())
        }
        TOOK => {
            done(p, "file receipt")?;
            Incoming::Took
        }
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
        ENDED if p.is_empty() => Incoming::Ended(None),
        ENDED => Incoming::Ended(Some(u32::from_le_bytes(
            p.try_into()
                .map_err(|_| format!("bad end ({} bytes)", p.len()))?,
        ))),
        CHAT => {
            let mut p = p;
            let n = take_note(&mut p)?;
            done(p, "chat")?;
            Incoming::Chat(n)
        }
        COMMENT => Incoming::Comment(decode_comment(p)?),
        k => return Err(format!("unknown frame kind {k}")),
    })
}

pub fn short_what(what: &str) -> String {
    let mut t = clean(what).replace('\n', " ");
    if t.len() > MAX_WHAT {
        let mut n = MAX_WHAT;
        while !t.is_char_boundary(n) {
            n -= 1;
        }
        t.truncate(n);
    }
    t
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
    out.extend_from_slice(&p.top.unwrap_or(NO_ITEM).to_le_bytes());
    out.push(u8::from(p.host));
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
    let (top, p) = p.split_first_chunk::<4>().ok_or_else(bad)?;
    let (&flags, p) = p.split_first().filter(|f| *f.0 <= 1).ok_or_else(bad)?;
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
        top: Some(u32::from_le_bytes(*top)).filter(|&t| t != NO_ITEM && item.is_some()),
        sel: sel.filter(|_| item.is_some()),
        host: flags == 1,
    })
}

fn take_pos(rest: &mut &[u8]) -> Result<StickyIndex, String> {
    let bad = || "bad position".to_string();
    let (&n, r) = rest.split_first().ok_or_else(bad)?;
    let b = r.get(..n as usize).ok_or_else(bad)?;
    *rest = &r[n as usize..];
    std::panic::catch_unwind(|| StickyIndex::decode_v1(b))
        .map_err(|_| bad())?
        .map_err(|_| bad())
}

fn done(p: &[u8], what: &str) -> Result<(), String> {
    if p.is_empty() {
        Ok(())
    } else {
        Err(format!("bad {what}: {} bytes too many", p.len()))
    }
}

fn take<'a>(p: &mut &'a [u8], n: usize) -> Result<&'a [u8], String> {
    let b = p
        .get(..n)
        .ok_or_else(|| format!("cut frame: {n} bytes wanted"))?;
    *p = &p[n..];
    Ok(b)
}

fn take_n<const N: usize>(p: &mut &[u8]) -> Result<[u8; N], String> {
    let mut out = [0; N];
    out.copy_from_slice(take(p, N)?);
    Ok(out)
}

fn put_pos(out: &mut Vec<u8>, a: &StickyIndex) {
    let b = a.encode_v1();
    out.push(b.len().min(255) as u8);
    out.extend_from_slice(&b[..b.len().min(255)]);
}

fn encode_note(n: &Note) -> Vec<u8> {
    let name = clean_name(&n.name);
    let text = clean_text(&n.text);
    let mut out = Vec::with_capacity(24 + name.len() + text.len());
    out.extend_from_slice(&n.from.to_le_bytes());
    out.extend_from_slice(&n.color);
    out.extend_from_slice(&n.at.to_le_bytes());
    out.push(name.len() as u8);
    out.extend_from_slice(name.as_bytes());
    out.extend_from_slice(&(text.len() as u16).to_le_bytes());
    out.extend_from_slice(text.as_bytes());
    out
}

fn take_note(p: &mut &[u8]) -> Result<Note, String> {
    let from = u64::from_le_bytes(take_n(p)?);
    let color = take_n::<3>(p)?;
    let at = u64::from_le_bytes(take_n(p)?);
    let n = take_n::<1>(p)?[0] as usize;
    let name = clean_name(&String::from_utf8_lossy(take(p, n)?));
    let n = u16::from_le_bytes(take_n(p)?) as usize;
    if n > MAX_TEXT {
        return Err(format!("text of {n} bytes"));
    }
    let text = clean_text(&String::from_utf8_lossy(take(p, n)?));
    Ok(Note {
        from,
        name,
        color,
        at,
        text,
    })
}

fn encode_comment(op: &CommentOp) -> Vec<u8> {
    let mut out = Vec::new();
    match op {
        CommentOp::New(id, anchor, note) => {
            out.push(0);
            out.extend_from_slice(&id.to_le_bytes());
            match anchor {
                Anchor::Text(item, a, b) => {
                    out.push(0);
                    out.extend_from_slice(&item.to_le_bytes());
                    put_pos(&mut out, a);
                    put_pos(&mut out, b);
                }
                Anchor::Pdf(file, rects) => {
                    out.push(1);
                    out.extend_from_slice(file);
                    let rects = &rects[..rects.len().min(MAX_RECTS)];
                    out.push(rects.len() as u8);
                    for (page, r) in rects {
                        out.extend_from_slice(&page.to_le_bytes());
                        for v in r {
                            out.extend_from_slice(&v.to_le_bytes());
                        }
                    }
                }
            }
            out.extend_from_slice(&encode_note(note));
        }
        CommentOp::Reply(id, note) => {
            out.push(1);
            out.extend_from_slice(&id.to_le_bytes());
            out.extend_from_slice(&encode_note(note));
        }
        CommentOp::Resolve(id) => {
            out.push(2);
            out.extend_from_slice(&id.to_le_bytes());
        }
    }
    out
}

fn decode_comment(mut p: &[u8]) -> Result<CommentOp, String> {
    let p = &mut p;
    let op = take_n::<1>(p)?[0];
    let id = u64::from_le_bytes(take_n(p)?);
    let out = match op {
        0 => {
            let anchor = match take_n::<1>(p)?[0] {
                0 => {
                    let item = u32::from_le_bytes(take_n(p)?);
                    Anchor::Text(item, take_pos(p)?, take_pos(p)?)
                }
                1 => {
                    let file = take_n::<32>(p)?;
                    let n = take_n::<1>(p)?[0] as usize;
                    if n == 0 || n > MAX_RECTS {
                        return Err(format!("comment with {n} rectangles"));
                    }
                    let mut rects = Vec::with_capacity(n);
                    for _ in 0..n {
                        let page = u32::from_le_bytes(take_n(p)?);
                        let mut r = [0f32; 4];
                        for v in &mut r {
                            *v = f32::from_le_bytes(take_n(p)?);
                        }
                        if !r.iter().all(|v| v.is_finite() && v.abs() <= MAX_COORD)
                            || r[0] > r[2]
                            || r[1] > r[3]
                        {
                            return Err("bad comment rectangle".into());
                        }
                        rects.push((page, r));
                    }
                    Anchor::Pdf(file, rects)
                }
                k => return Err(format!("unknown comment anchor {k}")),
            };
            CommentOp::New(id, anchor, take_note(p)?)
        }
        1 => CommentOp::Reply(id, take_note(p)?),
        2 => CommentOp::Resolve(id),
        k => return Err(format!("unknown comment op {k}")),
    };
    done(p, "comment")?;
    Ok(out)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ticket {
    pub note: [u8; 16],
    pub token: [u8; 16],
    pub folder: bool,
    pub password: bool,
    pub name: String,
    pub addr: Vec<u8>,
}

pub const JOIN_LINK: &str = "iron-sheets://join?ticket=";

pub fn ticket_text(s: &str) -> String {
    iron_sheets_core::applink::join_ticket(s).unwrap_or_else(|| s.trim().to_string())
}

fn base64url(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = c
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, x)| n | u32::from(*x) << (16 - 8 * i));
        for i in 0..=c.len() {
            s.push(B64[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    s
}

fn unbase64url(s: &str) -> Option<Vec<u8>> {
    if s.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    for c in s.as_bytes().chunks(4) {
        let mut n = 0u32;
        for (i, x) in c.iter().enumerate() {
            let v = B64.iter().position(|b| b == x)? as u32;
            n |= v << (18 - 6 * i);
        }
        let bytes = c.len() - 1;
        if n & (0xff_ffff >> (8 * bytes)) != 0 {
            return None;
        }
        out.extend_from_slice(&n.to_be_bytes()[1..=bytes]);
    }
    Some(out)
}

pub fn join_link(ticket: &str) -> String {
    format!("{JOIN_LINK}{ticket}")
}

impl Ticket {
    pub fn encode(&self) -> String {
        let name = &self.name.as_bytes()[..self.name.len().min(255)];
        let mut b = Vec::with_capacity(35 + name.len() + self.addr.len());
        b.extend_from_slice(&self.note);
        b.extend_from_slice(&self.token);
        b.push(u8::from(self.folder) | u8::from(self.password) << 1);
        b.push(name.len() as u8);
        b.extend_from_slice(name);
        b.extend_from_slice(&self.addr);
        format!("{TICKET_PREFIX}{}", base64url(&b))
    }

    pub fn parse(s: &str) -> Result<Ticket, String> {
        let s = ticket_text(s);
        if s.starts_with(OLD_TICKET_PREFIX) {
            return Err(tr("the ticket is from an older version of iron sheets").into());
        }
        let b = if let Some(t) = s.strip_prefix(TICKET_PREFIX) {
            if t.len() > 8192 {
                return Err(tr("the ticket is cut or damaged").into());
            }
            unbase64url(t).ok_or(tr("the ticket is damaged"))?
        } else {
            let hex = s
                .strip_prefix(HEX_TICKET_PREFIX)
                .ok_or(tr("not an iron sheets share ticket"))?;
            if hex.len() % 2 != 0 || hex.len() > 8192 {
                return Err(tr("the ticket is cut or damaged").into());
            }
            (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(hex.get(i..i + 2).unwrap_or("zz"), 16))
                .collect::<Result<_, _>>()
                .map_err(|_| tr("the ticket is damaged"))?
        };
        let flags = *b.get(32).ok_or(tr("the ticket is cut"))?;
        let n = *b.get(33).ok_or(tr("the ticket is cut"))? as usize;
        if b.len() < 34 + n + 1 || flags > 3 {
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
            folder: flags & 1 == 1,
            password: flags & 2 == 2,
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
const BLOB_EXT: &[&str] = &["gif", "jpeg", "jpg", "pdf", "png", "svg", "webp"];
pub const MAX_DEPTH: usize = 16;
const MAX_PART: usize = 200;

pub fn blob_ext(name: &str) -> Option<&'static str> {
    let ext = split_ext(name).1?;
    BLOB_EXT
        .iter()
        .find(|e| ext.eq_ignore_ascii_case(e))
        .copied()
}

fn strip_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .filter(|c| !c.is_control() && !r#"/\:*?"<>|"#.contains(*c))
        .filter(|c| !matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'))
        .collect();
    clean.trim().trim_end_matches('.').trim().to_string()
}

pub fn split_ext(name: &str) -> (&str, Option<&str>) {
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

pub fn create_new_file(p: &std::path::Path) -> std::io::Result<()> {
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
    let p = plain_path(root, rel)?;
    let name = inert_name(p.file_name()?.to_str()?).into_owned();
    Some(p.with_file_name(name))
}

pub fn plain_path(root: &std::path::Path, rel: &str) -> Option<std::path::PathBuf> {
    if rel.is_empty() || rel.len() > MAX_REL {
        return None;
    }
    let parts: Vec<&str> = rel.split('/').collect();
    if parts.len() > MAX_DEPTH {
        return None;
    }
    let mut p = root.to_path_buf();
    for part in &parts {
        if strip_name(part) != *part || !safe_stem(split_ext(part).0) || part.len() > MAX_PART {
            return None;
        }
        p.push(part);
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

#[derive(Debug, Clone, Default)]
pub struct Auth {
    pub note: [u8; 16],
    pub token: [u8; 16],
    pub password: Option<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct Admit {
    pub note: [u8; 16],
    pub token: [u8; 16],
    pub key: Option<[u8; 32]>,
}

impl Auth {
    pub fn admit(&self) -> Admit {
        Admit {
            note: self.note,
            token: self.token,
            key: self
                .password
                .as_deref()
                .map(|p| password_key(p, &self.note)),
        }
    }
}

impl Admit {
    pub fn hello(&self, ekm: &[u8; 32]) -> Frame {
        Frame::Hello {
            version: VERSION,
            note: self.note,
            token: self.token,
            proof: self.key.map_or([0; 32], |k| proof(&k, ekm)),
        }
    }
}

pub const HELLO_FRAME: usize = 4 + 1 + 65;
pub const OLD_HELLO_FRAME: usize = 4 + 1 + 33;
pub const EKM_LABEL: &[u8] = b"iron-sheets pw v1";
pub const PBKDF2_ROUNDS: u32 = 600_000;
pub const NOT_A_HELLO: &str = "expected a hello";
pub const OLD_PEER: &str = "this share needs a newer version of iron sheets: update it to join";
pub const WRONG_PASSWORD: &str = "wrong password";
pub const TOO_MANY: &str = "too many wrong passwords: wait a minute and try again";

pub fn password_key(password: &str, note: &[u8; 16]) -> [u8; 32] {
    let mut out = [0; 32];
    ring::pbkdf2::derive(
        ring::pbkdf2::PBKDF2_HMAC_SHA256,
        std::num::NonZeroU32::new(PBKDF2_ROUNDS).unwrap_or(std::num::NonZeroU32::MIN),
        &[EKM_LABEL, note].concat(),
        password.trim().as_bytes(),
        &mut out,
    );
    out
}

fn proof_input(ekm: &[u8; 32]) -> Vec<u8> {
    [&ekm[..], b"guest"].concat()
}

pub fn proof(key: &[u8; 32], ekm: &[u8; 32]) -> [u8; 32] {
    let tag = ring::hmac::sign(
        &ring::hmac::Key::new(ring::hmac::HMAC_SHA256, key),
        &proof_input(ekm),
    );
    let mut out = [0; 32];
    out.copy_from_slice(tag.as_ref());
    out
}

pub fn hello_len(head: [u8; 4]) -> Option<usize> {
    let n = u32::from_le_bytes(head) as usize + 4;
    [HELLO_FRAME, OLD_HELLO_FRAME].contains(&n).then_some(n)
}

pub fn check_hello(frame: &[u8], admit: &Admit, ekm: &[u8; 32]) -> Result<(), &'static str> {
    let head = |n: usize, version: u8| {
        frame.len() == n
            && frame[..4] == (n as u32 - 4).to_le_bytes()
            && frame[4] == HELLO
            && frame[5] == version
    };
    if head(OLD_HELLO_FRAME, 3) {
        return Err(OLD_PEER);
    }
    if frame.len() == HELLO_FRAME && frame[4] == HELLO && frame[5] != VERSION {
        return Err(if frame[5] > VERSION {
            "another version of iron sheets"
        } else {
            OLD_PEER
        });
    }
    if !head(HELLO_FRAME, VERSION) {
        return Err(NOT_A_HELLO);
    }
    let want = [admit.note, admit.token].concat();
    if frame[6..38]
        .iter()
        .zip(&want)
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        != 0
    {
        return Err("the ticket is not for this note (or sharing was restarted)");
    }
    match &admit.key {
        None => Ok(()),
        Some(k) => ring::hmac::verify(
            &ring::hmac::Key::new(ring::hmac::HMAC_SHA256, k),
            &proof_input(ekm),
            &frame[38..70],
        )
        .map_err(|_| WRONG_PASSWORD),
    }
}

pub const TRIES_PER_PEER: usize = 3;
pub const TRIES_ALL: usize = 10;
pub const MIN_PASSWORD: usize = 8;
const MAX_BACKOFF: u32 = 6;
pub const TRY_WINDOW: std::time::Duration = std::time::Duration::from_secs(60);

#[derive(Default)]
pub struct Tries {
    failed: Vec<(Vec<u8>, std::time::Instant)>,
    until: Option<std::time::Instant>,
    level: u32,
}

impl Tries {
    pub fn blocked(&mut self, who: &[u8], now: std::time::Instant) -> bool {
        if self.until.is_some_and(|t| now < t) {
            return true;
        }
        self.failed
            .retain(|(_, t)| now.saturating_duration_since(*t) < TRY_WINDOW);
        if self.failed.len() >= TRIES_ALL {
            self.until = Some(now + TRY_WINDOW * 2u32.pow(self.level));
            self.level = (self.level + 1).min(MAX_BACKOFF);
            self.failed.clear();
            return true;
        }
        self.failed.iter().filter(|(w, _)| w == who).count() >= TRIES_PER_PEER
    }

    pub fn failed(&mut self, who: &[u8], now: std::time::Instant) {
        self.failed.push((who.to_vec(), now));
    }

    pub fn ok(&mut self) {
        *self = Tries::default();
    }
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
            proof: [3; 32],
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
        for e in [None, Some(5)] {
            let b = Frame::Ended(e).encode();
            assert!(matches!(decode(&b[4..]), Ok(Incoming::Ended(x)) if x == e));
        }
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
            &[UPDATE, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff],
            &[REVERTED, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0],
            &[
                REVERTED, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1, 2, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff,
            ],
            &[LEFT, 1, 2, 3],
            &[ENDED, 1, 2],
            &[FILES, 0, 0, 0, 0, 5, 0, b'a'],
            &[FILES, 0, 0, 0, 0, 1, 0, 0xff],
            &[FILES, 0, 0],
        ] {
            assert!(decode(body).is_err(), "{body:?}");
        }
    }

    #[test]
    fn updates_name_their_author_and_undo_notices_round_trip_cleaned() {
        let mut d = crate::docs::Doc::scratch("");
        d.share().expect("share");
        d.apply_edit(0..0, "hi");
        let u = d.collab_take_updates().concat();
        let b = Frame::Update(3, 42, u.clone()).encode();
        assert!(matches!(decode(&b[4..]), Ok(Incoming::Update(3, 42, _))));
        let r = Reverted {
            item: 3,
            by: 7,
            targets: vec![42, 43],
            what: format!("\u{202e}line\nnext {}", "é".repeat(MAX_WHAT)),
            update: u.clone(),
        };
        let b = Frame::Reverted(r).encode();
        assert!(b.len() < u.len() + MAX_WHAT + 48);
        let Ok(Incoming::Reverted(got)) = decode(&b[4..]) else {
            panic!("reverted")
        };
        assert_eq!((got.item, got.by, &got.targets[..]), (3, 7, &[42, 43][..]));
        assert!(got.what.starts_with("line next éé") && got.what.len() <= MAX_WHAT);
        let mut long = b[4..].to_vec();
        long[30..32].copy_from_slice(&(MAX_WHAT as u16 + 1).to_le_bytes());
        assert!(decode(&long).is_err(), "a notice text over the cap");
        let mut many = b[4..].to_vec();
        many[13] = MAX_TARGETS as u8 + 1;
        assert!(decode(&many).is_err(), "too many authors");
        many[13] = 0;
        assert!(decode(&many).is_err(), "no author");
        for cut in 1..=31 {
            assert!(decode(&b[4..4 + cut]).is_err(), "cut at {cut}");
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
            top: Some(12),
            sel: Some((a, h)),
            host: true,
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
            top: Some(4),
            sel: None,
            host: false,
        })
        .encode();
        let Ok(Incoming::Presence(q)) = decode(&none[4..]) else {
            panic!("presence")
        };
        assert_eq!(
            (q.name.chars().count(), q.item, q.top, q.sel, q.host),
            (MAX_NAME, None, None, None, false),
            "names are cut; no line without a note"
        );
        assert_eq!(clean_name(" \u{1b}\n "), "Guest");
        assert_eq!(clean_name("\u{202E}evE\u{200B}\u{FEFF}\u{2066}"), "evE");
        assert_eq!(clean_name("\u{200F}\u{2060}"), "Guest");
        let mut big = vec![PRESENCE];
        big.extend([0; 20]);
        big.push(0);
        big.extend(vec![0; MAX_PRESENCE]);
        let mut trailing = b[4..].to_vec();
        trailing.push(0);
        let mut garbage = vec![PRESENCE];
        garbage.extend([0; 20]);
        garbage.extend([0, 5, 0xff, 0xff, 0xff, 0xff, 0xff, 1, 0]);
        for body in [
            &big[..],
            &trailing,
            &garbage,
            &b[4..12],
            &[PRESENCE, 0, 0, 0, 0, 0, 0, 0, 0, 9],
            &[[PRESENCE].as_slice(), &[0; 19], &[2, 0]].concat(),
        ] {
            assert!(decode(body).is_err(), "{body:?}");
        }
    }

    fn note(text: &str) -> Note {
        Note {
            from: 7,
            name: "Ann".into(),
            color: [1, 2, 3],
            at: 1_700_000_000_000,
            text: text.into(),
        }
    }

    #[test]
    fn chat_and_comments_round_trip_cleaned_and_capped() {
        let b = Frame::Chat(note("hi\u{7}\nthere \u{202E}x ")).encode();
        let Ok(Incoming::Chat(n)) = decode(&b[4..]) else {
            panic!("chat")
        };
        assert_eq!(
            n,
            note("hi\nthere x"),
            "controls and bidi overrides go, newlines stay"
        );
        assert_eq!(
            clean_text(" a\u{200D}b\u{200C}c\u{061C}d\u{2028}e\u{2029}f\u{200B} "),
            "a\u{200D}b\u{200C}cd\ne\nf",
            "joiners stay (scripts need them), the Arabic letter mark goes, line separators become newlines"
        );
        let long = Frame::Chat(note(&"ü".repeat(MAX_TEXT))).encode();
        let Ok(Incoming::Chat(n)) = decode(&long[4..]) else {
            panic!("long chat")
        };
        assert!(
            n.text.len() <= MAX_TEXT && n.text.len() >= MAX_TEXT - 1,
            "cut on a char boundary"
        );
        let mut d = crate::docs::Doc::scratch("hello world");
        d.share().expect("share");
        let (a, z) = (
            d.collab_sticky(0).expect("a"),
            d.collab_sticky(5).expect("z"),
        );
        let ops = [
            CommentOp::New(9, Anchor::Text(3, a, z), note("look")),
            CommentOp::New(
                10,
                Anchor::Pdf([4; 32], vec![(0, [1.0, 2.0, 30.5, 40.0]), (2, [0.0; 4])]),
                note(""),
            ),
            CommentOp::Reply(9, note("yes")),
            CommentOp::Resolve(9),
        ];
        for op in ops {
            let b = Frame::Comment(op.clone()).encode();
            let Ok(Incoming::Comment(got)) = decode(&b[4..]) else {
                panic!("{op:?}")
            };
            assert_eq!(got, op);
        }
        let mut over = vec![CHAT];
        over.extend(&note("").from.to_le_bytes());
        over.extend([0; 3]);
        over.extend([0; 8]);
        over.push(0);
        over.extend(&((MAX_TEXT + 1) as u16).to_le_bytes());
        over.extend(vec![b'a'; MAX_TEXT + 1]);
        let pdf = |n: u8, r: [f32; 4]| {
            let mut b = vec![COMMENT, 0];
            b.extend(1u64.to_le_bytes());
            b.push(1);
            b.extend([0; 32]);
            b.push(n);
            for _ in 0..n {
                b.extend(0u32.to_le_bytes());
                for v in r {
                    b.extend(v.to_le_bytes());
                }
            }
            b.extend(&encode_note(&note("x")));
            b
        };
        assert!(decode(&pdf(1, [0.0, 0.0, 1.0, 1.0])).is_ok());
        let mut trailing = Frame::Chat(note("x")).encode()[4..].to_vec();
        trailing.push(0);
        for body in [
            over,
            trailing,
            pdf(0, [0.0; 4]),
            pdf(MAX_RECTS as u8 + 1, [0.0; 4]),
            pdf(1, [f32::NAN, 0.0, 1.0, 1.0]),
            pdf(1, [0.0, 0.0, 1e9, 1.0]),
            pdf(1, [5.0, 0.0, 1.0, 1.0]),
            vec![COMMENT, 3, 0, 0, 0, 0, 0, 0, 0, 0],
            vec![COMMENT, 0, 1, 0, 0, 0, 0, 0, 0, 0, 7],
            vec![COMMENT, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 5, 0xff],
            vec![COMMENT, 2, 1],
            vec![CHAT, 1, 2, 3],
        ] {
            assert!(decode(&body).is_err(), "{body:?}");
        }
    }

    #[test]
    fn tickets_round_trip_and_reject_garbage() {
        let t = Ticket {
            note: [7; 16],
            token: [9; 16],
            folder: false,
            password: false,
            name: "Plan ü.md".into(),
            addr: vec![1, 2, 3],
        };
        assert_eq!(Ticket::parse(&format!("  {}\n", t.encode())), Ok(t.clone()));
        for (folder, password) in [(true, false), (false, true), (true, true)] {
            let f = Ticket {
                folder,
                password,
                ..t.clone()
            };
            assert_eq!(Ticket::parse(&f.encode()), Ok(f.clone()));
            let link = join_link(&f.encode());
            assert!(link.starts_with("iron-sheets://join?ticket=iron-sheets-share-3-"));
            assert_eq!(Ticket::parse(&format!(" {link}\n")), Ok(f.clone()));
            assert_eq!(
                Ticket::parse(&link.replace("iron-sheets://join", "IRON-SHEETS://JOIN")),
                Ok(f)
            );
        }
        let hex: String = t
            .encode()
            .strip_prefix(TICKET_PREFIX)
            .and_then(unbase64url)
            .expect("base64url")
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(
            Ticket::parse(&format!("{HEX_TICKET_PREFIX}{hex}")),
            Ok(t.clone()),
            "tickets of version 0.7 still join"
        );
        for b in (0..=255u8).collect::<Vec<_>>().chunks(7) {
            for n in 0..=b.len() {
                assert_eq!(unbase64url(&base64url(&b[..n])).as_deref(), Some(&b[..n]));
            }
        }
        assert_eq!(ticket_text("iron-sheets://join?ticket=abc&x=1"), "abc");
        assert_eq!(
            ticket_text("iron-sheets://open?path=a.md"),
            "iron-sheets://open?path=a.md"
        );
        let s = t.encode();
        for bad in [
            "",
            "hello",
            &s[..TICKET_PREFIX.len() + 45],
            &s[..TICKET_PREFIX.len() + 40],
            &format!("{TICKET_PREFIX}zz"),
            &format!("{TICKET_PREFIX}a+b/"),
            &format!("{HEX_TICKET_PREFIX}0"),
            &format!("{HEX_TICKET_PREFIX}zz"),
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
        let open = Admit {
            note: [1; 16],
            token: [2; 16],
            key: None,
        };
        let ekm = [5; 32];
        let hello = |v: u8, n: u8, t: u8| {
            Frame::Hello {
                version: v,
                note: [n; 16],
                token: [t; 16],
                proof: [0; 32],
            }
            .encode()
        };
        assert_eq!(hello(VERSION, 1, 2).len(), HELLO_FRAME);
        assert_eq!(check_hello(&hello(VERSION, 1, 2), &open, &ekm), Ok(()));
        assert!(check_hello(&hello(VERSION, 1, 3), &open, &ekm).is_err());
        assert!(check_hello(&hello(VERSION, 9, 2), &open, &ekm).is_err());
        assert_eq!(
            check_hello(&hello(VERSION + 1, 1, 2), &open, &ekm),
            Err("another version of iron sheets")
        );
        let mut v3 = vec![34, 0, 0, 0, HELLO, 3];
        v3.extend([1; 16]);
        v3.extend([2; 16]);
        assert_eq!(v3.len(), OLD_HELLO_FRAME);
        assert_eq!(
            check_hello(&v3, &open, &ekm),
            Err(OLD_PEER),
            "a clear reason for old guests"
        );
        assert_eq!(
            check_hello(&hello(4, 1, 2), &open, &ekm),
            Err(OLD_PEER),
            "wire 4 (no chat or comments) is told to update too"
        );
        assert_eq!(
            hello_len(v3[..4].try_into().expect("head")),
            Some(OLD_HELLO_FRAME)
        );
        assert_eq!(hello_len([9, 0, 0, 0]), None);
        let mut sv = Frame::Sv(0, vec![0; 61]).encode();
        assert_eq!(check_hello(&sv, &open, &ekm), Err(NOT_A_HELLO));
        sv.truncate(10);
        assert!(check_hello(&sv, &open, &ekm).is_err());
    }

    #[test]
    fn a_password_proof_is_bound_to_the_password_the_note_and_the_session() {
        let auth = |p: Option<&str>| Auth {
            note: [1; 16],
            token: [2; 16],
            password: p.map(str::to_string),
        };
        let t0 = std::time::Instant::now();
        let host = auth(Some("correct horse")).admit();
        let derive = t0.elapsed();
        println!("PBKDF2-HMAC-SHA256 with {PBKDF2_ROUNDS} rounds: {derive:?}");
        let (ekm, other) = ([5; 32], [6; 32]);
        let enc = |f: Frame| f.encode();
        let right = auth(Some(" correct horse\n")).admit();
        assert_eq!(right.key, host.key, "surrounding spaces do not count");
        assert_eq!(check_hello(&enc(right.hello(&ekm)), &host, &ekm), Ok(()));
        assert_eq!(
            check_hello(&enc(right.hello(&other)), &host, &ekm),
            Err(WRONG_PASSWORD),
            "a proof recorded in another session is useless"
        );
        let wrong = auth(Some("correct hors")).admit();
        assert_eq!(
            check_hello(&enc(wrong.hello(&ekm)), &host, &ekm),
            Err(WRONG_PASSWORD)
        );
        assert_eq!(
            check_hello(&enc(auth(None).admit().hello(&ekm)), &host, &ekm),
            Err(WRONG_PASSWORD)
        );
        let other_note = Auth {
            note: [9; 16],
            ..auth(Some("correct horse"))
        }
        .admit();
        assert_ne!(other_note.key, host.key, "salted with the note id");
        assert_eq!(
            check_hello(&enc(right.hello(&ekm)), &auth(None).admit(), &ekm),
            Ok(()),
            "a share without a password ignores the proof"
        );
    }

    #[test]
    fn wrong_passwords_are_limited_per_peer_and_in_all() {
        let mut t = Tries::default();
        let now = std::time::Instant::now();
        for _ in 0..TRIES_PER_PEER {
            assert!(!t.blocked(b"a", now));
            t.failed(b"a", now);
        }
        assert!(t.blocked(b"a", now));
        assert!(!t.blocked(b"b", now), "others still get in");
        assert!(!t.blocked(b"a", now + TRY_WINDOW), "a minute later");
        let mut all = Tries::default();
        let flood = |all: &mut Tries, at| {
            for i in 0..TRIES_ALL {
                all.failed(&i.to_le_bytes(), at);
            }
        };
        flood(&mut all, now);
        assert!(
            all.blocked(b"new", now),
            "a flood of new endpoint ids is capped too"
        );
        let s = std::time::Duration::from_secs;
        assert!(all.blocked(b"new", now + s(59)));
        let later = now + s(61);
        assert!(!all.blocked(b"new", later), "one minute the first time");
        flood(&mut all, later);
        assert!(all.blocked(b"new", later));
        assert!(
            all.blocked(b"new", later + s(119)),
            "two minutes the second time"
        );
        let after = later + s(121);
        assert!(!all.blocked(b"new", after));
        all.ok();
        flood(&mut all, after);
        assert!(all.blocked(b"new", after));
        assert!(
            !all.blocked(b"new", after + s(61)),
            "a guest let in resets the back-off"
        );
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
