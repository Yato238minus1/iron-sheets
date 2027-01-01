use super::wire::{self, Frame, Incoming, Presence};
use crate::i18n::{fill, tr};
use crate::platform::Waker;
use crossbeam_channel::Sender;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

pub enum NetEvent {
    Listening(Vec<u8>),
    Connected(u64, [u8; 32]),
    Frame(u64, Incoming),
    Presence(u64, PresenceSlot),
    Closed(u64, String),
    Failed(String),
}

#[derive(Clone)]
pub struct Events {
    pub tx: Sender<NetEvent>,
    pub waker: Arc<dyn Waker>,
}

impl Events {
    pub fn send(&self, ev: NetEvent) {
        if self.tx.send(ev).is_ok() {
            self.waker.wake();
        }
    }
}

pub type PresenceSlot = Arc<Mutex<Option<Presence>>>;

const MAX_PRESENCE_SLOTS: usize = 64;

struct Inbound {
    peer: u64,
    events: Events,
    presence: HashMap<u64, PresenceSlot>,
}

impl Inbound {
    fn new(peer: u64, events: Events) -> Inbound {
        Inbound {
            peer,
            events,
            presence: HashMap::new(),
        }
    }

    fn push(&mut self, i: Incoming) {
        let Incoming::Presence(p) = i else {
            self.presence.clear();
            return self.events.send(NetEvent::Frame(self.peer, i));
        };
        if let Some(slot) = self.presence.get(&p.id)
            && let Some(waiting) = slot.lock().as_mut()
        {
            *waiting = p;
            return;
        }
        if self.presence.len() >= MAX_PRESENCE_SLOTS {
            self.presence.clear();
        }
        let id = p.id;
        let slot = Arc::new(Mutex::new(Some(p)));
        self.presence.insert(id, slot.clone());
        self.events.send(NetEvent::Presence(self.peer, slot));
    }
}

pub trait Link: Send {
    fn send(&self, peer: u64, frame: &Frame);
    fn queued(&self, peer: u64) -> usize;
}

pub trait Transport: Send + Sync {
    fn listen(&self, key: [u8; 32], auth: wire::Auth, events: Events) -> Box<dyn Link>;
    fn dial(
        &self,
        addr: &[u8],
        key: [u8; 32],
        hello: Option<wire::Auth>,
        events: Events,
    ) -> Box<dyn Link>;
    fn shutdown(&self, _budget: std::time::Duration) {}
}

type Peers<S> = Arc<Mutex<HashMap<u64, S>>>;
type Pipe = (Sender<Vec<u8>>, Arc<AtomicUsize>);
type MemPeers = Peers<Pipe>;
type QuicPeers = Peers<(
    tokio::sync::mpsc::UnboundedSender<Vec<u8>>,
    Arc<AtomicUsize>,
)>;
type Tries = Arc<Mutex<wire::Tries>>;
type Listeners = Arc<Mutex<HashMap<Vec<u8>, (Events, MemPeers, u64, wire::Admit, Tries)>>>;
pub const MAX_QUEUED: usize = 4 * wire::MAX_FRAME;
const MAX_WAITING: usize = 1024;
const MAX_PENDING: usize = 8;
const HELLO_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

#[derive(Clone, Default)]
pub struct Memory {
    listeners: Listeners,
    bytes_per_sec: Option<usize>,
}

impl Memory {
    pub fn throttled(bytes_per_sec: usize) -> Memory {
        Memory {
            bytes_per_sec: Some(bytes_per_sec.max(1)),
            ..Memory::default()
        }
    }
}

struct MemLink {
    peers: MemPeers,
    addr: Option<(Vec<u8>, Memory)>,
}

impl Link for MemLink {
    fn send(&self, peer: u64, frame: &Frame) {
        let mut peers = self.peers.lock();
        let Some((tx, queued)) = peers.get(&peer) else {
            return;
        };
        let b = frame.encode();
        if queued.fetch_add(b.len(), Ordering::Relaxed) + b.len() > MAX_QUEUED {
            peers.remove(&peer);
            return;
        }
        let _ = tx.send(b);
    }

    fn queued(&self, peer: u64) -> usize {
        self.peers
            .lock()
            .get(&peer)
            .map_or(0, |(_, q)| q.load(Ordering::Relaxed))
    }
}

impl Drop for MemLink {
    fn drop(&mut self) {
        if let Some((addr, m)) = self.addr.take() {
            m.listeners.lock().remove(&addr);
        }
        self.peers.lock().clear();
    }
}

type Gate = Box<dyn FnOnce(&[u8]) -> bool + Send>;

fn gate_hello(
    tries: &Mutex<wire::Tries>,
    who: &[u8],
    first: &[u8],
    admit: &wire::Admit,
    ekm: &[u8; 32],
) -> Result<(), &'static str> {
    let now = std::time::Instant::now();
    if admit.key.is_some() && tries.lock().blocked(who, now) {
        return Err(wire::TOO_MANY);
    }
    let r = wire::check_hello(first, admit, ekm);
    match r {
        Err(wire::WRONG_PASSWORD) => tries.lock().failed(who, now),
        Ok(()) if admit.key.is_some() => tries.lock().ok(),
        _ => {}
    }
    r
}

fn mem_pipe(to: Events, peer: u64, gate: Option<Gate>, rate: Option<usize>) -> Pipe {
    let (tx, rx) = crossbeam_channel::unbounded::<Vec<u8>>();
    let queued: Arc<AtomicUsize> = Arc::default();
    let q = queued.clone();
    std::thread::spawn(move || {
        let mut rx = rx.into_iter().inspect(|b| {
            if let Some(r) = rate {
                std::thread::sleep(std::time::Duration::from_secs_f64(
                    b.len() as f64 / r as f64,
                ));
            }
            q.fetch_sub(b.len(), Ordering::Relaxed);
        });
        if let Some(gate) = gate {
            match rx.next() {
                Some(first) if gate(&first) => {}
                _ => return,
            }
        }
        let mut inbound = Inbound::new(peer, to.clone());
        for b in rx {
            let why = match b.get(4..).map(wire::decode) {
                Some(Ok(i)) => {
                    inbound.push(i);
                    continue;
                }
                Some(Err(e)) => e,
                None => "short frame".into(),
            };
            return to.send(NetEvent::Closed(peer, why));
        }
        to.send(NetEvent::Closed(peer, tr("the peer left").into()));
    });
    (tx, queued)
}

impl Transport for Memory {
    fn listen(&self, key: [u8; 32], auth: wire::Auth, events: Events) -> Box<dyn Link> {
        let addr = key.to_vec();
        let peers: MemPeers = Arc::default();
        self.listeners.lock().insert(
            addr.clone(),
            (
                events.clone(),
                peers.clone(),
                0,
                auth.admit(),
                Arc::default(),
            ),
        );
        events.send(NetEvent::Listening(addr.clone()));
        Box::new(MemLink {
            peers,
            addr: Some((addr, self.clone())),
        })
    }

    fn dial(
        &self,
        addr: &[u8],
        key: [u8; 32],
        hello: Option<wire::Auth>,
        events: Events,
    ) -> Box<dyn Link> {
        let peers: MemPeers = Arc::default();
        let ekm: [u8; 32] = wire::random().unwrap_or([7; 32]);
        let first = hello.map(|h| h.admit().hello(&ekm));
        let mut l = self.listeners.lock();
        let Some((host, host_peers, count, admit, tries)) = l.get_mut(addr) else {
            events.send(NetEvent::Failed(
                tr("the host is not sharing this note any more").into(),
            ));
            return Box::new(MemLink { peers, addr: None });
        };
        *count += 1;
        let id = *count;
        let to_guest = mem_pipe(events.clone(), 0, None, self.bytes_per_sec);
        let (h, hp, admit, tries) = (host.clone(), host_peers.clone(), *admit, tries.clone());
        let gate: Gate = Box::new(move |first: &[u8]| {
            match gate_hello(&tries, b"memory", first, &admit, &ekm) {
                Ok(()) => {
                    hp.lock().insert(id, to_guest);
                    h.send(NetEvent::Connected(id, key));
                    true
                }
                Err(why) => {
                    let _ = to_guest.0.send(Frame::Refused(why.into()).encode());
                    false
                }
            }
        });
        let pipe = mem_pipe(host.clone(), id, Some(gate), self.bytes_per_sec);
        events.send(NetEvent::Connected(0, [0; 32]));
        if let Some(f) = first {
            let b = f.encode();
            pipe.1.fetch_add(b.len(), Ordering::Relaxed);
            let _ = pipe.0.send(b);
        }
        peers.lock().insert(0, pipe);
        Box::new(MemLink { peers, addr: None })
    }
}

pub struct Iroh {
    rt: tokio::runtime::Runtime,
    local_only: bool,
    exit: tokio::sync::watch::Sender<bool>,
    live: Arc<AtomicUsize>,
}

struct Live(Arc<AtomicUsize>);

impl Live {
    fn new(n: &Arc<AtomicUsize>) -> Live {
        n.fetch_add(1, Ordering::SeqCst);
        Live(n.clone())
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

#[derive(Clone)]
struct Close {
    ending: Arc<AtomicBool>,
    exit: tokio::sync::watch::Receiver<bool>,
}

const ALPN: &[u8] = b"iron-sheets/collab/1";
const NET_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);
const FLUSH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);
const EXIT_FLUSH: std::time::Duration = std::time::Duration::from_millis(100);
const ENDED: &[u8] = b"ended";

fn ended(e: &dyn std::fmt::Display) -> String {
    fill(
        tr("connection ended: {error}"),
        &[("error", &e.to_string())],
    )
}

fn unreachable_host(e: &dyn std::fmt::Display) -> String {
    fill(
        tr("cannot reach the host: {error}"),
        &[("error", &e.to_string())],
    )
}

impl Iroh {
    pub fn new(local_only: bool) -> std::io::Result<Iroh> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("collab-net")
            .enable_all()
            .build()?;
        Ok(Iroh {
            rt,
            local_only,
            exit: tokio::sync::watch::channel(false).0,
            live: Arc::default(),
        })
    }

    async fn endpoint(local_only: bool, key: Option<[u8; 32]>) -> Result<iroh::Endpoint, String> {
        let b = if local_only {
            iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
                .relay_mode(iroh::RelayMode::Disabled)
                .clear_ip_transports()
                .bind_addr("127.0.0.1:0")
                .map_err(|e| e.to_string())?
        } else {
            iroh::Endpoint::builder(iroh::endpoint::presets::N0)
        };
        let b = match key {
            Some(k) => b.secret_key(iroh::SecretKey::from_bytes(&k)),
            None => b,
        };
        b.alpns(vec![ALPN.to_vec()]).bind().await.map_err(|e| {
            fill(
                tr("cannot start networking: {error}"),
                &[("error", &e.to_string())],
            )
        })
    }
}

struct IrohLink {
    peers: QuicPeers,
    _stop: tokio::sync::oneshot::Sender<()>,
}

impl Link for IrohLink {
    fn send(&self, peer: u64, frame: &Frame) {
        let mut peers = self.peers.lock();
        let Some((tx, queued)) = peers.get(&peer) else {
            return;
        };
        let b = frame.encode();
        if queued.fetch_add(b.len(), Ordering::Relaxed) + b.len() > MAX_QUEUED {
            peers.remove(&peer);
            return;
        }
        let _ = tx.send(b);
    }

    fn queued(&self, peer: u64) -> usize {
        self.peers
            .lock()
            .get(&peer)
            .map_or(0, |(_, q)| q.load(Ordering::Relaxed))
    }
}

async fn room_for(events: &Events, bytes: usize) {
    let full = |n: usize| n > MAX_WAITING || n.saturating_mul(bytes) > MAX_QUEUED;
    while full(events.tx.len()) {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
}

async fn read_frames(
    mut recv: iroh::endpoint::RecvStream,
    peer: u64,
    events: &Events,
) -> (String, bool) {
    let mut inbound = Inbound::new(peer, events.clone());
    loop {
        let mut head = [0; 4];
        if let Err(e) = recv.read_exact(&mut head).await {
            let clean = matches!(e, iroh::endpoint::ReadExactError::FinishedEarly(0));
            return (ended(&e), clean);
        }
        let n = match wire::frame_len(head) {
            Ok(n) => n,
            Err(e) => return (e, false),
        };
        let mut body = vec![0; n];
        if let Err(e) = recv.read_exact(&mut body).await {
            return (ended(&e), false);
        }
        room_for(events, n).await;
        match wire::decode(&body) {
            Ok(i) => inbound.push(i),
            Err(e) => {
                let why = fill(tr("bad data from the peer: {error}"), &[("error", &e)]);
                return (why, false);
            }
        }
    }
}

fn ekm_of(conn: &iroh::endpoint::Connection) -> Option<[u8; 32]> {
    let mut ekm = [0; 32];
    conn.export_keying_material(&mut ekm, wire::EKM_LABEL, b"")
        .ok()
        .map(|()| ekm)
}

async fn admit_conn(
    conn: &iroh::endpoint::Connection,
    gate: &wire::Admit,
    tries: &Mutex<wire::Tries>,
) -> Option<(iroh::endpoint::SendStream, iroh::endpoint::RecvStream)> {
    let (mut send, mut recv) = tokio::time::timeout(HELLO_TIMEOUT, conn.accept_bi())
        .await
        .ok()?
        .ok()?;
    let read = tokio::time::timeout(HELLO_TIMEOUT, async {
        let mut head = [0; 4];
        recv.read_exact(&mut head).await.ok()?;
        let Some(n) = wire::hello_len(head) else {
            return Some(head.to_vec());
        };
        let mut first = vec![0; n];
        first[..4].copy_from_slice(&head);
        recv.read_exact(&mut first[4..]).await.ok()?;
        Some(first)
    })
    .await;
    let why = match (read, ekm_of(conn)) {
        (Ok(Some(first)), Some(ekm)) => {
            match gate_hello(tries, conn.remote_id().as_bytes(), &first, gate, &ekm) {
                Ok(()) => return Some((send, recv)),
                Err(why) => why,
            }
        }
        _ => "no hello",
    };
    let _ = send.write_all(&Frame::Refused(why.into()).encode()).await;
    let _ = send.finish();
    let _ = tokio::time::timeout(std::time::Duration::from_secs(2), conn.closed()).await;
    conn.close(1u32.into(), b"refused");
    None
}

async fn run_conn(
    conn: iroh::endpoint::Connection,
    streams: (iroh::endpoint::SendStream, iroh::endpoint::RecvStream),
    peer: u64,
    peers: QuicPeers,
    events: Events,
    close: Close,
) {
    let (mut send, recv) = streams;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
    let queued: Arc<AtomicUsize> = Arc::default();
    peers.lock().insert(peer, (tx, queued.clone()));
    events.send(NetEvent::Connected(peer, *conn.remote_id().as_bytes()));
    let c = conn.clone();
    let writer = tokio::spawn(async move {
        while let Some(b) = rx.recv().await {
            if send.write_all(&b).await.is_err() {
                return c.close(0u32.into(), b"bye");
            }
            queued.fetch_sub(b.len(), Ordering::Relaxed);
        }
        let _ = send.finish();
        let Close { ending, mut exit } = close;
        let _ = tokio::time::timeout(FLUSH_TIMEOUT, async {
            tokio::select! {
                _ = send.stopped() => {}
                () = async {
                    let _ = exit.wait_for(|e| *e).await;
                    tokio::time::sleep(EXIT_FLUSH).await;
                } => {}
            }
        })
        .await;
        let ended = ending.load(Ordering::SeqCst);
        c.close(0u32.into(), if ended { ENDED } else { b"bye" });
    });
    let (why, clean) = read_frames(recv, peer, &events).await;
    let closed = if clean {
        tokio::time::timeout(FLUSH_TIMEOUT, conn.closed())
            .await
            .ok()
    } else {
        conn.close_reason()
    };
    peers.lock().remove(&peer);
    writer.abort();
    conn.close(0u32.into(), b"bye");
    if matches!(closed, Some(iroh::endpoint::ConnectionError::ApplicationClosed(c)) if &c.reason[..] == ENDED)
    {
        events.send(NetEvent::Frame(peer, Incoming::Ended(None)));
    }
    events.send(NetEvent::Closed(peer, why));
}

impl Transport for Iroh {
    fn listen(&self, key: [u8; 32], auth: wire::Auth, events: Events) -> Box<dyn Link> {
        let peers: QuicPeers = Arc::default();
        let (stop, mut stopped) = tokio::sync::oneshot::channel::<()>();
        let (p, local_only) = (peers.clone(), self.local_only);
        let live = Live::new(&self.live);
        let close = Close {
            ending: Arc::default(),
            exit: self.exit.subscribe(),
        };
        self.rt.spawn(async move {
            let _live = live;
            let start = async move {
                let admit = tokio::task::spawn_blocking(move || auth.admit())
                    .await
                    .map_err(|e| e.to_string())?;
                let ep = Iroh::endpoint(local_only, Some(key)).await?;
                if !local_only {
                    let _ = tokio::time::timeout(NET_TIMEOUT, ep.online()).await;
                }
                Ok::<_, String>((ep, admit))
            };
            let (ep, admit) = tokio::select! {
                r = start => match r {
                    Ok(x) => x,
                    Err(e) => return events.send(NetEvent::Failed(e)),
                },
                _ = &mut stopped => return,
            };
            let mut addr = ep.addr();
            if local_only {
                addr = iroh::EndpointAddr::from_parts(
                    ep.id(),
                    ep.bound_sockets().into_iter().map(iroh::TransportAddr::Ip),
                );
            }
            match postcard::to_stdvec(&addr) {
                Ok(a) => events.send(NetEvent::Listening(a)),
                Err(e) => return events.send(NetEvent::Failed(e.to_string())),
            }
            let mut next = 0;
            let pending: Arc<AtomicUsize> = Arc::default();
            let tries: Tries = Arc::default();
            let mut conns = tokio::task::JoinSet::new();
            loop {
                while conns.try_join_next().is_some() {}
                let incoming = tokio::select! {
                    i = ep.accept() => i,
                    _ = &mut stopped => {
                        close.ending.store(true, Ordering::SeqCst);
                        None
                    }
                };
                let Some(incoming) = incoming else { break };
                if pending.fetch_add(1, Ordering::Relaxed) >= MAX_PENDING {
                    pending.fetch_sub(1, Ordering::Relaxed);
                    drop(incoming);
                    continue;
                }
                next += 1;
                let (peer, p, ev, pending, tries, close) = (
                    next,
                    p.clone(),
                    events.clone(),
                    pending.clone(),
                    tries.clone(),
                    close.clone(),
                );
                conns.spawn(async move {
                    let admitted = match tokio::time::timeout(HELLO_TIMEOUT, incoming).await {
                        Ok(Ok(conn)) => admit_conn(&conn, &admit, &tries).await.map(|s| (conn, s)),
                        _ => None,
                    };
                    pending.fetch_sub(1, Ordering::Relaxed);
                    if let Some((conn, streams)) = admitted {
                        run_conn(conn, streams, peer, p, ev, close).await;
                    }
                });
            }
            p.lock().clear();
            let _ = tokio::time::timeout(FLUSH_TIMEOUT, conns.join_all()).await;
            ep.close().await;
        });
        Box::new(IrohLink { peers, _stop: stop })
    }

    fn dial(
        &self,
        addr: &[u8],
        key: [u8; 32],
        hello: Option<wire::Auth>,
        events: Events,
    ) -> Box<dyn Link> {
        let peers: QuicPeers = Arc::default();
        let (stop, mut stopped) = tokio::sync::oneshot::channel::<()>();
        let (p, local_only) = (peers.clone(), self.local_only);
        let addr: Result<iroh::EndpointAddr, String> = postcard::from_bytes(addr)
            .map_err(|_| tr("the ticket's address is damaged").to_string());
        let live = Live::new(&self.live);
        let close = Close {
            ending: Arc::default(),
            exit: self.exit.subscribe(),
        };
        self.rt.spawn(async move {
            let _live = live;
            let run = async move {
                let addr = addr?;
                let admit = match hello {
                    Some(h) => Some(
                        tokio::task::spawn_blocking(move || h.admit())
                            .await
                            .map_err(|e| e.to_string())?,
                    ),
                    None => None,
                };
                let ep = Iroh::endpoint(local_only, Some(key)).await?;
                let conn = match tokio::time::timeout(NET_TIMEOUT, ep.connect(addr, ALPN)).await {
                    Ok(Ok(c)) => c,
                    Ok(Err(e)) => return Err(unreachable_host(&e)),
                    Err(_) => {
                        return Err(tr(
                            "the host did not answer (offline, or not sharing any more)",
                        )
                        .to_string());
                    }
                };
                let mut streams = conn.open_bi().await.map_err(|e| unreachable_host(&e))?;
                if let Some(a) = admit {
                    let ekm = ekm_of(&conn).ok_or_else(|| unreachable_host(&"no session keys"))?;
                    streams
                        .0
                        .write_all(&a.hello(&ekm).encode())
                        .await
                        .map_err(|e| unreachable_host(&e))?;
                }
                Ok((ep, conn, streams))
            };
            let (ep, conn, streams) = tokio::select! {
                r = run => match r {
                    Ok(x) => x,
                    Err(e) => return events.send(NetEvent::Failed(e)),
                },
                _ = &mut stopped => return,
            };
            tokio::select! {
                () = run_conn(conn, streams, 0, p, events, close) => {}
                _ = stopped => {}
            }
            ep.close().await;
        });
        Box::new(IrohLink { peers, _stop: stop })
    }

    fn shutdown(&self, budget: std::time::Duration) {
        self.exit.send_replace(true);
        let end = std::time::Instant::now() + budget;
        while self.live.load(Ordering::SeqCst) > 0 && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Counting(AtomicUsize);
    impl Waker for Counting {
        fn wake(&self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn a_peer_waits_while_too_much_is_unread() {
        let (tx, rx) = crossbeam_channel::unbounded();
        let events = Events {
            tx,
            waker: Arc::new(crate::test_support::NoopWaker),
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("runtime");
        let fits = |bytes: usize| {
            let soon = std::time::Duration::from_millis(50);
            rt.block_on(async { tokio::time::timeout(soon, room_for(&events, bytes)).await })
                .is_ok()
        };
        let add = |n: usize| {
            for _ in 0..n {
                let slot = PresenceSlot::default();
                events.send(NetEvent::Presence(1, slot));
            }
        };
        add(4);
        assert!(fits(wire::MAX_FRAME));
        add(1);
        assert!(!fits(wire::MAX_FRAME) && fits(1000));
        add(MAX_WAITING);
        assert!(!fits(1));
        while rx.try_recv().is_ok() {}
        assert!(fits(wire::MAX_FRAME));
    }

    #[test]
    fn a_presence_flood_is_one_event_and_one_wake_until_taken() {
        let net = Memory::default();
        let auth = wire::Auth {
            note: [1; 16],
            token: [2; 16],
            password: None,
        };
        let (tx, rx) = crossbeam_channel::unbounded();
        let wakes = Arc::new(Counting(AtomicUsize::new(0)));
        let events = Events {
            tx,
            waker: wakes.clone(),
        };
        let _host = net.listen([3; 32], auth.clone(), events);
        let (gtx, _grx) = crossbeam_channel::unbounded();
        let guest_events = Events {
            tx: gtx,
            waker: Arc::new(crate::test_support::NoopWaker),
        };
        let guest = net.dial(&[3; 32], [4; 32], None, guest_events);
        guest.send(
            0,
            &Frame::Hello {
                version: wire::VERSION,
                note: auth.note,
                token: auth.token,
                proof: [0; 32],
            },
        );
        let presence = |n: u64| {
            Frame::Presence(Presence {
                id: 9,
                name: format!("p{n}"),
                color: [0; 3],
                item: None,
                top: None,
                sel: None,
                host: false,
            })
        };
        for n in 0..200 {
            guest.send(0, &presence(n));
        }
        guest.send(0, &Frame::Sv(0, vec![0]));
        guest.send(0, &presence(500));
        let mut got = Vec::new();
        let t0 = std::time::Instant::now();
        while got.len() < 5 && t0.elapsed() < std::time::Duration::from_secs(10) {
            got.extend(rx.try_iter());
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        got.extend(rx.try_iter());
        assert_eq!(got.len(), 5);
        assert!(matches!(got[0], NetEvent::Listening(_)));
        assert!(matches!(got[1], NetEvent::Connected(_, [4, ..])));
        assert!(matches!(got[3], NetEvent::Frame(_, Incoming::Sv(..))));
        let names: Vec<String> = got
            .iter()
            .filter_map(|e| match e {
                NetEvent::Presence(_, s) => s.lock().take().map(|p| p.name),
                _ => None,
            })
            .collect();
        assert_eq!(names, ["p199", "p500"]);
        assert_eq!(wakes.0.load(Ordering::Relaxed), 5);
    }

    fn next_event(rx: &crossbeam_channel::Receiver<NetEvent>) -> NetEvent {
        match rx.recv_timeout(std::time::Duration::from_secs(10)) {
            Ok(e) => e,
            Err(e) => panic!("no event: {e}"),
        }
    }

    #[test]
    fn a_share_ended_without_its_frame_still_ends_the_share_for_the_guest() {
        let net = Iroh::new(true).expect("runtime");
        let auth = wire::Auth {
            note: [1; 16],
            token: [2; 16],
            password: None,
        };
        let events = |tx| Events {
            tx,
            waker: Arc::new(crate::test_support::NoopWaker),
        };
        let (htx, hrx) = crossbeam_channel::unbounded();
        let host = net.listen([3; 32], auth.clone(), events(htx));
        let NetEvent::Listening(addr) = next_event(&hrx) else {
            panic!("not listening");
        };
        let (gtx, grx) = crossbeam_channel::unbounded();
        let _guest = net.dial(&addr, [9; 32], Some(auth), events(gtx));
        assert!(matches!(next_event(&grx), NetEvent::Connected(0, _)));
        let NetEvent::Connected(_, who) = next_event(&hrx) else {
            panic!("not connected");
        };
        assert_eq!(
            &who,
            iroh::SecretKey::from_bytes(&[9; 32]).public().as_bytes(),
            "the host learns the guest's authenticated key"
        );
        drop(host);
        assert!(
            matches!(next_event(&grx), NetEvent::Frame(0, Incoming::Ended(None))),
            "the close reason says the share ended"
        );
        assert!(matches!(next_event(&grx), NetEvent::Closed(0, _)));
    }

    #[test]
    fn a_typical_ticket_is_short() {
        let relay: iroh::RelayUrl = "https://euc1-1.relay.n0.iroh.link./"
            .parse()
            .expect("relay url");
        let ips = [
            "192.168.178.23:51234",
            "203.0.113.77:51234",
            "[2001:db8:4f2a:1c00:1234:5678:9abc:def0]:51235",
            "[2001:db8:4f2a:1c00:a1b2:c3d4:e5f6:789a]:51235",
        ];
        let addr = iroh::EndpointAddr::from_parts(
            iroh::SecretKey::from_bytes(&[3; 32]).public(),
            std::iter::once(iroh::TransportAddr::Relay(relay)).chain(
                ips.iter()
                    .map(|a| iroh::TransportAddr::Ip(a.parse().expect("socket address"))),
            ),
        );
        let t = wire::Ticket {
            note: [7; 16],
            token: [9; 16],
            folder: false,
            password: false,
            name: "Meeting notes.md".into(),
            addr: postcard::to_stdvec(&addr).expect("postcard"),
        };
        let s = t.encode();
        eprintln!("typical ticket: {} chars", s.len());
        assert!(s.len() <= 260, "{} chars, 380 as hex: {s}", s.len());
        assert_eq!(wire::Ticket::parse(&s), Ok(t));
    }
}
