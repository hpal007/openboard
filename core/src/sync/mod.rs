//! Sync between a person's own devices, with no account and no server.
//!
//! Every device is equal. Each one keeps the latest value of every field it knows (`sync_cell`),
//! stamped with a clock and the device that wrote it. Triggers record local edits there; when two
//! devices meet they swap the fields the other has not seen, and for each field the newest write
//! wins. A row is deleted when its `_del` field is 1, and that field follows the same rule.
//!
//! Devices that share a sync key find each other on the same network (Bonjour) or over Tailscale,
//! and talk over TCP, encrypted with that key. A device that is always on, such as a home server
//! running `openboard sync serve`, carries changes between devices that are never on at once, but
//! nothing depends on it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::db;
use crate::error::CoreError;

mod command;
mod service;
#[cfg(test)]
mod tests;
mod wire;

pub(crate) use command::{HELP, run_command};
pub use service::{SyncPeer, SyncService, SyncStatus};
use wire::*;

/// The TCP port every device listens on.
pub const PORT: u16 = 47321;
const SERVICE_TYPE: &str = "_openboard._tcp.local.";
const SEP: &str = "\u{1f}";
const DELETED: &str = "_del";
const MAGIC: &[u8; 8] = b"OBSYNC1\n";
/// The version of the exchange after the handshake (the messages and what they mean). Devices on
/// different versions don't sync; each shows the other's name with "update OpenBoard". Bump it when
/// a message changes shape or meaning. `Hello` must keep its fields so the check can always run.
const PROTOCOL: u32 = 3;
/// The largest message before the other device has proven it has the key (its hello).
const HELLO_FRAME: usize = 4 << 10;
/// The largest message after that. Batches go in pieces of `CHUNK_BYTES`, up to `MAX_BATCH` in all.
const MAX_FRAME: usize = 16 << 20;
const CHUNK_BYTES: usize = 4 << 20;
const MAX_BATCH: usize = 256 << 20;
/// How long the other device has to prove it has the key; after that, how long each message may
/// take, so a big catch-up over a slow link finishes as long as it keeps moving.
const HANDSHAKE: Duration = Duration::from_secs(10);
const MESSAGE_TIME: Duration = Duration::from_secs(60);
/// How many devices may be talking to this one at once, in all and from one address.
const MAX_SESSIONS: usize = 8;
const MAX_SESSIONS_PER_ADDRESS: usize = 2;
/// A round stops calling more devices after this long, so one that never answers can't hold it.
const ROUND_BUDGET: Duration = Duration::from_secs(60);
/// How far ahead of this device's clock another device's write may be. Later ones wait (the
/// watermark holds) until this clock catches up, so a wrong date can't win every edit for good.
const MAX_AHEAD_US: i64 = 10 * 60 * 1_000_000;
/// Clocks are microseconds; this keeps `+ 1` far from overflowing (the year 148,000 or so).
const MAX_HLC: i64 = 1 << 62;
/// How often devices check in with each other when nothing changes.
const ROUND_EVERY: Duration = Duration::from_secs(20);

/// The synced tables, parents first, with their primary key columns. A task's change history
/// (`task_change`) stays on the device that made it.
const TABLES: &[(&str, &[&str])] = &[
    ("project", &["id"]),
    ("lane", &["id"]),
    ("label", &["id"]),
    ("cycle", &["id"]),
    ("module", &["id"]),
    ("task", &["id"]),
    ("task_label", &["task_id", "label_id"]),
    ("pin", &["id"]),
];

/// The wall clock in microseconds (milliseconds × 1000), so the +1 per local write in `TICK`
/// runs ahead of real time by 1 µs, not 1 ms: a big import stays milliseconds ahead, not minutes.
const NOW_MS: &str = "CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)";
const NOW_US: &str = "CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) * 1000";
/// `sync_clock` is one row: the newest clock this device knows, its newest change number, and its
/// own id in `sync_device`. Every local write moves the clock and the number on first (`TICK`),
/// then stamps its fields with them, so neither needs an index over every field to find.
const TICK: &str = "UPDATE sync_clock SET hlc = max(CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) * 1000, hlc + 1), seq = seq + 1;";
const HLC_SQL: &str = "(SELECT hlc FROM sync_clock)";
const SEQ_SQL: &str = "(SELECT seq FROM sync_clock)";
const DEVICE_SQL: &str = "(SELECT device FROM sync_clock)";
const NOT_APPLYING: &str = "(SELECT 1 FROM sync_meta WHERE key = 'applying') IS NULL";
const CELL_COLUMNS: &str = "INSERT INTO sync_cell (tbl, row_id, col, value, hlc, device, seq)";
const UPSERT: &str = "ON CONFLICT (tbl, row_id, col) DO UPDATE SET value = excluded.value, hlc = excluded.hlc, \
     device = excluded.device, seq = excluded.seq";

pub(crate) fn add_sync_tables(conn: &Connection) -> Result<(), CoreError> {
    conn.execute_batch(
        r"
        CREATE TABLE sync_meta (key TEXT PRIMARY KEY, value);
        CREATE TABLE sync_cell (
            tbl     TEXT NOT NULL,
            row_id  TEXT NOT NULL,
            col     TEXT NOT NULL,
            value,
            hlc     INTEGER NOT NULL,
            device  TEXT NOT NULL,
            seq     INTEGER NOT NULL,
            PRIMARY KEY (tbl, row_id, col)
        ) WITHOUT ROWID;
        CREATE INDEX sync_cell_by_seq ON sync_cell (seq);
        CREATE INDEX sync_cell_by_hlc ON sync_cell (hlc);
        ",
    )?;
    Ok(())
}

/// Clocks must be whole numbers in range: one huge value overflowed the next local clock into a
/// floating-point number, after which nothing could be exported. Rebuilds `sync_cell` with a check.
/// A field whose clock is broken or far ahead keeps its value (a deletion stays a deletion) and is
/// stamped again now, as this device's own write with a change number after all the others, so it
/// is sent everywhere again, the device that made it included, and no change number goes back.
pub(crate) fn check_sync_clocks(conn: &Connection) -> Result<(), CoreError> {
    let ok = format!("(typeof(hlc) = 'integer' AND hlc >= 0 AND hlc <= {NOW_US} + {MAX_AHEAD_US})");
    drop_triggers(conn)?;
    conn.execute_batch(&format!(
        "CREATE TABLE sync_cell_checked (
            tbl     TEXT NOT NULL,
            row_id  TEXT NOT NULL,
            col     TEXT NOT NULL,
            value,
            hlc     INTEGER NOT NULL CHECK (typeof(hlc) = 'integer' AND hlc >= 0 AND hlc < {MAX_HLC}),
            device  TEXT NOT NULL,
            seq     INTEGER NOT NULL,
            PRIMARY KEY (tbl, row_id, col)
        ) WITHOUT ROWID;
        INSERT INTO sync_cell_checked SELECT tbl, row_id, col, value,
                CASE WHEN {ok} THEN hlc ELSE {NOW_US} END,
                CASE WHEN {ok} THEN device ELSE coalesce((SELECT value FROM sync_meta WHERE key = 'device'), device) END,
                CASE WHEN {ok} THEN seq ELSE (SELECT coalesce(max(seq), 0) + 1 FROM sync_cell) END
            FROM sync_cell;
        DROP TABLE sync_cell;
        ALTER TABLE sync_cell_checked RENAME TO sync_cell;
        CREATE INDEX sync_cell_by_seq ON sync_cell (seq);
        CREATE INDEX sync_cell_by_hlc ON sync_cell (hlc);"
    ))?;
    // The triggers come back, and the dropped rows are recorded again, in `after_migrations`.
    Ok(())
}

/// A smaller record: each device's id is stored once (`sync_device`) and fields refer to it by
/// number, and the clock and change number live in one row (`sync_clock`) instead of being found
/// through an index over every field. 4,000 tasks went from 25 MB of sync record to about half.
pub(crate) fn compact_sync_cell(conn: &Connection) -> Result<(), CoreError> {
    drop_triggers(conn)?;
    conn.execute_batch(&format!(
        "CREATE TABLE sync_device (id INTEGER PRIMARY KEY, uuid TEXT NOT NULL UNIQUE);
        INSERT INTO sync_device (uuid) SELECT DISTINCT device FROM sync_cell;
        INSERT OR IGNORE INTO sync_device (uuid) SELECT value FROM sync_meta WHERE key = 'device';
        CREATE TABLE sync_clock (hlc INTEGER NOT NULL, seq INTEGER NOT NULL, device INTEGER NOT NULL);
        INSERT INTO sync_clock SELECT
            coalesce((SELECT max(hlc) FROM sync_cell), 0),
            coalesce((SELECT max(seq) FROM sync_cell), 0),
            coalesce((SELECT d.id FROM sync_device d JOIN sync_meta m ON m.key = 'device' AND m.value = d.uuid), 0);
        CREATE TABLE sync_cell_compact (
            tbl     TEXT NOT NULL,
            row_id  TEXT NOT NULL,
            col     TEXT NOT NULL,
            value,
            hlc     INTEGER NOT NULL CHECK (typeof(hlc) = 'integer' AND hlc >= 0 AND hlc < {MAX_HLC}),
            device  INTEGER NOT NULL,
            seq     INTEGER NOT NULL,
            PRIMARY KEY (tbl, row_id, col)
        ) WITHOUT ROWID;
        INSERT INTO sync_cell_compact
            SELECT c.tbl, c.row_id, c.col, c.value, c.hlc, d.id, c.seq FROM sync_cell c JOIN sync_device d ON d.uuid = c.device;
        DROP TABLE sync_cell;
        ALTER TABLE sync_cell_compact RENAME TO sync_cell;
        CREATE INDEX sync_cell_by_seq ON sync_cell (seq);
        -- A deleted row needs only its deletion mark.
        DELETE FROM sync_cell WHERE col != '{DELETED}' AND EXISTS (SELECT 1 FROM sync_cell d
            WHERE d.tbl = sync_cell.tbl AND d.row_id = sync_cell.row_id AND d.col = '{DELETED}' AND d.value = 1);"
    ))?;
    Ok(())
}

/// After an app update changed the schema: the triggers again, and anything they missed recorded.
/// Runs inside the migrations' transaction.
pub(crate) fn after_migrations(conn: &Connection) -> Result<(), CoreError> {
    if conn.query_row("SELECT 1 FROM sync_meta WHERE key = 'key'", [], |_| Ok(())).optional()?.is_some() {
        install_triggers(conn)?;
        reconcile(conn)?;
    }
    Ok(())
}

/// Makes `uuid` this device's id: in `sync_meta`, in `sync_device`, and in the clock row.
fn set_device(conn: &Connection, uuid: &str) -> Result<(), CoreError> {
    conn.execute("INSERT OR REPLACE INTO sync_meta (key, value) VALUES ('device', ?1)", [uuid])?;
    conn.execute("INSERT OR IGNORE INTO sync_device (uuid) VALUES (?1)", [uuid])?;
    conn.execute("UPDATE sync_clock SET device = (SELECT id FROM sync_device WHERE uuid = ?1)", [uuid])?;
    Ok(())
}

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
        id.filter(|id| !id.is_empty()).map(|id| hash_of(&format!("openboard host {id}")))
    })
    .clone()
}

fn now_us() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_micros() as i64).unwrap_or(0)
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

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
enum Val {
    N,
    I(i64),
    F(f64),
    S(String),
    B(Vec<u8>),
}

impl From<Value> for Val {
    fn from(value: Value) -> Self {
        match value {
            Value::Null => Val::N,
            Value::Integer(i) => Val::I(i),
            Value::Real(f) => Val::F(f),
            Value::Text(s) => Val::S(s),
            Value::Blob(b) => Val::B(b),
        }
    }
}

impl From<Val> for Value {
    fn from(value: Val) -> Self {
        match value {
            Val::N => Value::Null,
            Val::I(i) => Value::Integer(i),
            Val::F(f) => Value::Real(f),
            Val::S(s) => Value::Text(s),
            Val::B(b) => Value::Blob(b),
        }
    }
}

/// One field of one row: table, row id, column, value, clock, and the device that wrote it.
#[derive(Serialize, Deserialize, Clone, Debug)]
struct Cell {
    t: String,
    r: String,
    c: String,
    v: Val,
    h: i64,
    d: String,
}

#[derive(Serialize, Deserialize, Debug)]
struct Batch {
    cells: Vec<Cell>,
    /// The sender's newest change number; the receiver asks for what came after it next time.
    upto: i64,
}

/// Goes before a batch on the wire: the batch follows as `pieces` raw sealed frames, `bytes` in all,
/// so no single value has to fit in one message.
#[derive(Serialize, Deserialize, Debug)]
struct Pieces {
    bytes: usize,
    pieces: usize,
}

fn columns(conn: &Connection, table: &str) -> Result<Vec<String>, CoreError> {
    let mut statement = conn.prepare(&format!("PRAGMA table_info(\"{table}\")"))?;
    let names = statement.query_map([], |row| row.get::<_, String>(1))?.collect::<Result<_, _>>()?;
    Ok(names)
}

fn row_expr(prefix: &str, keys: &[&str]) -> String {
    keys.iter().map(|k| format!("{prefix}.\"{k}\"")).collect::<Vec<_>>().join(" || char(31) || ")
}

/// A connection to the store for syncing, beside the app's own.
pub(crate) struct Engine {
    conn: Connection,
}

impl Engine {
    pub(crate) fn open(path: &str) -> Result<Self, CoreError> {
        let conn = Connection::open(path)?;
        db::prepare(&conn)?;
        let engine = Self { conn };
        // Only write when needed: opening for a status check shouldn't wait on a sync in progress.
        let ready: bool = engine.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM sync_clock c JOIN sync_device d ON d.id = c.device
                                JOIN sync_meta m ON m.key = 'device' AND m.value = d.uuid)",
            [],
            |row| row.get(0),
        )?;
        // A store copied to another Mac (Migration Assistant, a restored backup) would carry this
        // device's id along, and the two would take each other for themselves and never sync. The
        // file's identity on disk tells a copy apart: the copy takes a new id.
        let file = file_identity(path);
        let recorded = engine.meta("device_file")?;
        // A store recorded by an earlier build (by inode) just records where it is now.
        let copied = ready
            && file.is_some()
            && recorded.as_ref().is_some_and(|f| f.starts_with("host:") && Some(f) != file.as_ref());
        if !ready || copied || (file.is_some() && recorded != file) {
            let tx = Transaction::new_unchecked(&engine.conn, TransactionBehavior::Immediate)?;
            let uuid = match engine.meta("device")? {
                Some(uuid) if !copied => uuid,
                _ => uuid::Uuid::new_v4().to_string(),
            };
            set_device(&tx, &uuid)?;
            if let Some(file) = &file {
                tx.execute("INSERT OR REPLACE INTO sync_meta (key, value) VALUES ('device_file', ?1)", [file])?;
            }
            tx.commit()?;
            if copied {
                log(|| format!("{path} is a copy: this device is now {uuid}"));
            }
        }
        Ok(engine)
    }

    fn meta(&self, key: &str) -> Result<Option<String>, CoreError> {
        Ok(self.conn.query_row("SELECT value FROM sync_meta WHERE key = ?1", [key], |row| row.get(0)).optional()?)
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
        self.meta("device")?.ok_or_else(|| storage("This store has no device id."))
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

    /// The newest change number this device wrote itself. Fields taken in from others don't move
    /// it, so a merge doesn't start another round by itself.
    fn local_seq(&self) -> i64 {
        self.conn
            .query_row(&format!("SELECT coalesce(max(seq), 0) FROM sync_cell WHERE device = {DEVICE_SQL}"), [], |row| {
                row.get(0)
            })
            .unwrap_or(0)
    }

    /// Whether the triggers are in place and were made for the tables as they are now.
    fn triggers_current(&self) -> Result<bool, CoreError> {
        let installed: i64 = self.conn.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'trigger' AND name LIKE 'sync\\_%' ESCAPE '\\'",
            [],
            |row| row.get(0),
        )?;
        Ok(installed == 3 * TABLES.len() as i64 && self.meta("triggers")? == Some(triggers_hash(&self.conn)?))
    }

    /// Starts recording edits, and records the data already there.
    fn turn_on(&self, key: &SyncKey) -> Result<(), CoreError> {
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        tx.execute("INSERT OR REPLACE INTO sync_meta (key, value) VALUES ('key', ?1)", [key.display()])?;
        install_triggers(&tx)?;
        reconcile(&tx)?;
        tx.commit()?;
        Ok(())
    }

    /// Makes sure the triggers match the current tables, after an app update added a column. Does
    /// nothing (and no recording again) while they already do.
    fn refresh(&self) -> Result<(), CoreError> {
        if self.key()?.is_none() || self.triggers_current()? {
            return Ok(());
        }
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        install_triggers(&tx)?;
        reconcile(&tx)?;
        tx.commit()?;
        Ok(())
    }

    fn turn_off(&self) -> Result<(), CoreError> {
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        drop_triggers(&tx)?;
        tx.execute("DELETE FROM sync_meta WHERE key = 'key' OR key LIKE 'peer:%'", [])?;
        tx.commit()?;
        Ok(())
    }

    /// Forgets every recorded field and what each device was sent, and records this device's data
    /// again, under a new device id, as if sync had just been turned on. For a store whose sync record went wrong; the data
    /// itself stays.
    fn reset(&self) -> Result<(), CoreError> {
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        tx.execute_batch("DELETE FROM sync_cell; DELETE FROM sync_meta WHERE key LIKE 'peer:%';")?;
        rewind_clock(&tx)?;
        // A new id too, so the other devices ask this one for everything again.
        set_device(&tx, &uuid::Uuid::new_v4().to_string())?;
        if tx.query_row("SELECT 1 FROM sync_meta WHERE key = 'key'", [], |_| Ok(())).optional()?.is_some() {
            install_triggers(&tx)?;
            reconcile(&tx)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Brings this device's clock back to now when it ran ahead (the date was wrong for a while and
    /// is right again): the other devices turn away anything stamped that far ahead, so this device's
    /// own fields stamped ahead are stamped again now, with new change numbers so they're sent again.
    fn rewind_if_ahead(&self) -> Result<(), CoreError> {
        let ahead: bool =
            self.conn.query_row(&format!("SELECT {HLC_SQL} > {NOW_US} + {MAX_AHEAD_US}"), [], |row| row.get(0))?;
        if !ahead {
            return Ok(());
        }
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        rewind_clock(&tx)?;
        tx.commit()?;
        log(|| "this device's clock was ahead; it is back to now".to_string());
        Ok(())
    }

    /// A peer asked for this device's changes after a number this device hasn't reached: its store
    /// was put back from a backup, in place, so it kept its id while its numbers went back. It takes
    /// a new id: the peers then ask it for everything, and send it everything too, its own edits
    /// that the restore lost included (a device is never sent what it wrote itself). This exchange
    /// ends there, since it started under the old id; the next one runs under the new.
    fn notice_restore(&self, since: i64) -> Result<(), CoreError> {
        let seq: i64 = self.conn.query_row(&format!("SELECT {SEQ_SQL}"), [], |row| row.get(0))?;
        if since <= seq {
            return Ok(());
        }
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        set_device(&tx, &uuid::Uuid::new_v4().to_string())?;
        tx.execute("UPDATE sync_clock SET seq = max(seq, ?1)", [since])?;
        tx.commit()?;
        log(|| format!("asked for changes after {since}, but this device is at {seq}: restored, so it takes a new id"));
        Err(CoreError::invalid("This device's data was restored from a backup, so it syncs again as a new device."))
    }

    fn watermark(&self, device: &str) -> Result<i64, CoreError> {
        watermark_in(&self.conn, device)
    }

    /// `export` for an exchange that started under `key`, which sends nothing once sync is off or
    /// has another key. The key is read in the same transaction as the fields, so a turn-off that
    /// commits in between can't let one more batch out.
    fn export_under(&self, key: &SyncKey, since: i64, peer: &str) -> Result<Batch, CoreError> {
        self.export_checked(Some(key), since, peer)
    }

    /// The fields changed after `since`, leaving out what `peer` wrote itself.
    #[cfg(test)]
    fn export(&self, since: i64, peer: &str) -> Result<Batch, CoreError> {
        self.export_checked(None, since, peer)
    }

    fn export_checked(&self, key: Option<&SyncKey>, since: i64, peer: &str) -> Result<Batch, CoreError> {
        self.notice_restore(since)?;
        let tx = self.conn.unchecked_transaction()?;
        if let Some(key) = key {
            key_still(&tx, key)?;
        }
        let upto: i64 = tx.query_row(&format!("SELECT {SEQ_SQL}"), [], |row| row.get(0))?;
        let cells = tx
            .prepare(
                "SELECT c.tbl, c.row_id, c.col, c.value, c.hlc, d.uuid FROM sync_cell c JOIN sync_device d ON d.id = c.device
                 WHERE c.seq > ?1 AND d.uuid != ?2 ORDER BY c.seq",
            )?
            .query_map(params![since, peer], |row| {
                Ok(Cell {
                    t: row.get(0)?,
                    r: row.get(1)?,
                    c: row.get(2)?,
                    v: row.get::<_, Value>(3)?.into(),
                    h: row.get(4)?,
                    d: row.get(5)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        tx.commit()?;
        Ok(Batch { cells, upto })
    }

    /// Takes in another device's fields, keeping the newer write of each, and updates the rows.
    /// Returns how many rows changed, and whether every field was taken in: a device with a newer
    /// app can send fields this one has no column for yet.
    fn merge(&self, cells: Vec<Cell>, from: &str, upto: i64, key: Option<&SyncKey>) -> Result<Merged, CoreError> {
        // Rows are written as their fields say, with no cascades: a lane deleted after its tasks moved
        // out must not take their labels and pins along just because the deletion is applied first.
        // `repair_references` then settles what is really left without a parent, as the schema says.
        // (The pragma can't change inside a transaction, so it wraps the whole merge.)
        self.conn.execute_batch("PRAGMA foreign_keys = OFF")?;
        let merged = self.merge_rows(cells, from, upto, key);
        self.conn.execute_batch("PRAGMA foreign_keys = ON")?;
        merged
    }

    fn merge_rows(&self, cells: Vec<Cell>, from: &str, upto: i64, key: Option<&SyncKey>) -> Result<Merged, CoreError> {
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        // Sync may have been turned off, or the key changed, while this exchange ran.
        if let Some(key) = key {
            key_still(&tx, key)?;
        }
        let known: Vec<HashSet<String>> = TABLES
            .iter()
            .map(|(table, _)| columns(&tx, table).map(|cols| cols.into_iter().chain([DELETED.to_string()]).collect()))
            .collect::<Result<_, _>>()?;
        let shapes: Vec<Shape> =
            TABLES.iter().map(|(table, keys)| Shape::of(&tx, table, keys)).collect::<Result<_, _>>()?;
        let parents: Vec<Vec<(String, String, String)>> =
            TABLES.iter().map(|(table, _)| parent_keys(&tx, table)).collect::<Result<_, _>>()?;
        let mut unknown = 0;
        let mut ahead = 0;
        // Rows with a field from too far ahead, or a value from a newer app, wait whole, so they
        // aren't half written.
        let mut held: HashSet<(usize, String)> = HashSet::new();
        let mut malformed = 0;
        let latest = now_us() + MAX_AHEAD_US;
        // The newer fields of each row, by row.
        let mut incoming: BTreeMap<(usize, String), Vec<Cell>> = BTreeMap::new();
        {
            let mut current = tx.prepare(
                "SELECT c.hlc, d.uuid FROM sync_cell c JOIN sync_device d ON d.id = c.device
                 WHERE c.tbl = ?1 AND c.row_id = ?2 AND c.col = ?3",
            )?;
            for cell in cells {
                // Names from another device go into SQL, so only known tables and columns get through.
                let Some(index) = TABLES.iter().position(|(table, _)| *table == cell.t) else {
                    unknown += 1;
                    continue;
                };
                if !known[index].contains(&cell.c) {
                    unknown += 1;
                    continue;
                }
                if cell.h < 0 || cell.h > latest {
                    ahead += 1;
                    held.insert((index, cell.r.clone()));
                    continue;
                }
                if !shapes[index].fits(&cell) {
                    malformed += 1;
                    continue;
                }
                if !known_value(index, &cell) {
                    unknown += 1;
                    held.insert((index, cell.r.clone()));
                    continue;
                }
                let have: Option<(i64, String)> = current
                    .query_row(params![cell.t, cell.r, cell.c], |row| Ok((row.get(0)?, row.get(1)?)))
                    .optional()?;
                if have.is_none_or(|(hlc, device)| (cell.h, cell.d.as_str()) > (hlc, device.as_str())) {
                    incoming.entry((index, cell.r.clone())).or_default().push(cell);
                }
            }
        }
        incoming.retain(|row, _| !held.contains(row));
        // Deletions first, children before parents, so a row deleted on the other device makes room
        // (a pin, a label on a task) before the rows that replace it are written; then the rest,
        // parents first.
        let mut order: Vec<(bool, (usize, String))> = Vec::with_capacity(incoming.len());
        for (row, cells) in &incoming {
            let deleted = match cells.iter().find(|cell| cell.c == DELETED) {
                Some(cell) => cell.v == Val::I(1),
                None => tx
                    .query_row(
                        "SELECT value = 1 FROM sync_cell WHERE tbl = ?1 AND row_id = ?2 AND col = ?3",
                        params![TABLES[row.0].0, row.1, DELETED],
                        |r| r.get::<_, bool>(0),
                    )
                    .optional()?
                    .unwrap_or(false),
            };
            order.push((deleted, row.clone()));
        }
        order.sort_by(|(a_deleted, a), (b_deleted, b)| {
            b_deleted.cmp(a_deleted).then_with(|| if *a_deleted { b.cmp(a) } else { a.cmp(b) })
        });
        if order.is_empty() {
            // Nothing new: write nothing unless the watermark moves, so two idle devices don't wake
            // each other (and the app) with commits that change nothing.
            if unknown == 0 && ahead == 0 && upto > watermark_in(&tx, from)? {
                advance_watermark(&tx, from, upto)?;
                tx.commit()?;
            }
            return Ok(Merged { rows: 0, unknown, ahead, malformed });
        }

        tx.execute("INSERT OR REPLACE INTO sync_meta (key, value) VALUES ('applying', 1)", [])?;
        let mut seq: i64 = tx.query_row(&format!("SELECT {SEQ_SQL}"), [], |row| row.get(0))?;
        let mut newest: i64 = 0;
        // Every sending device gets its number before any row is written: a number made inside a
        // row's savepoint would go when that row is rolled back, and later rows would point at nothing.
        let mut devices: HashMap<String, i64> = HashMap::new();
        for cell in incoming.values().flatten() {
            if !devices.contains_key(&cell.d) {
                tx.execute("INSERT OR IGNORE INTO sync_device (uuid) VALUES (?1)", [&cell.d])?;
                let id = tx.query_row("SELECT id FROM sync_device WHERE uuid = ?1", [&cell.d], |r| r.get(0))?;
                devices.insert(cell.d.clone(), id);
            }
        }
        let mut rows = 0;
        let mut failed = 0;
        // Rows turned away for good: their children are turned away too, rather than wait for them.
        let mut dropped: HashSet<(String, String)> = HashSet::new();
        let mut pin_conflicts = Vec::new();
        {
            let mut write = tx.prepare(&format!("{CELL_COLUMNS} VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) {UPSERT}"))?;
            for (_, (index, row_id)) in order {
                let cells = incoming.remove(&(index, row_id.clone())).unwrap_or_default();
                // Each row is taken in whole or not at all: its fields are kept only if the row could
                // be written, so a row that can't be yet is sent again next time, and nothing here
                // mistakes it for a deletion.
                tx.execute_batch("SAVEPOINT sync_row")?;
                let written = cells.into_iter().try_for_each(|cell| {
                    seq += 1;
                    newest = newest.max(cell.h);
                    let device = devices[&cell.d];
                    let value: Value = cell.v.into();
                    write.execute(params![cell.t, cell.r, cell.c, value, cell.h, device, seq]).map(|_| ())
                });
                let written = written
                    .and_then(|()| materialize(&tx, index, &row_id, &known[index]))
                    .and_then(|()| parents_here(&tx, index, &row_id, &parents[index]));
                let table = TABLES[index].0;
                match written {
                    Ok(None) => rows += 1,
                    Err(error) if is_unique_violation(&error) && table == "pin" => {
                        rows += 1;
                        pin_conflicts.push(row_id)
                    }
                    // The parent isn't here yet: wait for it, unless it was turned away.
                    Ok(Some(parent)) if !dropped.contains(&parent) => {
                        log(|| format!("{table} {row_id} waits for its {}", parent.0));
                        tx.execute_batch("ROLLBACK TO sync_row")?;
                        failed += 1;
                    }
                    Ok(Some(_)) => {
                        tx.execute_batch("ROLLBACK TO sync_row")?;
                        malformed += 1;
                        dropped.insert((table.to_string(), row_id));
                    }
                    // A rule of the schema says no (a required field missing, a check): sending it
                    // again won't change that, so it's turned away and the watermark may pass it.
                    Err(error) if is_constraint(&error) => {
                        log(|| format!("{table} {row_id} turned away: {error}"));
                        tx.execute_batch("ROLLBACK TO sync_row")?;
                        malformed += 1;
                        dropped.insert((table.to_string(), row_id));
                    }
                    Err(error) => {
                        log(|| format!("{table} {row_id} waits: {error}"));
                        tx.execute_batch("ROLLBACK TO sync_row")?;
                        failed += 1;
                    }
                }
                tx.execute_batch("RELEASE sync_row")?;
            }
        }
        let complete = unknown == 0 && failed == 0 && ahead == 0;
        if rows == 0 {
            // Nothing could be written: commit nothing, so a peer that keeps sending a row that
            // waits doesn't wake this device's app every round.
            drop(tx);
            if complete && upto > watermark_in(&self.conn, from)? {
                advance_watermark(&self.conn, from, upto)?;
            }
            return Ok(Merged { rows, unknown, ahead, malformed });
        }
        tx.execute("DELETE FROM sync_meta WHERE key = 'applying'", [])?;
        // The next local write comes after everything taken in, by clock and by number.
        tx.execute("UPDATE sync_clock SET hlc = max(hlc, ?1), seq = max(seq, ?2)", params![newest, seq])?;

        resolve_pins(&tx, &pin_conflicts, &known[TABLES.iter().position(|(t, _)| *t == "pin").unwrap_or(0)])?;
        repair_references(&tx)?;
        status_follows_lane(&tx)?;
        fix_keys_and_numbers(&tx)?;
        if complete {
            advance_watermark(&tx, from, upto)?;
        }
        tx.commit()?;
        if unknown > 0 {
            log(|| format!("{unknown} fields from a newer app are kept back until this one is updated"));
        }
        if ahead > 0 {
            log(|| format!("{ahead} fields with a clock ahead of this one wait until it catches up"));
        }
        if malformed > 0 {
            log(|| format!("{malformed} fields that don't fit their column were turned away"));
        }
        Ok(Merged { rows, unknown, ahead, malformed })
    }

    /// Merges a batch and moves the watermark past it, unless some fields couldn't be taken in (a
    /// column this app doesn't have yet, a row that can't be written yet): then the peer sends them
    /// again (with the rest, which merging skips) until they can be, so nothing is lost.
    #[cfg(test)]
    fn take_in(&self, from: &str, batch: Batch) -> Result<Taken, CoreError> {
        self.take_in_under(None, from, batch)
    }

    /// `take_in` for an exchange that started under `key`: nothing is taken in if sync has since been
    /// turned off or given another key.
    fn take_in_under(&self, key: Option<&SyncKey>, from: &str, batch: Batch) -> Result<Taken, CoreError> {
        let merged = self.merge(batch.cells, from, batch.upto, key)?;
        log(|| format!("took in {} rows from {from}", merged.rows));
        let problem = if merged.ahead > 0 {
            Some("Its clock is ahead of this device's, so some of its changes wait. Check the date and time on both.")
        } else if merged.unknown > 0 {
            Some("It has a newer OpenBoard, so some of its changes wait. Update OpenBoard on this device.")
        } else if merged.malformed > 0 {
            Some("It sent changes this device can't use. Update OpenBoard on both.")
        } else {
            None
        };
        let problem = problem.map(str::to_string);
        Ok(Taken { rows: merged.rows, problem })
    }
}

/// Sets the clock back to now (or the newest field it may keep), stamping this device's own fields
/// from ahead now.
fn rewind_clock(conn: &Connection) -> Result<(), CoreError> {
    conn.execute_batch(&format!(
        "UPDATE sync_clock SET seq = seq + 1;
         UPDATE sync_cell SET hlc = {NOW_US}, seq = {SEQ_SQL}
             WHERE device = {DEVICE_SQL} AND hlc > {NOW_US} + {MAX_AHEAD_US};
         UPDATE sync_clock SET hlc = max({NOW_US},
             coalesce((SELECT max(hlc) FROM sync_cell WHERE hlc <= {NOW_US} + {MAX_AHEAD_US}), 0));"
    ))?;
    Ok(())
}

/// Fails when sync was turned off, or given another key, since an exchange under `key` started.
fn key_still(conn: &Connection, key: &SyncKey) -> Result<(), CoreError> {
    let now: Option<String> =
        conn.query_row("SELECT value FROM sync_meta WHERE key = 'key'", [], |row| row.get(0)).optional()?;
    if now.and_then(|text| SyncKey::parse(&text).ok()).as_ref() != Some(key) {
        return Err(CoreError::invalid("Sync was turned off or its key changed during the exchange."));
    }
    Ok(())
}

fn watermark_in(conn: &Connection, device: &str) -> Result<i64, CoreError> {
    Ok(conn
        .query_row("SELECT CAST(value AS INTEGER) FROM sync_meta WHERE key = ?1", [format!("peer:{device}")], |row| {
            row.get(0)
        })
        .optional()?
        .unwrap_or(0))
}

/// Moves the watermark for `device` up to `upto`, never back: two exchanges with one device can
/// overlap (it calls while this one calls it), and the one that finishes last may carry the older
/// number. Written in the merge's own transaction, so it moves only with the fields it covers.
fn advance_watermark(conn: &Connection, device: &str, upto: i64) -> Result<(), CoreError> {
    conn.execute(
        "INSERT INTO sync_meta (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value
         WHERE CAST(sync_meta.value AS INTEGER) < CAST(excluded.value AS INTEGER)",
        params![format!("peer:{device}"), upto.to_string()],
    )?;
    Ok(())
}

struct Merged {
    rows: usize,
    /// Fields this app can't take in yet (a table, a column, or a value from a newer app). They're
    /// asked for again until it's updated.
    unknown: usize,
    /// Fields turned away because their clock is broken or too far ahead of this device's.
    ahead: usize,
    /// Fields turned away because their value doesn't fit the column (a wrong type, a missing value
    /// for a required one, a key that isn't the row's own). They can never be written, so they're
    /// dropped rather than asked for again.
    malformed: usize,
}

/// What a synced table's fields may hold, from its schema.
struct Shape {
    keys: Vec<String>,
    /// Column name, its type as declared, and whether it's NOT NULL.
    columns: HashMap<String, (String, bool)>,
}

impl Shape {
    fn of(conn: &Connection, table: &str, keys: &[&str]) -> Result<Self, CoreError> {
        let mut statement = conn.prepare(&format!("PRAGMA table_info(\"{table}\")"))?;
        let columns = statement
            .query_map([], |row| {
                Ok((row.get::<_, String>(1)?, (row.get::<_, String>(2)?.to_ascii_uppercase(), row.get::<_, bool>(3)?)))
            })?
            .collect::<Result<_, _>>()?;
        Ok(Self { keys: keys.iter().map(|k| k.to_string()).collect(), columns })
    }

    /// Whether the field's value can be written as it is: the row's own key for a key column, 0 or 1
    /// for the deletion mark, and otherwise a value of the column's type (SQLite would store a
    /// number in a text column as text, and the rows would then differ between devices).
    fn fits(&self, cell: &Cell) -> bool {
        let ids: Vec<&str> = cell.r.split(SEP).collect();
        if ids.len() != self.keys.len() {
            return false;
        }
        if cell.c == DELETED {
            return matches!(cell.v, Val::I(0 | 1));
        }
        if let Some(position) = self.keys.iter().position(|k| *k == cell.c) {
            return cell.v == Val::S(ids[position].to_string());
        }
        let Some((kind, not_null)) = self.columns.get(&cell.c) else { return false };
        match &cell.v {
            Val::N => !not_null,
            Val::I(_) => kind.contains("INT") || kind.contains("REAL") || kind.contains("NUM") || kind.is_empty(),
            Val::F(_) => kind.contains("REAL") || kind.contains("NUM") || kind.is_empty(),
            Val::S(_) => kind.contains("TEXT") || kind.contains("CHAR") || kind.is_empty(),
            Val::B(_) => kind.contains("BLOB") || kind.is_empty(),
        }
    }
}

/// What came of taking in a batch: rows changed, and what to show beside the other device's name.
struct Taken {
    rows: usize,
    problem: Option<String>,
}

fn is_constraint(error: &rusqlite::Error) -> bool {
    matches!(error, rusqlite::Error::SqliteFailure(e, _) if e.code == rusqlite::ErrorCode::ConstraintViolation)
}

/// Whether a field's value is one this app knows, for the columns that hold one of a few words. A
/// newer app may add a priority or a theme; written here, the row couldn't be read back.
fn known_value(index: usize, cell: &Cell) -> bool {
    use crate::model::{Priority, TaskKind, TaskStatus, ThemeMode};
    let Val::S(text) = &cell.v else { return true };
    match (TABLES[index].0, cell.c.as_str()) {
        ("task", "priority") => Priority::parse(text).is_some(),
        ("task", "kind") => TaskKind::parse(text).is_some(),
        ("task" | "lane", "status") => TaskStatus::parse(text).is_some(),
        ("project", "theme_mode") => ThemeMode::parse(text).is_some(),
        _ => true,
    }
}

fn is_unique_violation(error: &rusqlite::Error) -> bool {
    matches!(error, rusqlite::Error::SqliteFailure(e, _) if e.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE)
}

fn drop_triggers(conn: &Connection) -> Result<(), CoreError> {
    for (table, _) in TABLES {
        for event in ["insert", "update", "delete"] {
            conn.execute_batch(&format!("DROP TRIGGER IF EXISTS sync_{table}_{event};"))?;
        }
    }
    Ok(())
}

/// The triggers that record every local write of a synced table, in order. One statement per
/// firing: move the clock on, then write all the changed fields with it.
fn trigger_sql(conn: &Connection) -> Result<String, CoreError> {
    let mut sql = String::new();
    for (table, keys) in TABLES {
        let cols = columns(conn, table)?;
        let new_row = row_expr("NEW", keys);
        let old_row = row_expr("OLD", keys);
        let write = |row: &str, fields: &str| {
            format!(
                "{CELL_COLUMNS} SELECT '{table}', {row}, c, v, {HLC_SQL}, {DEVICE_SQL}, {SEQ_SQL} FROM ({fields}) WHERE true {UPSERT};"
            )
        };
        let inserted: Vec<String> = cols
            .iter()
            .map(|c| format!("SELECT '{c}' AS c, NEW.\"{c}\" AS v"))
            .chain([format!("SELECT '{DELETED}', 0")])
            .collect();
        let updated: Vec<String> = cols
            .iter()
            .map(|c| format!("SELECT '{c}' AS c, NEW.\"{c}\" AS v WHERE OLD.\"{c}\" IS NOT NEW.\"{c}\""))
            .collect();
        let changed = cols.iter().map(|c| format!("OLD.\"{c}\" IS NOT NEW.\"{c}\"")).collect::<Vec<_>>().join(" OR ");
        sql.push_str(&format!(
            "CREATE TRIGGER sync_{table}_insert AFTER INSERT ON \"{table}\" WHEN {NOT_APPLYING}
                 BEGIN {TICK} {} END;
             CREATE TRIGGER sync_{table}_update AFTER UPDATE ON \"{table}\" WHEN {NOT_APPLYING} AND ({changed})
                 BEGIN {TICK} {} END;
             CREATE TRIGGER sync_{table}_delete AFTER DELETE ON \"{table}\" WHEN {NOT_APPLYING}
                 BEGIN {TICK} {CELL_COLUMNS} VALUES ('{table}', {old_row}, '{DELETED}', 1, {HLC_SQL}, {DEVICE_SQL}, {SEQ_SQL}) {UPSERT};
                 DELETE FROM sync_cell WHERE tbl = '{table}' AND row_id = {old_row} AND col != '{DELETED}'; END;\n",
            write(&new_row, &inserted.join(" UNION ALL ")),
            write(&new_row, &updated.join(" UNION ALL ")),
        ));
    }
    Ok(sql)
}

fn hash_of(sql: &str) -> String {
    Sha256::digest(sql.as_bytes())[..8].iter().map(|b| format!("{b:02x}")).collect()
}

fn triggers_hash(conn: &Connection) -> Result<String, CoreError> {
    Ok(hash_of(&trigger_sql(conn)?))
}

/// Installs the triggers and remembers which tables they were made for, so `refresh` can skip
/// recording everything again while nothing changed.
fn install_triggers(conn: &Connection) -> Result<(), CoreError> {
    drop_triggers(conn)?;
    let sql = trigger_sql(conn)?;
    conn.execute_batch(&sql)?;
    conn.execute("INSERT OR REPLACE INTO sync_meta (key, value) VALUES ('triggers', ?1)", [hash_of(&sql)])?;
    Ok(())
}

/// Brings the recorded fields in line with the rows: the data that was there before sync was turned
/// on (recorded at time zero, so any real edit elsewhere wins), and anything changed while it was off,
/// stamped now. A row marked deleted that is here again was made again while sync was off, so its
/// fields are stamped now too (fields first, the mark last, while it still says deleted).
/// Each column's values go into a keyed temporary table first, so matching them to recorded fields
/// is a lookup, not a scan (a label's key is two ids joined, which no index covers).
fn reconcile(conn: &Connection) -> Result<(), CoreError> {
    conn.execute_batch("CREATE TEMP TABLE IF NOT EXISTS sync_rows (row_id TEXT PRIMARY KEY, value) WITHOUT ROWID;")?;
    for (table, keys) in TABLES {
        let row = row_expr("T", keys);
        let mut fields: Vec<(String, String)> =
            columns(conn, table)?.into_iter().map(|c| (format!("T.\"{c}\""), c)).collect();
        fields.push(("0".to_string(), DELETED.to_string()));
        for (value, col) in &fields {
            conn.execute_batch(&format!(
                "DELETE FROM temp.sync_rows;
                 INSERT INTO temp.sync_rows SELECT {row}, {value} FROM \"{table}\" AS T;
                 {TICK}
                 UPDATE sync_cell SET value = r.value, hlc = {HLC_SQL}, device = {DEVICE_SQL}, seq = {SEQ_SQL}
                     FROM temp.sync_rows AS r
                     WHERE sync_cell.tbl = '{table}' AND sync_cell.col = '{col}' AND sync_cell.row_id = r.row_id
                       AND r.value IS NOT sync_cell.value;
                 INSERT OR IGNORE INTO sync_cell (tbl, row_id, col, value, hlc, device, seq)
                     SELECT '{table}', r.row_id, '{col}', r.value,
                            CASE WHEN EXISTS (SELECT 1 FROM sync_cell d WHERE d.tbl = '{table}' AND d.row_id = r.row_id
                                              AND d.col = '{DELETED}' AND d.value = 1) THEN {HLC_SQL} ELSE 0 END,
                            {DEVICE_SQL}, {SEQ_SQL} FROM temp.sync_rows AS r;"
            ))?;
        }
        // `temp.sync_rows` now holds every row of the table: the recorded ones not there were deleted.
        conn.execute_batch(&format!(
            "{CELL_COLUMNS}
                 SELECT DISTINCT '{table}', s.row_id, '{DELETED}', 1, {HLC_SQL}, {DEVICE_SQL}, {SEQ_SQL} FROM sync_cell s
                 WHERE s.tbl = '{table}'
                   AND NOT EXISTS (SELECT 1 FROM temp.sync_rows r WHERE r.row_id = s.row_id)
                   AND NOT EXISTS (SELECT 1 FROM sync_cell d WHERE d.tbl = '{table}' AND d.row_id = s.row_id
                                   AND d.col = '{DELETED}' AND d.value = 1)
                 {UPSERT};
             DELETE FROM sync_cell WHERE tbl = '{table}' AND col != '{DELETED}'
                 AND NOT EXISTS (SELECT 1 FROM temp.sync_rows r WHERE r.row_id = sync_cell.row_id);"
        ))?;
    }
    conn.execute_batch("DELETE FROM temp.sync_rows;")?;
    Ok(())
}

/// Writes one row from its recorded fields: deletes it, updates it, or creates it.
fn materialize(conn: &Connection, index: usize, row_id: &str, known: &HashSet<String>) -> rusqlite::Result<()> {
    let (table, keys) = TABLES[index];
    let ids: Vec<&str> = row_id.split(SEP).collect();
    if ids.len() != keys.len() {
        return Ok(());
    }
    let fields: Vec<(String, Value)> = conn
        .prepare_cached("SELECT col, value FROM sync_cell WHERE tbl = ?1 AND row_id = ?2")?
        .query_map(params![table, row_id], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let deleted = fields.iter().any(|(col, value)| col == DELETED && *value == Value::Integer(1));
    let match_keys = |first: usize| {
        keys.iter().enumerate().map(|(i, k)| format!("\"{k}\" = ?{}", first + i)).collect::<Vec<_>>().join(" AND ")
    };
    if deleted {
        conn.execute(&format!("DELETE FROM \"{table}\" WHERE {}", match_keys(1)), rusqlite::params_from_iter(&ids))?;
        // A deleted row needs only its deletion mark.
        conn.execute(
            "DELETE FROM sync_cell WHERE tbl = ?1 AND row_id = ?2 AND col != ?3",
            params![table, row_id, DELETED],
        )?;
        return Ok(());
    }
    let fields: Vec<(String, Value)> =
        fields.into_iter().filter(|(col, _)| col != DELETED && known.contains(col)).collect();
    let exists = conn
        .query_row(
            &format!("SELECT 1 FROM \"{table}\" WHERE {}", match_keys(1)),
            rusqlite::params_from_iter(&ids),
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    if exists {
        for (col, value) in &fields {
            let mut values: Vec<Value> = vec![value.clone()];
            values.extend(ids.iter().map(|id| Value::Text(id.to_string())));
            conn.execute(
                &format!("UPDATE \"{table}\" SET \"{col}\" = ?1 WHERE \"{col}\" IS NOT ?1 AND {}", match_keys(2)),
                rusqlite::params_from_iter(values),
            )?;
        }
    } else {
        let names = fields.iter().map(|(col, _)| format!("\"{col}\"")).collect::<Vec<_>>().join(", ");
        let marks = (1..=fields.len()).map(|i| format!("?{i}")).collect::<Vec<_>>().join(", ");
        conn.execute(
            &format!("INSERT INTO \"{table}\" ({names}) VALUES ({marks})"),
            rusqlite::params_from_iter(fields.iter().map(|(_, value)| value)),
        )?;
    }
    Ok(())
}

/// The parent table, the column here, and the column there, of each of `table`'s foreign keys.
fn parent_keys(conn: &Connection, table: &str) -> Result<Vec<(String, String, String)>, CoreError> {
    let mut statement = conn.prepare(&format!("PRAGMA foreign_key_list(\"{table}\")"))?;
    let keys = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(2)?, row.get::<_, String>(3)?, row.get::<_, Option<String>>(4)?))
        })?
        .map(|row| row.map(|(parent, from, to)| (parent, from, to.unwrap_or_else(|| "id".to_string()))))
        .collect::<Result<_, _>>()?;
    Ok(keys)
}

/// Whether the parent a field points at was deleted: its winning deletion mark says so. A parent
/// that isn't here and has no mark simply hasn't been written yet (it waits for its clock, or this
/// version can't write it), and its children must wait with it rather than be settled as orphans.
fn parent_deleted(conn: &Connection, parent: &str, id: &Value) -> rusqlite::Result<bool> {
    Ok(conn
        .prepare_cached("SELECT 1 FROM sync_cell WHERE tbl = ?1 AND row_id = ?2 AND col = ?3 AND value = 1")?
        .query_row(params![parent, id, DELETED], |_| Ok(()))
        .optional()?
        .is_some())
}

/// The parent (table and id) that the row just written points at, when it isn't here and wasn't
/// deleted.
fn parents_here(
    conn: &Connection,
    index: usize,
    row_id: &str,
    parents: &[(String, String, String)],
) -> rusqlite::Result<Option<(String, String)>> {
    let (table, keys) = TABLES[index];
    let ids: Vec<&str> = row_id.split(SEP).collect();
    let matching =
        keys.iter().enumerate().map(|(i, k)| format!("\"{k}\" = ?{}", i + 1)).collect::<Vec<_>>().join(" AND ");
    for (parent, from, to) in parents {
        let Some(id) = conn
            .query_row(
                &format!("SELECT \"{from}\" FROM \"{table}\" WHERE {matching}"),
                rusqlite::params_from_iter(&ids),
                |row| row.get::<_, Value>(0),
            )
            .optional()?
        else {
            continue;
        };
        if id == Value::Null {
            continue;
        }
        let here = conn
            .prepare_cached(&format!("SELECT 1 FROM \"{parent}\" WHERE \"{to}\" = ?1"))?
            .query_row([&id], |_| Ok(()))
            .optional()?
            .is_some();
        if !here && !parent_deleted(conn, parent, &id)? {
            let id = match id {
                Value::Text(text) => text,
                other => format!("{other:?}"),
            };
            return Ok(Some((parent.clone(), id)));
        }
    }
    Ok(None)
}

/// Records a local write of one field, as the triggers do.
fn write_local(conn: &Connection, table: &str, row_id: &str, col: &str, value: Value) -> Result<(), CoreError> {
    conn.execute_batch(TICK)?;
    conn.execute(
        &format!("{CELL_COLUMNS} VALUES (?1, ?2, ?3, ?4, {HLC_SQL}, {DEVICE_SQL}, {SEQ_SQL}) {UPSERT}"),
        params![table, row_id, col, value],
    )?;
    Ok(())
}

/// Both devices pinned the same item: the pin with the smaller id stays.
fn resolve_pins(conn: &Connection, rows: &[String], known: &HashSet<String>) -> Result<(), CoreError> {
    let index = TABLES.iter().position(|(t, _)| *t == "pin").unwrap_or(0);
    for row_id in rows {
        let item: Option<String> = conn
            .query_row(
                "SELECT coalesce(
                    (SELECT value FROM sync_cell WHERE tbl = 'pin' AND row_id = ?1 AND col = 'task_id'),
                    (SELECT value FROM sync_cell WHERE tbl = 'pin' AND row_id = ?1 AND col = 'cycle_id'),
                    (SELECT value FROM sync_cell WHERE tbl = 'pin' AND row_id = ?1 AND col = 'module_id'))",
                [row_id],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        let Some(item) = item else { continue };
        let existing: Option<String> = conn
            .query_row("SELECT id FROM pin WHERE coalesce(task_id, cycle_id, module_id) = ?1", [&item], |row| {
                row.get(0)
            })
            .optional()?;
        match existing {
            Some(existing) if row_id.as_str() < existing.as_str() => {
                conn.execute("DELETE FROM pin WHERE id = ?1", [&existing])?;
                conn.execute("INSERT OR REPLACE INTO sync_meta (key, value) VALUES ('applying', 1)", [])?;
                let result = materialize(conn, index, row_id, known);
                conn.execute("DELETE FROM sync_meta WHERE key = 'applying'", [])?;
                result?;
            }
            _ => write_local(conn, "pin", row_id, DELETED, Value::Integer(1))?,
        }
    }
    Ok(())
}

/// Rows whose parent another device deleted are settled the way the schema says, as a local write
/// so the fix is passed on: a nullable reference is cleared (`ON DELETE SET NULL`), a task whose lane
/// went moves to its project's Backlog (as deleting a lane here moves its tasks), and anything else
/// goes too (`ON DELETE CASCADE`).
fn repair_references(conn: &Connection) -> Result<(), CoreError> {
    for _ in 0..10 {
        let mut broken: BTreeMap<(String, i64), Vec<(String, i64)>> = BTreeMap::new();
        let mut check = conn.prepare("PRAGMA foreign_key_check")?;
        let rows = check.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)))?;
        for row in rows {
            let (table, rowid, parent, fk): (String, i64, String, i64) = row?;
            broken.entry((table, rowid)).or_default().push((parent, fk));
        }
        if broken.is_empty() {
            break;
        }
        for ((table, rowid), references) in broken {
            if !TABLES.iter().any(|(t, _)| *t == table) && table != "task_change" {
                continue;
            }
            let actions = foreign_key_actions(conn, &table)?;
            let mut delete = false;
            let mut lane_gone = false;
            let mut clear = Vec::new();
            for (parent, fk) in references {
                // Only a parent that was deleted settles its children; one that hasn't arrived yet
                // isn't a deletion, and nothing is recorded for it.
                let Some((columns, _)) = actions.get(&fk) else { continue };
                let id: Value = conn.query_row(
                    &format!("SELECT \"{}\" FROM \"{table}\" WHERE rowid = ?1", columns[0]),
                    [rowid],
                    |row| row.get(0),
                )?;
                if !parent_deleted(conn, &parent, &id)? {
                    continue;
                }
                match actions.get(&fk) {
                    Some((columns, action)) if action == "SET NULL" => clear.extend(columns.iter().cloned()),
                    _ if table == "task" && parent == "lane" => lane_gone = true,
                    _ => delete = true,
                }
            }
            if lane_gone && !delete {
                let backlog: Option<String> = conn
                    .query_row(
                        "SELECT l.id FROM task t JOIN lane l ON l.project_id = t.project_id AND l.status = 'backlog'
                         WHERE t.rowid = ?1 ORDER BY l.sort_order, l.id LIMIT 1",
                        [rowid],
                        |row| row.get(0),
                    )
                    .optional()?;
                match backlog {
                    Some(lane) => {
                        settle(conn, &table, rowid, "lane_id", Value::Text(lane))?;
                        conn.execute(
                            "UPDATE task SET status = 'backlog', completed_at = NULL WHERE rowid = ?1",
                            [rowid],
                        )?;
                    }
                    None => delete = true,
                }
            }
            if delete {
                conn.execute(&format!("DELETE FROM \"{table}\" WHERE rowid = ?1"), [rowid])?;
                continue;
            }
            for column in clear {
                settle(conn, &table, rowid, &column, Value::Null)?;
            }
        }
    }
    Ok(())
}

/// Sets a reference that points at a deleted parent, recorded just after the write that set it
/// rather than now: the fix must beat that write, but not a later valid one made elsewhere (a move
/// to another lane) that this device hasn't seen yet.
fn settle(conn: &Connection, table: &str, rowid: i64, column: &str, value: Value) -> Result<(), CoreError> {
    let Some((_, keys)) = TABLES.iter().find(|(t, _)| *t == table) else {
        conn.execute(&format!("UPDATE \"{table}\" SET \"{column}\" = ?2 WHERE rowid = ?1"), params![rowid, value])?;
        return Ok(());
    };
    let row_id: String = conn.query_row(
        &format!("SELECT {} FROM \"{table}\" AS T WHERE rowid = ?1", row_expr("T", keys)),
        [rowid],
        |row| row.get(0),
    )?;
    let set: Option<i64> = conn
        .query_row(
            "SELECT hlc FROM sync_cell WHERE tbl = ?1 AND row_id = ?2 AND col = ?3",
            params![table, row_id, column],
            |row| row.get(0),
        )
        .optional()?;
    conn.execute("INSERT OR REPLACE INTO sync_meta (key, value) VALUES ('applying', 1)", [])?;
    let updated =
        conn.execute(&format!("UPDATE \"{table}\" SET \"{column}\" = ?2 WHERE rowid = ?1"), params![rowid, value]);
    conn.execute("DELETE FROM sync_meta WHERE key = 'applying'", [])?;
    updated?;
    conn.execute_batch(TICK)?;
    conn.execute(
        &format!(
            "{CELL_COLUMNS} VALUES (?1, ?2, ?3, ?4, coalesce(?5 + 1, {HLC_SQL}), {DEVICE_SQL}, {SEQ_SQL}) {UPSERT}"
        ),
        params![table, row_id, column, value, set],
    )?;
    Ok(())
}

/// Each foreign key of `table` by its id: the columns it covers and its `ON DELETE` action.
fn foreign_key_actions(conn: &Connection, table: &str) -> Result<HashMap<i64, (Vec<String>, String)>, CoreError> {
    let mut actions: HashMap<i64, (Vec<String>, String)> = HashMap::new();
    let mut statement = conn.prepare(&format!("PRAGMA foreign_key_list(\"{table}\")"))?;
    let rows = statement
        .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(3)?, row.get::<_, String>(6)?)))?;
    for row in rows {
        let (id, column, action) = row?;
        let entry = actions.entry(id).or_insert_with(|| (Vec::new(), action));
        entry.0.push(column);
    }
    Ok(actions)
}

/// A task's status is its lane's type, but the two are separate fields: a move to another lane on
/// one device and a status change on another both win their own field. Settle it from the lane that
/// won, as a local write so every device ends the same.
fn status_follows_lane(conn: &Connection) -> Result<(), CoreError> {
    conn.execute_batch(&format!(
        "UPDATE task SET
             status = (SELECT status FROM lane WHERE lane.id = task.lane_id),
             completed_at = CASE WHEN (SELECT status FROM lane WHERE lane.id = task.lane_id) = 'done'
                                 THEN coalesce(completed_at, {NOW_MS}) END
         WHERE EXISTS (SELECT 1 FROM lane WHERE lane.id = task.lane_id AND (
             lane.status IS NOT task.status
             OR (lane.status = 'done') = (task.completed_at IS NULL)))"
    ))?;
    Ok(())
}

/// Two devices that made a project or a task while apart can pick the same key or number. The
/// older one (by when it was made, then by id) keeps it and the newer gets the next free one, the
/// same on every device, so work items people already know keep their ids. A task whose id changed
/// gets a history entry saying so.
fn fix_keys_and_numbers(conn: &Connection) -> Result<(), CoreError> {
    let newer = |a: &str, b: &str| {
        format!("({b}.created_at < {a}.created_at OR ({b}.created_at = {a}.created_at AND {b}.id < {a}.id))")
    };
    let clashing_keys: Vec<(String, String)> = conn
        .prepare(&format!(
            "SELECT p.id, p.key FROM project p
             WHERE EXISTS (SELECT 1 FROM project q WHERE q.key = p.key AND q.id != p.id AND {})
             ORDER BY p.created_at, p.id",
            newer("p", "q")
        ))?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (id, key) in clashing_keys {
        let new_key = db::unique_key(conn, &key, &id)?;
        conn.execute("UPDATE project SET key = ?2 WHERE id = ?1", params![id, new_key])?;
        let numbers: Vec<(String, i64)> = conn
            .prepare("SELECT id, number FROM task WHERE project_id = ?1")?
            .query_map([&id], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<_, _>>()?;
        for (task, number) in numbers {
            renumbered(conn, &task, &format!("{key}-{number}"), &format!("{new_key}-{number}"))?;
        }
    }
    let clashing_numbers: Vec<(String, String, i64)> = conn
        .prepare(&format!(
            "SELECT t.id, t.project_id, t.number FROM task t
             WHERE EXISTS (SELECT 1 FROM task u WHERE u.project_id = t.project_id AND u.number = t.number
                           AND u.id != t.id AND {})
             ORDER BY t.project_id, t.created_at, t.id",
            newer("t", "u")
        ))?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<Result<_, _>>()?;
    for (id, project_id, old) in clashing_numbers {
        let (key, number): (String, i64) = conn.query_row(
            "SELECT p.key, max(p.next_number, coalesce((SELECT max(number) FROM task WHERE project_id = p.id), 0) + 1)
             FROM project p WHERE p.id = ?1",
            [&project_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        conn.execute("UPDATE task SET number = ?2 WHERE id = ?1", params![id, number])?;
        conn.execute("UPDATE project SET next_number = ?2 WHERE id = ?1", params![project_id, number + 1])?;
        renumbered(conn, &id, &format!("{key}-{old}"), &format!("{key}-{number}"))?;
    }
    conn.execute(
        "UPDATE project SET next_number = (SELECT max(number) + 1 FROM task WHERE project_id = project.id)
         WHERE next_number <= (SELECT coalesce(max(number), 0) FROM task WHERE project_id = project.id)",
        [],
    )?;
    Ok(())
}

/// A history entry for a task whose id changed because another device's item had it first.
fn renumbered(conn: &Connection, task_id: &str, old: &str, new: &str) -> Result<(), CoreError> {
    db::record_change(
        conn,
        &crate::model::TaskChange {
            task_id: task_id.to_string(),
            at: db::now_millis(),
            field: "id".to_string(),
            old_value: old.to_string(),
            new_value: new.to_string(),
        },
    )
}
