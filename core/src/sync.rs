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

/// The TCP port every device listens on.
pub const PORT: u16 = 47321;
const SERVICE_TYPE: &str = "_openboard._tcp.local.";
const SEP: &str = "\u{1f}";
const DELETED: &str = "_del";
const MAGIC: &[u8; 8] = b"OBSYNC1\n";
/// The version of the exchange after the handshake (the messages and what they mean). Devices on
/// different versions don't sync; each shows the other's name with "update OpenBoard". Bump it when
/// a message changes shape or meaning. `Hello` must keep its fields so the check can always run.
const PROTOCOL: u32 = 2;
/// The largest message before the other device has proven it has the key (its hello).
const HELLO_FRAME: usize = 4 << 10;
/// The largest message after that. Batches go in parts of about `CHUNK_BYTES`.
const MAX_FRAME: usize = 16 << 20;
const CHUNK_BYTES: usize = 4 << 20;
/// How long the other device has to prove it has the key, and then to finish the exchange.
const HANDSHAKE: Duration = Duration::from_secs(10);
const SESSION: Duration = Duration::from_secs(300);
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
/// floating-point number, after which nothing could be exported. Rebuilds `sync_cell` with a check,
/// drops fields whose clock is broken or far ahead, and records the rows' current values again.
pub(crate) fn check_sync_clocks(conn: &Connection) -> Result<(), CoreError> {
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
        INSERT INTO sync_cell_checked SELECT * FROM sync_cell
            WHERE typeof(hlc) = 'integer' AND hlc >= 0 AND hlc <= {NOW_US} + {MAX_AHEAD_US};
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
pub(crate) fn after_migrations(conn: &Connection) -> Result<(), CoreError> {
    if conn.query_row("SELECT 1 FROM sync_meta WHERE key = 'key'", [], |_| Ok(())).optional()?.is_some() {
        let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
        install_triggers(&tx)?;
        reconcile(&tx)?;
        tx.commit()?;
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

/// Which file on which disk the store is, so a copy can be told from the original.
fn file_identity(path: &str) -> Option<String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(path).ok().map(|m| format!("{}:{}", m.dev(), m.ino()))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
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
        let digest = Sha256::new().chain_update(b"openboard group").chain_update(self.0).finalize();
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

/// One part of a batch on the wire; the last part has `more: false`.
#[derive(Serialize, Deserialize, Debug)]
struct Part {
    cells: Vec<Cell>,
    upto: i64,
    more: bool,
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
        let copied = ready && file.is_some() && engine.meta("device_file")?.is_some_and(|f| Some(f) != file);
        if !ready || copied || (file.is_some() && engine.meta("device_file")?.is_none()) {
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
        // A new id too, so the other devices ask this one for everything again.
        set_device(&tx, &uuid::Uuid::new_v4().to_string())?;
        if tx.query_row("SELECT 1 FROM sync_meta WHERE key = 'key'", [], |_| Ok(())).optional()?.is_some() {
            install_triggers(&tx)?;
            reconcile(&tx)?;
        }
        tx.commit()?;
        Ok(())
    }

    fn watermark(&self, device: &str) -> Result<i64, CoreError> {
        watermark_in(&self.conn, device)
    }

    /// `export` for an exchange that started under `key`, which sends nothing once sync is off.
    fn export_under(&self, key: &SyncKey, since: i64, peer: &str) -> Result<Batch, CoreError> {
        if self.key()?.as_ref() != Some(key) {
            return Err(CoreError::invalid("Sync was turned off or its key changed during the exchange."));
        }
        self.export(since, peer)
    }

    /// The fields changed after `since`, leaving out what `peer` wrote itself.
    fn export(&self, since: i64, peer: &str) -> Result<Batch, CoreError> {
        let tx = self.conn.unchecked_transaction()?;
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
            let now: Option<String> =
                tx.query_row("SELECT value FROM sync_meta WHERE key = 'key'", [], |row| row.get(0)).optional()?;
            if now.and_then(|text| SyncKey::parse(&text).ok()).as_ref() != Some(key) {
                return Err(CoreError::invalid("Sync was turned off or its key changed during the exchange."));
            }
        }
        let known: Vec<HashSet<String>> = TABLES
            .iter()
            .map(|(table, _)| columns(&tx, table).map(|cols| cols.into_iter().chain([DELETED.to_string()]).collect()))
            .collect::<Result<_, _>>()?;
        let shapes: Vec<Shape> =
            TABLES.iter().map(|(table, keys)| Shape::of(&tx, table, keys)).collect::<Result<_, _>>()?;
        let mut unknown = 0;
        let mut ahead = 0;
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
                    continue;
                }
                if !shapes[index].fits(&cell) {
                    malformed += 1;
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
            }
            tx.commit()?;
            return Ok(Merged { rows: 0, ahead, malformed });
        }

        tx.execute("INSERT OR REPLACE INTO sync_meta (key, value) VALUES ('applying', 1)", [])?;
        let mut seq: i64 = tx.query_row(&format!("SELECT {SEQ_SQL}"), [], |row| row.get(0))?;
        let mut newest: i64 = 0;
        let mut devices: HashMap<String, i64> = HashMap::new();
        let mut rows = 0;
        let mut failed = 0;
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
                    let device = match devices.get(&cell.d) {
                        Some(id) => *id,
                        None => {
                            tx.execute("INSERT OR IGNORE INTO sync_device (uuid) VALUES (?1)", [&cell.d])?;
                            let id =
                                tx.query_row("SELECT id FROM sync_device WHERE uuid = ?1", [&cell.d], |r| r.get(0))?;
                            devices.insert(cell.d.clone(), id);
                            id
                        }
                    };
                    let value: Value = cell.v.into();
                    write.execute(params![cell.t, cell.r, cell.c, value, cell.h, device, seq]).map(|_| ())
                });
                match written.and_then(|()| materialize(&tx, index, &row_id, &known[index])) {
                    Ok(()) => rows += 1,
                    Err(error) if is_unique_violation(&error) && TABLES[index].0 == "pin" => {
                        rows += 1;
                        pin_conflicts.push(row_id)
                    }
                    Err(error) => {
                        log(|| format!("{} {row_id} waits: {error}", TABLES[index].0));
                        tx.execute_batch("ROLLBACK TO sync_row")?;
                        failed += 1;
                    }
                }
                tx.execute_batch("RELEASE sync_row")?;
            }
        }
        tx.execute("DELETE FROM sync_meta WHERE key = 'applying'", [])?;
        // The next local write comes after everything taken in, by clock and by number.
        tx.execute("UPDATE sync_clock SET hlc = max(hlc, ?1), seq = max(seq, ?2)", params![newest, seq])?;

        resolve_pins(&tx, &pin_conflicts, &known[TABLES.iter().position(|(t, _)| *t == "pin").unwrap_or(0)])?;
        repair_references(&tx)?;
        status_follows_lane(&tx)?;
        fix_keys_and_numbers(&tx)?;
        let complete = unknown == 0 && failed == 0 && ahead == 0;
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
        Ok(Merged { rows, ahead, malformed })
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
        } else if merged.malformed > 0 {
            Some("It sent changes this device can't use. Update OpenBoard on both.")
        } else {
            None
        };
        let problem = problem.map(str::to_string);
        Ok(Taken { rows: merged.rows, problem })
    }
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
/// on (recorded at time zero, so any real edit elsewhere wins), and anything changed while it was off.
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
                     SELECT '{table}', r.row_id, '{col}', r.value, 0, {DEVICE_SQL}, {SEQ_SQL} FROM temp.sync_rows AS r;"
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
                        conn.execute(
                            "UPDATE task SET lane_id = ?2, status = 'backlog', completed_at = NULL WHERE rowid = ?1",
                            params![rowid, lane],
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
                conn.execute(&format!("UPDATE \"{table}\" SET \"{column}\" = NULL WHERE rowid = ?1"), [rowid])?;
            }
        }
    }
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

// MARK: - Wire

/// An encrypted connection. Each message is a length and a sealed JSON body; a wrong key fails the
/// first message. Until the other side's first message proves it has the key, messages are small
/// and the whole handshake must finish within `HANDSHAKE`; after that the exchange has `SESSION`.
/// Every read and write counts against that deadline, so a peer that trickles bytes is cut off.
struct Channel {
    stream: TcpStream,
    send: ChaCha20Poly1305,
    recv: ChaCha20Poly1305,
    sent: u64,
    received: u64,
    deadline: Instant,
    limit: usize,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Hello {
    device: String,
    name: String,
    /// Missing in builds from before the field, which spoke version 1.
    #[serde(default = "first_protocol")]
    protocol: u32,
}

fn first_protocol() -> u32 {
    1
}

impl Hello {
    fn mine(engine: &Engine, name: &str) -> Result<Self, CoreError> {
        Ok(Self::new(engine.device()?, name))
    }

    fn new(device: String, name: &str) -> Self {
        Self { device, name: name.to_string(), protocol: PROTOCOL }
    }

    /// An error to show when the two devices speak different versions.
    fn mismatch(&self) -> Option<String> {
        (self.protocol != PROTOCOL).then(|| {
            let newer = if self.protocol > PROTOCOL { "this device" } else { &self.name };
            format!(
                "{} uses sync version {}, this device {PROTOCOL}. Update OpenBoard on {newer}.",
                self.name, self.protocol
            )
        })
    }
}

#[derive(Serialize, Deserialize, Debug)]
struct Want {
    since: i64,
}

fn nonce(counter: u64) -> [u8; 12] {
    let mut nonce = [0u8; 12];
    nonce[4..].copy_from_slice(&counter.to_le_bytes());
    nonce
}

fn io_error(message: impl Into<String>) -> std::io::Error {
    std::io::Error::other(message.into())
}

/// Reads exactly `buf.len()` bytes before `deadline`, however slowly they come.
fn read_by(stream: &mut TcpStream, buf: &mut [u8], deadline: Instant) -> std::io::Result<()> {
    let mut filled = 0;
    while filled < buf.len() {
        stream.set_read_timeout(Some(time_left(deadline)?))?;
        match stream.read(&mut buf[filled..]) {
            Ok(0) => return Err(std::io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => filled += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn write_by(stream: &mut TcpStream, mut buf: &[u8], deadline: Instant) -> std::io::Result<()> {
    while !buf.is_empty() {
        stream.set_write_timeout(Some(time_left(deadline)?))?;
        match stream.write(buf) {
            Ok(0) => return Err(std::io::ErrorKind::WriteZero.into()),
            Ok(n) => buf = &buf[n..],
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn time_left(deadline: Instant) -> std::io::Result<Duration> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() { Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "took too long")) } else { Ok(left) }
}

impl Channel {
    fn client(stream: TcpStream, key: &SyncKey) -> std::io::Result<Self> {
        Self::client_within(stream, key, HANDSHAKE)
    }

    fn client_within(mut stream: TcpStream, key: &SyncKey, handshake: Duration) -> std::io::Result<Self> {
        let deadline = Instant::now() + handshake;
        let mut mine = [0u8; 16];
        getrandom::fill(&mut mine).map_err(|e| io_error(e.to_string()))?;
        let mut hello = Vec::with_capacity(32);
        hello.extend_from_slice(MAGIC);
        hello.extend_from_slice(key.group().as_bytes());
        hello.extend_from_slice(&mine);
        write_by(&mut stream, &hello, deadline)?;
        let mut answer = [0u8; 24];
        read_by(&mut stream, &mut answer, deadline)?;
        if &answer[..8] != MAGIC {
            return Err(io_error("not OpenBoard"));
        }
        let theirs = &answer[8..];
        Ok(Self {
            send: key.session_key(b"openboard c2s", &mine, theirs),
            recv: key.session_key(b"openboard s2c", &mine, theirs),
            stream,
            sent: 0,
            received: 0,
            deadline,
            limit: HELLO_FRAME,
        })
    }

    fn server(stream: TcpStream, key: &SyncKey) -> std::io::Result<Self> {
        Self::server_within(stream, key, HANDSHAKE)
    }

    fn server_within(mut stream: TcpStream, key: &SyncKey, handshake: Duration) -> std::io::Result<Self> {
        let deadline = Instant::now() + handshake;
        let mut hello = [0u8; 32];
        read_by(&mut stream, &mut hello, deadline)?;
        if &hello[..8] != MAGIC || hello[8..16] != *key.group().as_bytes() {
            return Err(io_error("not in this sync group"));
        }
        let theirs = &hello[16..];
        let mut mine = [0u8; 16];
        getrandom::fill(&mut mine).map_err(|e| io_error(e.to_string()))?;
        let mut answer = Vec::with_capacity(24);
        answer.extend_from_slice(MAGIC);
        answer.extend_from_slice(&mine);
        write_by(&mut stream, &answer, deadline)?;
        Ok(Self {
            send: key.session_key(b"openboard s2c", theirs, &mine),
            recv: key.session_key(b"openboard c2s", theirs, &mine),
            stream,
            sent: 0,
            received: 0,
            deadline,
            limit: HELLO_FRAME,
        })
    }

    /// The other device's hello decrypted, so it has the key: allow full-size messages and give the
    /// exchange its own time.
    fn trusted(&mut self) {
        self.limit = MAX_FRAME;
        self.deadline = Instant::now() + SESSION;
    }

    fn write<T: Serialize>(&mut self, message: &T) -> std::io::Result<()> {
        let body = serde_json::to_vec(message).map_err(|e| io_error(e.to_string()))?;
        let sealed = self
            .send
            .encrypt(Nonce::from_slice(&nonce(self.sent)), body.as_slice())
            .map_err(|_| io_error("could not encrypt"))?;
        self.sent += 1;
        let mut frame = Vec::with_capacity(4 + sealed.len());
        frame.extend_from_slice(&(sealed.len() as u32).to_be_bytes());
        frame.extend_from_slice(&sealed);
        write_by(&mut self.stream, &frame, self.deadline)?;
        self.stream.flush()
    }

    fn read<T: DeserializeOwned>(&mut self) -> std::io::Result<T> {
        let mut length = [0u8; 4];
        read_by(&mut self.stream, &mut length, self.deadline)?;
        let length = u32::from_be_bytes(length) as usize;
        if length > self.limit {
            return Err(io_error("message too large"));
        }
        let mut sealed = vec![0u8; length];
        read_by(&mut self.stream, &mut sealed, self.deadline)?;
        let body = self
            .recv
            .decrypt(Nonce::from_slice(&nonce(self.received)), sealed.as_slice())
            .map_err(|_| io_error("the other device has a different sync key"))?;
        self.received += 1;
        serde_json::from_slice(&body).map_err(|e| io_error(e.to_string()))
    }

    /// Sends a batch in parts of about `CHUNK_BYTES`, so a big catch-up never needs one huge message.
    fn write_batch(&mut self, batch: Batch) -> std::io::Result<()> {
        let mut part = Vec::new();
        let mut size = 0;
        for cell in batch.cells {
            let cell_size = 64
                + cell.t.len()
                + cell.r.len()
                + cell.c.len()
                + cell.d.len()
                + match &cell.v {
                    Val::S(text) => text.len() * 2,
                    Val::B(bytes) => bytes.len() * 4,
                    _ => 24,
                };
            if size + cell_size > CHUNK_BYTES && !part.is_empty() {
                self.write(&Part { cells: std::mem::take(&mut part), upto: batch.upto, more: true })?;
                size = 0;
            }
            size += cell_size;
            part.push(cell);
        }
        self.write(&Part { cells: part, upto: batch.upto, more: false })
    }

    fn read_batch(&mut self) -> std::io::Result<Batch> {
        let mut cells = Vec::new();
        loop {
            let part: Part = self.read()?;
            cells.extend(part.cells);
            if !part.more {
                return Ok(Batch { cells, upto: part.upto });
            }
        }
    }
}

/// Why an exchange failed, with the other device's hello once it arrived.
type Failure = (Option<Hello>, String);

enum Outcome {
    Synced(Hello),
    AlreadyDone,
    Myself,
}

/// Syncs with the device at `address`: introduce, ask for what's new on both sides, swap, merge.
fn sync_as_client(
    engine: &Engine,
    key: &SyncKey,
    name: &str,
    address: SocketAddr,
    done: &HashSet<String>,
) -> Result<Outcome, Failure> {
    let failed = |e: std::io::Error| (None, e.to_string());
    let stream = TcpStream::connect_timeout(&address, Duration::from_millis(1500)).map_err(failed)?;
    let mut channel = Channel::client(stream, key).map_err(failed)?;
    let me = Hello::mine(engine, name).map_err(|e| (None, e.to_string()))?;
    channel.write(&me).map_err(failed)?;
    let them: Hello = channel.read().map_err(failed)?;
    channel.trusted();
    if them.device == me.device {
        return Ok(Outcome::Myself);
    }
    if let Some(error) = them.mismatch() {
        return Err((Some(them), error));
    }
    if done.contains(&them.device) {
        return Ok(Outcome::AlreadyDone);
    }
    let fail = |e: String| (Some(them.clone()), e);
    let want: Want = channel.read().map_err(|e| fail(e.to_string()))?;
    let since = engine.watermark(&them.device).map_err(|e| fail(e.to_string()))?;
    channel.write(&Want { since }).map_err(|e| fail(e.to_string()))?;
    let batch = engine.export_under(key, want.since, &them.device).map_err(|e| fail(e.to_string()))?;
    channel.write_batch(batch).map_err(|e| fail(e.to_string()))?;
    let theirs = channel.read_batch().map_err(|e| fail(e.to_string()))?;
    let taken = engine.take_in_under(Some(key), &them.device, theirs).map_err(|e| fail(e.to_string()))?;
    if let Some(problem) = taken.problem {
        return Err(fail(problem));
    }
    Ok(Outcome::Synced(them))
}

/// Answers a device that connected to this one. The store is opened only once the other device has
/// proven it has the key. The error carries the other device's hello once it has arrived, so
/// Settings can show what went wrong beside its name.
fn sync_as_server(
    open: impl FnOnce() -> Result<Engine, CoreError>,
    key: &SyncKey,
    me: &Hello,
    stream: TcpStream,
) -> Result<Option<(Hello, usize)>, Failure> {
    let failed = |e: std::io::Error| (None, e.to_string());
    let mut channel = Channel::server(stream, key).map_err(failed)?;
    let them: Hello = channel.read().map_err(failed)?;
    channel.trusted();
    channel.write(me).map_err(failed)?;
    if them.device == me.device {
        return Ok(None);
    }
    if let Some(error) = them.mismatch() {
        return Err((Some(them), error));
    }
    let fail = |e: String| (Some(them.clone()), e);
    let engine = open().map_err(|e| fail(e.to_string()))?;
    let since = engine.watermark(&them.device).map_err(|e| fail(e.to_string()))?;
    channel.write(&Want { since }).map_err(|e| fail(e.to_string()))?;
    let want: Want = channel.read().map_err(|e| fail(e.to_string()))?;
    let theirs = channel.read_batch().map_err(|e| fail(e.to_string()))?;
    let batch = engine.export_under(key, want.since, &them.device).map_err(|e| fail(e.to_string()))?;
    channel.write_batch(batch).map_err(|e| fail(e.to_string()))?;
    let taken = engine.take_in_under(Some(key), &them.device, theirs).map_err(|e| fail(e.to_string()))?;
    if let Some(problem) = taken.problem {
        return Err(fail(problem));
    }
    Ok(Some((them, taken.rows)))
}

// MARK: - Finding devices

/// The devices on this person's tailnet that are online now.
fn tailscale_peers() -> Option<Vec<(String, IpAddr)>> {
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
fn own_tailnet_peers(status: &serde_json::Value) -> Vec<(String, IpAddr)> {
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

fn is_tailscale(ip: IpAddr) -> bool {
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
struct LanPeer {
    group: String,
    addresses: Vec<SocketAddr>,
}

#[derive(Default)]
struct State {
    lan: HashMap<String, LanPeer>,
    peers: HashMap<String, SyncPeer>,
    group: Option<String>,
    /// The key and this device's id, kept here so answering a device needs no store until it has
    /// proven it has the key.
    key: Option<SyncKey>,
    device: Option<String>,
    /// Devices talking to this one now, by address.
    sessions: HashMap<IpAddr, usize>,
    other_devices: Vec<String>,
    /// Whether this device is on Bonjour now (only while sync is on).
    announcing: bool,
    listening: bool,
    tailscale_found: bool,
    wake: bool,
}

struct Shared {
    path: String,
    name: String,
    stop: AtomicBool,
    state: Mutex<State>,
    signal: Condvar,
}

impl Shared {
    fn record(&self, device: &str, name: &str, via: &str, error: Option<String>) {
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
    fn load(&self, engine: &Engine) {
        let key = engine.key().ok().flatten();
        let device = engine.device().ok();
        let other_devices = engine.other_devices().unwrap_or_default();
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.group = key.as_ref().map(SyncKey::group);
        state.key = key;
        state.device = device;
        state.other_devices = other_devices;
    }

    fn sync_soon(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.wake = true;
        self.signal.notify_all();
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

/// Keeps this device in step with the person's other devices while the app runs.
#[derive(uniffi::Object)]
pub struct SyncService {
    shared: Arc<Shared>,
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
                // Off the caller's (the app's main) thread: usually a quick check that the triggers
                // still fit the tables, but recording everything again after an update takes longer.
                if let Err(error) = engine.refresh() {
                    log(|| format!("couldn't refresh the sync triggers: {error}"));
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
        let other_keys_nearby = state.lan.values().filter(|peer| Some(&peer.group) != state.group.as_ref()).count();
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

fn via_for(address: IpAddr) -> &'static str {
    if is_tailscale(address) { "Tailscale" } else { "Wi-Fi" }
}

/// Answers other devices while sync is on.
fn listen(shared: &Arc<Shared>) {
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
                        Ok(Some((them, rows))) => {
                            shared.record(&them.device, &them.name, via_for(address.ip()), None);
                            if rows > 0 {
                                // Pass what came in on to the other devices.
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
struct Session {
    shared: Arc<Shared>,
    address: IpAddr,
}

impl Session {
    fn begin(shared: &Arc<Shared>, address: IpAddr) -> Option<Self> {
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

fn set_listening(shared: &Shared, listening: bool) {
    if let Ok(mut state) = shared.state.lock() {
        state.listening = listening;
    }
}

/// A random name for this launch's announcement, so nothing in it follows the device around.
fn random_name() -> String {
    let mut bytes = [0u8; 6];
    let _ = getrandom::fill(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Announces this device on the local network and keeps a list of the others there, only while
/// sync is on: with no key there is no Bonjour at all (and so no local-network prompt). The
/// announcement carries only the group (a hash of the key, needed to pick out the right devices)
/// under a random name: the device's name and id travel only inside the encrypted hello.
fn discover(shared: &Arc<Shared>) {
    let instance = random_name();
    while !shared.stopped() {
        match shared.state.lock().ok().and_then(|s| s.group.clone()) {
            Some(group) => announce(shared, &instance, &group),
            None => std::thread::sleep(Duration::from_secs(1)),
        }
    }
}

/// Runs Bonjour for `group` until sync stops or the key changes.
fn announce(shared: &Arc<Shared>, instance: &str, group: &str) {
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
        &[("g", group)][..],
    )
    .map(mdns_sd::ServiceInfo::enable_addr_auto);
    let mine = mine.ok().and_then(|info| {
        let fullname = info.get_fullname().to_string();
        daemon.register(info).ok().map(|_| fullname)
    });
    if let Ok(events) = daemon.browse(SERVICE_TYPE) {
        set_announcing(shared, true);
        while !shared.stopped() && shared.state.lock().ok().and_then(|s| s.group.clone()).as_deref() == Some(group) {
            match events.recv_timeout(Duration::from_secs(1)) {
                Ok(mdns_sd::ServiceEvent::ServiceResolved(info)) => {
                    let fullname = info.get_fullname().to_string();
                    if mine.as_ref() == Some(&fullname) {
                        continue;
                    }
                    let port = info.get_port();
                    let peer = LanPeer {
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

fn set_announcing(shared: &Shared, announcing: bool) {
    if let Ok(mut state) = shared.state.lock() {
        state.announcing = announcing;
    }
}

/// Syncs every so often, soon after a local change, and when asked.
fn run_rounds(shared: &Arc<Shared>, engine: Engine) {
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
        run_round(shared, &engine, &key, &tailnet.1);
        last_round = Some(Instant::now());
        changed_at = None;
        seen_version = engine.data_version();
        seen_seq = engine.local_seq();
    }
}

fn run_round(shared: &Shared, engine: &Engine, key: &SyncKey, tailnet: &[(String, IpAddr)]) {
    let group = key.group();
    // Where to call, how it was found, and for a typed address, the address as typed.
    let mut candidates: Vec<(SocketAddr, &str, Option<String>)> = Vec::new();
    if let Ok(state) = shared.state.lock() {
        for peer in state.lan.values().filter(|p| p.group == group) {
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
            Ok(Outcome::Synced(them)) => format!("synced with {} at {address} ({via})", them.name),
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
            Ok(Outcome::Synced(them)) => {
                shared.record(&them.device, &them.name, via, None);
                done.insert(them.device);
            }
            Ok(Outcome::AlreadyDone | Outcome::Myself) => {}
            Err((Some(them), error)) => shared.record(&them.device, &them.name, via, Some(error)),
            // Nothing that speaks OpenBoard there, or not in this group.
            Err((None, _)) => {}
        }
    }
}

// MARK: - Command

/// The `openboard sync` commands, as `openboard sync` and `openboard help` list them.
pub(crate) const HELP: &str = "\
Sync with your other devices (the same as Settings › Sync in the app):

openboard sync new-key              turn sync on with a new key (while on: change the key)
openboard sync join                 turn sync on with another device's key, read from stdin
openboard sync off                  stop syncing (the data stays)
openboard sync reset                rebuild this device's sync record from its data
openboard sync devices <host>…      addresses to try besides Wi-Fi and Tailscale
openboard sync status [--show-key]  on or off, this device's id, the addresses
openboard sync serve                stay running and sync (for an always-on machine)";

/// Reads a sync key from the first line of `input`.
fn read_key(input: &mut dyn std::io::BufRead) -> Result<SyncKey, CoreError> {
    let mut line = String::new();
    input.read_line(&mut line).map_err(|e| CoreError::invalid(e.to_string()))?;
    SyncKey::parse(line.trim())
}

/// What `openboard sync status` prints. The key only with `--show-key`, so a status check pasted
/// into a chat or a bug report doesn't give it away.
fn status_json(engine: &Engine, show_key: bool) -> Result<serde_json::Value, CoreError> {
    let key = engine.key()?;
    let mut json = serde_json::json!({
        "on": key.is_some(),
        "device": engine.device()?,
        "other_devices": engine.other_devices()?,
    });
    if show_key {
        json["key"] = serde_json::json!(key.map(|k| k.display()));
    }
    Ok(json)
}

/// `openboard sync …`, for a Mac without the app open, a Windows PC (whose app has no Sync tab yet),
/// or an always-on Linux box.
pub(crate) fn run_command(store_path: &str, args: &[String]) -> i32 {
    let fail = |message: String| {
        eprintln!("openboard: {message}");
        1
    };
    let engine = match Engine::open(store_path) {
        Ok(engine) => engine,
        Err(error) => return fail(error.to_string()),
    };
    let name = std::env::var("OPENBOARD_DEVICE_NAME")
        .ok()
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok().map(|s| s.trim().to_string()))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "OpenBoard server".to_string());
    let result = match args.first().map(String::as_str) {
        // Also how to change the key: the other devices then join with the new one.
        Some("new-key") => SyncKey::generate().and_then(|key| {
            engine.turn_on(&key)?;
            println!("{}", key.display());
            Ok(())
        }),
        // The key comes in on stdin, so it stays out of the shell's history and the process list.
        Some("join") if args.len() > 1 => {
            Err(CoreError::invalid("Paste the key when asked, or pipe it in: openboard sync join < key.txt"))
        }
        Some("join") => {
            if std::io::IsTerminal::is_terminal(&std::io::stdin()) {
                eprint!("Sync key (from Settings › Sync on your other Mac): ");
            }
            read_key(&mut std::io::stdin().lock()).and_then(|key| {
                engine.turn_on(&key)?;
                println!("sync is on");
                Ok(())
            })
        }
        Some("off") => engine.turn_off().map(|_| println!("sync is off")),
        Some("reset") => engine.reset().map(|_| println!("sync record rebuilt from this device's data")),
        Some("devices") => {
            let joined = args[1..].join("\n");
            engine.set_meta("other_devices", (!joined.is_empty()).then_some(joined.as_str())).map(|_| ())
        }
        Some("status") => status_json(&engine, args.iter().any(|a| a == "--show-key")).map(|json| println!("{json}")),
        Some("serve") => {
            if engine.key().ok().flatten().is_none() {
                return fail("Sync is off. Run `openboard sync join` and paste the key from Settings › Sync.".into());
            }
            drop(engine);
            match SyncService::start(store_path.to_string(), name) {
                Ok(_service) => loop {
                    std::thread::sleep(Duration::from_secs(3600));
                },
                Err(error) => Err(error),
            }
        }
        _ => {
            println!("{HELP}");
            Ok(())
        }
    };
    match result {
        Ok(()) => 0,
        Err(error) => fail(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Priority;
    use crate::store::ProjectStore;

    fn temp_store() -> Device {
        let dir = std::env::temp_dir().join(format!("openboard-sync-{}", uuid::Uuid::new_v4()));
        let path = dir.join("OpenBoard.sqlite").to_string_lossy().into_owned();
        let store = ProjectStore::open(path.clone()).unwrap();
        (path, store)
    }

    type Device = (String, Arc<ProjectStore>);

    fn pair() -> (Device, Device, SyncKey) {
        let key = SyncKey::generate().unwrap();
        let a = temp_store();
        let b = temp_store();
        Engine::open(&a.0).unwrap().turn_on(&key).unwrap();
        Engine::open(&b.0).unwrap().turn_on(&key).unwrap();
        (a, b, key)
    }

    /// The same exchange the network does, without the network.
    fn exchange(a: &str, b: &str) {
        let a = Engine::open(a).unwrap();
        let b = Engine::open(b).unwrap();
        let (da, db_) = (a.device().unwrap(), b.device().unwrap());
        let to_b = a.export(b.watermark(&da).unwrap(), &db_).unwrap();
        let to_a = b.export(a.watermark(&db_).unwrap(), &da).unwrap();
        b.take_in(&da, to_b).unwrap();
        a.take_in(&db_, to_a).unwrap();
    }

    fn dump(path: &str) -> String {
        let conn = Connection::open(path).unwrap();
        let mut out = String::new();
        for (table, keys) in TABLES {
            let order = keys.join(", ");
            let mut statement = conn.prepare(&format!("SELECT * FROM {table} ORDER BY {order}")).unwrap();
            let count = statement.column_count();
            let rows = statement
                .query_map([], |row| (0..count).map(|i| row.get::<_, Value>(i)).collect::<Result<Vec<_>, _>>())
                .unwrap();
            for row in rows {
                out.push_str(&format!("{table} {:?}\n", row.unwrap()));
            }
        }
        out
    }

    #[test]
    fn keys_round_trip_and_forgive_typos() {
        let key = SyncKey::generate().unwrap();
        let shown = key.display();
        assert_eq!(shown.len(), 39, "{shown}");
        assert_eq!(SyncKey::parse(&shown).unwrap(), key);
        assert_eq!(SyncKey::parse(&shown.to_lowercase().replace('-', " ")).unwrap(), key);
        assert!(SyncKey::parse("ABCD").is_err());
    }

    #[test]
    fn a_new_device_gets_everything() {
        let ((pa, a), (pb, b), _) = pair();
        let project = a.create_project("Website".into()).unwrap();
        let lanes = a.lanes(project.id.clone()).unwrap();
        let label = a.create_label(project.id.clone(), "Bug".into(), "red".into()).unwrap();
        let task = a.create_task(lanes[0].id.clone(), "Fix header".into(), false).unwrap();
        a.set_task_labels(task.id.clone(), vec![label.id.clone()]).unwrap();
        exchange(&pa, &pb);
        assert_eq!(dump(&pa), dump(&pb));
        let tasks = b.tasks(project.id.clone()).unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].label_ids, vec![label.id]);
    }

    #[test]
    fn data_from_before_sync_comes_along() {
        let (pa, a) = temp_store();
        let project = a.create_project("Old".into()).unwrap();
        let (pb, b) = temp_store();
        let key = SyncKey::generate().unwrap();
        Engine::open(&pa).unwrap().turn_on(&key).unwrap();
        Engine::open(&pb).unwrap().turn_on(&key).unwrap();
        exchange(&pa, &pb);
        assert_eq!(b.projects(false).unwrap()[0].id, project.id);
        assert_eq!(dump(&pa), dump(&pb));
    }

    #[test]
    fn edits_to_different_fields_both_survive() {
        let ((pa, a), (pb, b), _) = pair();
        let project = a.create_project("Website".into()).unwrap();
        let lane = a.lanes(project.id.clone()).unwrap()[0].id.clone();
        let task = a.create_task(lane, "Fix header".into(), false).unwrap();
        exchange(&pa, &pb);

        let mut on_a = a.tasks(project.id.clone()).unwrap()[0].clone();
        on_a.title = "Fix the header".into();
        a.update_task(on_a).unwrap();
        let mut on_b = b.tasks(project.id.clone()).unwrap()[0].clone();
        on_b.priority = Priority::High;
        b.update_task(on_b).unwrap();
        exchange(&pa, &pb);

        for store in [&a, &b] {
            let t = store.tasks(project.id.clone()).unwrap().into_iter().find(|t| t.id == task.id).unwrap();
            assert_eq!(t.title, "Fix the header");
            assert_eq!(t.priority, Priority::High);
        }
        assert_eq!(dump(&pa), dump(&pb));
    }

    #[test]
    fn the_newer_edit_of_one_field_wins() {
        let ((pa, a), (pb, b), _) = pair();
        let project = a.create_project("Website".into()).unwrap();
        let lane = a.lanes(project.id.clone()).unwrap()[0].id.clone();
        a.create_task(lane, "Original".into(), false).unwrap();
        exchange(&pa, &pb);
        let mut first = a.tasks(project.id.clone()).unwrap()[0].clone();
        first.title = "From A".into();
        a.update_task(first).unwrap();
        std::thread::sleep(Duration::from_millis(5));
        let mut second = b.tasks(project.id.clone()).unwrap()[0].clone();
        second.title = "From B".into();
        b.update_task(second).unwrap();
        exchange(&pa, &pb);
        assert_eq!(a.tasks(project.id.clone()).unwrap()[0].title, "From B");
        assert_eq!(dump(&pa), dump(&pb));
    }

    #[test]
    fn a_deletion_beats_an_edit_made_meanwhile() {
        let ((pa, a), (pb, b), _) = pair();
        let project = a.create_project("Website".into()).unwrap();
        let lane = a.lanes(project.id.clone()).unwrap()[0].id.clone();
        let task = a.create_task(lane, "Doomed".into(), false).unwrap();
        exchange(&pa, &pb);
        a.delete_task(task.id.clone()).unwrap();
        let mut edited = b.tasks(project.id.clone()).unwrap()[0].clone();
        edited.title = "Still here?".into();
        b.update_task(edited).unwrap();
        exchange(&pa, &pb);
        assert!(a.tasks(project.id.clone()).unwrap().is_empty());
        assert!(b.tasks(project.id.clone()).unwrap().is_empty());
        assert_eq!(dump(&pa), dump(&pb));
    }

    #[test]
    fn a_task_added_to_a_project_deleted_elsewhere_goes_too() {
        let ((pa, a), (pb, b), _) = pair();
        let project = a.create_project("Website".into()).unwrap();
        exchange(&pa, &pb);
        a.delete_project(project.id.clone()).unwrap();
        let lane = b.lanes(project.id.clone()).unwrap()[0].id.clone();
        b.create_task(lane, "Orphan".into(), false).unwrap();
        exchange(&pa, &pb);
        exchange(&pa, &pb);
        assert!(a.projects(true).unwrap().is_empty());
        assert!(b.projects(true).unwrap().is_empty());
        assert_eq!(dump(&pa), dump(&pb));
    }

    #[test]
    fn labels_taken_off_and_put_back_stay_on() {
        let ((pa, a), (pb, b), _) = pair();
        let project = a.create_project("Website".into()).unwrap();
        let lane = a.lanes(project.id.clone()).unwrap()[0].id.clone();
        let label = a.create_label(project.id.clone(), "Bug".into(), "red".into()).unwrap();
        let task = a.create_task(lane, "Fix".into(), false).unwrap();
        a.set_task_labels(task.id.clone(), vec![label.id.clone()]).unwrap();
        exchange(&pa, &pb);
        a.set_task_labels(task.id.clone(), vec![]).unwrap();
        exchange(&pa, &pb);
        assert!(b.tasks(project.id.clone()).unwrap()[0].label_ids.is_empty());
        a.set_task_labels(task.id.clone(), vec![label.id.clone()]).unwrap();
        exchange(&pa, &pb);
        assert_eq!(b.tasks(project.id.clone()).unwrap()[0].label_ids, vec![label.id]);
        assert_eq!(dump(&pa), dump(&pb));
    }

    #[test]
    fn tasks_made_apart_get_different_numbers() {
        let ((pa, a), (pb, b), _) = pair();
        let project = a.create_project("Website".into()).unwrap();
        exchange(&pa, &pb);
        let lane = a.lanes(project.id.clone()).unwrap()[0].id.clone();
        a.create_task(lane.clone(), "On A".into(), false).unwrap();
        b.create_task(lane.clone(), "On B".into(), false).unwrap();
        exchange(&pa, &pb);
        exchange(&pa, &pb);
        let mut numbers: Vec<i64> = a.tasks(project.id.clone()).unwrap().iter().map(|t| t.number).collect();
        numbers.sort();
        assert_eq!(numbers, vec![1, 2]);
        assert_eq!(dump(&pa), dump(&pb));
        let next = b.create_task(lane, "Next".into(), false).unwrap();
        assert_eq!(next.number, 3);
    }

    #[test]
    fn projects_made_apart_get_different_keys() {
        let ((pa, a), (pb, b), _) = pair();
        a.create_project("Website".into()).unwrap();
        b.create_project("Website".into()).unwrap();
        exchange(&pa, &pb);
        exchange(&pa, &pb);
        let mut keys: Vec<String> = a.projects(false).unwrap().into_iter().map(|p| p.key).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), 2);
        assert_eq!(dump(&pa), dump(&pb));
    }

    #[test]
    fn three_devices_meet_through_the_middle_one() {
        let key = SyncKey::generate().unwrap();
        let (pa, a) = temp_store();
        let (pb, _) = temp_store();
        let (pc, c) = temp_store();
        for path in [&pa, &pb, &pc] {
            Engine::open(path).unwrap().turn_on(&key).unwrap();
        }
        let project = a.create_project("Relay".into()).unwrap();
        exchange(&pa, &pb);
        exchange(&pb, &pc);
        assert_eq!(c.projects(false).unwrap()[0].id, project.id);
        assert_eq!(dump(&pa), dump(&pc));
    }

    #[test]
    fn devices_sync_over_tcp_and_a_wrong_key_gets_nothing() {
        let ((pa, a), (pb, b), key) = pair();
        let project = a.create_project("Over the wire".into()).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server_path = pa.clone();
        let server_key = key.clone();
        let server = std::thread::spawn(move || {
            let engine = Engine::open(&server_path).unwrap();
            for _ in 0..2 {
                let (stream, _) = listener.accept().unwrap();
                let me = Hello::mine(&engine, "A").unwrap();
                let _ = sync_as_server(|| Engine::open(&server_path), &server_key, &me, stream);
            }
        });
        let wrong = SyncKey::generate().unwrap();
        let engine = Engine::open(&pb).unwrap();
        assert!(sync_as_client(&engine, &wrong, "B", address, &HashSet::new()).is_err());
        let outcome = sync_as_client(&engine, &key, "B", address, &HashSet::new());
        assert!(matches!(outcome, Ok(Outcome::Synced(_))));
        server.join().unwrap();
        assert_eq!(b.projects(false).unwrap()[0].id, project.id);
        assert_eq!(dump(&pa), dump(&pb));
    }

    #[test]
    fn a_field_from_a_newer_app_waits_until_this_one_has_it() {
        let ((pa, a), (pb, b), _) = pair();
        let project = a.create_project("Website".into()).unwrap();
        exchange(&pa, &pb);
        // A's app is newer: its project table has a column B's doesn't have yet.
        let newer = Engine::open(&pa).unwrap();
        newer.conn.execute_batch("ALTER TABLE project ADD COLUMN motto TEXT").unwrap();
        newer.refresh().unwrap();
        newer.conn.execute("UPDATE project SET motto = 'Ship it' WHERE id = ?1", [&project.id]).unwrap();
        a.rename_project(project.id.clone(), "Site".into()).unwrap();
        exchange(&pa, &pb);
        assert_eq!(b.projects(false).unwrap()[0].name, "Site", "known fields still arrive");
        // B updates; the field it skipped comes over at the next sync.
        let updated = Engine::open(&pb).unwrap();
        updated.conn.execute_batch("ALTER TABLE project ADD COLUMN motto TEXT").unwrap();
        updated.refresh().unwrap();
        exchange(&pa, &pb);
        let motto: Option<String> =
            updated.conn.query_row("SELECT motto FROM project WHERE id = ?1", [&project.id], |r| r.get(0)).unwrap();
        assert_eq!(motto.as_deref(), Some("Ship it"));
        assert_eq!(dump(&pa), dump(&pb));
    }

    #[test]
    fn devices_on_different_sync_versions_say_so_and_swap_nothing() {
        let ((pa, a), (pb, b), key) = pair();
        a.create_project("Not yet".into()).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut channel = Channel::server(stream, &key).unwrap();
            let _: Hello = channel.read().unwrap();
            let engine = Engine::open(&pa).unwrap();
            let future = Hello { protocol: PROTOCOL + 1, ..Hello::mine(&engine, "Future Mac").unwrap() };
            channel.write(&future).unwrap();
        });
        let engine = Engine::open(&pb).unwrap();
        let outcome = sync_as_client(&engine, &engine.key().unwrap().unwrap(), "B", address, &HashSet::new());
        server.join().unwrap();
        let Err((Some(them), error)) = outcome else { panic!("expected a version error") };
        assert_eq!(them.name, "Future Mac");
        assert!(error.contains("Update OpenBoard on this device"), "{error}");
        assert!(b.projects(false).unwrap().is_empty());
    }

    #[test]
    fn a_hello_from_before_versions_reads_as_version_one() {
        let hello: Hello = serde_json::from_str(r#"{"device":"d","name":"Old Mac"}"#).unwrap();
        assert_eq!(hello.protocol, 1);
        assert!(hello.mismatch().unwrap().contains("Update OpenBoard on Old Mac"));
    }

    fn foreign_keys_hold(path: &str) {
        let conn = Connection::open(path).unwrap();
        let broken: Vec<String> = conn
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .query_map([], |row| row.get::<_, String>(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert!(broken.is_empty(), "rows with a missing parent: {broken:?}");
    }

    fn task_on(store: &ProjectStore, project: &str, id: &str) -> Option<crate::model::TaskItem> {
        store.tasks(project.to_string()).unwrap().into_iter().find(|t| t.id == id)
    }

    #[test]
    fn a_task_pointed_at_a_module_or_cycle_deleted_elsewhere_stays() {
        let ((pa, a), (pb, b), _) = pair();
        let project = a.create_project("Website".into()).unwrap();
        let lane = a.lanes(project.id.clone()).unwrap()[1].id.clone();
        let task = a.create_task(lane, "Keep me".into(), false).unwrap();
        let module = a.create_module(project.id.clone(), "Launch".into(), String::new()).unwrap();
        let cycle =
            a.create_cycle(project.id.clone(), "Week 1".into(), "2026-01-01".into(), "2026-01-07".into()).unwrap();
        exchange(&pa, &pb);
        a.delete_module(module.id.clone()).unwrap();
        a.delete_cycle(cycle.id.clone()).unwrap();
        let mut edited = task_on(&b, &project.id, &task.id).unwrap();
        edited.module_id = Some(module.id.clone());
        edited.cycle_id = Some(cycle.id.clone());
        b.update_task(edited).unwrap();
        exchange(&pa, &pb);
        exchange(&pa, &pb);
        for store in [&a, &b] {
            let kept = task_on(store, &project.id, &task.id).expect("the task survives");
            assert_eq!((kept.module_id, kept.cycle_id), (None, None));
        }
        foreign_keys_hold(&pa);
        assert_eq!(dump(&pa), dump(&pb));
    }

    #[test]
    fn a_task_moved_into_a_lane_deleted_elsewhere_goes_to_the_backlog() {
        let ((pa, a), (pb, b), _) = pair();
        let project = a.create_project("Website".into()).unwrap();
        let lanes = a.lanes(project.id.clone()).unwrap();
        let (backlog, todo, doing) = (lanes[0].id.clone(), lanes[1].id.clone(), lanes[2].id.clone());
        let task = a.create_task(todo.clone(), "Keep me".into(), false).unwrap();
        exchange(&pa, &pb);
        a.delete_lane(doing.clone(), todo.clone()).unwrap();
        b.move_task(task.id.clone(), doing.clone(), 0).unwrap();
        exchange(&pa, &pb);
        exchange(&pa, &pb);
        for store in [&a, &b] {
            let kept = task_on(store, &project.id, &task.id).expect("the task survives");
            assert_eq!(kept.lane_id, backlog);
            assert_eq!(kept.status, crate::model::TaskStatus::Backlog);
        }
        foreign_keys_hold(&pa);
        assert_eq!(dump(&pa), dump(&pb));
    }

    #[test]
    fn deleting_a_lane_keeps_the_labels_pins_and_history_of_its_tasks() {
        let ((pa, a), (pb, b), _) = pair();
        let project = a.create_project("Website".into()).unwrap();
        let lanes = a.lanes(project.id.clone()).unwrap();
        let (todo, doing) = (lanes[1].id.clone(), lanes[2].id.clone());
        let label = a.create_label(project.id.clone(), "Bug".into(), "red".into()).unwrap();
        let task = a.create_task(doing.clone(), "Labelled".into(), false).unwrap();
        a.set_task_labels(task.id.clone(), vec![label.id.clone()]).unwrap();
        a.pin_item(crate::model::PinKind::Task, task.id.clone()).unwrap();
        exchange(&pa, &pb);
        b.move_task(task.id.clone(), todo.clone(), 0).unwrap();
        b.move_task(task.id.clone(), doing.clone(), 0).unwrap();
        let history = b.task_history(task.id.clone()).unwrap().len();
        exchange(&pa, &pb);
        a.delete_lane(doing.clone(), todo.clone()).unwrap();
        exchange(&pa, &pb);
        Engine::open(&pb).unwrap().refresh().unwrap();
        exchange(&pa, &pb);
        for store in [&a, &b] {
            let kept = task_on(store, &project.id, &task.id).unwrap();
            assert_eq!(kept.lane_id, todo);
            assert_eq!(kept.label_ids, vec![label.id.clone()]);
            assert_eq!(store.pins(project.id.clone()).unwrap().len(), 1);
        }
        assert_eq!(b.task_history(task.id.clone()).unwrap().len(), history);
        foreign_keys_hold(&pb);
        assert_eq!(dump(&pa), dump(&pb));
    }

    fn insert_pin(store: &str, id: &str, project: &str, task: &str) {
        let conn = Connection::open(store).unwrap();
        conn.execute(
            "INSERT INTO pin (id, project_id, task_id, sort_order) VALUES (?1, ?2, ?3, 0)",
            params![id, project, task],
        )
        .unwrap();
    }

    #[test]
    fn unpinning_and_pinning_again_stays_pinned() {
        let ((pa, a), (pb, b), _) = pair();
        let project = a.create_project("Website".into()).unwrap();
        let lane = a.lanes(project.id.clone()).unwrap()[1].id.clone();
        let task = a.create_task(lane, "Pinned".into(), false).unwrap();
        insert_pin(&pa, "zzzz", &project.id, &task.id);
        exchange(&pa, &pb);
        a.unpin_item(crate::model::PinKind::Task, task.id.clone()).unwrap();
        // The new pin's id sorts before the old one's.
        insert_pin(&pa, "aaaa", &project.id, &task.id);
        exchange(&pa, &pb);
        exchange(&pa, &pb);
        for store in [&a, &b] {
            let pins = store.pins(project.id.clone()).unwrap();
            assert_eq!(pins.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), vec!["aaaa"]);
        }
        assert_eq!(dump(&pa), dump(&pb));
    }

    fn cell(t: &str, r: &str, c: &str, v: Val, h: i64, d: &str) -> Cell {
        Cell { t: t.into(), r: r.into(), c: c.into(), v, h, d: d.into() }
    }

    #[test]
    fn a_row_that_cant_be_written_is_neither_kept_nor_deleted() {
        let ((pa, a), _, _) = pair();
        let engine = Engine::open(&pa).unwrap();
        let h = now_us();
        // A project with only its id: its other fields are NOT NULL, so it can't be written.
        let partial = vec![
            cell("project", "p1", "id", Val::S("p1".into()), h, "peer"),
            cell("project", "p1", DELETED, Val::I(0), h, "peer"),
        ];
        engine.take_in("peer", Batch { cells: partial, upto: 5 }).unwrap();
        assert_eq!(engine.watermark("peer").unwrap(), 0, "the peer sends it again");
        engine.refresh().unwrap();
        let recorded: i64 =
            engine.conn.query_row("SELECT count(*) FROM sync_cell WHERE row_id = 'p1'", [], |row| row.get(0)).unwrap();
        assert_eq!(recorded, 0, "no fields kept and no deletion made up");
        assert!(a.projects(true).unwrap().is_empty());
    }

    #[test]
    fn status_follows_the_lane_after_moves_made_apart() {
        let ((pa, a), (pb, b), _) = pair();
        let project = a.create_project("Website".into()).unwrap();
        let todo = a.lanes(project.id.clone()).unwrap()[1].id.clone();
        let review = a.create_lane(project.id.clone(), "Review".into(), crate::model::TaskStatus::Todo).unwrap();
        let task = a.create_task(todo.clone(), "Moved twice".into(), false).unwrap();
        exchange(&pa, &pb);
        b.set_task_status(task.id.clone(), crate::model::TaskStatus::Done).unwrap();
        std::thread::sleep(Duration::from_millis(5));
        a.move_task(task.id.clone(), review.id.clone(), 0).unwrap();
        exchange(&pa, &pb);
        exchange(&pa, &pb);
        for store in [&a, &b] {
            let t = task_on(store, &project.id, &task.id).unwrap();
            assert_eq!(t.lane_id, review.id);
            assert_eq!((t.status, t.completed_at), (crate::model::TaskStatus::Todo, None));
        }
        assert_eq!(dump(&pa), dump(&pb));
    }

    #[test]
    fn a_field_with_a_clock_far_ahead_is_turned_away() {
        let ((pa, a), _, _) = pair();
        let project = a.create_project("Website".into()).unwrap();
        let engine = Engine::open(&pa).unwrap();
        for h in [i64::MAX, now_us() + 3_600_000_000, -1] {
            let poisoned = vec![cell("project", &project.id, "name", Val::S("Poisoned".into()), h, "peer")];
            let taken = engine.take_in("peer", Batch { cells: poisoned, upto: 9 }).unwrap();
            assert!(taken.problem.is_some());
        }
        assert_eq!(engine.watermark("peer").unwrap(), 0, "the peer sends them again later");
        a.rename_project(project.id.clone(), "Still works".into()).unwrap();
        let batch = engine.export(0, "peer").unwrap();
        assert!(batch.cells.iter().all(|c| c.h < now_us() + MAX_AHEAD_US));
        assert_eq!(a.projects(false).unwrap()[0].name, "Still works");
    }

    #[test]
    fn broken_clocks_already_recorded_are_dropped_and_recorded_again() {
        let conn = Connection::open_in_memory().unwrap();
        add_sync_tables(&conn).unwrap();
        conn.execute_batch(&format!(
            "INSERT INTO sync_cell VALUES ('project', 'a', 'name', 'Fine', 5, 'd', 1);
             INSERT INTO sync_cell VALUES ('project', 'b', 'name', 'Float', 9.3e18, 'd', 2);
             INSERT INTO sync_cell VALUES ('project', 'c', 'name', 'Ahead', {}, 'd', 3);",
            now_us() + 3_600_000_000
        ))
        .unwrap();
        check_sync_clocks(&conn).unwrap();
        let rows: Vec<String> = conn
            .prepare("SELECT row_id FROM sync_cell")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(rows, vec!["a"]);
        assert!(conn.execute("INSERT INTO sync_cell VALUES ('project', 'd', 'name', 'x', 1.5, 'd', 4)", []).is_err());
    }

    #[test]
    fn reset_records_the_data_again() {
        let ((pa, a), (pb, b), _) = pair();
        let project = a.create_project("Website".into()).unwrap();
        exchange(&pa, &pb);
        Engine::open(&pb).unwrap().reset().unwrap();
        assert_eq!(Engine::open(&pb).unwrap().watermark(&Engine::open(&pa).unwrap().device().unwrap()).unwrap(), 0);
        a.rename_project(project.id.clone(), "After reset".into()).unwrap();
        exchange(&pa, &pb);
        assert_eq!(b.projects(false).unwrap()[0].name, "After reset");
        assert_eq!(dump(&pa), dump(&pb));
    }

    #[test]
    fn a_watermark_never_moves_back() {
        let ((pa, _), _, _) = pair();
        let engine = Engine::open(&pa).unwrap();
        engine.take_in("peer", Batch { cells: Vec::new(), upto: 10 }).unwrap();
        engine.take_in("peer", Batch { cells: Vec::new(), upto: 4 }).unwrap();
        assert_eq!(engine.watermark("peer").unwrap(), 10);
    }

    #[test]
    fn values_that_dont_fit_their_column_are_turned_away() {
        let ((pa, a), _, _) = pair();
        let project = a.create_project("Website".into()).unwrap();
        let lane = a.lanes(project.id.clone()).unwrap()[1].id.clone();
        a.create_task(lane, "Task".into(), false).unwrap();
        let engine = Engine::open(&pa).unwrap();
        let h = now_us();
        let bad = vec![
            // A blob where the name is text: the projects could no longer be read.
            cell("project", &project.id, "name", Val::B(vec![1, 2, 3]), h, "peer"),
            // A key that isn't the row's own would move the row to another id.
            cell("project", &project.id, "id", Val::S("someone-else".into()), h, "peer"),
            // Text where a number goes, and nothing where something must be.
            cell("project", &project.id, "sort_order", Val::S("first".into()), h, "peer"),
            cell("project", &project.id, "key", Val::N, h, "peer"),
            cell("project", &project.id, DELETED, Val::I(7), h, "peer"),
        ];
        let taken = engine.take_in("peer", Batch { cells: bad, upto: 3 }).unwrap();
        assert!(taken.problem.is_some());
        let projects = a.projects(false).unwrap();
        assert_eq!((projects[0].id.as_str(), projects[0].name.as_str()), (project.id.as_str(), "Website"));
        assert_eq!(a.tasks(project.id.clone()).unwrap().len(), 1);
        assert_eq!(engine.watermark("peer").unwrap(), 3, "they can never be written, so they aren't asked for again");
    }

    #[test]
    fn the_sample_data_syncs_whole() {
        let ((pa, a), (pb, _), _) = pair();
        a.import_json(include_str!("../../samples/sample-data.json").into(), crate::transfer::ImportMode::Replace)
            .unwrap();
        exchange(&pa, &pb);
        assert_eq!(dump(&pa), dump(&pb));
        assert!(Engine::open(&pb).unwrap().watermark(&Engine::open(&pa).unwrap().device().unwrap()).unwrap() > 0);
    }

    /// A server reading the first hello from a raw connection that sends `bytes`, slowly if asked.
    fn first_hello_after(bytes: Vec<u8>, pause: Duration) -> (std::io::Result<Hello>, Duration) {
        let key = SyncKey::generate().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let group = key.group();
        let client = std::thread::spawn(move || {
            let mut stream = TcpStream::connect(address).unwrap();
            let mut preamble = MAGIC.to_vec();
            preamble.extend_from_slice(group.as_bytes());
            preamble.extend_from_slice(&[7u8; 16]);
            stream.write_all(&preamble).unwrap();
            let mut answer = [0u8; 24];
            let _ = stream.read_exact(&mut answer);
            for byte in bytes {
                if stream.write_all(&[byte]).is_err() {
                    break;
                }
                std::thread::sleep(pause);
            }
        });
        let (stream, _) = listener.accept().unwrap();
        let started = Instant::now();
        let result =
            Channel::server_within(stream, &key, Duration::from_millis(600)).and_then(|mut c| c.read::<Hello>());
        let took = started.elapsed();
        drop(client);
        (result, took)
    }

    #[test]
    fn a_stranger_cant_send_much_or_hold_on() {
        // An oversized first message is refused from its length, before any of it is read.
        let (result, took) = first_hello_after((1u32 << 20).to_be_bytes().to_vec(), Duration::ZERO);
        assert!(result.unwrap_err().to_string().contains("too large"));
        assert!(took < Duration::from_millis(500));
        // A message cut short.
        let mut truncated = 100u32.to_be_bytes().to_vec();
        truncated.extend_from_slice(&[0u8; 10]);
        let (result, _) = first_hello_after(truncated, Duration::ZERO);
        assert!(result.is_err());
        // A byte now and then doesn't keep the connection: the handshake has one deadline.
        let (result, took) =
            first_hello_after(vec![0, 0, 0, 50, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10], Duration::from_millis(100));
        assert!(result.is_err());
        assert!(took < Duration::from_millis(1000), "{took:?}");
    }

    #[test]
    fn a_big_batch_goes_in_parts() {
        let ((pa, a), (pb, b), key) = pair();
        let project = a.create_project("Big".into()).unwrap();
        let lane = a.lanes(project.id.clone()).unwrap()[1].id.clone();
        let notes = "x".repeat(300_000);
        for i in 0..40 {
            let mut task = a.create_task(lane.clone(), format!("Task {i}"), false).unwrap();
            task.notes = notes.clone();
            a.update_task(task).unwrap();
        }
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server_key = key.clone();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let me = Hello::mine(&Engine::open(&pa).unwrap(), "A").unwrap();
            sync_as_server(|| Engine::open(&pa), &server_key, &me, stream).map(|_| ()).map_err(|(_, e)| e)
        });
        let engine = Engine::open(&pb).unwrap();
        assert!(matches!(sync_as_client(&engine, &key, "B", address, &HashSet::new()), Ok(Outcome::Synced(_))));
        server.join().unwrap().unwrap();
        assert_eq!(b.tasks(project.id.clone()).unwrap().len(), 40);
    }

    #[test]
    fn only_a_few_devices_are_answered_at_once() {
        let shared = Arc::new(Shared {
            path: String::new(),
            name: "A".into(),
            stop: AtomicBool::new(false),
            state: Mutex::new(State::default()),
            signal: Condvar::new(),
        });
        let one: IpAddr = "10.0.0.1".parse().unwrap();
        let first = Session::begin(&shared, one).unwrap();
        let _second = Session::begin(&shared, one).unwrap();
        assert!(Session::begin(&shared, one).is_none(), "two at a time from one address");
        drop(first);
        assert!(Session::begin(&shared, one).is_some());
        let others: Vec<Session> =
            (2..20).filter_map(|i| Session::begin(&shared, format!("10.0.0.{i}").parse().unwrap())).collect();
        assert_eq!(others.len() + 1, MAX_SESSIONS, "the one held above and these");
    }

    #[test]
    fn only_this_persons_tailnet_nodes_are_called() {
        let node = |user: i64, online: bool, extra: serde_json::Value| {
            let mut peer = serde_json::json!({
                "HostName": format!("node-{user}"), "UserID": user, "Online": online,
                "TailscaleIPs": ["100.64.0.9", "fd7a:115c:a1e0::9"],
            });
            for (k, v) in extra.as_object().unwrap() {
                peer[k] = v.clone();
            }
            peer
        };
        let status = serde_json::json!({
            "Self": { "UserID": 1 },
            "Peer": {
                "mine": node(1, true, serde_json::json!({})),
                "asleep": node(1, false, serde_json::json!({})),
                "coworker": node(2, true, serde_json::json!({})),
                "shared-in": node(1, true, serde_json::json!({ "ShareeNode": true })),
                "tagged": node(1, true, serde_json::json!({ "Tags": ["tag:server"] })),
            }
        });
        let peers = own_tailnet_peers(&status);
        assert_eq!(peers, vec![("node-1".to_string(), "100.64.0.9".parse().unwrap())]);
        assert!(own_tailnet_peers(&serde_json::json!({ "Peer": {} })).is_empty());
    }

    #[test]
    fn an_idle_exchange_writes_nothing() {
        let ((pa, a), (pb, _), _) = pair();
        a.create_project("Website".into()).unwrap();
        exchange(&pa, &pb);
        exchange(&pa, &pb);
        let watchers: Vec<Connection> = [&pa, &pb].iter().map(|p| Connection::open(p).unwrap()).collect();
        let versions = |conns: &[Connection]| -> Vec<i64> {
            conns.iter().map(|c| c.query_row("PRAGMA data_version", [], |r| r.get(0)).unwrap()).collect()
        };
        let before = versions(&watchers);
        exchange(&pa, &pb);
        exchange(&pa, &pb);
        assert_eq!(versions(&watchers), before, "nothing was committed");
    }

    #[test]
    fn nothing_listens_or_announces_without_a_key() {
        let (path, _) = temp_store();
        let service = SyncService::start(path, "A".into()).unwrap();
        std::thread::sleep(Duration::from_millis(2500));
        {
            let state = service.shared.state.lock().unwrap();
            assert!(!state.listening && !state.announcing);
        }
        assert!(service.status().key.is_none());
        service.stop();
    }

    /// `cargo test --release --lib sync_cost -- --ignored --nocapture`: store size, a task's write
    /// time, and turning on / refreshing, with 4,000 labelled tasks.
    #[test]
    #[ignore]
    fn sync_cost() {
        let (path, store) = temp_store();
        let project = store.create_project("Big".into()).unwrap();
        let lanes = store.lanes(project.id.clone()).unwrap();
        let label = store.create_label(project.id.clone(), "Bug".into(), "red".into()).unwrap();
        for i in 0..4000 {
            let task = store.create_task(lanes[1 + i % 3].id.clone(), format!("Task {i}"), false).unwrap();
            store.set_task_labels(task.id, vec![label.id.clone()]).unwrap();
        }
        let size = |path: &str| {
            let conn = Connection::open(path).unwrap();
            conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();
            std::fs::metadata(path).unwrap().len() as f64 / 1e6
        };
        let before = size(&path);
        let started = Instant::now();
        for i in 0..20 {
            store.create_task(lanes[1].id.clone(), format!("Before {i}"), false).unwrap();
        }
        let create_off = started.elapsed() / 20;
        let started = Instant::now();
        Engine::open(&path).unwrap().turn_on(&SyncKey::generate().unwrap()).unwrap();
        let turn_on = started.elapsed();
        let started = Instant::now();
        Engine::open(&path).unwrap().refresh().unwrap();
        let refresh = started.elapsed();
        let started = Instant::now();
        for i in 0..20 {
            store.create_task(lanes[1].id.clone(), format!("More {i}"), false).unwrap();
        }
        let create = started.elapsed() / 20;
        if std::env::var_os("SYNC_COST_KEEP").is_some() {
            eprintln!("store at {path}");
        }
        eprintln!(
            "size {before:.1} MB -> {:.1} MB, turn on {turn_on:?}, refresh {refresh:?}, create_task {create_off:?} -> {create:?}",
            size(&path)
        );
    }

    #[test]
    fn the_compact_record_keeps_what_was_recorded() {
        let conn = Connection::open_in_memory().unwrap();
        add_sync_tables(&conn).unwrap();
        check_sync_clocks(&conn).unwrap();
        conn.execute_batch(
            "INSERT INTO sync_meta VALUES ('device', 'me');
             INSERT INTO sync_cell VALUES ('project', 'a', 'name', 'Kept', 5, 'other', 7);
             INSERT INTO sync_cell VALUES ('project', 'a', '_del', 0, 5, 'other', 7);
             INSERT INTO sync_cell VALUES ('project', 'b', 'name', 'Gone', 6, 'me', 8);
             INSERT INTO sync_cell VALUES ('project', 'b', '_del', 1, 9, 'me', 9);",
        )
        .unwrap();
        compact_sync_cell(&conn).unwrap();
        let cells: Vec<(String, String, i64, String)> = conn
            .prepare(
                "SELECT c.row_id, c.col, c.seq, d.uuid FROM sync_cell c JOIN sync_device d ON d.id = c.device
                 ORDER BY c.row_id, c.col",
            )
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let expected = [("a", "_del", 7, "other"), ("a", "name", 7, "other"), ("b", "_del", 9, "me")];
        assert_eq!(
            cells,
            expected.map(|(r, c, s, d)| (r.to_string(), c.to_string(), s, d.to_string())).to_vec(),
            "a deleted row keeps only its mark"
        );
        let clock: (i64, i64, String) = conn
            .query_row("SELECT c.hlc, c.seq, d.uuid FROM sync_clock c JOIN sync_device d ON d.id = c.device", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .unwrap();
        assert_eq!(clock, (9, 9, "me".to_string()));
    }

    #[test]
    fn a_deleted_row_keeps_only_its_mark_and_launch_records_nothing_new() {
        let ((pa, a), _, _) = pair();
        let project = a.create_project("Website".into()).unwrap();
        let lane = a.lanes(project.id.clone()).unwrap()[1].id.clone();
        let task = a.create_task(lane, "Short-lived".into(), false).unwrap();
        a.delete_task(task.id.clone()).unwrap();
        let engine = Engine::open(&pa).unwrap();
        let cols: Vec<String> = engine
            .conn
            .prepare("SELECT col FROM sync_cell WHERE row_id = ?1")
            .unwrap()
            .query_map([&task.id], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(cols, vec![DELETED]);
        let before = engine.local_seq();
        engine.refresh().unwrap();
        assert_eq!(engine.local_seq(), before, "the triggers already fit: nothing is recorded again");
    }

    #[test]
    fn the_older_item_keeps_its_key_and_number() {
        let ((pa, a), (pb, b), _) = pair();
        let first = a.create_project("Website".into()).unwrap();
        std::thread::sleep(Duration::from_millis(5));
        let second = b.create_project("Website".into()).unwrap();
        let lane = b.lanes(second.id.clone()).unwrap()[1].id.clone();
        let moved = b.create_task(lane, "Renamed".into(), false).unwrap();
        exchange(&pa, &pb);
        exchange(&pa, &pb);
        for store in [&a, &b] {
            let projects = store.projects(false).unwrap();
            let key = |id: &str| projects.iter().find(|p| p.id == id).unwrap().key.clone();
            assert_eq!(key(&first.id), "WEB", "the project made first keeps its key");
            assert_ne!(key(&second.id), "WEB");
        }
        let history = b.task_history(moved.id.clone()).unwrap();
        let change = history.iter().find(|c| c.field == "id").expect("the new id is in the history");
        assert_eq!(change.old_value, "WEB-1");

        let lane = a.lanes(first.id.clone()).unwrap()[1].id.clone();
        exchange(&pa, &pb);
        let older = a.create_task(lane.clone(), "Made first".into(), false).unwrap();
        std::thread::sleep(Duration::from_millis(5));
        let newer = b.create_task(lane, "Made second".into(), false).unwrap();
        assert_eq!(older.number, newer.number);
        exchange(&pa, &pb);
        exchange(&pa, &pb);
        for store in [&a, &b] {
            assert_eq!(task_on(store, &first.id, &older.id).unwrap().number, older.number);
            assert_ne!(task_on(store, &first.id, &newer.id).unwrap().number, older.number);
        }
        assert_eq!(dump(&pa), dump(&pb));
    }

    #[test]
    fn the_key_stays_out_of_status_and_argv() {
        let ((pa, _), _, key) = pair();
        let engine = Engine::open(&pa).unwrap();
        assert!(status_json(&engine, false).unwrap().get("key").is_none());
        assert_eq!(status_json(&engine, true).unwrap()["key"], key.display());
        let typed = format!("{}\n", key.display().to_lowercase());
        assert_eq!(read_key(&mut typed.as_bytes()).unwrap(), key);
        let refused = run_command(&pa, &["join".to_string(), key.display()]);
        assert_eq!(refused, 1, "a key on the command line is refused");
    }

    #[test]
    fn changing_the_key_keeps_the_data_and_starts_a_new_group() {
        let ((pa, a), _, key) = pair();
        a.create_project("Website".into()).unwrap();
        let service = SyncService::start(pa.clone(), "A".into()).unwrap();
        let new = service.change_key().unwrap();
        service.stop();
        let engine = Engine::open(&pa).unwrap();
        let now = engine.key().unwrap().unwrap();
        assert_eq!(now.display(), new);
        assert_ne!(now.group(), key.group());
        assert_eq!(a.projects(false).unwrap().len(), 1);
    }

    #[test]
    fn a_copied_store_is_another_device() {
        let ((pa, _), _, _) = pair();
        let original = Engine::open(&pa).unwrap().device().unwrap();
        let copy = std::env::temp_dir().join(format!("openboard-copy-{}.sqlite", uuid::Uuid::new_v4()));
        Connection::open(&pa).unwrap().execute("VACUUM INTO ?1", [copy.to_string_lossy()]).unwrap();
        let copy = copy.to_string_lossy().into_owned();
        let moved = Engine::open(&copy).unwrap().device().unwrap();
        assert_ne!(moved, original);
        assert_eq!(Engine::open(&copy).unwrap().device().unwrap(), moved, "and keeps its new id");
        assert_eq!(Engine::open(&pa).unwrap().device().unwrap(), original);
    }

    #[test]
    fn an_exchange_after_sync_was_turned_off_takes_nothing_in() {
        let ((pa, a), (pb, b), key) = pair();
        a.create_project("Website".into()).unwrap();
        let (ea, eb) = (Engine::open(&pa).unwrap(), Engine::open(&pb).unwrap());
        let batch = ea.export_under(&key, 0, &eb.device().unwrap()).unwrap();
        eb.turn_off().unwrap();
        assert!(eb.take_in_under(Some(&key), &ea.device().unwrap(), batch).is_err());
        assert!(eb.export_under(&key, 0, &ea.device().unwrap()).is_err());
        assert!(b.projects(false).unwrap().is_empty());
    }

    #[test]
    fn status_tells_devices_apart_and_counts_other_keys_nearby() {
        let (path, _) = temp_store();
        let service = SyncService::start(path, "A".into()).unwrap();
        service.stop();
        {
            let mut state = service.shared.state.lock().unwrap();
            state.group = Some("mine".into());
            state.lan.insert("x".into(), LanPeer { group: "mine".into(), addresses: Vec::new() });
            state.lan.insert("y".into(), LanPeer { group: "other".into(), addresses: Vec::new() });
        }
        service.shared.record("device-1", "MacBook", "Wi-Fi", None);
        service.shared.record("device-2", "MacBook", "Wi-Fi", None);
        let status = service.status();
        let ids: Vec<&str> = status.peers.iter().map(|p| p.device_id.as_str()).collect();
        assert_eq!(ids, vec!["device-1", "device-2"]);
        assert_eq!(status.other_keys_nearby, 1);
    }

    #[test]
    fn turning_off_and_on_again_catches_up() {
        let ((pa, a), (pb, b), key) = pair();
        let project = a.create_project("Website".into()).unwrap();
        exchange(&pa, &pb);
        Engine::open(&pa).unwrap().turn_off().unwrap();
        a.rename_project(project.id.clone(), "Renamed offline".into()).unwrap();
        Engine::open(&pa).unwrap().turn_on(&key).unwrap();
        exchange(&pa, &pb);
        assert_eq!(b.projects(false).unwrap()[0].name, "Renamed offline");
    }
}
