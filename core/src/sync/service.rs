//! The background service: finding devices, listening, and the rounds of sync.

use super::*;

/// The devices on this person's tailnet that are online now.
pub(super) fn tailscale_peers() -> Option<Vec<(String, IpAddr)>> {
    #[cfg(windows)]
    const PLACES: [&str; 2] =
        [r"C:\Program Files\Tailscale\tailscale.exe", r"C:\Program Files (x86)\Tailscale\tailscale.exe"];
    #[cfg(not(windows))]
    const PLACES: [&str; 5] = [
        "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
        "/opt/homebrew/bin/tailscale",
        "/usr/local/bin/tailscale",
        "/usr/bin/tailscale",
        "/usr/sbin/tailscale",
    ];
    for place in PLACES {
        if !std::path::Path::new(place).exists() {
            continue;
        }
        let Ok(output) = std::process::Command::new(place).args(["status", "--json"]).output() else { continue };
        if !output.status.success() {
            continue;
        }
        let Ok(status) = serde_json::from_slice::<serde_json::Value>(&output.stdout) else { continue };
        return Some(own_tailnet_peers(&status));
    }
    None
}

/// The online nodes on the tailnet that belong to this person: the same user as this node, not
/// shared in from someone else's tailnet, and not a tagged (server or shared) node. On a work
/// tailnet, coworkers' machines aren't called.
pub(super) fn own_tailnet_peers(status: &serde_json::Value) -> Vec<(String, IpAddr)> {
    let Some(me) = status["Self"]["UserID"].as_i64() else { return Vec::new() };
    let Some(peers) = status["Peer"].as_object() else { return Vec::new() };
    peers
        .values()
        .filter(|peer| peer["Online"].as_bool() == Some(true))
        .filter(|peer| peer["UserID"].as_i64() == Some(me))
        .filter(|peer| peer["ShareeNode"].as_bool() != Some(true))
        .filter(|peer| peer["Tags"].as_array().is_none_or(Vec::is_empty))
        .filter_map(|peer| {
            let name = peer["HostName"].as_str().unwrap_or("").to_string();
            let ip = peer["TailscaleIPs"]
                .as_array()?
                .iter()
                .filter_map(|ip| ip.as_str()?.parse::<IpAddr>().ok())
                .find(IpAddr::is_ipv4)?;
            Some((name, ip))
        })
        .collect()
}

pub(super) fn is_tailscale(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            a == 100 && (64..128).contains(&b)
        }
        IpAddr::V6(v6) => v6.segments()[0] == 0xfd7a,
    }
}

// MARK: - Service

/// A device this one has synced with, for Settings.
#[derive(uniffi::Record, Clone, Debug)]
pub struct SyncPeer {
    /// The device's id, or `address:<host>` for an address under Other devices that didn't answer.
    /// Two Macs can share a name, never an id.
    pub device_id: String,
    pub name: String,
    /// "Wi-Fi", "Tailscale", or "Other device".
    pub via: String,
    /// Seconds since 1970.
    pub last_synced_at: Option<i64>,
    pub error: Option<String>,
}

#[derive(uniffi::Record, Clone, Debug)]
pub struct SyncStatus {
    /// The sync key, when sync is on.
    pub key: Option<String>,
    pub device_name: String,
    pub listening: bool,
    pub tailscale_found: bool,
    /// Addresses typed in Settings, for devices neither Bonjour nor Tailscale finds.
    pub other_devices: Vec<String>,
    /// OpenBoard devices on this network that sync with a different key: most likely one of this
    /// person's own Macs with the key mistyped.
    pub other_keys_nearby: u32,
    pub peers: Vec<SyncPeer>,
}

#[derive(Clone)]
pub(super) struct LanPeer {
    /// The salt and the group hashed with it, from the announcement.
    pub(super) salt: String,
    pub(super) group: String,
    pub(super) addresses: Vec<SocketAddr>,
}

impl LanPeer {
    pub(super) fn is_in(&self, key: &SyncKey) -> bool {
        key.tag(&self.salt) == self.group
    }
}

#[derive(Default)]
pub(super) struct State {
    pub(super) lan: HashMap<String, LanPeer>,
    pub(super) peers: HashMap<String, SyncPeer>,
    pub(super) group: Option<String>,
    /// The key and this device's id, kept here so answering a device needs no store until it has
    /// proven it has the key.
    pub(super) key: Option<SyncKey>,
    pub(super) device: Option<String>,
    /// Devices talking to this one now, by address.
    pub(super) sessions: HashMap<IpAddr, usize>,
    pub(super) other_devices: Vec<String>,
    /// Whether this device is on Bonjour now (only while sync is on).
    pub(super) announcing: bool,
    pub(super) listening: bool,
    pub(super) tailscale_found: bool,
    pub(super) wake: bool,
    /// Addresses that finished an exchange, and when; a round calls them first.
    pub(super) answered: HashMap<SocketAddr, Instant>,
}

pub(super) struct Shared {
    pub(super) path: String,
    pub(super) name: String,
    pub(super) stop: AtomicBool,
    pub(super) state: Mutex<State>,
    pub(super) signal: Condvar,
}

impl Shared {
    pub(super) fn record(&self, device: &str, name: &str, via: &str, error: Option<String>) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let entry = state.peers.entry(device.to_string()).or_insert_with(|| SyncPeer {
            device_id: device.to_string(),
            name: name.to_string(),
            via: via.to_string(),
            last_synced_at: None,
            error: None,
        });
        entry.name = name.to_string();
        entry.via = via.to_string();
        if error.is_none() {
            entry.last_synced_at = Some(now_secs());
        }
        entry.error = error;
    }

    /// Takes what the store says now: the key, this device's id, and the addresses to try.
    pub(super) fn load(&self, engine: &Engine) {
        let key = engine.key().ok().flatten();
        let device = engine.device().ok();
        let other_devices = engine.other_devices().unwrap_or_default();
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.group = key.as_ref().map(SyncKey::group);
        state.key = key;
        state.device = device;
        state.other_devices = other_devices;
    }

    pub(super) fn sync_soon(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.wake = true;
        self.signal.notify_all();
    }

    pub(super) fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

/// Keeps this device in step with the person's other devices while the app runs.
#[derive(uniffi::Object)]
pub struct SyncService {
    pub(super) shared: Arc<Shared>,
}

#[uniffi::export]
impl SyncService {
    /// Starts listening, looking for other devices, and syncing whenever sync is on. `device_name` is
    /// what other devices show for this one.
    #[uniffi::constructor]
    pub fn start(store_path: String, device_name: String) -> Result<Arc<Self>, CoreError> {
        let engine = Engine::open(&store_path)?;
        let shared = Arc::new(Shared {
            path: store_path,
            name: device_name,
            stop: AtomicBool::new(false),
            state: Mutex::new(State::default()),
            signal: Condvar::new(),
        });
        shared.load(&engine);
        {
            let shared = shared.clone();
            std::thread::spawn(move || listen(&shared));
        }
        {
            let shared = shared.clone();
            std::thread::spawn(move || discover(&shared));
        }
        {
            let shared = shared.clone();
            std::thread::spawn(move || {
                // Off the caller's (the app's main) thread: usually a quick check, but putting
                // everything into the change feed after an update takes longer.
                if let Err(error) = engine.refresh() {
                    log(|| format!("couldn't bring the change feed up to date: {error}"));
                }
                run_rounds(&shared, engine)
            });
        }
        Ok(Arc::new(Self { shared }))
    }

    pub fn status(&self) -> SyncStatus {
        // From memory only: Settings asks every few seconds while the Sync pane is open.
        let state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut peers: Vec<SyncPeer> = state.peers.values().cloned().collect();
        peers.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.device_id.cmp(&b.device_id)));
        let other_keys_nearby =
            state.lan.values().filter(|peer| state.key.as_ref().is_none_or(|key| !peer.is_in(key))).count();
        SyncStatus {
            key: state.key.as_ref().map(SyncKey::display),
            device_name: self.shared.name.clone(),
            listening: state.listening,
            tailscale_found: state.tailscale_found,
            other_devices: state.other_devices.clone(),
            other_keys_nearby: other_keys_nearby as u32,
            peers,
        }
    }

    /// Turns sync on with a new key, for the first device. Returns the key to type on the others.
    pub fn create_key(&self) -> Result<String, CoreError> {
        let key = SyncKey::generate()?;
        let engine = Engine::open(&self.shared.path)?;
        engine.turn_on(&key)?;
        self.shared.load(&engine);
        self.sync_now();
        Ok(key.display())
    }

    /// Replaces the key with a new one, for when a device is lost or the key got out. This device
    /// keeps syncing under the new key; every other device has to join again with it.
    pub fn change_key(&self) -> Result<String, CoreError> {
        let engine = Engine::open(&self.shared.path)?;
        if engine.key()?.is_none() {
            return Err(CoreError::invalid("Sync is off."));
        }
        let key = SyncKey::generate()?;
        engine.turn_on(&key)?;
        self.shared.load(&engine);
        self.shared.state.lock().unwrap_or_else(|e| e.into_inner()).peers.clear();
        self.sync_now();
        Ok(key.display())
    }

    /// Turns sync on with the key from another device.
    pub fn join(&self, key: String) -> Result<(), CoreError> {
        let key = SyncKey::parse(&key)?;
        let engine = Engine::open(&self.shared.path)?;
        engine.turn_on(&key)?;
        self.shared.load(&engine);
        self.sync_now();
        Ok(())
    }

    /// Stops syncing. This device keeps its data.
    pub fn turn_off(&self) -> Result<(), CoreError> {
        let engine = Engine::open(&self.shared.path)?;
        engine.turn_off()?;
        self.shared.load(&engine);
        let mut state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        state.peers.clear();
        Ok(())
    }

    /// Host names or addresses to try besides the ones found on Wi-Fi and Tailscale.
    pub fn set_other_devices(&self, addresses: Vec<String>) -> Result<(), CoreError> {
        let joined = addresses.iter().map(|a| a.trim()).filter(|a| !a.is_empty()).collect::<Vec<_>>().join("\n");
        let engine = Engine::open(&self.shared.path)?;
        engine.set_meta("other_devices", (!joined.is_empty()).then_some(joined.as_str()))?;
        self.shared.load(&engine);
        self.sync_now();
        Ok(())
    }

    pub fn sync_now(&self) {
        self.shared.sync_soon();
    }

    pub fn stop(&self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        self.shared.signal.notify_all();
    }
}

pub(super) fn via_for(address: IpAddr) -> &'static str {
    if is_tailscale(address) { "Tailscale" } else { "Wi-Fi" }
}

/// Answers other devices while sync is on.
pub(super) fn listen(shared: &Arc<Shared>) {
    let mut listener: Option<TcpListener> = None;
    while !shared.stopped() {
        let on = shared.state.lock().map(|s| s.group.is_some()).unwrap_or(false);
        if !on {
            listener = None;
            set_listening(shared, false);
            std::thread::sleep(Duration::from_secs(1));
            continue;
        }
        if listener.is_none() {
            listener = TcpListener::bind(("0.0.0.0", PORT)).ok().inspect(|l| {
                let _ = l.set_nonblocking(true);
            });
            set_listening(shared, listener.is_some());
            if listener.is_none() {
                // Another copy (the `openboard sync serve` command) has the port; try again later.
                std::thread::sleep(Duration::from_secs(10));
                continue;
            }
        }
        let Some(open) = &listener else { continue };
        match open.accept() {
            Ok((stream, address)) => {
                let _ = stream.set_nonblocking(false);
                let Some(session) = Session::begin(shared, address.ip()) else {
                    log(|| format!("turned away {address}: too many at once"));
                    continue;
                };
                let (key, device) = {
                    let state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
                    (state.key.clone(), state.device.clone())
                };
                let (Some(key), Some(device)) = (key, device) else { continue };
                let shared = shared.clone();
                std::thread::spawn(move || {
                    let _session = session;
                    let me = Hello::new(device, &shared.name);
                    let outcome = sync_as_server(|| Engine::open(&shared.path), &key, &me, stream);
                    log(|| format!("answered {address}: {outcome:?}"));
                    match outcome {
                        Ok(Some((them, taken))) => {
                            shared.record(&them.device, &them.name, via_for(address.ip()), None);
                            if taken.new > 0 || taken.more {
                                // Pass what came in on to the other devices, and get the rest.
                                shared.sync_soon();
                            }
                        }
                        Err((Some(them), error)) => {
                            shared.record(&them.device, &them.name, via_for(address.ip()), Some(error))
                        }
                        _ => {}
                    }
                });
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(250));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(250)),
        }
    }
}

/// A device talking to this one; the count goes down when it ends.
pub(super) struct Session {
    pub(super) shared: Arc<Shared>,
    pub(super) address: IpAddr,
}

impl Session {
    pub(super) fn begin(shared: &Arc<Shared>, address: IpAddr) -> Option<Self> {
        let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
        let total: usize = state.sessions.values().sum();
        let here = state.sessions.get(&address).copied().unwrap_or(0);
        if total >= MAX_SESSIONS || here >= MAX_SESSIONS_PER_ADDRESS {
            return None;
        }
        state.sessions.insert(address, here + 1);
        Some(Self { shared: shared.clone(), address })
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let mut state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(count) = state.sessions.get_mut(&self.address) {
            *count -= 1;
            if *count == 0 {
                state.sessions.remove(&self.address);
            }
        }
    }
}

pub(super) fn set_listening(shared: &Shared, listening: bool) {
    if let Ok(mut state) = shared.state.lock() {
        state.listening = listening;
    }
}

/// A random name for this launch's announcement, so nothing in it follows the device around.
pub(super) fn random_name() -> String {
    let mut bytes = [0u8; 6];
    let _ = getrandom::fill(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Announces this device on the local network and keeps a list of the others there, only while
/// sync is on: with no key there is no Bonjour at all (and so no local-network prompt). The
/// announcement carries only the group hashed with a fresh salt (enough to pick out the right
/// devices, not to link the announcement across networks or hours) under a random name: the
/// device's name and id travel only inside the encrypted hello.
pub(super) fn discover(shared: &Arc<Shared>) {
    while !shared.stopped() {
        match shared.state.lock().ok().and_then(|s| s.key.clone()) {
            // A new name and salt each time, and at least every hour.
            Some(key) => announce(shared, &random_name(), &key),
            None => std::thread::sleep(Duration::from_secs(1)),
        }
    }
}

/// Runs Bonjour for `key` until sync stops, the key changes, or an hour has passed.
pub(super) fn announce(shared: &Arc<Shared>, instance: &str, key: &SyncKey) {
    let group = key.group();
    let salt = random_name();
    let started = Instant::now();
    let Ok(daemon) = mdns_sd::ServiceDaemon::new() else {
        std::thread::sleep(Duration::from_secs(10));
        return;
    };
    let mine = mdns_sd::ServiceInfo::new(
        SERVICE_TYPE,
        instance,
        &format!("openboard-{instance}.local."),
        (),
        PORT,
        &[("g", key.tag(&salt).as_str()), ("s", salt.as_str())][..],
    )
    .map(mdns_sd::ServiceInfo::enable_addr_auto);
    let mine = mine.ok().and_then(|info| {
        let fullname = info.get_fullname().to_string();
        daemon.register(info).ok().map(|_| fullname)
    });
    if let Ok(events) = daemon.browse(SERVICE_TYPE) {
        set_announcing(shared, true);
        while !shared.stopped()
            && started.elapsed() < Duration::from_secs(3600)
            && shared.state.lock().ok().and_then(|s| s.group.clone()) == Some(group.clone())
        {
            match events.recv_timeout(Duration::from_secs(1)) {
                Ok(mdns_sd::ServiceEvent::ServiceResolved(info)) => {
                    let fullname = info.get_fullname().to_string();
                    if mine.as_ref() == Some(&fullname) {
                        continue;
                    }
                    let port = info.get_port();
                    let peer = LanPeer {
                        salt: info.get_property_val_str("s").unwrap_or("").to_string(),
                        group: info.get_property_val_str("g").unwrap_or("").to_string(),
                        addresses: info
                            .get_addresses_v4()
                            .into_iter()
                            .map(|ip| SocketAddr::new(IpAddr::V4(ip), port))
                            .collect(),
                    };
                    if let Ok(mut state) = shared.state.lock() {
                        state.lan.insert(fullname, peer);
                        state.wake = true;
                    }
                    shared.signal.notify_all();
                }
                Ok(mdns_sd::ServiceEvent::ServiceRemoved(_, fullname)) => {
                    if let Ok(mut state) = shared.state.lock() {
                        state.lan.remove(&fullname);
                    }
                }
                _ => {}
            }
        }
    }
    if let Some(fullname) = mine {
        let _ = daemon.unregister(&fullname);
    }
    let _ = daemon.shutdown();
    if let Ok(mut state) = shared.state.lock() {
        state.lan.clear();
    }
    set_announcing(shared, false);
}

pub(super) fn set_announcing(shared: &Shared, announcing: bool) {
    if let Ok(mut state) = shared.state.lock() {
        state.announcing = announcing;
    }
}

/// Syncs every so often, soon after a local change, and when asked.
pub(super) fn run_rounds(shared: &Arc<Shared>, engine: Engine) {
    let mut seen_version = engine.data_version();
    let mut seen_seq = engine.local_seq();
    let mut changed_at: Option<Instant> = None;
    let mut last_round: Option<Instant> = None;
    let mut tailnet: (Option<Instant>, Vec<(String, IpAddr)>) = (None, Vec::new());
    while !shared.stopped() {
        let woken = {
            let state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
            let (mut state, _) = shared
                .signal
                .wait_timeout_while(state, Duration::from_secs(2), |s| !s.wake && !shared.stopped())
                .unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut state.wake)
        };
        if shared.stopped() {
            break;
        }
        // The command can turn sync on or off while the app runs.
        shared.load(&engine);
        let key = shared.state.lock().unwrap_or_else(|e| e.into_inner()).key.clone();
        let Some(key) = key else { continue };
        // Something wrote the store; a round is due soon only if it was an edit made here.
        let version = engine.data_version();
        if version != seen_version {
            seen_version = version;
            let seq = engine.local_seq();
            if seq != seen_seq {
                seen_seq = seq;
                changed_at.get_or_insert_with(Instant::now);
            }
        }
        let due = woken
            || last_round.is_none_or(|t| t.elapsed() >= ROUND_EVERY)
            || changed_at.is_some_and(|t| t.elapsed() >= Duration::from_millis(800));
        if !due {
            continue;
        }
        if tailnet.0.is_none_or(|t| t.elapsed() >= Duration::from_secs(60)) {
            let found = tailscale_peers();
            if let Ok(mut state) = shared.state.lock() {
                state.tailscale_found = found.is_some();
            }
            tailnet = (Some(Instant::now()), found.unwrap_or_default());
        }
        if let Err(error) = engine.rewind_if_ahead() {
            log(|| format!("couldn't bring the clock back: {error}"));
        }
        run_round(shared, &engine, &key, &tailnet.1);
        last_round = Some(Instant::now());
        changed_at = None;
        seen_version = engine.data_version();
        seen_seq = engine.local_seq();
    }
}

pub(super) fn run_round(shared: &Shared, engine: &Engine, key: &SyncKey, tailnet: &[(String, IpAddr)]) {
    // Where to call, how it was found, and for a typed address, the address as typed.
    let mut candidates: Vec<(SocketAddr, &str, Option<String>)> = Vec::new();
    if let Ok(state) = shared.state.lock() {
        for peer in state.lan.values().filter(|p| p.is_in(key)) {
            candidates.extend(peer.addresses.iter().map(|a| (*a, "Wi-Fi", None)));
        }
    }
    candidates.extend(tailnet.iter().map(|(_, ip)| (SocketAddr::new(*ip, PORT), "Tailscale", None)));
    for host in engine.other_devices().unwrap_or_default() {
        let target = if host.contains(':') && !host.starts_with('[') && host.matches(':').count() == 1 {
            host.clone()
        } else {
            format!("{host}:{PORT}")
        };
        match target.to_socket_addrs().ok().and_then(|mut a| a.next()) {
            Some(address) => candidates.push((address, "Other device", Some(host))),
            None => shared.record(&format!("address:{host}"), &host, "Other device", Some("Not found.".into())),
        }
    }
    if let Ok(state) = shared.state.lock() {
        answered_first(&mut candidates, &state.answered);
    }
    let mut done = HashSet::new();
    let mut tried = HashSet::new();
    let started = Instant::now();
    for (address, via, typed) in candidates {
        if shared.stopped() || started.elapsed() > ROUND_BUDGET {
            return;
        }
        if !tried.insert(address) {
            continue;
        }
        let outcome = sync_as_client(engine, key, &shared.name, address, &done);
        log(|| match &outcome {
            Ok(Outcome::Synced(them, _)) => format!("synced with {} at {address} ({via})", them.name),
            Ok(_) => format!("skipped {address}"),
            Err((_, error)) => format!("{address} ({via}): {error}"),
        });
        if let Some(host) = &typed {
            // A typed address shows only while it doesn't answer; once it does, the device shows.
            let quiet = matches!(outcome, Err((None, _)));
            let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
            state.peers.remove(&format!("address:{host}"));
            drop(state);
            if quiet {
                let problem = "No answer, or it syncs with a different key.".to_string();
                shared.record(&format!("address:{host}"), host, via, Some(problem));
            }
        }
        match outcome {
            Ok(Outcome::Synced(them, more)) => {
                if more {
                    shared.sync_soon();
                }
                shared.record(&them.device, &them.name, via, None);
                shared.state.lock().unwrap_or_else(|e| e.into_inner()).answered.insert(address, Instant::now());
                done.insert(them.device);
            }
            Ok(Outcome::AlreadyDone | Outcome::Myself) => {}
            Err((Some(them), error)) => shared.record(&them.device, &them.name, via, Some(error)),
            // Nothing that speaks OpenBoard there, or not in this group.
            Err((None, _)) => {
                shared.state.lock().unwrap_or_else(|e| e.into_inner()).answered.remove(&address);
            }
        }
    }
}

/// Puts the addresses that last finished an exchange first, the most recent first, and leaves the
/// rest in the order they were found. A round has `ROUND_BUDGET`; entries that accept and then stall
/// (a fake announcement) can then only use what's left after the devices known to answer.
pub(super) fn answered_first<T, U>(candidates: &mut [(SocketAddr, T, U)], answered: &HashMap<SocketAddr, Instant>) {
    candidates.sort_by_key(|(address, _, _)| std::cmp::Reverse(answered.get(address).copied()));
}
