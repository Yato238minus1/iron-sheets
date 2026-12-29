use crossbeam_channel::{Receiver, Sender, unbounded};
use egui::ColorImage;
pub use iron_sheets_app_core::command::attachment_dir;
use std::io::Write;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub struct Done {
    pub note: PathBuf,
    pub dir: PathBuf,
    pub caret: Range<usize>,
    pub version: u64,
    pub res: Result<String, String>,
}

pub struct Pasting {
    tx: Sender<Done>,
    pub rx: Receiver<Done>,
}

impl Default for Pasting {
    fn default() -> Self {
        let (tx, rx) = unbounded();
        Pasting { tx, rx }
    }
}

impl Pasting {
    pub fn start(
        &self,
        ctx: &egui::Context,
        img: Arc<ColorImage>,
        dir: PathBuf,
        note: PathBuf,
        caret: Range<usize>,
        version: u64,
    ) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let res = write_png(&dir, &img, &now_stamp());
            let _ = tx.send(Done {
                note,
                dir,
                caret,
                version,
                res,
            });
            crate::platform_egui::wake_root(&ctx);
        });
    }
}

fn now_stamp() -> String {
    chrono::Local::now().format("%Y%m%d%H%M%S").to_string()
}

fn write_png(dir: &Path, img: &ColorImage, stamp: &str) -> Result<String, String> {
    let mut png = Vec::new();
    let [w, h] = img.resolution();
    let rgba: Vec<u8> = img
        .pixels()
        .iter()
        .flat_map(egui::Color32::to_srgba_unmultiplied)
        .collect();
    let buf = image::RgbaImage::from_raw(w as u32, h as u32, rgba).ok_or("bad image size")?;
    buf.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    write_bytes(dir, &png, "png", stamp).map(|w| w.0)
}

fn write_bytes(dir: &Path, bytes: &[u8], ext: &str, stamp: &str) -> Result<(String, bool), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    if let Some(name) = same_file(dir, bytes, ext) {
        return Ok((name, false));
    }
    for n in 0..1000 {
        let name = if n == 0 {
            format!("Pasted image {stamp}.{ext}")
        } else {
            format!("Pasted image {stamp} {n}.{ext}")
        };
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dir.join(&name))
        {
            Ok(mut f) => {
                let r = f.write_all(bytes);
                drop(f);
                if let Err(e) = r {
                    let _ = std::fs::remove_file(dir.join(&name));
                    return Err(e.to_string());
                }
                return Ok((name, true));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("{}: {e}", dir.join(&name).display())),
        }
    }
    Err("no free file name".into())
}

fn same_file(dir: &Path, bytes: &[u8], ext: &str) -> Option<String> {
    let len = bytes.len() as u64;
    std::fs::read_dir(dir).ok()?.flatten().find_map(|e| {
        let name = e.file_name().into_string().ok()?;
        let fits = name.to_ascii_lowercase().ends_with(&format!(".{ext}"))
            && e.metadata().is_ok_and(|m| m.is_file() && m.len() == len);
        (fits && std::fs::read(e.path()).is_ok_and(|b| b == bytes)).then_some(name)
    })
}

const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "avif"];
const MAX_IMAGE: u64 = 64 << 20;

fn is_kind(bytes: &[u8], ext: &str) -> bool {
    use image::ImageFormat as F;
    if ext == "svg" {
        let head = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]).to_ascii_lowercase();
        return head.contains("<svg");
    }
    let want = match ext {
        "png" => F::Png,
        "jpg" | "jpeg" => F::Jpeg,
        "gif" => F::Gif,
        "webp" => F::WebP,
        "bmp" => F::Bmp,
        "avif" => F::Avif,
        _ => return false,
    };
    image::guess_format(bytes).is_ok_and(|f| f == want)
}

fn too_small(bytes: &[u8]) -> bool {
    bytes.len() < 64
        || image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .ok()
            .and_then(|r| r.into_dimensions().ok())
            .is_some_and(|(w, h)| u64::from(w) * u64::from(h) <= 4)
}

struct Source {
    bytes: Vec<u8>,
    ext: String,
    disk: bool,
}

fn source_bytes(src: &str) -> Option<Result<Source, String>> {
    let res = if let Some(data) = src.strip_prefix("data:") {
        let (head, body) = data.split_once(',')?;
        let mime = head.split(';').next()?.to_ascii_lowercase();
        let ext = match mime.strip_prefix("image/")? {
            "jpeg" => "jpg",
            "svg+xml" => "svg",
            e => e,
        };
        if !IMAGE_EXTS.contains(&ext) {
            return None;
        }
        let bytes = if head.ends_with(";base64") {
            base64_decode(body).ok_or_else(|| "bad base64 data".to_string())
        } else {
            Ok(percent_decode(body))
        };
        bytes.map(|bytes| Source {
            bytes,
            ext: ext.to_string(),
            disk: false,
        })
    } else {
        let path = file_url_path(src)?;
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        if !IMAGE_EXTS.contains(&ext.as_str()) {
            return None;
        }
        let err = |e: String| format!("{}: {e}", path.display());
        std::fs::metadata(&path)
            .map_err(|e| err(e.to_string()))
            .and_then(|m| {
                if m.len() > MAX_IMAGE {
                    Err(err(format!("larger than {} MB", MAX_IMAGE >> 20)))
                } else {
                    std::fs::read(&path).map_err(|e| err(e.to_string()))
                }
            })
            .map(|bytes| Source {
                bytes,
                ext,
                disk: true,
            })
    };
    Some(res.and_then(|s| {
        if s.bytes.len() as u64 > MAX_IMAGE {
            Err(format!("image larger than {} MB", MAX_IMAGE >> 20))
        } else if !is_kind(&s.bytes, &s.ext) {
            Err(format!("not a {} image: {}", s.ext, short(src)))
        } else {
            Ok(s)
        }
    }))
}

fn short(src: &str) -> String {
    src.chars().take(80).collect()
}

fn file_url_path(src: &str) -> Option<PathBuf> {
    let rest = src.strip_prefix("file://")?;
    let (host, path) = rest.split_at(rest.find('/')?);
    let p = String::from_utf8(percent_decode(path)).ok()?;
    if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
        return unc(host, &p);
    }
    let b = p.as_bytes();
    let drive = b.len() > 2 && b[0] == b'/' && b[1].is_ascii_alphabetic() && b[2] == b':';
    Some(PathBuf::from(if drive { &p[1..] } else { &p[..] }))
}

#[cfg(windows)]
fn unc(host: &str, path: &str) -> Option<PathBuf> {
    Some(PathBuf::from(format!(
        r"\\{host}{}",
        path.replace('/', r"\")
    )))
}

#[cfg(not(windows))]
fn unc(_: &str, _: &str) -> Option<PathBuf> {
    None
}

fn percent_decode(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        match (
            b[i],
            b.get(i + 1).and_then(|&c| hex(c)),
            b.get(i + 2).and_then(|&c| hex(c)),
        ) {
            (b'%', Some(h), Some(l)) => {
                out.push((h * 16 + l) as u8);
                i += 3;
            }
            (c, ..) => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

#[derive(Default)]
pub struct Saved {
    pub files: Vec<PathBuf>,
    pub failed: Vec<String>,
    pub from_disk: usize,
}

pub fn save_source(src: &str, dir: &Path, note_dir: &Path, saved: &mut Saved) -> Option<String> {
    let s = match source_bytes(src)? {
        Ok(s) => s,
        Err(e) => {
            saved.failed.push(e);
            return None;
        }
    };
    if too_small(&s.bytes) {
        return Some(String::new());
    }
    match write_bytes(dir, &s.bytes, &s.ext, &now_stamp()) {
        Ok((name, new)) => {
            let file = dir.join(&name);
            let link = iron_sheets_core::relink::rel_path(note_dir, &file)
                .unwrap_or_else(|| file.to_string_lossy().replace('\\', "/"));
            if new {
                saved.files.push(file);
            }
            saved.from_disk += usize::from(s.disk);
            Some(link)
        }
        Err(e) => {
            saved.failed.push(e);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iron_sheets_core::config::{AppConfig, AttachmentMode};

    #[test]
    fn stamp_has_14_digits() {
        let t = now_stamp();
        assert!(
            t.len() == 14 && t.bytes().all(|b| b.is_ascii_digit()),
            "{t}"
        );
    }

    #[test]
    fn dir_follows_the_setting() {
        let note = Path::new("/ws/a/sub/n.md");
        let roots = [PathBuf::from("/other"), PathBuf::from("/ws/a")];
        let mut c = AppConfig::default();
        assert_eq!(
            attachment_dir(&c, note, &roots).0,
            Path::new("/ws/a/sub/assets")
        );
        c.attachment_mode = AttachmentMode::Same;
        assert_eq!(attachment_dir(&c, note, &roots).0, Path::new("/ws/a/sub"));
        c.attachment_mode = AttachmentMode::Root;
        assert_eq!(attachment_dir(&c, note, &roots).0, Path::new("/ws/a"));
        c.attachment_mode = AttachmentMode::Folder;
        let absolute = if cfg!(windows) { "C:/x/y" } else { "/x/y" };
        c.attachment_folder = absolute.into();
        assert_eq!(attachment_dir(&c, note, &roots).0, Path::new(absolute));
        c.attachment_folder = "~/pics".into();
        assert_eq!(
            attachment_dir(&c, note, &roots).0,
            iron_sheets_app_core::settings_model::expand_home("~/pics")
        );
        c.attachment_folder = "rel/dir".into();
        let (d, msg) = attachment_dir(&c, note, &roots);
        assert!(d == Path::new("/ws/a/sub/assets") && msg.is_some());
        c.attachment_mode = AttachmentMode::Subfolder;
        c.attachment_subfolder = "../up".into();
        let (d, msg) = attachment_dir(&c, note, &roots);
        assert!(d == Path::new("/ws/a/sub/assets") && msg.is_some());
        c.attachment_subfolder = "img/pasted".into();
        assert_eq!(
            attachment_dir(&c, note, &roots).0,
            Path::new("/ws/a/sub/img/pasted")
        );
    }

    #[test]
    fn pasted_sources_that_are_local_images_give_bytes() {
        assert_eq!(
            file_url_path("file:///tmp/a%20b.png"),
            Some(PathBuf::from("/tmp/a b.png"))
        );
        assert_eq!(
            file_url_path("file:///C:/x/y.png"),
            Some(PathBuf::from("C:/x/y.png"))
        );
        assert!(source_bytes("https://x.org/y.png").is_none());
        assert!(source_bytes("data:text/html;base64,AAAA").is_none());
        assert!(source_bytes("file:///nowhere/missing.png").is_some_and(|r| r.is_err()));
        assert_eq!(base64_decode("aGk="), Some(b"hi".to_vec()));
        assert_eq!(base64_decode("a!"), None);
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let img =
            image::RgbaImage::from_fn(w, h, |x, y| image::Rgba([x as u8 * 9, y as u8 * 7, 3, 255]));
        let mut out = Vec::new();
        let _ = img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png);
        out
    }

    #[test]
    fn local_files_are_checked_before_they_are_copied() {
        let base =
            std::env::temp_dir().join(format!("iron-sheets-paste-src-{}", std::process::id()));
        let dir = base.join("assets");
        let _ = std::fs::create_dir_all(&base);
        let url = |name: &str| {
            let path = base.join(name).to_string_lossy().replace('\\', "/");
            format!("file:///{}", path.trim_start_matches('/'))
        };
        let _ = std::fs::write(
            base.join("fake.png"),
            b"<html>not an image at all, but long enough to pass the tiny check</html>",
        );
        let _ = std::fs::File::create(base.join("big.png")).and_then(|f| f.set_len(MAX_IMAGE + 1));
        let _ = std::fs::write(base.join("real.png"), png(16, 16));
        let _ = std::fs::write(base.join("dot.png"), png(1, 1));
        let mut saved = Saved::default();
        assert_eq!(save_source(&url("fake.png"), &dir, &base, &mut saved), None);
        assert_eq!(save_source(&url("big.png"), &dir, &base, &mut saved), None);
        assert_eq!(saved.failed.len(), 2, "{:?}", saved.failed);
        assert!(
            saved.failed[1].contains("larger than"),
            "{:?}",
            saved.failed
        );
        assert_eq!(
            save_source(&url("dot.png"), &dir, &base, &mut saved).as_deref(),
            Some("")
        );
        let link = save_source(&url("real.png"), &dir, &base, &mut saved);
        assert!(link.is_some_and(|l| l.starts_with("assets/Pasted image")));
        assert_eq!((saved.files.len(), saved.from_disk), (1, 1));
        assert!(save_source(&url("real.png"), &dir, &base, &mut saved).is_some());
        assert_eq!(
            saved.files.len(),
            1,
            "a file linked again is not a new file"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn data_urls_are_decoded_as_bytes_and_remote_hosts_are_refused() {
        let svg = "data:image/svg+xml,%3Csvg%20xmlns='http://www.w3.org/2000/svg'%3E%FF%3C/svg%3E";
        let s = source_bytes(svg).and_then(Result::ok).expect("svg");
        assert!(s.bytes.contains(&0xFF) && !s.disk);
        assert!(source_bytes("data:image/png;base64,aGVsbG8=").is_some_and(|r| r.is_err()));
        #[cfg(not(windows))]
        assert_eq!(file_url_path("file://server/share/a.png"), None);
        assert_eq!(
            file_url_path("file://localhost/tmp/a.png"),
            Some(PathBuf::from("/tmp/a.png"))
        );
    }

    #[test]
    fn never_overwrites() {
        let dir = std::env::temp_dir()
            .join(format!("iron-sheets-paste-{}", std::process::id()))
            .join("assets");
        let img = ColorImage::filled([2, 2], egui::Color32::RED);
        let other = ColorImage::filled([2, 2], egui::Color32::BLUE);
        let a = write_png(&dir, &img, "1").expect("a");
        let b = write_png(&dir, &other, "1").expect("b");
        assert_eq!(
            (a.as_str(), b.as_str()),
            ("Pasted image 1.png", "Pasted image 1 1.png")
        );
        assert!(image::open(dir.join(&a)).is_ok());
        assert_eq!(
            write_png(&dir, &img, "2").expect("again"),
            a,
            "the same image links the file it was saved to before"
        );
        assert_eq!(std::fs::read_dir(&dir).map(Iterator::count).ok(), Some(2));
        let _ = std::fs::remove_dir_all(dir.parent().unwrap_or(&dir));
    }
}
