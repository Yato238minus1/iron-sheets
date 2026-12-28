use super::{Session, new_file, scratch_name};
use crate::collab::wire::{self, Frame};
use crate::i18n::tr;
use crossbeam_channel::{Receiver, Sender, TryRecvError};
use sha2::Digest;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::JoinHandle;

pub const MAX_BLOBS: usize = 500;
const MAX_TOTAL: usize = 512 << 20;
const MAX_WAITING: usize = 4 * wire::MAX_BLOB;
const MAX_SVG: usize = 4 << 20;
const MAX_SVG_NODES: u32 = 500_000;
const MAX_SVG_QUOTES: usize = 512;
const MAX_SVG_NAMESPACES: usize = 256;

pub struct Blob {
    pub rel: String,
    pub path: PathBuf,
}

pub struct Wrote {
    pub rel: String,
    pub done: Result<PathBuf, String>,
}

struct Writer {
    tx: Sender<(String, Vec<u8>)>,
    rx: Receiver<Wrote>,
    stop: Arc<AtomicBool>,
    waiting: Arc<AtomicUsize>,
    thread: JoinHandle<Taken>,
}

#[derive(Default)]
pub struct Blobs {
    pub list: Vec<Blob>,
    pub past: Vec<PathBuf>,
    pub waker: Option<Arc<dyn crate::platform::Waker>>,
    load: Option<(u64, usize, Receiver<Frame>)>,
    writer: Option<Writer>,
    unwritten: Vec<Wrote>,
    #[cfg(test)]
    pub no_thread: bool,
    pub stopped: Vec<JoinHandle<Taken>>,
}

pub fn sendable(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| wire::blob_ext(n).is_some())
}

impl Session {
    pub(super) fn blob_changed(&mut self, path: &Path) {
        if scratch_name(path)
            || !std::fs::symlink_metadata(path)
                .is_ok_and(|m| m.is_file() && m.len() <= wire::MAX_BLOB as u64)
        {
            return;
        }
        let Some(rel) =
            wire::rel_of(&self.path, path).filter(|r| !r.split('/').any(|c| c.starts_with('.')))
        else {
            return;
        };
        let list = &mut self.blobs.list;
        let i = match list.iter().position(|b| b.path == path) {
            Some(i) => i,
            None if list.len() >= MAX_BLOBS => return,
            None => {
                list.push(Blob {
                    rel,
                    path: path.to_path_buf(),
                });
                list.len() - 1
            }
        };
        for r in self.remotes.iter_mut().filter(|r| !r.blobs.contains(&i)) {
            r.blobs.push_back(i);
        }
    }

    pub(super) fn send_blobs(&mut self) -> bool {
        if let Some((to, i, rx)) = &self.blobs.load {
            let (to, i) = (*to, *i);
            match rx.try_recv() {
                Ok(frame) => {
                    let room = self
                        .link
                        .as_ref()
                        .is_some_and(|l| l.queued(to) <= super::SV_BUDGET);
                    if let Some(r) = self.remotes.iter_mut().find(|r| r.link == to) {
                        r.blob_sent = room;
                        if room {
                            self.send_to(to, &frame);
                        } else {
                            r.blobs.push_front(i);
                        }
                    }
                }
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => {}
            }
            self.blobs.load = None;
        }
        let Some(link) = &self.link else {
            return false;
        };
        let free = |r: &&mut super::Remote| {
            !r.blobs.is_empty() && !r.blob_sent && link.queued(r.link) == 0
        };
        if let Some(r) = self.remotes.iter_mut().find(free)
            && let Some(i) = r.blobs.pop_front()
            && let Some(b) = self.blobs.list.get(i)
        {
            let (root, rel, path) = (self.path.clone(), b.rel.clone(), b.path.clone());
            let (tx, rx) = crossbeam_channel::bounded(1);
            let read = move || {
                if let Some(b) = read_inside(&root, &path) {
                    let _ = tx.send(Frame::File(rel, b));
                }
            };
            let name = "iron-sheets-share-read".into();
            if std::thread::Builder::new().name(name).spawn(read).is_ok() {
                self.blobs.load = Some((r.link, i, rx));
            }
        }
        self.blobs.load.is_some()
            || self
                .remotes
                .iter()
                .any(|r| !r.blobs.is_empty() && !r.blob_sent)
    }
}

fn read_inside(root: &Path, path: &Path) -> Option<Vec<u8>> {
    let up = path.parent()?.strip_prefix(root).ok()?;
    let mut dir = root.to_path_buf();
    for c in up {
        dir.push(c);
        if !std::fs::symlink_metadata(&dir).ok()?.is_dir() {
            return None;
        }
    }
    read(path)
}

fn read(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    if !std::fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let mut b = Vec::new();
    let max = wire::MAX_BLOB as u64;
    let f = std::fs::File::open(path).ok()?;
    f.take(max + 1).read_to_end(&mut b).ok()?;
    (b.len() as u64 <= max).then_some(b)
}

fn cost(rel: &str, bytes: &[u8]) -> usize {
    bytes.len() + rel.len() + 64
}

impl Blobs {
    pub fn write(&mut self, root: &Path, rel: String, bytes: Vec<u8>) -> bool {
        if self.writer.is_none() {
            match self.spawn(root.to_path_buf()) {
                Ok(w) => self.writer = Some(w),
                Err(e) => {
                    let done = Err(e.to_string());
                    self.unwritten.push(Wrote { rel, done });
                    if let Some(w) = &self.waker {
                        w.wake();
                    }
                    return true;
                }
            }
        }
        let Some(w) = &self.writer else {
            return true;
        };
        let n = cost(&rel, &bytes);
        if w.waiting.fetch_add(n, Ordering::Relaxed) + n > MAX_WAITING {
            w.waiting.fetch_sub(n, Ordering::Relaxed);
            return false;
        }
        let _ = w.tx.send((rel, bytes));
        true
    }

    fn spawn(&self, root: PathBuf) -> std::io::Result<Writer> {
        #[cfg(test)]
        if self.no_thread {
            return Err(std::io::Error::other("no thread"));
        }
        let (tx, jobs) = crossbeam_channel::unbounded::<(String, Vec<u8>)>();
        let (out, rx) = crossbeam_channel::unbounded();
        let (stop, waiting) = (
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicUsize::new(0)),
        );
        let (stopped, left, waker) = (stop.clone(), Arc::clone(&waiting), self.waker.clone());
        let thread = std::thread::Builder::new()
            .name("iron-sheets-share-write".into())
            .spawn(move || {
                let mut taken = Taken::default();
                for (rel, bytes) in jobs {
                    if stopped.load(Ordering::Relaxed) {
                        break;
                    }
                    let done = taken.write(&root, &rel, &bytes);
                    left.fetch_sub(cost(&rel, &bytes), Ordering::Relaxed);
                    let _ = out.send(Wrote { rel, done });
                    if let Some(w) = &waker {
                        w.wake();
                    }
                }
                taken
            })?;
        Ok(Writer {
            tx,
            rx,
            stop,
            waiting,
            thread,
        })
    }

    pub fn written(&mut self) -> Vec<Wrote> {
        let mut all = std::mem::take(&mut self.unwritten);
        all.extend(self.writer.iter().flat_map(|w| w.rx.try_iter()));
        all
    }

    pub fn stop(&mut self) -> Vec<JoinHandle<Taken>> {
        if let Some(w) = self.writer.take() {
            w.stop.store(true, Ordering::Relaxed);
            self.stopped.push(w.thread);
        }
        std::mem::take(&mut self.stopped)
    }
}

type Hash = [u8; 32];

fn hash(b: &[u8]) -> Hash {
    sha2::Sha256::digest(b).into()
}

#[derive(Default)]
pub struct Taken {
    files: std::collections::HashMap<PathBuf, (usize, Hash)>,
    dirs: Vec<PathBuf>,
}

#[derive(Default)]
pub struct Cleaned {
    pub dirs: Vec<PathBuf>,
    pub kept: usize,
    pub failed: Option<(PathBuf, String)>,
}

impl Taken {
    pub fn delete(self, out: &mut Cleaned) {
        for (path, (_, old)) in self.files {
            if std::fs::symlink_metadata(&path).is_err() {
                continue;
            }
            if read(&path).is_none_or(|b| hash(&b) != old) {
                out.kept += 1;
            } else if let Err(e) = std::fs::remove_file(&path) {
                out.failed = Some((path, e.to_string()));
            }
        }
        out.dirs.extend(self.dirs);
    }

    fn write(&mut self, root: &Path, rel: &str, bytes: &[u8]) -> Result<PathBuf, String> {
        let path = wire::plain_path(root, rel).ok_or_else(|| format!("bad path {rel:?}"))?;
        let ext = wire::blob_ext(rel).ok_or_else(|| tr("not an image or a PDF"))?;
        if bytes.len() > wire::MAX_BLOB || (ext == "svg" && bytes.len() > MAX_SVG) {
            return Err(tr("too large").into());
        }
        check(ext, bytes)?;
        let own = self.files.get(&path).copied();
        let total: usize = self.files.values().map(|f| f.0).sum();
        let total = total - own.map_or(0, |f| f.0);
        if total + bytes.len() > MAX_TOTAL || (own.is_none() && self.files.len() >= MAX_BLOBS) {
            return Err(tr("too many files").into());
        }
        let new = hash(bytes);
        let there = own.filter(|_| std::fs::symlink_metadata(&path).is_ok());
        if let Some((_, old)) = there {
            if read(&path).is_none_or(|b| hash(&b) != old) {
                return Err(
                    tr("you changed this file, so the host's version is not taken in").into(),
                );
            }
            if old == new {
                return Ok(path);
            }
        } else {
            new_file(root, &path, &mut self.dirs)?;
        }
        if let Err(e) = iron_sheets_core::textio::atomic_write(&path, bytes) {
            if there.is_none() && std::fs::remove_file(&path).is_ok() {
                self.files.remove(&path);
            }
            return Err(e.to_string());
        }
        self.files.insert(path.clone(), (bytes.len(), new));
        Ok(path)
    }
}

fn check(ext: &str, b: &[u8]) -> Result<(), String> {
    let fits = match ext {
        "png" => b.starts_with(b"\x89PNG\r\n\x1a\n"),
        "jpg" | "jpeg" => b.starts_with(b"\xff\xd8\xff"),
        "gif" => b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a"),
        "webp" => b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP"),
        "pdf" => b.starts_with(b"%PDF-"),
        "svg" => {
            return if safe_svg(b) {
                Ok(())
            } else {
                Err(
                    tr("not a plain SVG image (scripts, links to other places and tags with hundreds of attributes are refused)")
                        .into(),
                )
            };
        }
        _ => false,
    };
    if fits {
        Ok(())
    } else {
        Err(tr("the content does not match the file type").into())
    }
}

fn safe_svg(b: &[u8]) -> bool {
    const SVG: &str = "http://www.w3.org/2000/svg";
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        nodes_limit: MAX_SVG_NODES,
        ..Default::default()
    };
    let Ok(text) = std::str::from_utf8(b) else {
        return false;
    };
    let declared = text.split("?>").next().filter(|d| d.starts_with("<?xml"));
    if text.contains("<!ENTITY")
        || text.contains("<!ATTLIST")
        || text.matches("xmlns").count() > MAX_SVG_NAMESPACES
        || text
            .split('<')
            .any(|tag| tag.matches(['"', '\'']).count() > MAX_SVG_QUOTES)
        || declared.is_some_and(|d| {
            let d = d.to_ascii_lowercase();
            d.contains("encoding") && !d.contains("utf-8")
        })
    {
        return false;
    }
    let Ok(doc) = roxmltree::Document::parse_with_options(text, options) else {
        return false;
    };
    doc.root_element().has_tag_name((SVG, "svg"))
        && doc.descendants().all(|n| {
            if !n.is_element() {
                return n.pi().is_none_or(|p| !p.target.contains("stylesheet"));
            }
            let tag = n.tag_name();
            let foreign = tag.namespace() == Some("http://www.w3.org/1999/xhtml");
            let name = tag.name().to_ascii_lowercase();
            let css = || {
                n.children()
                    .filter_map(|t| t.text().filter(|_| t.is_text()))
                    .collect::<String>()
            };
            let style =
                name != "style" || (!n.children().any(|c| c.is_element()) && local_style(&css()));
            let active = ["script", "foreignobject", "handler", "listener"];
            !foreign && !active.contains(&name.as_str()) && style && n.attributes().all(plain_attr)
        })
}

fn plain_attr(a: roxmltree::Attribute<'_, '_>) -> bool {
    let name = a.name().to_ascii_lowercase();
    let value: String = a
        .value()
        .chars()
        .filter(|c| !c.is_whitespace() && !c.is_control())
        .collect::<String>()
        .to_ascii_lowercase();
    let local = |v: &str| {
        v.is_empty()
            || v.starts_with('#')
            || ["png", "jpeg", "jpg", "gif", "webp"].iter().any(|t| {
                v.strip_prefix("data:image/")
                    .is_some_and(|r| r.starts_with(t))
            })
    };
    !name.starts_with("on")
        && !value.contains("javascript:")
        && (!matches!(name.as_str(), "href" | "src") || local(&value))
        && !(name == "attributename" && value.ends_with("href"))
        && name != "base"
        && (a.namespace().is_some() || local_css(&value))
        && (name != "style" || local_style(&value))
}

fn local_style(css: &str) -> bool {
    let schemes = ["http:", "https:", "file:"];
    let bare: String = css.chars().filter(|c| !c.is_whitespace()).collect();
    let bare = bare.to_ascii_lowercase();
    local_css(&bare) && !schemes.iter().any(|s| bare.contains(s))
}

fn local_css(css: &str) -> bool {
    let css: String = css
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '"' | '\''))
        .collect::<String>()
        .to_ascii_lowercase();
    !css.contains('\\')
        && !css.contains("//")
        && !css.contains("@import")
        && !css.contains("image-set(")
        && css
            .match_indices("url(")
            .map(|(i, m)| &css[i + m.len()..])
            .all(|to| to.starts_with('#') || to.starts_with("data:"))
}

#[cfg(test)]
mod tests;
