use super::{CollabError, MAX_UPDATE_BYTES, decode_update};
use crate::i18n::tr;
use std::fmt::Write as _;
use yrs::StickyIndex;
use yrs::updates::decoder::Decode;
use yrs::updates::encoder::Encode;

pub const VERSION: u8 = 2;
pub const MAX_FRAME: usize = MAX_UPDATE_BYTES + 64;
const TICKET_PREFIX: &str = "iron-sheets-share-1-";

const HELLO: u8 = 1;
const SV: u8 = 2;
const UPDATE: u8 = 3;
const REFUSED: u8 = 4;
const PRESENCE: u8 = 5;
const LEFT: u8 = 6;
pub const MAX_PRESENCE: usize = 1024;
pub const MAX_NAME: usize = 40;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Presence {
    pub id: u64,
    pub name: String,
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
    PALETTE[color_index(id)]
}

fn color_index(id: u64) -> usize {
    (id.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 61) as usize
}

pub fn peer_color(id: u64, me: u64, peers: impl IntoIterator<Item = u64>) -> [u8; 3] {
    let mut ids: Vec<u64> = peers.into_iter().chain([id]).collect();
    ids.sort_unstable();
    ids.dedup();
    let mut used = vec![color_index(me)];
    for p in ids {
        let mut i = color_index(p);
        while used.contains(&i) && used.len() < PALETTE.len() {
            i = (i + 1) % PALETTE.len();
        }
        if p == id {
            return PALETTE[i];
        }
        used.push(i);
    }
    color_of(id)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frame {
    Hello {
        version: u8,
        note: [u8; 16],
        token: [u8; 16],
    },
    Sv(Vec<u8>),
    Update(Vec<u8>),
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
    Sv(Vec<u8>),
    Update(yrs::Update),
    Refused(String),
    Presence(Presence),
    Left(u64),
}

impl Frame {
    pub fn encode(&self) -> Vec<u8> {
        let (kind, payload): (u8, std::borrow::Cow<[u8]>) = match self {
            Frame::Hello {
                version,
                note,
                token,
            } => (HELLO, [&[*version][..], note, token].concat().into()),
            Frame::Sv(b) => (SV, b.as_slice().into()),
            Frame::Update(b) => (UPDATE, b.as_slice().into()),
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
        SV => Incoming::Sv(p.to_vec()),
        UPDATE => Incoming::Update(decode_update(p).map_err(|e: CollabError| e.to_string())?),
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

fn encode_presence(p: &Presence) -> Vec<u8> {
    let name = clean_name(&p.name);
    let mut out = Vec::with_capacity(64);
    out.extend_from_slice(&p.id.to_le_bytes());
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
    let id = u64::from_le_bytes(p.get(..8).ok_or_else(bad)?.try_into().map_err(|_| bad())?);
    let (&n, rest) = p[8..].split_first().ok_or_else(bad)?;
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
    Ok(Presence { id, name, sel })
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
    pub name: String,
    pub addr: Vec<u8>,
}

impl Ticket {
    pub fn encode(&self) -> String {
        let name = &self.name.as_bytes()[..self.name.len().min(255)];
        let mut b = Vec::with_capacity(34 + name.len() + self.addr.len());
        b.extend_from_slice(&self.note);
        b.extend_from_slice(&self.token);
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
        let hex = s
            .trim()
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
        let n = *b.get(32).ok_or(tr("the ticket is cut"))? as usize;
        if b.len() < 33 + n + 1 {
            return Err(tr("the ticket is cut").into());
        }
        let mut note = [0; 16];
        let mut token = [0; 16];
        note.copy_from_slice(&b[..16]);
        token.copy_from_slice(&b[16..32]);
        let name = String::from_utf8_lossy(&b[33..33 + n]).into_owned();
        Ok(Ticket {
            note,
            token,
            name,
            addr: b[33 + n..].to_vec(),
        })
    }
}

pub fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut b = [0; N];
    getrandom::fill(&mut b).map_err(|e| format!("no random numbers: {e}"))?;
    Ok(b)
}

pub fn create_guest_file(dir: &std::path::Path, name: &str) -> std::io::Result<std::path::PathBuf> {
    let clean: String = name
        .chars()
        .filter(|c| !c.is_control() && !r#"/\:*?"<>|"#.contains(*c))
        .collect();
    let clean = clean.trim().trim_end_matches('.').trim();
    let p = std::path::Path::new(clean);
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| matches!(e.to_ascii_lowercase().as_str(), "md" | "markdown" | "typ"));
    let stem = match ext {
        Some(_) => p.file_stem().and_then(|s| s.to_str()).unwrap_or(""),
        None => clean,
    };
    let stem = if stem.is_empty() || is_device_name(stem) || stem.starts_with('.') {
        "Shared note"
    } else {
        stem
    };
    let stem: String = stem.chars().take(100).collect();
    let ext = ext.unwrap_or("md");
    for i in 1..1000 {
        let p = dir.join(if i == 1 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem} {i}.{ext}")
        });
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&p)
        {
            Ok(_) => return Ok(p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "no free file name",
    ))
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
        let sv = Frame::Sv(vec![0]).encode();
        assert!(matches!(decode(&sv[4..]), Ok(Incoming::Sv(v)) if v == [0]));
        let r = Frame::Refused("no\u{7}pe".into()).encode();
        assert!(matches!(decode(&r[4..]), Ok(Incoming::Refused(s)) if s == "nope"));
        let l = Frame::Left(7).encode();
        assert!(matches!(decode(&l[4..]), Ok(Incoming::Left(7))));
        assert!(frame_len(u32::MAX.to_le_bytes()).is_err());
        assert!(frame_len([0; 4]).is_err());
        for body in [
            &[][..],
            &[9, 1, 2],
            &[HELLO, 1],
            &[UPDATE, 0xff, 0xff, 0xff],
            &[LEFT, 1, 2, 3],
        ] {
            assert!(decode(body).is_err(), "{body:?}");
        }
    }

    #[test]
    fn presence_round_trips_and_hostile_bodies_are_errors() {
        let mut d = crate::docs::Doc::scratch("héllo");
        d.share().expect("share");
        let (a, h) = (
            d.collab_sticky(1).expect("pos"),
            d.collab_sticky(d.text.len()).expect("end"),
        );
        let p = Presence {
            id: 42,
            name: "Ann\u{7}e".into(),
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
            sel: None,
        })
        .encode();
        let Ok(Incoming::Presence(q)) = decode(&none[4..]) else {
            panic!("presence")
        };
        assert_eq!(
            (q.name.chars().count(), q.sel),
            (MAX_NAME, None),
            "names are cut"
        );
        assert_eq!(clean_name(" \u{1b}\n "), "Guest");
        assert_eq!(clean_name("\u{202E}evE\u{200B}\u{FEFF}\u{2066}"), "evE");
        assert_eq!(clean_name("\u{200F}\u{2060}"), "Guest");
        for me in 0..64u64 {
            for id in 0..64u64 {
                assert_ne!(peer_color(id, me, []), color_of(me), "{id} {me}");
            }
        }
        let peers: Vec<u64> = (1..=7).map(|i| i * 8).collect();
        let mut seen: Vec<[u8; 3]> = peers
            .iter()
            .map(|&p| peer_color(p, 0, peers.iter().copied()))
            .collect();
        seen.push(color_of(0));
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), 8, "up to eight people get eight colours");
        assert_eq!(
            peer_color(8, 0, peers.iter().copied()),
            peer_color(8, 0, peers[..2].iter().copied()),
            "stable as others come and go above"
        );
        let mut big = vec![PRESENCE];
        big.extend([0; 8]);
        big.push(0);
        big.extend(vec![0; MAX_PRESENCE]);
        let mut trailing = b[4..].to_vec();
        trailing.push(0);
        let mut garbage = vec![PRESENCE];
        garbage.extend([0; 8]);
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
            name: "Plan ü.md".into(),
            addr: vec![1, 2, 3],
        };
        assert_eq!(Ticket::parse(&format!("  {}\n", t.encode())), Ok(t.clone()));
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
        let mut sv = Frame::Sv(vec![0; 33]).encode();
        assert!(check_hello(&sv, &auth).is_err());
        sv.truncate(10);
        assert!(check_hello(&sv, &auth).is_err());
    }

    #[test]
    fn guest_paths_stay_in_the_folder_and_never_overwrite() {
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
            ("draft.txt", "draft.txt.md"),
            ("a\u{0}b. ", "ab.md"),
            ("a€", "a€.md"),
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
    }
}
