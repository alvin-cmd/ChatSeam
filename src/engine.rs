use crate::{
    config::*,
    exchange,
    library::Library,
    store::*,
    transport::{self, *},
};
use anyhow::{Context, Result, ensure};
use notify::{RecursiveMode, Watcher};
use std::{
    collections::BTreeSet,
    net::SocketAddr,
    path::PathBuf,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicU8, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Pairing {
    pub until: u64,
    pub target: Option<SocketAddr>,
    pub request: Option<PairRequest>,
    pub approved: bool,
}

pub struct Live {
    pub config: Config,
    pub pair: Pairing,
    pub warning: Option<String>,
    pub net_error: Option<String>,
    pub syncing: BTreeSet<String>,
    pub refreshing: bool,
}
impl Live {
    fn pairing(&self) -> bool {
        self.config.enabled && !self.config.paused && self.pair.until > now()
    }
}
const IDLE: u8 = 0;
const SCANNING: u8 = 1;
const VERIFYING: u8 = 2;

pub enum Event {
    Refresh,
    Watch,
    Verify,
    Control,
    Stop,
}
pub struct Core {
    pub live: Mutex<Live>,
    pub id: String,
    pub signal: Condvar,
    pub index: Mutex<Index>,
    pub v: Vault,
    pub home: PathBuf,
    pub tx: SyncSender<Event>,
    pub listen: SocketAddr,
    pub switches: Mutex<crate::handoff::Queue>,
    pub summary: Mutex<serde_json::Value>,
}
impl Core {
    pub fn new(
        v: Vault,
        home: PathBuf,
        config: Config,
        id: &Identity,
    ) -> Result<(Arc<Self>, Receiver<Event>)> {
        let index = v.load()?;
        let (tx, rx) = mpsc::sync_channel(64);
        let live = Live {
            config,
            pair: Pairing::default(),
            warning: None,
            net_error: None,
            syncing: BTreeSet::new(),
            refreshing: false,
        };
        let listen = if let Ok(port) = std::env::var("CHATSEAM_LOOPBACK") {
            format!("127.0.0.1:{port}").parse()?
        } else {
            "0.0.0.0:48329".parse()?
        };
        Ok((
            Arc::new(Self {
                live: Mutex::new(live),
                id: hex::encode(id.public_key()),
                signal: Condvar::new(),
                index: Mutex::new(index),
                v,
                home,
                tx,
                listen,
                switches: Mutex::default(),
                summary: Mutex::new(serde_json::json!({"count":0,"projects":[],"conflicts":[]})),
            }),
            rx,
        ))
    }
    fn refresh(&self) -> Result<usize> {
        let settings = {
            let mut l = self.live.lock().unwrap();
            if !l.config.enabled || l.config.paused {
                return Ok(0);
            }
            l.refreshing = true;
            l.config.settings.clone()
        };
        let mut current = self.index.lock().unwrap();
        let mut i = current.clone();
        let mut lib = Library {
            index: &mut i,
            v: &self.v,
            home: &self.home,
            device: &self.id,
            settings: &settings,
        };
        let result = lib.refresh();
        if result.is_ok() {
            self.v.save(&i)?;
            *current = i;
        }
        result
    }
    fn run_refresh(&self) {
        let res = self.refresh();
        let mut l = self.live.lock().unwrap();
        l.refreshing = false;
        l.warning = match res {
            Ok(0) => None,
            Ok(n) => Some(format!(
                "{n} items could not be read or restored in Codex. Check the offline library."
            )),
            Err(e) => Some(format!("Local sync stopped. {e}")),
        };
    }

    pub fn run(self: Arc<Self>, id: Identity, rx: Receiver<Event>, source: PathBuf) -> Result<()> {
        // A second local app-server can also touch the WAL. Keep listening for
        // sessions and files throughout, and coalesce concurrent database writes
        // into one follow-up query rather than recursively querying our own reads.
        let phase = Arc::new(AtomicU8::new(SCANNING));
        let mut watcher = self.watch(phase.clone())?;
        self.run_refresh();
        phase.store(IDLE, Ordering::Release);
        if !self.live.lock().unwrap().config.enabled || !source.is_file() {
            return Ok(());
        }
        let network = transport::start(id, self.clone())?;
        ensure!(network.local_addr().port() != 0, "No listening port");
        let mut last_scan = Instant::now();
        loop {
            if !self.live.lock().unwrap().config.enabled || !source.is_file() {
                break;
            }
            match rx.recv_timeout(Duration::from_secs(60)) {
                Ok(Event::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Ok(Event::Control) => {
                    network.wake();
                }
                Ok(first @ (Event::Refresh | Event::Watch | Event::Verify)) => {
                    let mut verify = matches!(first, Event::Verify);
                    thread::sleep(Duration::from_millis(650));
                    while let Ok(event) = rx.try_recv() {
                        match event {
                            Event::Refresh | Event::Watch => verify = false,
                            Event::Stop => break,
                            Event::Verify | Event::Control => (),
                        }
                    }
                    phase.store(if verify { VERIFYING } else { SCANNING }, Ordering::Release);
                    self.run_refresh();
                    if !self.live.lock().unwrap().config.enabled || !source.is_file() {
                        break;
                    }
                    // Register newly mapped roots before releasing the old watcher.
                    let next = self.watch(phase.clone())?;
                    drop(std::mem::replace(&mut watcher, next));
                    phase.store(IDLE, Ordering::Release);
                    last_scan = Instant::now();
                    network.wake();
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    // Recover from dropped filesystem events, including changes while
                    // a native projection was running or the computer was asleep.
                    if last_scan.elapsed() >= Duration::from_secs(300) {
                        let _ = self.tx.try_send(Event::Refresh);
                    }
                }
            }
        }
        self.signal.notify_all();
        network.shutdown();
        Ok(())
    }
    fn watch(&self, phase: Arc<AtomicU8>) -> Result<notify::RecommendedWatcher> {
        let tx = self.tx.clone();
        let home = self.home.clone();
        let mut watcher = notify::recommended_watcher(move |e: notify::Result<notify::Event>| {
            let Ok(event) = e else { return };
            if event.kind.is_access() {
                return;
            }
            if event.paths.iter().any(|path| {
                if !path.starts_with(&home) {
                    return true;
                }
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                name.ends_with(".jsonl") || name == "sessions" || name == "archived_sessions"
            }) {
                let _ = tx.try_send(Event::Watch);
            } else if event.paths.iter().any(|path| {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                name.starts_with("state_")
                    && (name.ends_with(".sqlite-wal") || name.ends_with(".sqlite"))
            }) {
                let event = match phase.load(Ordering::Acquire) {
                    SCANNING => Event::Verify,
                    VERIFYING => return,
                    _ => Event::Watch,
                };
                let _ = tx.try_send(event);
            }
        })?;
        watcher.watch(&self.home, RecursiveMode::NonRecursive)?;
        for d in ["sessions", "archived_sessions"] {
            let p = self.home.join(d);
            if p.is_dir() {
                watcher.watch(&p, RecursiveMode::Recursive)?;
            }
        }
        let enabled = { self.live.lock().unwrap().config.settings.files };
        if enabled {
            for (k, m) in &self.index.lock().unwrap().maps {
                if k.starts_with("p:")
                    && m.files
                    && let Some(p) = &m.path
                    && p.is_dir()
                {
                    watcher.watch(p, RecursiveMode::Recursive)?
                }
            }
        }
        Ok(watcher)
    }
}
impl Host for Core {
    fn config(&self) -> NetworkConfig {
        let l = self.live.lock().unwrap();
        let active = l.config.enabled && !l.config.paused;
        NetworkConfig {
            name: l.config.name.clone(),
            listen: self.listen,
            pairing: l.pairing(),
            discover: !self.listen.ip().is_loopback()
                && active
                && (l.pairing() || !l.config.peers.is_empty()),
            pair_targets: l.pair.target.into_iter().collect(),
            addresses: if active {
                l.config.peers.values().map(|p| p.address).collect()
            } else {
                vec![]
            },
        }
    }
    fn is_trusted(&self, key: &[u8; 32]) -> bool {
        let l = self.live.lock().unwrap();
        l.config.enabled && !l.config.paused && l.config.peers.contains_key(&hex::encode(key))
    }
    fn pairing(&self, r: &PairRequest) -> bool {
        let mut l = self.live.lock().unwrap();
        if !l.pairing() || l.pair.request.is_some() {
            return false;
        }
        l.pair.request = Some(r.clone());
        let expiry = Instant::now() + Duration::from_secs(90);
        loop {
            if !l.pairing() || l.pair.request.as_ref().is_none_or(|x| x.code != r.code) {
                return false;
            }
            if l.pair.approved {
                return true;
            }
            let wait = expiry
                .saturating_duration_since(Instant::now())
                .min(Duration::from_secs(l.pair.until.saturating_sub(now())));
            if wait.is_zero() {
                l.pair = Pairing::default();
                return false;
            }
            l = self.signal.wait_timeout(l, wait).unwrap().0;
        }
    }
    fn remember(&self, p: &Peer) -> Result<()> {
        let mut l = self.live.lock().unwrap();
        ensure!(
            l.pairing()
                && l.pair.approved
                && l.pair
                    .request
                    .as_ref()
                    .is_some_and(|r| r.peer.public_key == p.public_key),
            "Pairing cancelled"
        );
        let mut config = l.config.clone();
        config.peers.insert(
            hex::encode(p.public_key),
            Device {
                name: p.name.clone(),
                address: p.address,
                last: 0,
            },
        );
        config.save(&self.v)?;
        l.config = config;
        l.pair = Pairing::default();
        l.net_error = None;
        Ok(())
    }
    fn error(&self, msg: &str) {
        let mut l = self.live.lock().unwrap();
        if !msg.contains("already has an active session") {
            l.net_error = Some("Connection interrupted. ChatSeam will retry automatically.".into());
            if std::env::var_os("CHATSEAM_TEST_DIAGNOSTICS").is_some() {
                eprintln!("{msg}")
            }
        }
    }
    fn sync(&self, p: &Peer, ch: &mut SecureChannel, initiator: bool) -> Result<()> {
        let peer = hex::encode(p.public_key);
        let settings = {
            let mut l = self.live.lock().unwrap();
            l.syncing.insert(peer.clone());
            l.config.settings.clone()
        };
        let result = (|| -> Result<()> {
            let snapshot = self.index.lock().unwrap().clone();
            let delta = exchange::exchange(&self.v, ch, initiator, &snapshot, &settings)?;
            ensure!(self.is_trusted(&p.public_key), "Device disconnected");
            if !delta.is_empty() {
                let mut i = self.index.lock().unwrap();
                let mut next = i.clone();
                for (k, r) in delta {
                    next.remote(&k, r)?;
                    self.v.cache_summary(&mut next, &k)?;
                }
                self.v.save(&next)?;
                *i = next;
                let _ = self.tx.try_send(Event::Refresh);
            }
            exchange::commit_ack(ch)?;
            self.switch_exchange(&peer, ch)?;
            let mut l = self.live.lock().unwrap();
            let entry = l
                .config
                .peers
                .get_mut(&peer)
                .context("Device disconnected")?;
            entry.last = now();
            entry.address = p.address;
            entry.name = p.name.clone();
            l.config.save(&self.v)?;
            l.net_error = None;
            Ok(())
        })();
        self.live.lock().unwrap().syncing.remove(&peer);
        result
    }
}
