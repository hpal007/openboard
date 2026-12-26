//! Runs the turned-on connectors by their mode while the app is open (or `openboard connector
//! serve` runs): `schedule` every `every`, `always` kept running and restarted after a crash with a
//! growing pause, `on-change` shortly after someone else changed the board, `manual` only when asked.
//! One run of a connector at a time, and one scheduler per connectors folder: the app and `serve`
//! never both run them (a lock file in the folder).

use super::schedule::Schedule;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;

use super::runner::{Call, Outcome, Setting};
use super::{Connectors, Installed, Mode, missing};
use crate::ProjectStore;
use crate::error::CoreError;

/// How the scheduler paces itself; tests shorten it.
#[derive(Debug, Clone)]
pub struct Timing {
    /// How often it looks at what's due.
    pub tick: Duration,
    /// How often it looks for connectors added or changed by another process (`openboard
    /// connector …`); its own changes and the end of a run are seen at once.
    pub recheck: Duration,
    /// An `on-change` connector runs once the board was quiet this long.
    pub quiet: Duration,
    /// The first pause before restarting an `always` connector that ended; it doubles each time.
    pub backoff_start: Duration,
    pub backoff_max: Duration,
    /// An `always` connector that ran this long before ending starts over from the first pause.
    pub healthy: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Timing {
            tick: Duration::from_secs(1),
            recheck: Duration::from_secs(5),
            quiet: Duration::from_secs(5),
            backoff_start: Duration::from_secs(1),
            backoff_max: Duration::from_secs(300),
            healthy: Duration::from_secs(60),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Started {
        id: String,
    },
    /// A status line as it came (`status`, `progress`, `error`).
    Line {
        id: String,
        line: Value,
    },
    Ended {
        id: String,
        outcome: Result<Outcome, String>,
    },
}

type Listener = Box<dyn Fn(Event) + Send + Sync>;

struct Shared {
    /// The registry, secrets backend included (a test's stays a file).
    connectors: Connectors,
    store: Arc<ProjectStore>,
    store_path: String,
    helper: PathBuf,
    timing: Timing,
    listener: Listener,
    quit: AtomicBool,
    state: Mutex<State>,
    wake: Condvar,
}

#[derive(Default)]
struct State {
    /// Read the connectors folder again on the next look, whatever its file times say.
    reread: bool,
    /// Stop flags and threads of the runs going on.
    running: HashMap<String, (Arc<AtomicBool>, JoinHandle<()>)>,
    /// Run Now, asked for.
    asked: Vec<String>,
    /// `always`: when it may start again, and the pause after the next end.
    backoff: HashMap<String, (Instant, Duration)>,
    /// `on-change`: the newest change it has seen, and when the board last changed for it.
    seen: HashMap<String, i64>,
    changed: HashMap<String, Instant>,
    /// `schedule`: when its next run is due, worked out from (the run it follows, its `every`).
    next: HashMap<String, (i64, String, Option<i64>)>,
    /// `schedule` with a cron line that never ran: counted from when it was first seen.
    first_seen: HashMap<String, i64>,
}

/// The connectors as last read, the file times they were read at, and when those were last looked
/// at. Reading the folder and the change feed every second doubled the idle app's CPU.
#[derive(Default)]
struct Cache {
    installed: Vec<Installed>,
    stamp: Option<Stamp>,
    checked: Option<Instant>,
}

/// When the folder (a connector added or removed), each connector's manifest, and its own folder
/// (`settings.json` and `status.json` are written beside it and renamed in) last changed.
type Stamp = Vec<(String, Option<SystemTime>)>;

fn stamp(root: &Path, installed: &[Installed]) -> Stamp {
    let modified = |path: &Path| std::fs::metadata(path).and_then(|meta| meta.modified()).ok();
    let mut stamp = vec![(String::new(), modified(root))];
    for connector in installed {
        let folder = &connector.folder;
        stamp.push((connector.manifest.id.clone(), modified(&folder.join("connector.json"))));
        stamp.push((connector.manifest.id.clone(), modified(&folder.join(super::OURS))));
    }
    stamp
}

pub struct Scheduler {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    /// Held while this scheduler runs; the system lets go of it when the process ends.
    _lock: std::fs::File,
}

impl Scheduler {
    pub fn start(
        connectors: Connectors,
        store: Arc<ProjectStore>,
        store_path: String,
        helper: PathBuf,
        timing: Timing,
        listener: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<Scheduler, CoreError> {
        let root = connectors.root().to_path_buf();
        std::fs::create_dir_all(&root)?;
        let lock =
            std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(root.join(".scheduler.lock"))?;
        if lock.try_lock().is_err() {
            return Err(CoreError::invalid(
                "Connectors already run in another process (the app, or `openboard connector serve`).",
            ));
        }
        let shared = Arc::new(Shared {
            connectors,
            store,
            store_path,
            helper,
            timing,
            listener: Box::new(listener),
            quit: AtomicBool::new(false),
            state: Mutex::default(),
            wake: Condvar::new(),
        });
        let looping = Arc::clone(&shared);
        let thread = std::thread::spawn(move || {
            let mut cache = Cache::default();
            while !looping.quit.load(Ordering::Relaxed) {
                tick(&looping, &mut cache);
                let state = looping.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                let _ = looping.wake.wait_timeout(state, looping.timing.tick);
            }
        });
        Ok(Scheduler { shared, thread: Some(thread), _lock: lock })
    }

    /// Runs a connector now, whatever its mode (if it isn't running already).
    pub fn run_now(&self, id: &str) {
        let mut state = self.shared.lock();
        state.asked.push(id.to_string());
        // It may have been added by another process since the last look.
        state.reread = true;
        drop(state);
        self.shared.wake.notify_all();
    }

    /// Stops a connector's run. An `always` connector starts again after its pause, unless it was
    /// turned off.
    pub fn stop_run(&self, id: &str) {
        if let Some((stop, _)) = self.shared.lock().running.get(id) {
            stop.store(true, Ordering::Relaxed);
        }
    }

    /// The connectors running now.
    pub fn running(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.shared.lock().running.keys().cloned().collect();
        ids.sort();
        ids
    }

    /// Looks again at once (after settings changed, or the app saved a change).
    pub fn poke(&self) {
        self.shared.lock().reread = true;
        self.shared.wake.notify_all();
    }

    /// Stops every run and the scheduler, and waits for them.
    pub fn shutdown(mut self) {
        self.stop_all();
    }

    fn stop_all(&mut self) {
        self.shared.quit.store(true, Ordering::Relaxed);
        self.shared.wake.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let runs: Vec<_> = self.shared.lock().running.drain().map(|(_, run)| run).collect();
        for (stop, _) in &runs {
            stop.store(true, Ordering::Relaxed);
        }
        for (_, thread) in runs {
            let _ = thread.join();
        }
    }
}

impl Drop for Scheduler {
    fn drop(&mut self) {
        self.stop_all();
    }
}

impl Shared {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn tick(shared: &Arc<Shared>, cache: &mut Cache) {
    let connectors = &shared.connectors;
    // A run asks for a read once its `status.json` is written, before its thread ends: letting go of
    // ended runs first means none is judged by the last run before its own.
    let reread = {
        let mut state = shared.lock();
        state.running.retain(|_, (_, thread)| !thread.is_finished());
        std::mem::take(&mut state.reread) || cache.stamp.is_none()
    };
    if reread || cache.checked.is_none_or(|at| at.elapsed() >= shared.timing.recheck) {
        // Taken before reading, so a change made while reading shows on the next look.
        let now = stamp(connectors.root(), &cache.installed);
        cache.checked = Some(Instant::now());
        if reread || cache.stamp.as_ref() != Some(&now) {
            let Ok(installed) = connectors.list() else {
                cache.stamp = None;
                return;
            };
            cache.installed = installed;
            cache.stamp = Some(now);
        }
    }
    let installed = &cache.installed;
    // Only `on-change` connectors look at the change feed.
    let watched =
        installed.iter().any(|connector| connector.saved.enabled && connector.manifest.mode == Mode::OnChange);
    let latest = if watched { shared.store.latest_change().unwrap_or(0) } else { 0 };
    let mut state = shared.lock();
    let asked = std::mem::take(&mut state.asked);
    for connector in installed {
        let id = connector.manifest.id.clone();
        if let Some((stop, _)) = state.running.get(&id) {
            // Turned off while running: an `always` connector stops.
            if !connector.saved.enabled && connector.manifest.mode == Mode::Always {
                stop.store(true, Ordering::Relaxed);
            }
            continue;
        }
        let due = asked.contains(&id)
            || (connector.saved.enabled
                && missing(connector).is_empty()
                && is_due(shared, &mut state, connector, latest));
        if due {
            let stop = Arc::new(AtomicBool::new(false));
            let thread = spawn_run(shared, id.clone(), Arc::clone(&stop), connector.manifest.mode);
            state.running.insert(id, (stop, thread));
        }
    }
}

fn is_due(shared: &Shared, state: &mut State, connector: &Installed, latest: i64) -> bool {
    let id = &connector.manifest.id;
    match connector.manifest.mode {
        Mode::Manual => false,
        Mode::Schedule => {
            let now = crate::db::now_millis();
            let every = connector.saved.every.clone().or(connector.manifest.every.clone()).unwrap_or_default();
            let Ok(schedule) = Schedule::parse(&every) else { return false };
            // A duration runs at once the first time; a cron line waits for its time.
            let anchor = match (&connector.last_run, schedule.is_cron()) {
                (Some(run), _) => run.started_at,
                (None, false) => return true,
                (None, true) => *state.first_seen.entry(id.clone()).or_insert(now),
            };
            let next = match state.next.get(id) {
                Some((at, text, next)) if *at == anchor && *text == every => *next,
                _ => {
                    let next = schedule.next_after(anchor);
                    state.next.insert(id.clone(), (anchor, every, next));
                    next
                }
            };
            next.is_some_and(|next| now >= next)
        }
        Mode::Always => state.backoff.get(id).is_none_or(|(next, _)| Instant::now() >= *next),
        Mode::OnChange => {
            let Some(&seen) = state.seen.get(id) else {
                // What was there before it was watched isn't a change for it.
                state.seen.insert(id.clone(), latest);
                return false;
            };
            if latest > seen {
                state.seen.insert(id.clone(), latest);
                // Its own writes don't wake it.
                let others = shared.store.changes_for(seen, 1, "", id).map(|lines| !lines.is_empty()).unwrap_or(false);
                if others {
                    state.changed.insert(id.clone(), Instant::now());
                }
            }
            match state.changed.get(id) {
                Some(at) if at.elapsed() >= shared.timing.quiet => {
                    state.changed.remove(id);
                    true
                }
                _ => false,
            }
        }
    }
}

fn spawn_run(shared: &Arc<Shared>, id: String, stop: Arc<AtomicBool>, mode: Mode) -> JoinHandle<()> {
    let shared = Arc::clone(shared);
    std::thread::spawn(move || {
        (shared.listener)(Event::Started { id: id.clone() });
        let started = Instant::now();
        let connectors = &shared.connectors;
        let projects =
            shared.store.projects(false).map(|projects| projects.into_iter().map(|p| (p.id, p.key)).collect());
        let outcome = projects.and_then(|projects| {
            let setting = Setting { helper: shared.helper.clone(), store_path: shared.store_path.clone(), projects };
            connectors.call(&id, &Call::Run, &setting, None, Some(&stop), |line| {
                (shared.listener)(Event::Line { id: id.clone(), line: line.clone() })
            })
        });
        // Its `status.json` is written: the next look reads it.
        shared.lock().reread = true;
        if mode == Mode::Always {
            let mut state = shared.lock();
            let timing = &shared.timing;
            let pause = match state.backoff.get(&id) {
                _ if started.elapsed() >= timing.healthy => timing.backoff_start,
                Some((_, pause)) => *pause,
                None => timing.backoff_start,
            };
            let next = (pause * 2).min(timing.backoff_max);
            state.backoff.insert(id.clone(), (Instant::now() + pause, next));
        }
        (shared.listener)(Event::Ended { id, outcome: outcome.map_err(|error| error.to_string()) });
        shared.wake.notify_all();
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::connector::tests::fixture;
    use serde_json::json;
    use std::sync::mpsc;

    fn manifest(id: &str, mode: &str) -> Value {
        let mut manifest = json!({
            "id": id, "name": id, "version": "1.0.0", "run": { "macos": "bin/run", "linux": "bin/run" },
            "mode": mode, "permissions": ["read"], "contract": 1
        });
        if mode == "schedule" {
            manifest["every"] = json!("1h");
        }
        manifest
    }

    fn timing() -> Timing {
        Timing {
            tick: Duration::from_millis(20),
            recheck: Duration::from_millis(20),
            quiet: Duration::from_millis(100),
            backoff_start: Duration::from_millis(50),
            backoff_max: Duration::from_millis(200),
            healthy: Duration::from_secs(60),
        }
    }

    /// Waits for `count` events matching `wanted`.
    fn wait_for(events: &mpsc::Receiver<Event>, count: usize, wanted: impl Fn(&Event) -> bool) -> Vec<Event> {
        let mut seen = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        while seen.len() < count {
            let left = deadline.saturating_duration_since(Instant::now());
            match events.recv_timeout(left) {
                Ok(event) if wanted(&event) => seen.push(event),
                Ok(_) => {}
                Err(_) => panic!("only {} of {count} events came: {seen:?}", seen.len()),
            }
        }
        seen
    }

    fn ended(id: &str) -> impl Fn(&Event) -> bool + '_ {
        move |event| matches!(event, Event::Ended { id: ended, .. } if ended == id)
    }

    #[test]
    fn connectors_run_by_their_mode() {
        let (scheduled, connectors) =
            fixture(manifest("every", "schedule"), "#!/bin/sh\necho '{\"status\": \"tick\"}'\n");
        connectors.add(&scheduled).unwrap();
        let base = scheduled.parent().unwrap().to_path_buf();
        for (id, mode, script) in [
            ("keeper", "always", "#!/bin/sh\nexit 1\n"),
            ("watcher", "on-change", "#!/bin/sh\necho '{\"status\": \"saw it\"}'\n"),
            ("button", "manual", "#!/bin/sh\necho '{\"status\": \"pressed\"}'\n"),
        ] {
            let (source, _) = fixture(manifest(id, mode), script);
            connectors.add(&source).unwrap();
            std::fs::remove_dir_all(source.parent().unwrap()).unwrap();
        }
        for id in ["every", "keeper", "watcher", "button"] {
            connectors.set_enabled(id, true, None).unwrap();
        }
        let store = ProjectStore::open(crate::store::IN_MEMORY.into()).unwrap();
        let project = store.create_project("Web".into()).unwrap();
        let (sender, events) = mpsc::channel();
        let sender = Mutex::new(sender);
        let scheduler = Scheduler::start(
            connectors.clone(),
            Arc::clone(&store),
            ":memory:".into(),
            "/bin/echo".into(),
            timing(),
            move |event| {
                let _ = sender.lock().unwrap().send(event);
            },
        )
        .unwrap();
        let again = Scheduler::start(
            connectors.clone(),
            Arc::clone(&store),
            ":memory:".into(),
            "/bin/echo".into(),
            timing(),
            |_| {},
        );
        assert!(again.is_err());

        // A scheduled connector runs at once (it never ran), then waits its hour.
        let first = wait_for(&events, 1, ended("every"));
        assert!(matches!(&first[0], Event::Ended { outcome: Ok(outcome), .. } if outcome.status == "tick"));
        // An always connector that keeps failing is started again, with longer pauses.
        wait_for(&events, 3, ended("keeper"));
        // On-change waits for a change, then for quiet.
        store.rename_project(project.id.clone(), "Website".into()).unwrap();
        wait_for(&events, 1, ended("watcher"));
        // Manual runs only when asked.
        scheduler.run_now("button");
        let pressed = wait_for(&events, 1, ended("button"));
        assert!(matches!(&pressed[0], Event::Ended { outcome: Ok(outcome), .. } if outcome.status == "pressed"));
        let last = connectors.get("every").unwrap().last_run.unwrap();
        assert_eq!(last.status, "tick");
        scheduler.shutdown();
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_run_is_stopped_and_turning_off_stops_an_always_connector() {
        let (source, connectors) = fixture(manifest("keeper", "always"), "#!/bin/sh\nexec sleep 30\n");
        connectors.add(&source).unwrap();
        connectors.set_enabled("keeper", true, None).unwrap();
        let store = ProjectStore::open(crate::store::IN_MEMORY.into()).unwrap();
        let (sender, events) = mpsc::channel();
        let sender = Mutex::new(sender);
        let scheduler = Scheduler::start(
            connectors.clone(),
            store,
            ":memory:".into(),
            "/bin/echo".into(),
            timing(),
            move |event| {
                let _ = sender.lock().unwrap().send(event);
            },
        )
        .unwrap();
        wait_for(&events, 1, |event| matches!(event, Event::Started { .. }));
        assert_eq!(scheduler.running(), ["keeper"]);
        scheduler.stop_run("keeper");
        let stopped = wait_for(&events, 1, ended("keeper"));
        assert!(matches!(&stopped[0], Event::Ended { outcome: Ok(outcome), .. } if outcome.error == "Stopped."));
        // It starts again after its pause; turned off, it stops for good.
        wait_for(&events, 1, |event| matches!(event, Event::Started { .. }));
        connectors.set_enabled("keeper", false, None).unwrap();
        scheduler.poke();
        wait_for(&events, 1, ended("keeper"));
        std::thread::sleep(Duration::from_millis(300));
        assert!(scheduler.running().is_empty());
        let started = Instant::now();
        scheduler.shutdown();
        assert!(started.elapsed() < Duration::from_secs(5));
        std::fs::remove_dir_all(source.parent().unwrap()).unwrap();
    }

    #[test]
    fn changes_from_another_process_are_seen_without_a_poke() {
        let (scheduled, connectors) =
            fixture(manifest("every", "schedule"), "#!/bin/sh\necho '{\"status\": \"tick\"}'\n");
        let (kept, _) = fixture(manifest("keeper", "always"), "#!/bin/sh\nexec sleep 30\n");
        let store = ProjectStore::open(crate::store::IN_MEMORY.into()).unwrap();
        let (sender, events) = mpsc::channel();
        let sender = Mutex::new(sender);
        let scheduler = Scheduler::start(
            connectors.clone(),
            store,
            ":memory:".into(),
            "/bin/echo".into(),
            timing(),
            move |event| {
                let _ = sender.lock().unwrap().send(event);
            },
        )
        .unwrap();
        std::thread::sleep(Duration::from_millis(100));
        // `openboard connector add` and `enable` in another process: nothing pokes this scheduler.
        connectors.add(&scheduled).unwrap();
        connectors.set_enabled("every", true, None).unwrap();
        wait_for(&events, 1, ended("every"));
        connectors.add(&kept).unwrap();
        connectors.set_enabled("keeper", true, None).unwrap();
        wait_for(&events, 1, |event| matches!(event, Event::Started { id } if id == "keeper"));
        connectors.set_enabled("keeper", false, None).unwrap();
        wait_for(&events, 1, ended("keeper"));
        std::thread::sleep(Duration::from_millis(300));
        assert!(scheduler.running().is_empty());
        scheduler.shutdown();
        std::fs::remove_dir_all(scheduled.parent().unwrap()).unwrap();
        std::fs::remove_dir_all(kept.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_end_of_a_run_and_a_poke_are_read_at_once_between_rechecks() {
        let (scheduled, connectors) =
            fixture(manifest("every", "schedule"), "#!/bin/sh\necho '{\"status\": \"tick\"}'\n");
        connectors.add(&scheduled).unwrap();
        let store = ProjectStore::open(crate::store::IN_MEMORY.into()).unwrap();
        let (sender, events) = mpsc::channel();
        let sender = Mutex::new(sender);
        let scheduler = Scheduler::start(
            connectors.clone(),
            store,
            ":memory:".into(),
            "/bin/echo".into(),
            Timing { recheck: Duration::from_secs(600), ..timing() },
            move |event| {
                let _ = sender.lock().unwrap().send(event);
            },
        )
        .unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert!(events.try_recv().is_err(), "turned off");
        // The app turns it on and pokes: it runs without waiting for the recheck.
        connectors.set_enabled("every", true, None).unwrap();
        scheduler.poke();
        wait_for(&events, 1, ended("every"));
        // It ran: it waits its hour, not judged by the run before.
        std::thread::sleep(Duration::from_millis(300));
        let again: Vec<Event> = events.try_iter().collect();
        assert!(again.is_empty(), "{again:?}");
        scheduler.shutdown();
        std::fs::remove_dir_all(scheduled.parent().unwrap()).unwrap();
    }
}
