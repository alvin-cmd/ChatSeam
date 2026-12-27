//! Authenticated LAN transport. Discovery data is always treated as untrusted.
use anyhow::{Context, Result, ensure};
use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use rand::{RngCore, rngs::OsRng};
use serde::{Deserialize, Serialize};
use snow::{Builder, HandshakeState, TransportState};
use std::{
    collections::{HashMap, HashSet},
    io::{Read, Write},
    net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};
use x25519_dalek::{X25519_BASEPOINT_BYTES, x25519};
use zeroize::Zeroizing;

const SERVICE: &str = "_chatseam._tcp.local.";
const NOISE: &str = "Noise_XX_25519_ChaChaPoly_BLAKE2s";
const PROTOCOL: u8 = 1;
const MAX_PLAIN: usize = 65_519;
const RETRY: Duration = Duration::from_secs(30);
const MAX_WORKERS: usize = 12;

/// A persistent X25519 key. The caller must protect it at rest.
pub struct Identity {
    secret: Zeroizing<[u8; 32]>,
    public: [u8; 32],
}
impl Identity {
    pub fn generate() -> Self {
        let mut secret = [0; 32];
        OsRng.fill_bytes(&mut secret);
        Self::from_secret(secret)
    }
    pub fn from_secret(secret: [u8; 32]) -> Self {
        let public = x25519(secret, X25519_BASEPOINT_BYTES);
        Self {
            secret: Zeroizing::new(secret),
            public,
        }
    }
    pub fn public_key(&self) -> [u8; 32] {
        self.public
    }
    pub fn secret_key(&self) -> &[u8; 32] {
        &self.secret
    }
}

#[derive(Clone, Debug)]
pub struct Peer {
    pub public_key: [u8; 32],
    pub name: String,
    pub address: SocketAddr,
}
#[derive(Clone, Debug)]
pub struct PairRequest {
    pub peer: Peer,
    pub code: String,
}
#[derive(Clone, Debug)]
pub struct NetworkConfig {
    pub name: String,
    pub listen: SocketAddr,
    pub discover: bool,
    pub pairing: bool,
    pub pair_targets: Vec<SocketAddr>,
    pub addresses: Vec<SocketAddr>,
}
pub trait Host: Send + Sync + 'static {
    fn config(&self) -> NetworkConfig;
    fn is_trusted(&self, key: &[u8; 32]) -> bool;
    /// Blocks until the local user accepts or rejects this code. Return false on expiry.
    fn pairing(&self, request: &PairRequest) -> bool;
    fn remember(&self, peer: &Peer) -> Result<()>;
    fn sync(&self, peer: &Peer, channel: &mut SecureChannel, initiator: bool) -> Result<()>;
    fn error(&self, message: &str);
    fn discovered(&self, _peers: &[Peer]) {}
}

fn write_frame(stream: &mut TcpStream, data: &[u8]) -> Result<()> {
    ensure!(data.len() <= u16::MAX as usize, "Frame is too large");
    stream.write_all(&(data.len() as u16).to_be_bytes())?;
    stream.write_all(data)?;
    Ok(())
}
fn read_frame(stream: &mut TcpStream) -> Result<Vec<u8>> {
    let mut size = [0; 2];
    stream.read_exact(&mut size)?;
    let mut frame = vec![0; u16::from_be_bytes(size) as usize];
    stream.read_exact(&mut frame)?;
    Ok(frame)
}

/// Encrypted, ordered, replay-protected messages for a single authenticated session.
pub struct SecureChannel {
    stream: TcpStream,
    noise: TransportState,
    host: Arc<dyn Host>,
    key: [u8; 32],
}
impl SecureChannel {
    fn check_trust(&self) -> Result<()> {
        ensure!(self.host.is_trusted(&self.key), "Device trust was revoked");
        Ok(())
    }
    pub fn send(&mut self, data: &[u8]) -> Result<()> {
        self.check_trust()?;
        self.write(data)
    }
    pub fn recv(&mut self) -> Result<Vec<u8>> {
        self.check_trust()?;
        let data = self.read()?;
        self.check_trust()?;
        Ok(data)
    }
    // Used only for protocol negotiation before either party is trusted.
    fn write(&mut self, data: &[u8]) -> Result<()> {
        ensure!(data.len() <= MAX_PLAIN, "Message is too large");
        let mut encrypted = vec![0; data.len() + 16];
        let n = self.noise.write_message(data, &mut encrypted)?;
        write_frame(&mut self.stream, &encrypted[..n])
    }
    fn read(&mut self) -> Result<Vec<u8>> {
        let encrypted = read_frame(&mut self.stream)?;
        ensure!(encrypted.len() >= 16, "Invalid encrypted frame");
        let mut data = vec![0; encrypted.len()];
        let n = self.noise.read_message(&encrypted, &mut data)?;
        data.truncate(n);
        Ok(data)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Greeting {
    version: u8,
    name: String,
    port: u16,
}

fn private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(x) => x.is_private() || x.is_loopback() || x.is_link_local(),
        IpAddr::V6(x) => x.is_loopback() || x.is_unique_local() || x.is_unicast_link_local(),
    }
}
fn valid_address(addr: SocketAddr) -> bool {
    addr.port() != 0 && private_ip(addr.ip())
}
fn code(handshake: &HandshakeState) -> String {
    // The full transcript includes both static keys and ephemeral keys.
    let bytes = handshake.get_handshake_hash();
    let number =
        u64::from_be_bytes(bytes[..8].try_into().expect("Noise hash length")) % 100_000_000;
    format!("{:04} {:04}", number / 10_000, number % 10_000)
}
fn noise_handshake(
    stream: &mut TcpStream,
    id: &Identity,
    initiator: bool,
) -> Result<(TransportState, [u8; 32], String)> {
    let params = NOISE.parse()?;
    let builder = Builder::new(params).local_private_key(id.secret_key());
    let mut handshake = if initiator {
        builder.build_initiator()?
    } else {
        builder.build_responder()?
    };
    let mut out = vec![0; 1024];
    let mut plain = vec![0; 1024];
    let send = |h: &mut HandshakeState, stream: &mut TcpStream, out: &mut [u8]| -> Result<()> {
        let n = h.write_message(&[], out)?;
        write_frame(stream, &out[..n])
    };
    let receive =
        |h: &mut HandshakeState, stream: &mut TcpStream, plain: &mut [u8]| -> Result<()> {
            let frame = read_frame(stream)?;
            ensure!(frame.len() <= 1024, "Handshake frame is too large");
            ensure!(
                h.read_message(&frame, plain)? == 0,
                "Unexpected handshake payload"
            );
            Ok(())
        };
    if initiator {
        send(&mut handshake, stream, &mut out)?;
        receive(&mut handshake, stream, &mut plain)?;
        send(&mut handshake, stream, &mut out)?;
    } else {
        receive(&mut handshake, stream, &mut plain)?;
        send(&mut handshake, stream, &mut out)?;
        receive(&mut handshake, stream, &mut plain)?;
    }
    let key: [u8; 32] = handshake
        .get_remote_static()
        .context("Missing peer key")?
        .try_into()?;
    ensure!(key != [0; 32], "Invalid peer key");
    ensure!(key != id.public_key(), "Cannot pair a device with itself");
    let verify = code(&handshake);
    Ok((handshake.into_transport_mode()?, key, verify))
}

struct Shared {
    stop: AtomicBool,
    host: Arc<dyn Host>,
    id: Identity,
    port: u16,
    wake: (Mutex<u64>, Condvar),
    candidates: Mutex<HashMap<String, Peer>>,
    outgoing: Mutex<HashSet<SocketAddr>>,
    active: Mutex<HashSet<[u8; 32]>>,
    workers: Mutex<usize>,
    sockets: Mutex<HashMap<u64, TcpStream>>,
    next_socket: std::sync::atomic::AtomicU64,
}
impl Shared {
    fn notify(&self) {
        let mut generation = self.wake.0.lock().unwrap();
        *generation = generation.wrapping_add(1);
        self.wake.1.notify_all();
    }
    fn worker(self: &Arc<Self>, stream: TcpStream, target: Option<SocketAddr>) {
        let id = self.next_socket.fetch_add(1, Ordering::Relaxed);
        {
            let mut workers = self.workers.lock().unwrap();
            if *workers >= MAX_WORKERS {
                if let Some(target) = target {
                    self.outgoing.lock().unwrap().remove(&target);
                }
                return;
            }
            let Ok(control) = stream.try_clone() else {
                if let Some(target) = target {
                    self.outgoing.lock().unwrap().remove(&target);
                }
                return;
            };
            self.sockets.lock().unwrap().insert(id, control);
            *workers += 1;
        }
        let shared = self.clone();
        thread::spawn(move || {
            if let Err(e) = shared.session(stream, target.is_some()) {
                // Failed unauthenticated inbound attempts should not flood the UI.
                if target.is_some() && !shared.stop.load(Ordering::Acquire) {
                    shared
                        .host
                        .error(&format!("Connection could not be completed: {e}"));
                }
            }
            if let Some(target) = target {
                shared.outgoing.lock().unwrap().remove(&target);
            }
            shared.sockets.lock().unwrap().remove(&id);
            *shared.workers.lock().unwrap() -= 1;
        });
    }
    fn session(&self, mut stream: TcpStream, initiator: bool) -> Result<()> {
        let remote_ip = stream.peer_addr()?.ip();
        ensure!(
            private_ip(remote_ip),
            "Only local network connections are allowed"
        );
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(Duration::from_secs(8)))?;
        stream.set_write_timeout(Some(Duration::from_secs(30)))?;
        let (noise, key, verify) = noise_handshake(&mut stream, &self.id, initiator)?;
        stream.set_read_timeout(Some(Duration::from_secs(120)))?;
        let mut ch = SecureChannel {
            stream,
            noise,
            host: self.host.clone(),
            key,
        };
        let cfg = self.host.config();
        ensure!(
            self.host.is_trusted(&key) || cfg.pairing,
            "Pairing is closed"
        );
        let greeting = Greeting {
            version: PROTOCOL,
            name: cfg.name.chars().take(80).collect(),
            port: self.port,
        };
        ch.write(&serde_json::to_vec(&greeting)?)?;
        let data = ch.read()?;
        ensure!(data.len() <= 1024, "Invalid greeting");
        let peer_info: Greeting = serde_json::from_slice(&data)?;
        ensure!(
            peer_info.version == PROTOCOL && peer_info.port != 0 && !peer_info.name.is_empty(),
            "Unsupported peer"
        );
        let peer = Peer {
            public_key: key,
            name: peer_info
                .name
                .chars()
                .filter(|c| !c.is_control())
                .take(80)
                .collect(),
            address: SocketAddr::new(remote_ip, peer_info.port),
        };
        // Avoid overlapping sync sessions with the same device, including during pairing.
        {
            let mut active = self.active.lock().unwrap();
            ensure!(active.insert(key), "Device already has an active session");
        }
        let result = (|| {
            let trusted = self.host.is_trusted(&key);
            let approved = trusted
                || (self.host.config().pairing
                    && self.host.pairing(&PairRequest {
                        peer: peer.clone(),
                        code: verify,
                    }));
            ensure!(!self.stop.load(Ordering::Acquire), "Network stopped");
            ch.write(&[u8::from(approved)])?;
            let response = ch.read()?;
            ensure!(approved && response == [1], "Device pairing was declined");
            if !trusted {
                ensure!(self.host.config().pairing, "Pairing was closed");
                self.host.remember(&peer)?;
            }
            ch.check_trust()?;
            ch.stream.set_read_timeout(Some(Duration::from_secs(120)))?;
            self.host.sync(&peer, &mut ch, initiator)
        })();
        self.active.lock().unwrap().remove(&key);
        result
    }
}

/// Controls the listener and reconnect scheduler. Call shutdown during application exit.
pub struct NetworkHandle {
    shared: Arc<Shared>,
    address: SocketAddr,
    threads: Vec<JoinHandle<()>>,
}
impl NetworkHandle {
    pub fn local_addr(&self) -> SocketAddr {
        self.address
    }
    pub fn wake(&self) {
        self.shared.notify();
    }
    pub fn shutdown(mut self) {
        self.shared.stop.store(true, Ordering::Release);
        self.shared.notify();
        for socket in self.shared.sockets.lock().unwrap().values() {
            let _ = socket.shutdown(Shutdown::Both);
        }
        let address = if self.address.ip().is_unspecified() {
            SocketAddr::new("127.0.0.1".parse().unwrap(), self.address.port())
        } else {
            self.address
        };
        let _ = TcpStream::connect_timeout(&address, Duration::from_secs(1));
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

pub fn start(identity: Identity, host: Arc<dyn Host>) -> Result<NetworkHandle> {
    let cfg = host.config();
    let listener = TcpListener::bind(cfg.listen).context("Cannot open the local sync listener")?;
    let address = listener.local_addr()?;
    let shared = Arc::new(Shared {
        stop: AtomicBool::new(false),
        host,
        id: identity,
        port: address.port(),
        wake: (Mutex::new(0), Condvar::new()),
        candidates: Mutex::new(HashMap::new()),
        outgoing: Mutex::new(HashSet::new()),
        active: Mutex::new(HashSet::new()),
        workers: Mutex::new(0),
        sockets: Mutex::new(HashMap::new()),
        next_socket: std::sync::atomic::AtomicU64::new(0),
    });
    let accept = shared.clone();
    let listener_thread = thread::spawn(move || {
        while !accept.stop.load(Ordering::Acquire) {
            match listener.accept() {
                Ok((stream, addr))
                    if !accept.stop.load(Ordering::Acquire) && private_ip(addr.ip()) =>
                {
                    accept.worker(stream, None)
                }
                Ok(_) => (),
                Err(e) => {
                    accept.host.error(&format!("Listener failed: {e}"));
                    break;
                }
            }
        }
    });
    let scheduler = shared.clone();
    let scheduler_thread = thread::spawn(move || schedule(scheduler));
    Ok(NetworkHandle {
        shared,
        address,
        threads: vec![listener_thread, scheduler_thread],
    })
}

fn schedule(shared: Arc<Shared>) {
    let mut mdns: Option<(ServiceDaemon, String)> = None;
    let mut last_name = String::new();
    while !shared.stop.load(Ordering::Acquire) {
        let observed = *shared.wake.0.lock().unwrap();
        let cfg = shared.host.config();
        if (!cfg.discover || cfg.name != last_name) && mdns.is_some() {
            if let Some((daemon, _)) = mdns.take() {
                let _ = daemon.shutdown();
            }
            shared.candidates.lock().unwrap().clear();
            shared.host.discovered(&[]);
        }
        if cfg.discover && mdns.is_none() {
            match discover(&shared, &cfg) {
                Ok(daemon) => {
                    last_name = cfg.name.clone();
                    mdns = Some(daemon);
                }
                Err(e) => shared
                    .host
                    .error(&format!("Device discovery unavailable: {e}")),
            }
        }
        let mut targets: HashSet<SocketAddr> = cfg.addresses.into_iter().collect();
        if cfg.pairing {
            targets.extend(cfg.pair_targets);
        }
        if cfg.discover {
            for peer in shared.candidates.lock().unwrap().values() {
                // The smaller public key dials when both peers discover one another.
                if peer.public_key != shared.id.public_key()
                    && shared.id.public_key() < peer.public_key
                    && (cfg.pairing || shared.host.is_trusted(&peer.public_key))
                {
                    targets.insert(peer.address);
                }
            }
        }
        for addr in targets {
            if !valid_address(addr) || addr.port() == shared.port && addr.ip().is_loopback() {
                continue;
            }
            if !shared.outgoing.lock().unwrap().insert(addr) {
                continue;
            }
            match TcpStream::connect_timeout(&addr, Duration::from_secs(3)) {
                Ok(stream) => shared.worker(stream, Some(addr)),
                Err(_) => {
                    shared.outgoing.lock().unwrap().remove(&addr);
                }
            }
        }
        let guard = shared.wake.0.lock().unwrap();
        if *guard == observed && !shared.stop.load(Ordering::Acquire) {
            let _ = shared.wake.1.wait_timeout(guard, RETRY).unwrap();
        }
    }
    if let Some((daemon, _)) = mdns {
        let _ = daemon.shutdown();
    }
}

fn discover(shared: &Arc<Shared>, cfg: &NetworkConfig) -> Result<(ServiceDaemon, String)> {
    let daemon = ServiceDaemon::new()?;
    let key = hex::encode(shared.id.public_key());
    let instance = format!("ChatSeam-{}", &key[..16]);
    let hostname = format!("chatseam-{}.local.", &key[..16]);
    let name: String = cfg
        .name
        .chars()
        .filter(|c| !c.is_control())
        .take(25)
        .collect();
    let info = ServiceInfo::new(
        SERVICE,
        &instance,
        &hostname,
        "",
        shared.port,
        &[("key", key.as_str()), ("name", name.as_str())][..],
    )?
    .enable_addr_auto();
    daemon.register(info)?;
    let events = daemon.browse(SERVICE)?;
    let state = shared.clone();
    thread::spawn(move || {
        while !state.stop.load(Ordering::Acquire) {
            match events.recv_timeout(Duration::from_secs(30)) {
                Ok(ServiceEvent::ServiceResolved(info)) => {
                    let Some(key) = info.get_property_val_str("key") else {
                        continue;
                    };
                    let Ok(bytes) = hex::decode(key) else {
                        continue;
                    };
                    let Ok(public_key): Result<[u8; 32], _> = bytes.try_into() else {
                        continue;
                    };
                    if public_key == state.id.public_key() {
                        continue;
                    }
                    let Some(ip) = info
                        .get_addresses()
                        .iter()
                        .map(|ip| ip.to_ip_addr())
                        // The sync listener binds IPv4. A dual-stack mDNS reply can
                        // otherwise select an unreachable scoped IPv6 address.
                        .find(|ip| ip.is_ipv4() && !ip.is_loopback() && private_ip(*ip))
                    else {
                        continue;
                    };
                    let address = SocketAddr::new(ip, info.get_port());
                    if !valid_address(address) {
                        continue;
                    }
                    let name = info
                        .get_property_val_str("name")
                        .unwrap_or("Device")
                        .chars()
                        .filter(|c| !c.is_control())
                        .take(80)
                        .collect();
                    let peer = Peer {
                        public_key,
                        name,
                        address,
                    };
                    let mut peers = state.candidates.lock().unwrap();
                    if peers.len() >= 128 && !peers.contains_key(info.get_fullname()) {
                        continue;
                    }
                    peers.insert(info.get_fullname().to_owned(), peer);
                    let list = peers.values().cloned().collect::<Vec<_>>();
                    drop(peers);
                    state.host.discovered(&list);
                    state.notify();
                }
                Ok(ServiceEvent::ServiceRemoved(_, name)) => {
                    let mut peers = state.candidates.lock().unwrap();
                    peers.remove(&name);
                    let list = peers.values().cloned().collect::<Vec<_>>();
                    drop(peers);
                    state.host.discovered(&list);
                    state.notify();
                }
                Ok(_) => (),
                Err(_) if events.is_disconnected() => break,
                Err(_) => (),
            }
        }
    });
    Ok((daemon, key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::time::Instant;

    struct TestHost {
        config: Mutex<NetworkConfig>,
        trusted: Mutex<HashSet<[u8; 32]>>,
        approve: AtomicBool,
        events: Sender<String>,
    }
    impl TestHost {
        fn new() -> (Arc<Self>, Receiver<String>) {
            let (events, rx) = mpsc::channel();
            let config = NetworkConfig {
                name: "Test device".into(),
                listen: "127.0.0.1:0".parse().unwrap(),
                discover: false,
                pairing: true,
                pair_targets: vec![],
                addresses: vec![],
            };
            (
                Arc::new(Self {
                    config: Mutex::new(config),
                    trusted: Mutex::new(HashSet::new()),
                    approve: AtomicBool::new(true),
                    events,
                }),
                rx,
            )
        }
    }
    impl Host for TestHost {
        fn config(&self) -> NetworkConfig {
            self.config.lock().unwrap().clone()
        }
        fn is_trusted(&self, key: &[u8; 32]) -> bool {
            self.trusted.lock().unwrap().contains(key)
        }
        fn pairing(&self, req: &PairRequest) -> bool {
            self.events.send(format!("code:{}", req.code)).unwrap();
            self.approve.load(Ordering::Acquire)
        }
        fn remember(&self, peer: &Peer) -> Result<()> {
            self.trusted.lock().unwrap().insert(peer.public_key);
            Ok(())
        }
        fn sync(&self, _: &Peer, ch: &mut SecureChannel, initiator: bool) -> Result<()> {
            if initiator {
                ch.send(b"private synthetic conversation")?;
                ensure!(ch.recv()? == b"ack", "Incorrect response");
            } else {
                ensure!(
                    ch.recv()? == b"private synthetic conversation",
                    "Incorrect message"
                );
                ch.send(b"ack")?;
            }
            let _ = self.events.send("sync".into());
            Ok(())
        }
        fn error(&self, msg: &str) {
            let _ = self.events.send(format!("error:{msg}"));
        }
    }
    fn event(rx: &Receiver<String>, prefix: &str) -> String {
        let deadline = Instant::now() + Duration::from_secs(8);
        while Instant::now() < deadline {
            if let Ok(msg) = rx.recv_timeout(Duration::from_millis(100))
                && msg.starts_with(prefix)
            {
                return msg;
            }
        }
        panic!("Timed out waiting for {prefix}");
    }
    #[test]
    fn pair_sync_reconnect_and_revoke() {
        let (a, arx) = TestHost::new();
        let (b, brx) = TestHost::new();
        let (aid, bid) = (Identity::generate(), Identity::generate());
        let (apub, bpub) = (aid.public_key(), bid.public_key());
        let ah = start(aid, a.clone()).unwrap();
        let bh = start(bid, b.clone()).unwrap();
        a.config.lock().unwrap().pair_targets.push(bh.local_addr());
        ah.wake();
        let ca = event(&arx, "code:");
        let cb = event(&brx, "code:");
        assert_eq!(ca, cb);
        assert_eq!(ca.len(), "code:1234 5678".len());
        event(&arx, "sync");
        event(&brx, "sync");
        assert!(a.is_trusted(&bpub) && b.is_trusted(&apub));
        {
            let mut cfg = a.config.lock().unwrap();
            cfg.pairing = false;
            cfg.pair_targets.clear();
            cfg.addresses.push(bh.local_addr());
        }
        b.config.lock().unwrap().pairing = false;
        // The previous worker may still be releasing its session lock.
        thread::sleep(Duration::from_millis(100));
        ah.wake();
        event(&arx, "sync");
        event(&brx, "sync");
        a.trusted.lock().unwrap().clear();
        b.trusted.lock().unwrap().clear();
        thread::sleep(Duration::from_millis(100));
        ah.wake();
        event(&arx, "error:");
        assert!(!a.is_trusted(&bpub) && !b.is_trusted(&apub));
        ah.shutdown();
        bh.shutdown();
    }
    #[test]
    fn rejection_never_establishes_trust() {
        let (a, arx) = TestHost::new();
        let (b, brx) = TestHost::new();
        b.approve.store(false, Ordering::Release);
        let (aid, bid) = (Identity::generate(), Identity::generate());
        let (apub, bpub) = (aid.public_key(), bid.public_key());
        let ah = start(aid, a.clone()).unwrap();
        let bh = start(bid, b.clone()).unwrap();
        a.config.lock().unwrap().pair_targets.push(bh.local_addr());
        ah.wake();
        event(&arx, "error:");
        event(&brx, "code:");
        assert!(!a.is_trusted(&bpub) && !b.is_trusted(&apub));
        ah.shutdown();
        bh.shutdown();
    }
    #[test]
    fn public_addresses_are_rejected() {
        assert!(!valid_address("8.8.8.8:1234".parse().unwrap()));
        assert!(!valid_address("127.0.0.1:0".parse().unwrap()));
        assert!(valid_address("192.168.10.2:1234".parse().unwrap()));
        assert!(valid_address("[::1]:1234".parse().unwrap()));
    }
}
