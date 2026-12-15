//! Sync between a person's own devices, with no account and no server.
//!
//! The store's change feed (`feed`) says what was edited and `apply` takes another device's changes
//! in: the newest edit of each field wins and the others stay in History. This module only carries
//! change lines between devices. Each device remembers how far into each other device's feed it has
//! read (`peer:<device>` in `sync_meta`) and asks for what came after.
//!
//! Devices that share a sync key find each other on the same network (Bonjour) or over Tailscale,
//! and talk over TCP, encrypted with that key. A device that is always on, such as a home server
//! running `openboard sync serve`, carries changes between devices that are never on at once, but
//! nothing depends on it.
//!
//! It keeps apart from the rest of the core so upstream changes merge easily: its one table is made
//! here and takes no place in `db::MIGRATIONS`.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::apply::{self, Line, to_map};
use crate::clock::{Clock, MAX_AHEAD_MS};
use crate::db;
use crate::error::CoreError;
use crate::feed;
use crate::model::Project;

mod command;
mod earlier;
mod seed;
mod service;
mod settle;
#[cfg(test)]
mod tests;
mod wire;

pub(crate) use command::{HELP, run_command};
pub(crate) use earlier::adopt_earlier_build;
pub use service::{SyncPeer, SyncService, SyncStatus};
use wire::*;

/// The port every device listens on.
pub const PORT: u16 = 47321;
const SERVICE_TYPE: &str = "_openboard._tcp.local.";
const MAGIC: &[u8; 8] = b"OBSYNC1\n";
/// The version of the exchange; bump it when a message changes. 4 sends change lines (before, the
/// values of fields). Devices also need the same data file schema, see `Hello::mismatch`.
const PROTOCOL: u32 = 4;
/// The largest message before the other side has proven it has the key.
const HELLO_FRAME: usize = 4 << 10;
/// The largest message after that.
const MAX_FRAME: usize = 16 << 20;
const CHUNK_BYTES: usize = 4 << 20;
const MAX_BATCH: usize = 256 << 20;
/// How many lines go in one exchange, and about how many bytes; the rest follows in the next.
const BATCH_LINES: u32 = 2000;
const BATCH_BYTES: usize = 32 << 20;
/// How long a device has to introduce itself.
const HANDSHAKE: Duration = Duration::from_secs(10);
const MESSAGE_TIME: Duration = Duration::from_secs(60);
/// Devices answered at once, in all and from one address.
const MAX_SESSIONS: usize = 8;
const MAX_SESSIONS_PER_ADDRESS: usize = 2;
/// How long one round of calls may take.
const ROUND_BUDGET: Duration = Duration::from_secs(60);
const ROUND_EVERY: Duration = Duration::from_secs(20);
/// Fields that stay on one device, and labels, which travel as their own change.
const NOT_IN_CREATE: [&str; 4] = ["agent", "agent_session", "agent_claim", "label_ids"];

/// Which machine and which path the store is at, so a copy (to another Mac by Migration Assistant,
/// or beside the original) can be told from the original. It doesn't depend on the file itself, so
/// the file replaced at its path (a restore, `VACUUM INTO` and a rename, a fresh download) stays the
/// same device.
fn file_identity(path: &str) -> Option<String> {
    let path = std::fs::canonicalize(path).ok()?;
    Some(format!("host:{}:{}", host_id()?, path.display()))
}

/// A hash of this machine's hardware id (the platform UUID on a Mac, `machine-id` on Linux). None
/// where there isn't one (Windows for now), and copies there aren't told apart.
fn host_id() -> Option<String> {
    static HOST: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    HOST.get_or_init(|| {
        #[cfg(target_os = "macos")]
        let id = std::process::Command::new("/usr/sbin/ioreg")
            .args(["-rd1", "-c", "IOPlatformExpertDevice"])
            .output()
            .ok()
            .and_then(|out| {
                let text = String::from_utf8_lossy(&out.stdout).into_owned();
                let line = text.lines().find(|l| l.contains("\"IOPlatformUUID\""))?.to_string();
                line.rsplit('"').nth(1).map(str::to_string)
            });
        #[cfg(not(target_os = "macos"))]
        let id = ["/etc/machine-id", "/var/lib/dbus/machine-id"]
            .iter()
            .find_map(|p| std::fs::read_to_string(p).ok())
            .map(|s| s.trim().to_string());
        id.filter(|id| !id.is_empty()).map(|id| {
            let digest = Sha256::digest(format!("openboard host {id}"));
            digest[..8].iter().map(|b| format!("{b:02x}")).collect()
        })
    })
    .clone()
}

fn now_secs() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Prints what sync is doing when `OPENBOARD_SYNC_LOG` is set.
fn log(message: impl FnOnce() -> String) {
    if std::env::var_os("OPENBOARD_SYNC_LOG").is_some() {
        eprintln!("sync: {}", message());
    }
}

fn storage(message: impl Into<String>) -> CoreError {
    CoreError::Storage { message: message.into() }
}

// MARK: - Key

/// The secret a person's devices share. Shown as eight groups of four letters and digits.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct SyncKey([u8; 20]);

const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

impl SyncKey {
    fn generate() -> Result<Self, CoreError> {
        let mut bytes = [0u8; 20];
        getrandom::fill(&mut bytes).map_err(|e| storage(format!("No randomness: {e}")))?;
        Ok(Self(bytes))
    }

    fn parse(text: &str) -> Result<Self, CoreError> {
        let mut bits: u64 = 0;
        let mut count = 0;
        let mut bytes = Vec::with_capacity(20);
        for ch in text.chars().filter(char::is_ascii_alphanumeric) {
            let ch = match ch.to_ascii_uppercase() {
                'O' => '0',
                'I' | 'L' => '1',
                other => other,
            };
            let Some(value) = ALPHABET.iter().position(|&a| a as char == ch) else {
                return Err(CoreError::invalid(
                    "That isn't a sync key. Copy it from Settings › Sync on your other Mac.",
                ));
            };
            bits = (bits << 5) | value as u64;
            count += 5;
            if count >= 8 {
                count -= 8;
                bytes.push((bits >> count) as u8);
                bits &= (1 << count) - 1;
            }
        }
        let bytes: [u8; 20] = bytes
            .try_into()
            .map_err(|_| CoreError::invalid("That sync key is too short or too long. It has 32 letters and digits."))?;
        Ok(Self(bytes))
    }

    fn display(&self) -> String {
        let mut out = String::new();
        let mut bits: u64 = 0;
        let mut count = 0;
        for &byte in &self.0 {
            bits = (bits << 8) | byte as u64;
            count += 8;
            while count >= 5 {
                count -= 5;
                if !out.is_empty() && out.replace('-', "").len().is_multiple_of(4) {
                    out.push('-');
                }
                out.push(ALPHABET[((bits >> count) & 31) as usize] as char);
            }
            bits &= (1 << count) - 1;
        }
        out
    }

    /// A short public name for the group of devices sharing this key, so strangers are turned away early.
    fn group(&self) -> String {
        self.tag("")
    }

    /// The group as announced with `salt`: a new salt each time, so the announcement can't be
    /// linked across networks or hours. With no salt it's the group itself (older builds).
    fn tag(&self, salt: &str) -> String {
        let digest = Sha256::new()
            .chain_update(b"openboard group")
            .chain_update(self.0)
            .chain_update(salt.as_bytes())
            .finalize();
        digest[..4].iter().map(|b| format!("{b:02x}")).collect()
    }

    fn session_key(&self, label: &[u8], client: &[u8], server: &[u8]) -> ChaCha20Poly1305 {
        let digest =
            Sha256::new().chain_update(label).chain_update(self.0).chain_update(client).chain_update(server).finalize();
        ChaCha20Poly1305::new(Key::from_slice(&digest))
    }
}

// MARK: - Store side

#[derive(Serialize, Deserialize, Debug)]
struct Batch {
    lines: Vec<Value>,
    /// Where the sender's feed was read up to; the receiver asks for what came after it next time.
    upto: i64,
    /// Whether there was more than fits in one exchange.
    more: bool,
}

/// Goes before a batch on the wire: the batch follows as `pieces` raw sealed frames, `bytes` in all,
/// so no single value has to fit in one message.
#[derive(Serialize, Deserialize, Debug)]
struct Pieces {
    bytes: usize,
    pieces: usize,
}

/// What became of a batch.
#[derive(Debug, Default)]
struct Taken {
    /// Lines this device hadn't seen, which now go on to the others.
    new: usize,
    more: bool,
    /// Why the rest of the batch waits, if it does.
    problem: Option<String>,
}

/// A connection to the store for syncing, beside the app's own.
pub(crate) struct Engine {
    conn: Connection,
}

impl Engine {
    pub(crate) fn open(path: &str) -> Result<Self, CoreError> {
        let mut conn = Connection::open(path)?;
        conn.set_transaction_behavior(TransactionBehavior::Immediate);
        db::prepare(&conn)?;
        // Only write when needed: opening for a status check shouldn't wait on a sync in progress.
        if !table_exists(&conn, "sync_meta")? {
            conn.execute_batch("CREATE TABLE IF NOT EXISTS sync_meta (key TEXT PRIMARY KEY, value)")?;
        }
        let engine = Self { conn };
        // A store copied to another Mac (Migration Assistant, a restored backup) would carry this
        // device's id along, and the two would take each other for themselves and never sync. Where
        // the file is tells a copy apart: the copy takes a new id.
        let file = file_identity(path);
        let recorded = engine.meta("device_file")?;
        if file.is_some() && recorded != file {
            db::in_write(&engine.conn, || {
                if recorded.as_ref().is_some_and(|recorded| recorded.starts_with("host:")) {
                    take_new_id(&engine.conn)?;
                    log(|| format!("{path} is a copy: this device has a new id"));
                }
                engine.set_meta("device_file", file.as_deref())
            })?;
        }
        Ok(engine)
    }

    fn meta(&self, key: &str) -> Result<Option<String>, CoreError> {
        meta_in(&self.conn, key)
    }

    fn set_meta(&self, key: &str, value: Option<&str>) -> Result<(), CoreError> {
        match value {
            Some(value) => self
                .conn
                .execute("INSERT OR REPLACE INTO sync_meta (key, value) VALUES (?1, ?2)", params![key, value])?,
            None => self.conn.execute("DELETE FROM sync_meta WHERE key = ?1", [key])?,
        };
        Ok(())
    }

    fn device(&self) -> Result<String, CoreError> {
        db::device_id(&self.conn)
    }

    fn key(&self) -> Result<Option<SyncKey>, CoreError> {
        Ok(self.meta("key")?.and_then(|text| SyncKey::parse(&text).ok()))
    }

    fn other_devices(&self) -> Result<Vec<String>, CoreError> {
        Ok(self
            .meta("other_devices")?
            .unwrap_or_default()
            .split(['\n', ',', ' '])
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect())
    }

    fn data_version(&self) -> i64 {
        self.conn.query_row("PRAGMA data_version", [], |row| row.get(0)).unwrap_or(0)
    }

    /// The newest change made here. Lines taken in from others don't move it, so taking some in
    /// doesn't start another round by itself.
    fn local_seq(&self) -> i64 {
        self.conn
            .query_row(
                "SELECT seq FROM change_feed WHERE device = (SELECT id FROM device) ORDER BY seq DESC LIMIT 1",
                [],
                |row| row.get(0),
            )
            .unwrap_or(0)
    }

    /// Starts syncing under `key`, with the data from before the change feed put into it.
    fn turn_on(&self, key: &SyncKey) -> Result<(), CoreError> {
        db::in_write(&self.conn, || {
            self.set_meta("key", Some(&key.display()))?;
            seed::seed(&self.conn)
        })
    }

    /// While sync is on, puts anything the change feed doesn't know yet into it (after an update
    /// from a build that kept its own record).
    fn refresh(&self) -> Result<(), CoreError> {
        if self.key()?.is_none() {
            return Ok(());
        }
        db::in_write(&self.conn, || seed::seed(&self.conn))
    }

    fn turn_off(&self) -> Result<(), CoreError> {
        self.conn.execute("DELETE FROM sync_meta WHERE key = 'key' OR key LIKE 'peer:%'", [])?;
        Ok(())
    }

    /// Makes this device a new one to the others, so they ask it for everything again and it asks
    /// them. The data and its change feed stay.
    fn reset(&self) -> Result<(), CoreError> {
        db::in_write(&self.conn, || {
            take_new_id(&self.conn)?;
            if self.key()?.is_some() { seed::seed(&self.conn) } else { Ok(()) }
        })
    }

    /// Brings this device's clock back to now when it ran ahead (the date was wrong for a while and
    /// is right again). The other devices hold off anything dated more than a day ahead, so this
    /// device's own changes from then are dated again now, in the order they were made. They keep
    /// their place in the feed, where the others are still waiting.
    fn rewind_if_ahead(&self) -> Result<(), CoreError> {
        let last: String = self.conn.query_row("SELECT clock FROM device", [], |row| row.get(0))?;
        let now = db::now_millis();
        if Clock::parse(&last).is_none_or(|clock| clock.wall <= now + MAX_AHEAD_MS) {
            return Ok(());
        }
        db::in_write(&self.conn, || {
            let limit = format!("{:013}", now + MAX_AHEAD_MS);
            let device = self.device()?;
            // The newest clock that is right, here or from another device.
            let newest: Option<String> =
                self.conn
                    .query_row("SELECT max(clock) FROM change_feed WHERE clock < ?1", [&limit], |row| row.get(0))?;
            let mut clock = newest.as_deref().and_then(Clock::parse);
            let ahead: Vec<(i64, String)> = self
                .conn
                .prepare("SELECT seq, clock FROM change_feed WHERE device = ?1 AND clock >= ?2 ORDER BY seq")?
                .query_map([&device, &limit], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<Result<_, _>>()?;
            for (seq, old) in ahead {
                let next = Clock::tick(clock.as_ref(), now, &device);
                let text = next.to_string();
                self.conn.execute("UPDATE change_feed SET clock = ?2 WHERE seq = ?1", params![seq, text])?;
                self.conn.execute("UPDATE field_clock SET clock = ?2 WHERE clock = ?1", [&old, &text])?;
                clock = Some(next);
            }
            let text = clock.map(|clock| clock.to_string()).unwrap_or_default();
            self.conn.execute("UPDATE device SET clock = ?1", [text])?;
            log(|| "this device's clock was ahead; it is back to now".to_string());
            Ok(())
        })
    }

    /// A peer asked for changes after a number this device hasn't reached: its store was put back
    /// from a backup, in place, so it kept its id while its numbers went back. It takes a new id:
    /// the peers then ask it for everything, and send it everything too, its own edits that the
    /// restore lost included (a device is never sent what it made itself). This exchange ends there,
    /// since it started under the old id; the next one runs under the new.
    fn notice_restore(&self, since: i64) -> Result<(), CoreError> {
        let newest = latest(&self.conn)?;
        if since <= newest {
            return Ok(());
        }
        db::in_write(&self.conn, || take_new_id(&self.conn))?;
        log(|| {
            format!("asked for changes after {since}, but this device is at {newest}: restored, so it has a new id")
        });
        Err(CoreError::invalid("This device's data was restored from a backup, so it syncs again as a new device."))
    }

    fn watermark(&self, device: &str) -> Result<i64, CoreError> {
        Ok(self.meta(&format!("peer:{device}"))?.and_then(|n| n.parse().ok()).unwrap_or(0))
    }

    /// The change lines after `since`, leaving out what `peer` made, for an exchange that started
    /// under `key`: nothing goes out once sync is off or has another key. The key is read in the
    /// same transaction as the lines, so a turn-off in between can't let one more batch out.
    fn export(&self, key: &SyncKey, since: i64, peer: &str) -> Result<Batch, CoreError> {
        self.notice_restore(since)?;
        self.conn.execute_batch("BEGIN")?;
        let batch = key_still(&self.conn, key).and_then(|()| read_batch(&self.conn, since, peer));
        self.conn.execute_batch("COMMIT")?;
        batch
    }

    /// Takes in another device's lines and remembers how far they went, in one transaction.
    fn take_in(&self, key: &SyncKey, peer: &str, batch: Batch) -> Result<Taken, CoreError> {
        let since = self.watermark(peer)?;
        if batch.lines.is_empty() && batch.upto <= since {
            return Ok(Taken::default());
        }
        db::in_write(&self.conn, || {
            // Sync may have been turned off, or the key changed, while this exchange ran.
            key_still(&self.conn, key)?;
            let mut taken = Taken { more: batch.more, ..Taken::default() };
            let mut upto = batch.upto;
            let me = self.device()?;
            let mut lines = Vec::with_capacity(batch.lines.len());
            let mut reached = since;
            for value in &batch.lines {
                // A line from a newer app or dated far ahead, and all that follow it, wait: later
                // lines can build on it. They come again next time, after the update or once the
                // other device's clock is right.
                match readable(value) {
                    Ok(line) => lines.push((line, value)),
                    Err(problem) => {
                        taken.problem = Some(problem);
                        taken.more = false;
                        upto = reached;
                        break;
                    }
                }
                reached = value["seq"].as_i64().unwrap_or(reached);
            }
            // Where each item is made, to pass over edits that come before it (see `seed`).
            let made: HashMap<(String, String), usize> = lines
                .iter()
                .enumerate()
                .filter(|(_, (line, _))| line.op == "create")
                .map(|(index, (line, _))| ((line.entity.clone(), line.entity_id.clone()), index))
                .collect();
            let mut orders = settle::Orders::default();
            for (index, (line, value)) in lines.iter().enumerate() {
                if line.device == me || feed::has_line(&self.conn, &line.id, &me)? {
                    continue;
                }
                let made_later =
                    made.get(&(line.entity.clone(), line.entity_id.clone())).is_some_and(|made| *made > index);
                match plan(&self.conn, line, made_later)? {
                    Plan::PassOver => {}
                    Plan::Note => {
                        see_clock(&self.conn, line)?;
                        feed::insert_line(&self.conn, line)?;
                        taken.new += 1;
                    }
                    Plan::Apply => {
                        let summary = apply::apply(&self.conn, std::slice::from_ref(*value))?;
                        for refusal in &summary.refusals {
                            log(|| format!("{} refused: {}", refusal.id, refusal.reason));
                        }
                        taken.new += (summary.applied + summary.older) as usize;
                        if summary.applied > 0 && line.op == "order" {
                            orders.came_in(line);
                        } else if summary.applied > 0 && line.entity == "project" {
                            settle::project_key(&self.conn, line)?;
                        }
                    }
                }
            }
            orders.settle(&self.conn)?;
            // Only forward: two exchanges with one device can end in either order.
            if upto > self.watermark(peer)? {
                self.set_meta(&format!("peer:{peer}"), Some(&upto.to_string()))?;
            }
            Ok(taken)
        })
    }
}

/// What to do with a line this device hasn't seen.
enum Plan {
    /// Nothing: it would bring back what was deleted here later, or the item itself comes later in
    /// the batch as it is now.
    PassOver,
    /// It says what is here already, as when two devices both had the item before they synced: keep
    /// it for the other devices and its clock, with no History entry.
    Note,
    Apply,
}

fn plan(conn: &Connection, line: &Line, made_later: bool) -> Result<Plan, CoreError> {
    let mut here = row_here(conn, &line.entity, &line.entity_id);
    if here.is_empty() && made_later && line.op != "delete" {
        return Ok(Plan::PassOver);
    }
    if here.is_empty() {
        let deleted = feed::current_clock(conn, &line.entity, &line.entity_id, "")?;
        return Ok(match line.op.as_str() {
            "create" if deleted > line.clock => Plan::PassOver,
            _ => Plan::Apply,
        });
    }
    let same = match line.op.as_str() {
        "create" => line.new.as_object().is_some_and(|new| {
            new.iter().all(|(field, value)| {
                ["id", "project_id", "created_at", "sort_order"].contains(&field.as_str())
                    || here.get(field) == Some(value)
            })
        }),
        "set" => here.remove(&line.field).as_ref() == Some(&line.new),
        "archive" | "restore" => {
            let archived = match line.entity.as_str() {
                "task" => here.get("archived_at").is_some_and(|at| !at.is_null()),
                _ => here.get("archived") == Some(&Value::Bool(true)),
            };
            archived == (line.op == "archive")
        }
        "order" => order_here(conn, line)?.is_some_and(|order| json!(order) == line.new),
        _ => false,
    };
    Ok(if same { Plan::Note } else { Plan::Apply })
}

/// The row as it is here, in the change feed's field names; empty when it isn't here.
fn row_here(conn: &Connection, entity: &str, id: &str) -> Map<String, Value> {
    match entity {
        "project" => db::project(conn, id).map(|row| to_map(&row)),
        "lane" => db::lane(conn, id).map(|row| to_map(&row)),
        "label" => db::label(conn, id).map(|row| to_map(&row)),
        "cycle" => db::cycle(conn, id).map(|row| to_map(&row)),
        "module" => db::module(conn, id).map(|row| to_map(&row)),
        "task" => db::task(conn, id).map(|row| to_map(&row)),
        "link" => db::item_link(conn, id).map(|row| to_map(&row)),
        "outside" => db::outside_link(conn, id).map(|row| to_map(&row)),
        _ => db::pins(conn, None)
            .map(|pins| pins.into_iter().find(|pin| pin.id == id).map(|pin| to_map(&pin)).unwrap_or_default()),
    }
    .unwrap_or_default()
}

/// The order `line` is about, as the change feed would record it here.
fn order_here(conn: &Connection, line: &Line) -> Result<Option<Vec<String>>, CoreError> {
    let sql = match line.field.as_str() {
        "tasks" => return Ok(Some(db::task_ids_in_lane(conn, &line.entity_id)?)),
        "projects" => "SELECT id FROM project WHERE ?1 = ?1 ORDER BY sort_order, created_at",
        "lanes" => "SELECT id FROM lane WHERE project_id = ?1 ORDER BY sort_order",
        "pins" => "SELECT id FROM pin WHERE project_id = ?1 ORDER BY sort_order, id",
        _ => return Ok(None),
    };
    let ids = conn.prepare_cached(sql)?.query_map([&line.entity_id], |row| row.get(0))?.collect::<Result<_, _>>()?;
    Ok(Some(ids))
}

/// The line, or why it has to wait.
fn readable(value: &Value) -> Result<Line, String> {
    let line = Line::parse(value)?;
    match Clock::parse(&line.clock) {
        Some(clock) if clock.wall <= db::now_millis() + MAX_AHEAD_MS => Ok(line),
        _ => Err("Its changes are dated more than a day ahead. Check the date and time on both devices.".into()),
    }
}

fn see_clock(conn: &Connection, line: &Line) -> Result<(), CoreError> {
    Clock::parse(&line.clock).map_or(Ok(()), |clock| db::see_clock(conn, &clock))
}

fn read_batch(conn: &Connection, since: i64, peer: &str) -> Result<Batch, CoreError> {
    let mut upto = latest(conn)?;
    let mut lines = feed::since(conn, since, BATCH_LINES, peer, "")?;
    let mut more = lines.len() == BATCH_LINES as usize;
    let mut bytes = 0;
    let fits = lines
        .iter()
        .take_while(|line| {
            let before = bytes;
            bytes += line.to_string().len();
            before < BATCH_BYTES
        })
        .count();
    if fits < lines.len() {
        lines.truncate(fits);
        more = true;
    }
    if more {
        upto = lines.last().and_then(|line| line["seq"].as_i64()).unwrap_or(upto);
    }
    Ok(Batch { lines, upto, more })
}

/// The newest number the feed has given out.
fn latest(conn: &Connection) -> Result<i64, CoreError> {
    Ok(conn.query_row("SELECT coalesce(max(seq), 0) FROM change_feed", [], |row| row.get(0))?)
}

fn table_exists(conn: &Connection, name: &str) -> Result<bool, CoreError> {
    let sql = "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)";
    Ok(conn.query_row(sql, [name], |row| row.get(0))?)
}

fn meta_in(conn: &Connection, key: &str) -> Result<Option<String>, CoreError> {
    Ok(conn.query_row("SELECT value FROM sync_meta WHERE key = ?1", [key], |row| row.get(0)).optional()?)
}

fn key_still(conn: &Connection, key: &SyncKey) -> Result<(), CoreError> {
    if meta_in(conn, "key")? == Some(key.display()) {
        return Ok(());
    }
    Err(CoreError::invalid("Sync was turned off or its key changed."))
}

/// Gives this store a new device id and forgets how far it read the others. The changes it made
/// under the old id keep their ids, so a device that has them already knows them again.
fn take_new_id(conn: &Connection) -> Result<(), CoreError> {
    conn.execute_batch(
        "UPDATE change_feed SET origin = device || ':' || seq WHERE origin = '';
         UPDATE device SET id = lower(hex(randomblob(8)));
         DELETE FROM sync_meta WHERE key LIKE 'peer:%';",
    )?;
    Ok(())
}
