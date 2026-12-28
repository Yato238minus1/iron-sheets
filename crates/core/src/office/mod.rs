mod biff;
pub mod document;
#[cfg(test)]
mod fixture;
mod numfmt;
pub mod sheet;

use crate::FileKind;
use roxmltree::Node;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const MAX_UNZIPPED: u64 = 256 << 20;
const MAX_TREE: u64 = 64 << 20;
const MAX_SMALL_PART: u64 = 16 << 20;
const MAX_MEDIA: u64 = 64 << 20;
const MAX_ENTRIES: usize = 20_000;
const MAX_NODES: usize = 2_000_000;
const MAX_ATTRS: usize = 3_000_000;
const MAX_TAG_ATTRS: usize = 256;
const MAX_NAMESPACES: usize = 512;
const MAX_NAMESPACE_COPIES: usize = 16 << 20;
const MAX_DEPTH: usize = 256;
const MAX_NAME: usize = 4096;

pub type Stop = Arc<AtomicBool>;

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    TooLarge,
    Encrypted,
    Damaged(String),
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

fn damaged(e: impl std::fmt::Display) -> Error {
    Error::Damaged(e.to_string())
}

fn go_on(stop: &Stop) -> io::Result<()> {
    if stop.load(Ordering::Relaxed) {
        return Err(io::Error::other("stopped"));
    }
    Ok(())
}

struct Source {
    file: File,
    stop: Stop,
    left: u64,
}

impl Source {
    fn open(path: &Path, stop: &Stop) -> io::Result<Source> {
        Ok(Source {
            file: File::open(path)?,
            stop: stop.clone(),
            left: u64::MAX,
        })
    }

    fn read_each_part_once(mut self) -> io::Result<Source> {
        self.left = self.file.metadata()?.len().saturating_mul(4) + (4 << 20);
        Ok(self)
    }
}

impl Read for Source {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        go_on(&self.stop)?;
        let n = self.file.read(buf)?;
        self.left = self
            .left
            .checked_sub(n as u64)
            .ok_or_else(|| io::Error::other("the same part is used too often"))?;
        Ok(n)
    }
}

impl Seek for Source {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.file.seek(to)
    }
}

struct Zip {
    files: zip::ZipArchive<BufReader<Source>>,
    left: u64,
}

fn guarded<T>(f: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
        .unwrap_or_else(|_| Err(damaged("the reader gave up")))
}

fn is_xml(name: &str) -> bool {
    name.ends_with(".xml") || name.ends_with(".rels")
}

fn limit(name: &str) -> u64 {
    let name = name.to_ascii_lowercase();
    if name.ends_with("sharedstrings.xml") || name.ends_with("document.xml") {
        MAX_TREE
    } else if !is_xml(&name) || name.contains("worksheets/") || name.ends_with("content.xml") {
        MAX_UNZIPPED
    } else {
        MAX_SMALL_PART
    }
}

fn open_zip(path: &Path, stop: &Stop, every_part: bool) -> Result<Zip, Error> {
    let mut file = Source::open(path, stop)?;
    let mut magic = [0; 4];
    let n = file.read(&mut magic)?;
    if magic[..n] == [0xD0, 0xCF, 0x11, 0xE0] {
        return Err(Error::Encrypted);
    }
    file.rewind()?;
    let files = zip::ZipArchive::new(BufReader::new(file)).map_err(damaged)?;
    let left = MAX_UNZIPPED;
    let mut zip = Zip { files, left };
    if zip.files.len() > MAX_ENTRIES {
        return Err(Error::TooLarge);
    }
    let mut left = MAX_UNZIPPED;
    for i in 0..zip.files.len() {
        let entry = zip.files.by_index(i).map_err(damaged)?;
        let name = entry.name().map_err(damaged)?.into_owned();
        if !every_part && !is_xml(&name.to_ascii_lowercase()) {
            continue;
        }
        let max = limit(&name).min(left);
        let size = io::copy(&mut entry.take(max + 1), &mut io::sink()).map_err(damaged)?;
        if size > max {
            return Err(Error::TooLarge);
        }
        left -= size;
    }
    let manifest = part(&mut zip, "META-INF/manifest.xml")?;
    if manifest.is_some_and(|m| m.contains("encryption-data")) {
        return Err(Error::Encrypted);
    }
    Ok(zip)
}

fn part(zip: &mut Zip, name: &str) -> Result<Option<String>, Error> {
    if zip.files.index_for_name(name).is_none() {
        return Ok(None);
    }
    let mut text = String::new();
    let entry = zip.files.by_name(name).map_err(damaged)?;
    let max = limit(name).min(MAX_TREE).min(zip.left);
    let mut entry = entry.take(max + 1);
    entry.read_to_string(&mut text).map_err(damaged)?;
    if text.len() as u64 > max {
        return Err(Error::TooLarge);
    }
    zip.left -= text.len() as u64;
    Ok(Some(text))
}

fn scan(xml: &str) -> Result<(), Error> {
    let count = |b| xml.bytes().filter(|x| *x == b).count();
    if count(b'<') > MAX_NODES || count(b'=') > MAX_ATTRS {
        return Err(Error::TooLarge);
    }
    let mut open = vec![0];
    let mut copies = 0;
    let mut rest = xml;
    while let Some(at) = rest.find('<') {
        rest = &rest[at..];
        let aside = [("<!--", "-->"), ("<![CDATA[", "]]>"), ("<?", "?>")];
        if let Some((from, to)) = aside.iter().find(|a| rest.starts_with(a.0)) {
            rest = &rest[from.len()..];
            let Some(end) = rest.find(to) else { break };
            rest = &rest[end + to.len()..];
            continue;
        }
        if rest.starts_with("</") {
            open.truncate(open.len().max(2) - 1);
            rest = &rest[2..];
            continue;
        }
        let (mut quote, mut attrs, mut end) = (None, 0, rest.len());
        for (i, b) in rest.bytes().enumerate() {
            match b {
                b'"' | b'\'' if quote == Some(b) => quote = None,
                _ if quote.is_some() => {}
                b'"' | b'\'' => quote = Some(b),
                b'=' => attrs += 1,
                b'>' => {
                    end = i;
                    break;
                }
                _ => {}
            }
        }
        let tag = &rest[..end];
        rest = &rest[end..];
        if attrs > MAX_TAG_ATTRS {
            return Err(Error::TooLarge);
        }
        let own = tag.matches("xmlns").count();
        let all = open.last().map_or(0, |n| n + own);
        if own > 0 {
            copies += all;
        }
        if all > MAX_NAMESPACES || copies > MAX_NAMESPACE_COPIES {
            return Err(Error::TooLarge);
        }
        if !tag.ends_with('/') {
            open.push(all);
        }
        if open.len() > MAX_DEPTH {
            return Err(damaged("nested too deeply"));
        }
    }
    Ok(())
}

fn tree(xml: &str) -> Result<roxmltree::Document<'_>, Error> {
    scan(xml)?;
    roxmltree::Document::parse(xml).map_err(damaged)
}

type El<'a> = Node<'a, 'a>;

fn is(n: El<'_>, name: &str) -> bool {
    n.is_element() && n.tag_name().name() == name
}

fn attr<'a>(n: El<'a>, name: &str) -> Option<&'a str> {
    n.attributes().find(|a| a.name() == name).map(|a| a.value())
}

fn archive_of(path: &Path) -> Option<&Path> {
    path.ancestors()
        .skip(1)
        .find(|a| FileKind::from_path(a) == FileKind::Document && a.is_file())
}

pub fn is_inside(path: &Path) -> bool {
    archive_of(path).is_some()
}

pub fn media(path: &Path) -> Option<io::Result<Vec<u8>>> {
    let archive = archive_of(path)?;
    let inner = path.strip_prefix(archive).ok()?;
    let name: Vec<_> = inner.iter().map(|c| c.to_string_lossy()).collect();
    let read = || -> io::Result<Vec<u8>> {
        let file = Source::open(archive, &Stop::default())?;
        let mut zip = zip::ZipArchive::new(BufReader::new(file))?;
        let mut data = Vec::new();
        let entry = zip.by_name(&name.join("/"))?;
        entry.take(MAX_MEDIA + 1).read_to_end(&mut data)?;
        if data.len() as u64 > MAX_MEDIA {
            return Err(io::Error::other("too large"));
        }
        Ok(data)
    };
    Some(read())
}

#[cfg(test)]
mod tests;
