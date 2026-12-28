use crate::i18n::{fill, tr};
use crate::platform::Waker;
use parking_lot::Mutex;
use rustc_hash::FxHashMap;
use std::io::Read;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime};

const MAX_BYTES: u64 = 20 << 20;
const MAX_REDIRECTS: usize = 5;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const TIMEOUT: Duration = Duration::from_secs(30);
const MAX_THREADS: usize = 4;
const CACHE_BYTES: u64 = 200 << 20;
const CACHE_AGE: Duration = Duration::from_secs(7 * 24 * 3600);
const EXTS: [&str; 6] = ["png", "jpg", "gif", "webp", "bmp", "svg"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteImage {
    Loading,
    Ready(PathBuf),
    Failed(String),
}

#[derive(Default)]
struct Inner {
    images: FxHashMap<String, (u64, RemoteImage)>,
    queue: Vec<(String, bool)>,
    running: usize,
    generation: u64,
}

#[derive(Clone, Default)]
pub struct RemoteImages(Arc<Mutex<Inner>>);

impl Inner {
    fn set(&mut self, url: &str, image: RemoteImage) {
        self.generation += 1;
        self.images
            .insert(url.to_string(), (self.generation, image));
    }
}

impl RemoteImages {
    pub fn get(&self, url: &str) -> Option<RemoteImage> {
        self.0.lock().images.get(url).map(|(_, i)| i.clone())
    }

    pub fn generation(&self) -> u64 {
        self.0.lock().generation
    }

    pub fn known(&self) -> Vec<String> {
        self.0.lock().images.keys().cloned().collect()
    }

    pub fn ready_since(&self, generation: u64) -> Vec<PathBuf> {
        let g = self.0.lock();
        let new = g.images.values().filter(|(at, _)| *at > generation);
        new.filter_map(|(_, i)| match i {
            RemoteImage::Ready(p) => Some(p.clone()),
            _ => None,
        })
        .collect()
    }

    pub fn load(&self, url: &str, cache: &Path, waker: &Arc<dyn Waker>) {
        let mut g = self.0.lock();
        let again = match g.images.get(url) {
            Some((_, RemoteImage::Loading)) => return,
            known => known.is_some(),
        };
        g.set(url, RemoteImage::Loading);
        g.queue.push((url.to_string(), again));
        if g.running >= MAX_THREADS {
            return;
        }
        g.running += 1;
        let (me, dir, waker) = (self.clone(), cache.join("remote-images"), waker.clone());
        let started = std::thread::Builder::new()
            .name("iron-sheets-remote-image".into())
            .spawn(move || me.work(&dir, &waker));
        if let Err(e) = started {
            g.running -= 1;
            g.queue.pop();
            g.set(url, RemoteImage::Failed(e.to_string()));
        }
    }

    fn work(&self, dir: &Path, waker: &Arc<dyn Waker>) {
        loop {
            let (url, again) = {
                let mut g = self.0.lock();
                match g.queue.pop() {
                    Some(job) => job,
                    None => {
                        g.running -= 1;
                        return;
                    }
                }
            };
            let got = std::panic::catch_unwind(|| obtain(&url, dir, again))
                .unwrap_or_else(|_| Err(tr("the worker crashed").to_string()));
            let image = got.map_or_else(RemoteImage::Failed, RemoteImage::Ready);
            self.0.lock().set(&url, image);
            waker.wake();
        }
    }
}

fn obtain(url: &str, dir: &Path, again: bool) -> Result<PathBuf, String> {
    let name = cache_name(url);
    let files = EXTS.map(|e| dir.join(format!("{name}.{e}")));
    let cached = files.iter().find(|p| p.is_file());
    if !again && let Some(p) = cached.filter(|p| fresh(p)) {
        return Ok(p.clone());
    }
    let (bytes, ext) = match download(url, is_local) {
        Ok(got) => got,
        Err(e) => return cached.cloned().ok_or(e),
    };
    let path = dir.join(format!("{name}.{ext}"));
    let part = part_file(dir, &name);
    let written = std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(&part, &bytes))
        .and_then(|()| std::fs::rename(&part, &path));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&part);
        return Err(e.to_string());
    }
    for old in files.iter().filter(|p| **p != path) {
        let _ = std::fs::remove_file(old);
    }
    prune(dir, CACHE_BYTES, &path);
    Ok(path)
}

fn part_file(dir: &Path, name: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    dir.join(format!("{name}.{}-{n}.part", std::process::id()))
}

fn cache_name(url: &str) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(url.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn fresh(p: &Path) -> bool {
    std::fs::metadata(p)
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().is_ok_and(|a| a < CACHE_AGE))
}

fn prune(dir: &Path, max: u64, keep: &Path) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(SystemTime, u64, PathBuf)> = rd
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok().filter(std::fs::Metadata::is_file)?;
            Some((m.modified().ok()?, m.len(), e.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort();
    for (_, len, p) in files {
        if total <= max {
            return;
        }
        if p != keep && std::fs::remove_file(&p).is_ok() {
            total -= len;
        }
    }
}

fn scheme(url: &str) -> Option<&'static str> {
    ["https://", "http://"].into_iter().find(|s| {
        url.get(..s.len())
            .is_some_and(|u| u.eq_ignore_ascii_case(s))
    })
}

pub fn is_remote(url: &str) -> bool {
    scheme(url).is_some()
}

fn redirect(base: &str, location: &str) -> Result<String, String> {
    let from = scheme(base).unwrap_or("https://");
    let loc = location.trim();
    let rest = &base[from.len()..];
    let host = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    let path = rest.split(['?', '#']).next().unwrap_or(rest);
    let absolute = loc.split_once(':').is_some_and(|(s, _)| {
        s.starts_with(|c: char| c.is_ascii_alphabetic())
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"+-.".contains(&c))
    });
    let to = if loc.starts_with("//") {
        format!("{}{loc}", from.trim_end_matches('/'))
    } else if loc.starts_with('/') {
        format!("{from}{host}{loc}")
    } else if absolute {
        loc.to_string()
    } else if loc.starts_with('?') {
        format!("{from}{path}{loc}")
    } else {
        let dir = path.rfind('/').map_or(host, |i| &path[..i]);
        format!("{from}{dir}/{loc}")
    };
    match scheme(&to) {
        Some(s) if s == from || s == "https://" => Ok(to),
        _ => Err(tr("the server redirects to an address that is not https").to_string()),
    }
}

fn is_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_multicast()
                || a == 0
                || (a == 100 && b & 0xc0 == 64)
        }
        IpAddr::V6(v6) => {
            let s = v6.segments();
            let inside = |hi: u16, lo: u16| {
                let ([a, b], [c, d]) = (hi.to_be_bytes(), lo.to_be_bytes());
                is_local(IpAddr::V4(Ipv4Addr::new(a, b, c, d)))
            };
            s[0] & 0xfe00 == 0xfc00
                || matches!(s[0] & 0xffc0, 0xfe80 | 0xfec0)
                || v6.is_multicast()
                || v6.to_ipv4().is_some_and(|v4| is_local(IpAddr::V4(v4)))
                || (s[..2] == [0x64, 0xff9b] && inside(s[6], s[7]))
                || (s[0] == 0x2002 && inside(s[1], s[2]))
        }
    }
}

struct Guard {
    local: fn(IpAddr) -> bool,
    from_local: OnceLock<bool>,
    refused: AtomicBool,
}

impl Guard {
    fn admit(&self, addrs: Vec<SocketAddr>) -> std::io::Result<Vec<SocketAddr>> {
        let local = |a: &SocketAddr| (self.local)(a.ip());
        let Some(from_local) = self.from_local.get() else {
            let _ = self.from_local.set(addrs.iter().all(local));
            return Ok(addrs);
        };
        if !from_local && addrs.iter().any(local) {
            self.refused.store(true, Ordering::Relaxed);
            return Err(std::io::ErrorKind::PermissionDenied.into());
        }
        Ok(addrs)
    }
}

fn download(url: &str, local: fn(IpAddr) -> bool) -> Result<(Vec<u8>, &'static str), String> {
    let guard = Arc::new(Guard {
        local,
        from_local: OnceLock::new(),
        refused: AtomicBool::new(false),
    });
    let gate = guard.clone();
    let tls = ureq::native_tls::TlsConnector::new().map_err(|e| e.to_string())?;
    let agent = ureq::AgentBuilder::new()
        .tls_connector(Arc::new(tls))
        .redirects(0)
        .resolver(move |host: &str| gate.admit(host.to_socket_addrs()?.collect()))
        .timeout_connect(CONNECT_TIMEOUT)
        .timeout(TIMEOUT)
        .user_agent("iron-sheets")
        .build();
    let mut url = url.split('#').next().unwrap_or(url).to_string();
    for _ in 0..=MAX_REDIRECTS {
        if scheme(&url).is_none() {
            return Err(tr("Only http and https content can be loaded").to_string());
        }
        let resp = match agent.get(&url).set("Accept", "image/*").call() {
            Ok(r) => r,
            Err(ureq::Error::Status(code, _)) => {
                return Err(fill(
                    tr("the server answered {code}"),
                    &[("code", &code.to_string())],
                ));
            }
            Err(ureq::Error::Transport(_)) if guard.refused.load(Ordering::Relaxed) => {
                return Err(
                    tr("the server redirects to an address in the local network").to_string(),
                );
            }
            Err(ureq::Error::Transport(t)) => {
                return Err(t
                    .message()
                    .map_or_else(|| t.kind().to_string(), str::to_string));
            }
        };
        if (300..400).contains(&resp.status()) {
            url = redirect(&url, resp.header("Location").unwrap_or_default())?;
            continue;
        }
        let mut out = Vec::new();
        resp.into_reader()
            .take(MAX_BYTES + 1)
            .read_to_end(&mut out)
            .map_err(|e| e.to_string())?;
        if out.len() as u64 > MAX_BYTES {
            return Err(tr("the image is larger than 20 MB").to_string());
        }
        let ext = sniff(&out).ok_or_else(|| tr("the server did not send an image").to_string())?;
        return Ok((out, ext));
    }
    Err(tr("too many redirects").to_string())
}

fn sniff(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some("png");
    }
    if b.starts_with(b"\xff\xd8\xff") {
        return Some("jpg");
    }
    if b.starts_with(b"GIF8") {
        return Some("gif");
    }
    if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") {
        return Some("webp");
    }
    if b.starts_with(b"BM") {
        return Some("bmp");
    }
    let head = String::from_utf8_lossy(&b[..b.len().min(4096)]);
    let text = head.trim_start_matches('\u{feff}').trim_start();
    (text.starts_with("<svg")
        || (["<?xml", "<!--", "<!DOCTYPE svg"]
            .iter()
            .any(|p| text.starts_with(p))
            && text.contains("<svg")))
    .then_some("svg")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::atomic::AtomicUsize;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";

    struct Quiet;
    impl Waker for Quiet {
        fn wake(&self) {}
    }

    struct Server {
        base: String,
        hits: Arc<AtomicUsize>,
        requests: Arc<Mutex<Vec<String>>>,
    }

    fn serve(answer: impl Fn(&str) -> Vec<u8> + Send + 'static) -> Server {
        let l = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let base = format!("http://{}", l.local_addr().expect("addr"));
        let hits = Arc::new(AtomicUsize::new(0));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let (n, r) = (hits.clone(), requests.clone());
        std::thread::spawn(move || {
            for s in l.incoming() {
                let Ok(mut s) = s else { return };
                let mut buf = Vec::new();
                let mut b = [0u8; 1024];
                while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    match s.read(&mut b) {
                        Ok(0) | Err(_) => break,
                        Ok(k) => buf.extend_from_slice(&b[..k]),
                    }
                }
                let head = String::from_utf8_lossy(&buf).into_owned();
                let path = head.split(' ').nth(1).unwrap_or("/").to_string();
                n.fetch_add(1, Ordering::SeqCst);
                r.lock().push(head);
                let _ = s.write_all(&answer(&path));
            }
        });
        Server {
            base,
            hits,
            requests,
        }
    }

    fn ok(body: &[u8]) -> Vec<u8> {
        let mut v = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nSet-Cookie: a=b\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        v.extend_from_slice(body);
        v
    }

    fn moved(to: &str) -> Vec<u8> {
        format!(
            "HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
        .into_bytes()
    }

    fn settle(r: &RemoteImages, url: &str) -> RemoteImage {
        for _ in 0..2000 {
            match r.get(url) {
                Some(RemoteImage::Loading) => std::thread::sleep(Duration::from_millis(5)),
                Some(done) => return done,
                None => panic!("never asked for"),
            }
        }
        panic!("still loading");
    }

    #[test]
    fn an_image_loads_once_is_cached_and_sends_nothing_personal() {
        let s = serve(|p| match p {
            "/a/start.png" => moved("next.png"),
            "/a/next.png" => moved("/pic"),
            _ => ok(PNG),
        });
        let dir = tempfile::tempdir().expect("dir");
        let w: Arc<dyn Waker> = Arc::new(Quiet);
        let url = format!("{}/a/start.png#frag", s.base);
        let r = RemoteImages::default();
        assert_eq!(r.get(&url), None);
        r.load(&url, dir.path(), &w);
        let RemoteImage::Ready(p) = settle(&r, &url) else {
            panic!("{:?}", r.get(&url));
        };
        assert_eq!(std::fs::read(&p).expect("cached"), PNG);
        assert_eq!(p.extension().and_then(|e| e.to_str()), Some("png"));
        assert_eq!(s.hits.load(Ordering::SeqCst), 3);
        for q in s.requests.lock().iter() {
            let q = q.to_ascii_lowercase();
            assert!(!q.contains("cookie:") && !q.contains("referer:"), "{q}");
        }
        let later = RemoteImages::default();
        later.load(&url, dir.path(), &w);
        assert_eq!(settle(&later, &url), RemoteImage::Ready(p));
        assert_eq!(s.hits.load(Ordering::SeqCst), 3, "from the cache");
        later.load(&url, dir.path(), &w);
        settle(&later, &url);
        assert_eq!(
            s.hits.load(Ordering::SeqCst),
            6,
            "asked again: fetched again"
        );
    }

    #[test]
    fn bad_answers_fail_with_a_reason_and_leave_no_file() {
        let s = serve(|p| match p {
            "/loop" => moved("/loop"),
            "/file" => moved("file:///etc/passwd"),
            "/html" => ok(b"<!DOCTYPE html><html><svg></svg></html>"),
            "/big" => ok(&[PNG, &vec![0; MAX_BYTES as usize][..]].concat()),
            _ => {
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
            }
        });
        let dir = tempfile::tempdir().expect("dir");
        let w: Arc<dyn Waker> = Arc::new(Quiet);
        let r = RemoteImages::default();
        for (path, why) in [
            ("/loop", "redirects"),
            ("/file", "not https"),
            ("/html", "not send an image"),
            ("/big", "20 MB"),
            ("/none", "404"),
        ] {
            let url = format!("{}{path}", s.base);
            r.load(&url, dir.path(), &w);
            match settle(&r, &url) {
                RemoteImage::Failed(e) => assert!(e.contains(why), "{path}: {e}"),
                other => panic!("{path}: {other:?}"),
            }
        }
        let files = std::fs::read_dir(dir.path().join("remote-images")).map_or(0, Iterator::count);
        assert_eq!(files, 0);
    }

    #[test]
    fn redirects_never_leave_https() {
        let to = |b, l| redirect(b, l).ok();
        let base = "https://a.org/x/y.png?q=/z";
        assert_eq!(to(base, "//b.org/p").as_deref(), Some("https://b.org/p"));
        assert_eq!(to(base, "/p").as_deref(), Some("https://a.org/p"));
        assert_eq!(to(base, "p").as_deref(), Some("https://a.org/x/p"));
        assert_eq!(to("https://a.org", "p").as_deref(), Some("https://a.org/p"));
        assert_eq!(
            to(base, "p?u=http://b.org/x").as_deref(),
            Some("https://a.org/x/p?u=http://b.org/x")
        );
        assert_eq!(
            to(base, "?a=1").as_deref(),
            Some("https://a.org/x/y.png?a=1")
        );
        assert_eq!(
            to("https://a.org", "?a=1").as_deref(),
            Some("https://a.org?a=1")
        );
        assert_eq!(to(base, "data:image/png,x"), None);
        assert_eq!(to(base, "http://a.org/p"), None);
        assert_eq!(to(base, "ftp://a.org/p"), None);
        assert_eq!(
            to("http://a.org/", "HTTPS://b.org/").as_deref(),
            Some("HTTPS://b.org/")
        );
    }

    #[test]
    fn a_public_server_cannot_send_the_app_into_the_local_network() {
        let s = serve(|p| match p {
            "/in" => moved("http://127.0.0.2:9/router.png"),
            _ => ok(PNG),
        });
        let second = |ip: IpAddr| ip == IpAddr::from([127, 0, 0, 2]);
        let e = download(&format!("{}/in", s.base), second).expect_err("refused");
        assert!(e.contains("local network"), "{e}");
        assert!(download(&format!("{}/pic", s.base), second).is_ok());
        let named = s.base.replace("127.0.0.1", "localhost");
        let e = download(&format!("{named}/in"), is_local).expect_err("nothing listens");
        assert!(!e.contains("local network"), "a local server may: {e}");

        let guard = |first: &[&str], then: &[&str]| {
            let addrs = |l: &[&str]| -> Vec<SocketAddr> {
                l.iter()
                    .map(|a| SocketAddr::new(a.parse().expect("ip"), 80))
                    .collect()
            };
            let g = Guard {
                local: is_local,
                from_local: OnceLock::new(),
                refused: AtomicBool::new(false),
            };
            assert!(g.admit(addrs(first)).is_ok());
            g.admit(addrs(then)).is_ok()
        };
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "0.0.0.0",
            "100.64.0.1",
            "::1",
            "::",
            "fe80::1",
            "fd00::1",
            "::ffff:192.168.1.1",
            "64:ff9b::7f00:1",
            "2002:c0a8:101::1",
        ] {
            assert!(!guard(&["93.184.216.34"], &[ip]), "{ip}");
            assert!(
                !guard(&["93.184.216.34"], &["1.1.1.1", ip]),
                "{ip} among others"
            );
            assert!(
                !guard(&["93.184.216.34", ip], &[ip]),
                "{ip} beside a public one"
            );
            assert!(guard(&[ip], &["192.168.1.7"]), "{ip} is local itself");
        }
        for ip in ["1.1.1.1", "172.32.0.1", "100.128.0.1", "2606:4700::1111"] {
            assert!(guard(&["93.184.216.34"], &[ip]), "{ip}");
        }
    }

    #[test]
    fn part_files_never_collide() {
        let d = Path::new("d");
        assert_ne!(part_file(d, "a"), part_file(d, "a"));
    }

    #[test]
    fn an_expired_file_is_shown_when_the_server_does_not_answer() {
        let first = AtomicUsize::new(0);
        let s = serve(move |_| match first.fetch_add(1, Ordering::SeqCst) {
            0 => ok(PNG),
            _ => b"HTTP/1.1 500 Oops\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
        });
        let dir = tempfile::tempdir().expect("dir");
        let w: Arc<dyn Waker> = Arc::new(Quiet);
        let url = format!("{}/a.png", s.base);
        let r = RemoteImages::default();
        r.load(&url, dir.path(), &w);
        let RemoteImage::Ready(p) = settle(&r, &url) else {
            panic!("{:?}", r.get(&url));
        };
        let f = std::fs::File::options().write(true).open(&p).expect("open");
        f.set_modified(SystemTime::now() - CACHE_AGE * 2)
            .expect("time");
        let later = RemoteImages::default();
        later.load(&url, dir.path(), &w);
        assert_eq!(settle(&later, &url), RemoteImage::Ready(p.clone()));
        assert_eq!(s.hits.load(Ordering::SeqCst), 2, "the server was asked");
        assert_eq!(std::fs::read(&p).expect("kept"), PNG);
    }

    #[test]
    fn the_newest_request_goes_first() {
        let s = serve(|p| {
            if p.starts_with("/slow") {
                std::thread::sleep(Duration::from_millis(100));
            }
            ok(PNG)
        });
        let dir = tempfile::tempdir().expect("dir");
        let w: Arc<dyn Waker> = Arc::new(Quiet);
        let r = RemoteImages::default();
        for i in 0..MAX_THREADS {
            r.load(&format!("{}/slow{i}", s.base), dir.path(), &w);
        }
        while !r.0.lock().queue.is_empty() {
            std::thread::sleep(Duration::from_millis(1));
        }
        for p in ["/a", "/b", "/c"] {
            r.load(&format!("{}{p}", s.base), dir.path(), &w);
        }
        for p in ["/a", "/b", "/c"] {
            settle(&r, &format!("{}{p}", s.base));
        }
        let asked: Vec<String> = s.requests.lock()[MAX_THREADS..]
            .iter()
            .filter_map(|q| q.split(' ').nth(1).map(str::to_string))
            .collect();
        assert_eq!(asked, ["/c", "/b", "/a"]);
    }

    #[test]
    fn the_oldest_files_go_when_the_cache_is_full() {
        let dir = tempfile::tempdir().expect("dir");
        let now = SystemTime::now();
        for (i, name) in ["old", "mid", "new"].iter().enumerate() {
            let p = dir.path().join(name);
            std::fs::write(&p, [0; 100]).expect("write");
            let f = std::fs::File::options().write(true).open(&p).expect("open");
            f.set_modified(now - Duration::from_secs(100 - i as u64))
                .expect("time");
        }
        prune(dir.path(), 200, &dir.path().join("old"));
        assert!(
            dir.path().join("old").exists(),
            "the one just written stays"
        );
        assert!(!dir.path().join("mid").exists());
        assert!(dir.path().join("new").exists());
    }
}
