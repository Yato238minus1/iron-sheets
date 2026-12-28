use super::sheet::{MAX_CELLS, MAX_TEXT};
use super::{Error, Source, damaged};
use rustc_hash::FxHashSet;
use std::io::{BufReader, Cursor, Read, Write};

const MAX_FILE: u64 = 64 << 20;
const MAX_CONTINUED: usize = 20_000;

const FORMULA: u16 = 0x0006;
const EOF: u16 = 0x000A;
const EXTERN_SHEET: u16 = 0x0017;
const NAME: u16 = 0x0018;
const FILE_PASS: u16 = 0x002F;
const CONTINUE: u16 = 0x003C;
const SHEET: u16 = 0x0085;
const MUL_RK: u16 = 0x00BD;
const RICH_LABEL: u16 = 0x00D6;
const STRINGS: u16 = 0x00FC;
const LABEL_SST: u16 = 0x00FD;
const NUMBER: u16 = 0x0203;
const LABEL: u16 = 0x0204;
const BOOL_ERR: u16 = 0x0205;
const TEXT_RESULT: u16 = 0x0207;
const ARRAY: u16 = 0x0221;
const RK: u16 = 0x027E;
const SHARED: u16 = 0x04BC;
const BEGIN: u16 = 0x0809;
const IGNORED: u16 = 0xFFFF;

fn u16_at(b: &[u8], at: usize) -> usize {
    b.get(at..at + 2)
        .map_or(0, |b| usize::from(u16::from_le_bytes([b[0], b[1]])))
}

fn u32_at(b: &[u8], at: usize) -> usize {
    u16_at(b, at) | u16_at(b, at + 2) << 16
}

struct Records {
    at: usize,
}

impl Records {
    fn next(&mut self, b: &[u8]) -> Option<(usize, u16, std::ops::Range<usize>)> {
        let at = self.at;
        let from = at + 4;
        let to = from + u16_at(b, at + 2);
        (to <= b.len()).then(|| {
            self.at = to;
            (at, u16_at(b, at) as u16, from..to)
        })
    }
}

struct Pieces<'a> {
    now: &'a [u8],
    next: std::vec::IntoIter<&'a [u8]>,
}

impl<'a> Pieces<'a> {
    fn more(&mut self) -> bool {
        self.next.next().map(|n| self.now = n).is_some()
    }

    fn take(&mut self, n: usize) -> &'a [u8] {
        let (a, b) = self.now.split_at(n.min(self.now.len()));
        self.now = b;
        a
    }

    fn skip(&mut self, mut n: usize) -> Option<()> {
        while n > 0 {
            if self.now.is_empty() && !self.more() {
                return None;
            }
            n -= self.take(n).len();
        }
        Some(())
    }

    fn string(&mut self) -> Option<usize> {
        let head = self.take(3);
        let (len, flags) = (u16_at(head, 0), *head.get(2)?);
        let runs = if flags & 8 == 0 {
            0
        } else {
            u16_at(self.take(2), 0)
        };
        let extra = if flags & 4 == 0 {
            0
        } else {
            u32_at(self.take(4), 0)
        };
        let (mut left, mut wide) = (len, flags & 1 != 0);
        while left > 0 {
            let size = 1 + usize::from(wide);
            let n = (self.now.len() / size).min(left);
            self.take(n * size);
            left -= n;
            if left > 0 {
                self.more().then_some(())?;
                wide = self.take(1).first()? & 1 != 0;
            }
        }
        self.skip(runs * 4 + extra)?;
        Some(len)
    }
}

fn strings(b: &[u8], first: std::ops::Range<usize>) -> Result<Vec<usize>, Error> {
    let mut parts = Vec::new();
    let mut ahead = Records { at: first.end };
    while let Some((_, CONTINUE, d)) = ahead.next(b) {
        parts.push(&b[d]);
    }
    if parts.len() > MAX_CONTINUED {
        return Err(Error::TooLarge);
    }
    let mut p = Pieces {
        now: &b[first],
        next: parts.into_iter(),
    };
    p.take(8);
    let mut out = Vec::new();
    while !p.now.is_empty() || p.more() {
        if out.len() == MAX_CELLS {
            return Err(Error::TooLarge);
        }
        let len = if p.now.is_empty() {
            Some(0)
        } else {
            p.string()
        };
        out.push(len.ok_or_else(|| damaged("the shared strings are cut off"))?);
    }
    Ok(out)
}

fn tame(b: &mut [u8]) -> Result<(), Error> {
    let mut sheets = FxHashSet::default();
    let mut shared = Vec::new();
    let mut records = Records { at: 0 };
    while let Some((at, kind, d)) = records.next(b) {
        match kind {
            FILE_PASS => return Err(Error::Encrypted),
            SHEET if !sheets.insert(u32_at(b, d.start)) => return Err(Error::TooLarge),
            NAME | EXTERN_SHEET => b[at..at + 2].copy_from_slice(&IGNORED.to_le_bytes()),
            STRINGS => shared = strings(b, d)?,
            EOF => break,
            _ => {}
        }
    }
    let (mut walked, mut cells, mut text) = (0, 0, 0);
    for at in sheets {
        let mut records = Records { at };
        let (mut begun, mut inner) = (false, 0);
        while let Some((at, kind, d)) = records.next(b) {
            walked += d.len() + 4;
            if inner > 0 {
                match kind {
                    BEGIN => inner += 1,
                    EOF => inner -= 1,
                    _ => {}
                }
                continue;
            }
            let data = &mut b[d];
            match kind {
                BEGIN if begun => inner = 1,
                BEGIN => begun = true,
                EOF => break,
                MUL_RK => cells += data.len() / 6,
                NUMBER | RK | BOOL_ERR => cells += 1,
                LABEL_SST => {
                    cells += 1;
                    text += shared.get(u32_at(data, 6)).unwrap_or(&0);
                }
                LABEL | RICH_LABEL => {
                    cells += 1;
                    text += u16_at(data, 6);
                }
                TEXT_RESULT => {
                    cells += 1;
                    text += u16_at(data, 0);
                }
                SHARED | ARRAY => b[at..at + 2].copy_from_slice(&IGNORED.to_le_bytes()),
                FORMULA if data.len() >= 22 => {
                    cells += 1;
                    data[20..22].fill(0);
                    if data[12..14] != [0xFF; 2] {
                        b[at..at + 2].copy_from_slice(&NUMBER.to_le_bytes());
                    }
                }
                _ => {}
            }
            if walked > 2 * b.len() || cells > MAX_CELLS || text > MAX_TEXT / 2 {
                return Err(Error::TooLarge);
            }
        }
    }
    Ok(())
}

pub fn checked(file: Source) -> Result<Vec<u8>, Error> {
    if file.file.metadata()?.len() > MAX_FILE {
        return Err(Error::TooLarge);
    }
    let mut old = cfb::CompoundFile::open(BufReader::new(file)).map_err(damaged)?;
    if old.exists("/EncryptedPackage") {
        return Err(Error::Encrypted);
    }
    let name = ["/Workbook", "/Book"]
        .into_iter()
        .find(|n| old.is_stream(n));
    let name = name.ok_or_else(|| damaged("no workbook"))?;
    let mut data = Vec::new();
    let stream = old.open_stream(name).map_err(damaged)?;
    stream
        .take(MAX_FILE)
        .read_to_end(&mut data)
        .map_err(damaged)?;
    tame(&mut data)?;
    let mut new = cfb::CompoundFile::create(Cursor::new(Vec::new()))?;
    new.create_stream("/Workbook")?.write_all(&data)?;
    new.flush()?;
    Ok(new.into_inner().into_inner())
}
