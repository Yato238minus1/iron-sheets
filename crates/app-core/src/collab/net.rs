use super::wire::{self, Frame, Incoming, Presence};
use crate::i18n::{fill, tr};
use crate::platform::Waker;
use crossbeam_channel::Sender;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

pub enum NetEvent {
    Listening(Vec<u8>),
    Connected(u64),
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
    fn dial(&self, addr: &[u8], events: Events) -> Box<dyn Link>;
}

type Peers<S> = Arc<Mutex<HashMap<u64, S>>>;
type Pipe = (Sender<Vec<u8>>, Arc<AtomicUsize>);
type MemPeers = Peers<Pipe>;
type QuicPeers = Peers<(
    tokio::sync::mpsc::UnboundedSender<Vec<u8>>,
    Arc<AtomicUsize>,
)>;
type Listeners = Arc<Mutex<HashMap<Vec<u8>, (Events, MemPeers, u64, wire::Auth)>>>;
pub const MAX_QUEUED: usize = 4 * wire::MAX_FRAME;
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
        self.listeners
            .lock()
            .insert(addr.clone(), (events.clone(), peers.clone(), 0, auth));
        events.send(NetEvent::Listening(addr.clone()));
        Box::new(MemLink {
            peers,
            addr: Some((addr, self.clone())),
        })
    }

    fn dial(&self, addr: &[u8], events: Events) -> Box<dyn Link> {
        let peers: MemPeers = Arc::default();
        let mut l = self.listeners.lock();
        let Some((host, host_peers, count, auth)) = l.get_mut(addr) else {
            events.send(NetEvent::Failed(
                tr("the host is not sharing this note any more").into(),
            ));
            return Box::new(MemLink { peers, addr: None });
        };
        *count += 1;
        let id = *count;
        let to_guest = mem_pipe(events.clone(), 0, None, self.bytes_per_sec);
        let (h, hp, auth) = (host.clone(), host_peers.clone(), *auth);
        let gate: Gate = Box::new(move |first: &[u8]| match wire::check_hello(first, &auth) {
            Ok(()) => {
                hp.lock().insert(id, to_guest);
                h.send(NetEvent::Connected(id));
                true
            }
            Err(why) => {
                let _ = to_guest.0.send(Frame::Refused(why.into()).encode());
                false
            }
        });
        peers.lock().insert(
            0,
            mem_pipe(host.clone(), id, Some(gate), self.bytes_per_sec),
        );
        events.send(NetEvent::Connected(0));
        Box::new(MemLink { peers, addr: None })
    }
}

pub struct Iroh {
    rt: tokio::runtime::Runtime,
    local_only: bool,
}

const ALPN: &[u8] = b"iron-sheets/collab/1";
const NET_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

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
        Ok(Iroh { rt, local_only })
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

async fn read_frames(mut recv: iroh::endpoint::RecvStream, peer: u64, events: &Events) -> String {
    let mut inbound = Inbound::new(peer, events.clone());
    loop {
        let mut head = [0; 4];
        if let Err(e) = recv.read_exact(&mut head).await {
            return ended(&e);
        }
        let n = match wire::frame_len(head) {
            Ok(n) => n,
            Err(e) => return e,
        };
        let mut body = vec![0; n];
        if let Err(e) = recv.read_exact(&mut body).await {
            return ended(&e);
        }
        match wire::decode(&body) {
            Ok(i) => inbound.push(i),
            Err(e) => {
                return fill(tr("bad data from the peer: {error}"), &[("error", &e)]);
            }
        }
    }
}

async fn admit(
    conn: &iroh::endpoint::Connection,
    auth: &wire::Auth,
) -> Option<(iroh::endpoint::SendStream, iroh::endpoint::RecvStream)> {
    let (mut send, mut recv) = tokio::time::timeout(HELLO_TIMEOUT, conn.accept_bi())
        .await
        .ok()?
        .ok()?;
    let mut first = [0; wire::HELLO_FRAME];
    let read = tokio::time::timeout(HELLO_TIMEOUT, recv.read_exact(&mut first)).await;
    let why = match read {
        Ok(Ok(())) => match wire::check_hello(&first, auth) {
            Ok(()) => return Some((send, recv)),
            Err(why) => why,
        },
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
) {
    let (mut send, recv) = streams;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
    let queued: Arc<AtomicUsize> = Arc::default();
    peers.lock().insert(peer, (tx, queued.clone()));
    events.send(NetEvent::Connected(peer));
    let c = conn.clone();
    let writer = tokio::spawn(async move {
        while let Some(b) = rx.recv().await {
            if send.write_all(&b).await.is_err() {
                break;
            }
            queued.fetch_sub(b.len(), Ordering::Relaxed);
        }
        c.close(0u32.into(), b"bye");
    });
    let why = read_frames(recv, peer, &events).await;
    peers.lock().remove(&peer);
    writer.abort();
    conn.close(0u32.into(), b"bye");
    events.send(NetEvent::Closed(peer, why));
}

impl Transport for Iroh {
    fn listen(&self, key: [u8; 32], auth: wire::Auth, events: Events) -> Box<dyn Link> {
        let peers: QuicPeers = Arc::default();
        let (stop, mut stopped) = tokio::sync::oneshot::channel::<()>();
        let (p, local_only) = (peers.clone(), self.local_only);
        self.rt.spawn(async move {
            let start = async {
                let ep = Iroh::endpoint(local_only, Some(key)).await?;
                if !local_only {
                    let _ = tokio::time::timeout(NET_TIMEOUT, ep.online()).await;
                }
                Ok::<_, String>(ep)
            };
            let ep = tokio::select! {
                r = start => match r {
                    Ok(ep) => ep,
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
            loop {
                let incoming = tokio::select! {
                    i = ep.accept() => i,
                    _ = &mut stopped => None,
                };
                let Some(incoming) = incoming else { break };
                if pending.fetch_add(1, Ordering::Relaxed) >= MAX_PENDING {
                    pending.fetch_sub(1, Ordering::Relaxed);
                    drop(incoming);
                    continue;
                }
                next += 1;
                let (peer, p, ev, pending) = (next, p.clone(), events.clone(), pending.clone());
                tokio::spawn(async move {
                    let admitted = match tokio::time::timeout(HELLO_TIMEOUT, incoming).await {
                        Ok(Ok(conn)) => admit(&conn, &auth).await.map(|s| (conn, s)),
                        _ => None,
                    };
                    pending.fetch_sub(1, Ordering::Relaxed);
                    if let Some((conn, streams)) = admitted {
                        run_conn(conn, streams, peer, p, ev).await;
                    }
                });
            }
            ep.close().await;
        });
        Box::new(IrohLink { peers, _stop: stop })
    }

    fn dial(&self, addr: &[u8], events: Events) -> Box<dyn Link> {
        let peers: QuicPeers = Arc::default();
        let (stop, mut stopped) = tokio::sync::oneshot::channel::<()>();
        let (p, local_only) = (peers.clone(), self.local_only);
        let addr: Result<iroh::EndpointAddr, String> = postcard::from_bytes(addr)
            .map_err(|_| tr("the ticket's address is damaged").to_string());
        self.rt.spawn(async move {
            let run = async {
                let addr = addr?;
                let ep = Iroh::endpoint(local_only, None).await?;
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
                let streams = conn.open_bi().await.map_err(|e| unreachable_host(&e))?;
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
                _ = run_conn(conn, streams, 0, p, events) => {}
                _ = stopped => {}
            }
            ep.close().await;
        });
        Box::new(IrohLink { peers, _stop: stop })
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
    fn a_presence_flood_is_one_event_and_one_wake_until_taken() {
        let net = Memory::default();
        let auth = wire::Auth {
            note: [1; 16],
            token: [2; 16],
        };
        let (tx, rx) = crossbeam_channel::unbounded();
        let wakes = Arc::new(Counting(AtomicUsize::new(0)));
        let events = Events {
            tx,
            waker: wakes.clone(),
        };
        let _host = net.listen([3; 32], auth, events);
        let (gtx, _grx) = crossbeam_channel::unbounded();
        let guest_events = Events {
            tx: gtx,
            waker: Arc::new(crate::test_support::NoopWaker),
        };
        let guest = net.dial(&[3; 32], guest_events);
        guest.send(
            0,
            &Frame::Hello {
                version: wire::VERSION,
                note: auth.note,
                token: auth.token,
            },
        );
        let presence = |n: u64| {
            Frame::Presence(Presence {
                id: 9,
                name: format!("p{n}"),
                color: [0; 3],
                item: None,
                sel: None,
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
        assert!(matches!(got[1], NetEvent::Connected(_)));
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
}
