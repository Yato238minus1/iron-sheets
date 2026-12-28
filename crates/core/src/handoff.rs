use crate::applink::is_app_link;
use crossbeam_channel::{Receiver, unbounded};
use std::hash::{BuildHasher, Hasher};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_millis(800);
const MAX_MSG: u64 = 64 * 1024;

pub struct LinkServer {
    pub links: Receiver<String>,
    addr: SocketAddr,
    file: PathBuf,
    text: String,
    stop: Arc<AtomicBool>,
}

fn token() -> String {
    let s = std::collections::hash_map::RandomState::new();
    let mut a = s.build_hasher();
    a.write_u32(std::process::id());
    let mut b = std::collections::hash_map::RandomState::new().build_hasher();
    b.write_u64(a.finish());
    format!("{:016x}{:016x}", a.finish(), b.finish())
}

fn accepted(item: &str) -> bool {
    is_app_link(item) || Path::new(item).is_absolute()
}

pub fn serve(dir: &Path, wake: impl Fn() + Send + 'static) -> io::Result<LinkServer> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let addr = listener.local_addr()?;
    let tok = token();
    let text = format!("{} {tok}\n", addr.port());
    let file = dir.join(addr.port().to_string());
    let (path, body) = (file.clone(), text.clone());
    let (tx, links) = unbounded();
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    std::thread::Builder::new()
        .name("iron-sheets-links".into())
        .spawn(move || {
            if let Err(e) = write_private(&path, &body) {
                eprintln!(
                    "iron sheets: link handoff disabled, {}: {e}",
                    path.display()
                );
                return;
            }
            for conn in listener.incoming() {
                if stopped.load(Ordering::SeqCst) {
                    return;
                }
                let Ok(mut conn) = conn else { continue };
                if let Some(items) = receive(&mut conn, &tok) {
                    if items.into_iter().any(|i| tx.send(i).is_err()) {
                        return;
                    }
                    wake();
                    let _ = conn.write_all(b"ok\n");
                }
            }
        })?;
    Ok(LinkServer {
        links,
        addr,
        file,
        text,
        stop,
    })
}

fn write_private(file: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o.open(&tmp)?.write_all(text.as_bytes())?;
    std::fs::rename(&tmp, file).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

fn receive(conn: &mut TcpStream, tok: &str) -> Option<Vec<String>> {
    conn.set_read_timeout(Some(TIMEOUT)).ok()?;
    let mut lines = BufReader::new(conn.take(MAX_MSG)).lines();
    if lines.next()?.ok()? != tok {
        return None;
    }
    let items = lines.collect::<io::Result<Vec<_>>>().ok()?;
    (!items.is_empty() && items.iter().all(|i| accepted(i))).then_some(items)
}

impl LinkServer {
    pub fn prefer(&self) {
        if let Ok(f) = std::fs::File::options().write(true).open(&self.file) {
            let _ = f.set_modified(std::time::SystemTime::now());
        }
    }
}

impl Drop for LinkServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect_timeout(&self.addr, TIMEOUT);
        if std::fs::read_to_string(&self.file).is_ok_and(|t| t == self.text) {
            let _ = std::fs::remove_file(&self.file);
        }
    }
}

pub fn hand_over(dir: &Path, items: &[&str]) -> bool {
    let size: usize = items.iter().map(|i| i.len() + 1).sum();
    if size as u64 + 64 > MAX_MSG || items.iter().any(|i| i.contains('\n') || !accepted(i)) {
        return false;
    }
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .filter(|(_, p)| p.extension().is_none())
        .collect();
    entries.sort();
    entries.iter().rev().any(|(_, file)| {
        let Some((port, tok)) = std::fs::read_to_string(file).ok().and_then(|t| {
            let (port, tok) = t.trim().split_once(' ')?;
            Some((port.parse::<u16>().ok()?, tok.to_string()))
        }) else {
            return false;
        };
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        match TcpStream::connect_timeout(&addr, TIMEOUT) {
            Ok(conn) => send(conn, &tok, items).is_ok(),
            Err(_) => {
                let _ = std::fs::remove_file(file);
                false
            }
        }
    })
}

fn send(mut conn: TcpStream, tok: &str, items: &[&str]) -> io::Result<()> {
    conn.set_read_timeout(Some(TIMEOUT))?;
    conn.write_all(format!("{tok}\n{}\n", items.join("\n")).as_bytes())?;
    conn.shutdown(std::net::Shutdown::Write)?;
    let mut reply = String::new();
    BufReader::new(conn.take(16)).read_line(&mut reply)?;
    if reply == "ok\n" {
        Ok(())
    } else {
        Err(io::ErrorKind::InvalidData.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINK: &str = "iron-sheets://open?root=a&path=b.md";

    fn until_handed(dir: &Path, items: &[&str]) {
        let t0 = std::time::Instant::now();
        while !hand_over(dir, items) {
            assert!(t0.elapsed().as_secs() < 5, "server never listened");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn serve_writes_its_file_off_the_caller_thread_and_private() {
        let t = tempfile::tempdir().unwrap();
        let blocker = t.path().join("blocker");
        std::fs::write(&blocker, "").unwrap();
        assert!(
            serve(&blocker.join("links"), || {}).is_ok(),
            "no file IO in serve"
        );
        let dir = t.path().join("cache").join("links");
        let _server = serve(&dir, || {}).unwrap();
        until_handed(&dir, &[LINK]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&_server.file)
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn a_message_that_would_be_cut_is_not_sent() {
        let t = tempfile::tempdir().unwrap();
        let one = serve(t.path(), || {}).unwrap();
        until_handed(t.path(), &[LINK]);
        let long = t.path().join("x".repeat(70_000)).display().to_string();
        assert!(!hand_over(t.path(), &[&long]));
        assert_eq!(one.links.try_iter().count(), 1);
    }

    #[test]
    fn links_and_files_go_to_the_instance_used_last_and_a_dead_one_is_skipped() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("cache").join("links");
        assert!(!hand_over(&dir, &[LINK]));
        let woken = Arc::new(AtomicBool::new(false));
        let w = woken.clone();
        let one = serve(&dir, move || w.store(true, Ordering::SeqCst)).unwrap();
        until_handed(&dir, &[LINK]);
        assert_eq!(one.links.recv_timeout(TIMEOUT).unwrap(), LINK);
        assert!(woken.load(Ordering::SeqCst));
        let two = serve(&dir, || {}).unwrap();
        while !two.file.exists() {
            std::thread::sleep(Duration::from_millis(5));
        }
        let note = t.path().join("a note.md").display().to_string();
        std::thread::sleep(Duration::from_millis(20));
        one.prefer();
        until_handed(&dir, &[&note, LINK]);
        let got: Vec<String> = one.links.try_iter().collect();
        assert_eq!(got, [note.as_str(), LINK]);
        std::thread::sleep(Duration::from_millis(20));
        two.prefer();
        until_handed(&dir, &[&note]);
        assert_eq!(two.links.try_iter().count(), 1);
        for refused in ["https://example.org", "relative.md", "/a\n/b"] {
            assert!(!hand_over(&dir, &[refused]), "{refused:?}");
        }

        std::thread::sleep(Duration::from_millis(20));
        let dead = dir.join("1");
        std::fs::write(&dead, "1 token\n").unwrap();
        until_handed(&dir, &[LINK]);
        assert!(!dead.exists(), "nobody listens there any more");
        let file = two.file.clone();
        drop(two);
        assert!(!file.exists(), "the server removes its file");
        until_handed(&dir, &[LINK]);
        assert_eq!(one.links.try_iter().count(), 1, "the other one takes over");

        std::fs::write(&one.file, format!("{} wrong-token\n", one.addr.port())).unwrap();
        assert!(!hand_over(&dir, &[LINK]));
        assert!(one.links.try_recv().is_err());
    }
}
