//! The change feed: every write to synced data, one row per change, in the order it happened.
//!
//! Connectors and device sync read it with `openboard changes`. The store's write helpers in `db`
//! record into it, so no write path can leave it out. Each row carries this device, a clock (see
//! `clock`), the actor, and raw values (ids, enum names), in the export file's field names. Claims
//! (`agent`, `agent_session`, `agent_claim`), repository paths, and History are never in it.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use rusqlite::functions::FunctionFlags;
use rusqlite::{Connection, params};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::db;
use crate::error::CoreError;

/// Fields that belong to one device and never sync: who holds a task right now.
const LOCAL_FIELDS: [&str; 3] = ["agent", "agent_session", "agent_claim"];

pub(crate) fn create_table(conn: &Connection) -> Result<(), CoreError> {
    conn.execute_batch(
        r"
        CREATE TABLE IF NOT EXISTS change_feed (
            seq        INTEGER PRIMARY KEY AUTOINCREMENT,
            origin     TEXT NOT NULL DEFAULT '',
            clock      TEXT NOT NULL,
            at         INTEGER NOT NULL,
            device     TEXT NOT NULL,
            actor      TEXT NOT NULL DEFAULT '',
            entity     TEXT NOT NULL,
            entity_id  TEXT NOT NULL,
            project_id TEXT NOT NULL DEFAULT '',
            op         TEXT NOT NULL,
            field      TEXT NOT NULL DEFAULT '',
            old        TEXT NOT NULL DEFAULT 'null',
            new        TEXT NOT NULL DEFAULT 'null'
        );
        ",
    )?;
    Ok(())
}

/// Per-connection actor registry kept in memory instead of a SQLite TEMP table, avoiding
/// creating a temp database on every store open and avoiding a SQL lookup on every write.
/// Keyed by the raw `sqlite3*` handle address (never dereferenced). Each registered connection
/// attaches a `SessionGuard` via SQLite's function `xDestroy` callback so `sqlite3_close` always
/// removes the entry before freeing the `sqlite3*` handle — covering raw `Connection`s, failed
/// opens, and poisoned mutexes alike.
fn actors() -> &'static Mutex<HashMap<usize, String>> {
    static ACTORS: OnceLock<Mutex<HashMap<usize, String>>> = OnceLock::new();
    ACTORS.get_or_init(|| Mutex::new(HashMap::new()))
}

const SESSION_GUARD_FN: &str = "__ob_feed_session";

struct SessionGuard {
    key: usize,
}

impl Drop for SessionGuard {
    fn drop(&mut self) {
        actors().lock().unwrap_or_else(|e| e.into_inner()).remove(&self.key);
    }
}

fn conn_key(conn: &Connection) -> usize {
    // SAFETY: `handle()` only returns the connection's opaque pointer address used as a map key.
    unsafe { conn.handle() as usize }
}

fn register_session(conn: &Connection, actor: String) -> Result<(), CoreError> {
    let key = conn_key(conn);
    {
        let mut map = actors().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(slot) = map.get_mut(&key) {
            *slot = actor;
            return Ok(());
        }
    }
    let guard = SessionGuard { key };
    conn.create_scalar_function(
        SESSION_GUARD_FN,
        0,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        move |_| {
            let _ = &guard;
            Ok(0_i64)
        },
    )?;
    actors().lock().unwrap_or_else(|e| e.into_inner()).insert(key, actor);
    Ok(())
}

pub(crate) fn clear_session(conn: &Connection) {
    let key = conn_key(conn);
    let _ = conn.remove_function(SESSION_GUARD_FN, 0);
    actors().lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
}

/// Who the connection writes for (the app, `cli`, an MCP client's name).
pub(crate) fn prepare_session(conn: &Connection) -> Result<(), CoreError> {
    register_session(conn, String::new())
}

pub(crate) fn set_actor(conn: &Connection, actor: &str) -> Result<(), CoreError> {
    register_session(conn, actor.to_string())
}

/// The connection's actor, or `None` while the store is still being set up: migrations write
/// through the same helpers before the feed and the device exist, and that isn't a change to sync.
pub(crate) fn actor(conn: &Connection) -> Option<String> {
    actors().lock().unwrap_or_else(|e| e.into_inner()).get(&conn_key(conn)).cloned()
}

/// One row: what it is, where it belongs, what changed.
pub(crate) struct Target<'a> {
    pub entity: &'a str,
    pub id: &'a str,
    pub project_id: &'a str,
}

fn insert_json(
    conn: &Connection,
    target: &Target,
    op: &str,
    field: &str,
    old_json: &str,
    new_json: &str,
) -> Result<(), CoreError> {
    let Some(actor) = actor(conn) else { return Ok(()) };
    let (device, clock) = db::next_device_and_clock(conn)?;
    conn.prepare_cached(
        "INSERT INTO change_feed (clock, at, device, actor, entity, entity_id, project_id, op, field, old, new)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
    )?
    .execute(params![
        clock,
        db::now_millis(),
        device,
        actor,
        target.entity,
        target.id,
        target.project_id,
        op,
        field,
        old_json,
        new_json
    ])?;
    bump_clock(conn, target.entity, target.id, &clock_key(op, field), &clock)
}

fn insert(
    conn: &Connection,
    target: &Target,
    op: &str,
    field: &str,
    old: &Value,
    new: &Value,
) -> Result<(), CoreError> {
    insert_json(conn, target, op, field, &old.to_string(), &new.to_string())
}

/// The field whose clock a row moves: the field itself, `archived` for archive and restore, and the
/// whole row (`""`) for create and delete.
pub(crate) fn clock_key(op: &str, field: &str) -> String {
    match op {
        "set" | "order" => field.to_string(),
        "archive" | "restore" => "archived".into(),
        _ => String::new(),
    }
}

pub(crate) fn bump_clock(conn: &Connection, entity: &str, id: &str, key: &str, clock: &str) -> Result<(), CoreError> {
    conn.prepare_cached(
        "INSERT INTO field_clock (entity, entity_id, field, clock) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (entity, entity_id, field) DO UPDATE SET clock = MAX(clock, excluded.clock)",
    )?
    .execute(params![entity, id, key, clock])?;
    Ok(())
}

/// The newest clock that set `key` on the row, counting its create; `""` when none did.
pub(crate) fn current_clock(conn: &Connection, entity: &str, id: &str, key: &str) -> Result<String, CoreError> {
    let sql = if key.is_empty() {
        "SELECT COALESCE(MAX(clock), '') FROM field_clock WHERE entity = ?1 AND entity_id = ?2 AND ?3 = ?3"
    } else {
        "SELECT COALESCE(MAX(clock), '') FROM field_clock WHERE entity = ?1 AND entity_id = ?2 AND field IN (?3, '')"
    };
    Ok(conn.prepare_cached(sql)?.query_row(params![entity, id, key], |row| row.get(0))?)
}

/// A change line from another device, kept as it came (its id as `origin`, its device, clock, and
/// actor), so it goes on to the next device unchanged. Moves the field's clock if it's newer.
pub(crate) fn insert_line(conn: &Connection, line: &crate::apply::Line) -> Result<(), CoreError> {
    conn.prepare_cached(
        "INSERT INTO change_feed (origin, clock, at, device, actor, entity, entity_id, project_id, op, field, old, new)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
    )?
    .execute(params![
        line.id,
        line.clock,
        line.at,
        line.device,
        line.actor,
        line.entity,
        line.entity_id,
        line.project_id,
        line.op,
        line.field,
        line.old.to_string(),
        line.new.to_string()
    ])?;
    bump_clock(conn, &line.entity, &line.entity_id, &clock_key(&line.op, &line.field), &line.clock)
}

/// Whether a change with this id is in the feed already, made here or brought in before.
pub(crate) fn has_line(conn: &Connection, id: &str, device: &str) -> Result<bool, CoreError> {
    let local_seq = id.strip_prefix(&format!("{device}:")).and_then(|seq| seq.parse::<i64>().ok());
    let found: i64 = conn
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM change_feed WHERE origin = ?1)
             OR EXISTS (SELECT 1 FROM change_feed WHERE seq = ?2 AND origin = '' AND device = ?3)",
        )?
        .query_row(params![id, local_seq, device], |row| row.get(0))?;
    Ok(found != 0)
}

fn fields<T: Serialize>(row: &T) -> Result<Map<String, Value>, CoreError> {
    match serde_json::to_value(row).map_err(|error| CoreError::invalid(error.to_string()))? {
        Value::Object(mut map) => {
            for field in LOCAL_FIELDS {
                map.remove(field);
            }
            Ok(map)
        }
        _ => Ok(Map::new()),
    }
}

/// Records a row as written: `create` with the whole row when there was none `before`, otherwise
/// one `set` per field that changed. Fields in `apart` are recorded another way (order, labels).
/// Archiving and restoring are their own ops (`archived_at` on tasks, `archived` on projects and modules).
pub(crate) fn record_row<T: Serialize>(
    conn: &Connection,
    target: &Target,
    before: Option<&T>,
    after: &T,
    apart: &[&str],
) -> Result<(), CoreError> {
    let mut after = fields(after)?;
    let Some(before) = before else {
        // Labels come as their own change right after a task is created.
        after.remove("label_ids");
        return insert(conn, target, "create", "", &Value::Null, &Value::Object(after));
    };
    let before = fields(before)?;
    for (field, new) in &after {
        if apart.contains(&field.as_str()) {
            continue;
        }
        let old = before.get(field).unwrap_or(&Value::Null);
        if old == new {
            continue;
        }
        match field.as_str() {
            "archived_at" | "archived" => {
                let archived = !new.is_null() && *new != Value::Bool(false);
                insert(conn, target, if archived { "archive" } else { "restore" }, "", &Value::Null, &Value::Null)?;
            }
            _ => insert(conn, target, "set", field, old, new)?,
        }
    }
    Ok(())
}

/// Direct zero-DOM serialization for new `TaskItem` creation (omits local claim fields & `label_ids`).
#[derive(Serialize)]
struct SyncedTaskRef<'a> {
    id: &'a str,
    project_id: &'a str,
    lane_id: &'a str,
    number: i64,
    title: &'a str,
    notes: &'a str,
    status: crate::model::TaskStatus,
    priority: crate::model::Priority,
    due_date: &'a Option<String>,
    sort_order: i64,
    created_at: i64,
    completed_at: Option<i64>,
    commit_id: &'a Option<String>,
    commit_date: &'a Option<String>,
    kind: crate::model::TaskKind,
    cycle_id: &'a Option<String>,
    module_id: &'a Option<String>,
    parent_id: &'a Option<String>,
    archived_at: Option<i64>,
}

pub(crate) fn record_task_create(
    conn: &Connection,
    target: &Target,
    task: &crate::model::TaskItem,
) -> Result<(), CoreError> {
    if actor(conn).is_none() {
        return Ok(());
    }
    let view = SyncedTaskRef {
        id: &task.id,
        project_id: &task.project_id,
        lane_id: &task.lane_id,
        number: task.number,
        title: &task.title,
        notes: &task.notes,
        status: task.status,
        priority: task.priority,
        due_date: &task.due_date,
        sort_order: task.sort_order,
        created_at: task.created_at,
        completed_at: task.completed_at,
        commit_id: &task.commit_id,
        commit_date: &task.commit_date,
        kind: task.kind,
        cycle_id: &task.cycle_id,
        module_id: &task.module_id,
        parent_id: &task.parent_id,
        archived_at: task.archived_at,
    };
    let json = serde_json::to_string(&view).map_err(|error| CoreError::invalid(error.to_string()))?;
    insert_json(conn, target, "create", "", "null", &json)
}

/// Direct field comparison for `TaskItem` updates, avoiding serializing unchanged fields
/// (such as multi-KB markdown notes) into `serde_json::Value` maps.
pub(crate) fn record_task_diff(
    conn: &Connection,
    target: &Target,
    before: &crate::model::TaskItem,
    after: &crate::model::TaskItem,
) -> Result<(), CoreError> {
    if actor(conn).is_none() {
        return Ok(());
    }
    macro_rules! diff {
        ($field:literal, $a:expr, $b:expr) => {
            if $a != $b {
                let old_s = serde_json::to_string($a).map_err(|error| CoreError::invalid(error.to_string()))?;
                let new_s = serde_json::to_string($b).map_err(|error| CoreError::invalid(error.to_string()))?;
                insert_json(conn, target, "set", $field, &old_s, &new_s)?;
            }
        };
    }
    diff!("project_id", &before.project_id, &after.project_id);
    diff!("lane_id", &before.lane_id, &after.lane_id);
    diff!("number", &before.number, &after.number);
    diff!("title", &before.title, &after.title);
    diff!("notes", &before.notes, &after.notes);
    diff!("status", &before.status, &after.status);
    diff!("priority", &before.priority, &after.priority);
    diff!("due_date", &before.due_date, &after.due_date);
    diff!("created_at", &before.created_at, &after.created_at);
    diff!("completed_at", &before.completed_at, &after.completed_at);
    diff!("commit_id", &before.commit_id, &after.commit_id);
    diff!("commit_date", &before.commit_date, &after.commit_date);
    diff!("kind", &before.kind, &after.kind);
    diff!("cycle_id", &before.cycle_id, &after.cycle_id);
    diff!("module_id", &before.module_id, &after.module_id);
    diff!("parent_id", &before.parent_id, &after.parent_id);
    if before.archived_at != after.archived_at {
        let op = if after.archived_at.is_some() { "archive" } else { "restore" };
        insert_json(conn, target, op, "", "null", "null")?;
    }
    Ok(())
}

pub(crate) fn record_delete(conn: &Connection, target: &Target) -> Result<(), CoreError> {
    insert_json(conn, target, "delete", "", "null", "null")
}

/// Records a new order of `field` (`projects`, `lanes`, `tasks`, `pins`) on `target`. Unchanged
/// orders are left out unless `always`: a task that moved into a lane already counts in its `before`,
/// at a place its old lane gave it, so only the new order says where it went.
pub(crate) fn record_order(
    conn: &Connection,
    target: &Target,
    field: &str,
    before: &[String],
    after: &[String],
    always: bool,
) -> Result<(), CoreError> {
    if before == after && !always {
        return Ok(());
    }
    insert(conn, target, "order", field, &json!(before), &json!(after))
}

/// A task's labels, as one set of ids.
pub(crate) fn record_labels(
    conn: &Connection,
    target: &Target,
    mut before: Vec<String>,
    mut after: Vec<String>,
) -> Result<(), CoreError> {
    before.sort();
    before.dedup();
    after.sort();
    after.dedup();
    if before == after {
        return Ok(());
    }
    insert(conn, target, "set", "label_ids", &json!(before), &json!(after))
}

/// Feed rows after `since`, oldest first, as change lines (see `CONNECTORS.md` section 17).
/// Rows made on `skip_device` are left out, so a device's own changes aren't sent back to it.
pub(crate) fn since(
    conn: &Connection,
    since: i64,
    limit: u32,
    skip_device: &str,
    skip_actor: &str,
) -> Result<Vec<Value>, CoreError> {
    let mut statement = conn.prepare_cached(
        "SELECT seq, origin, clock, at, device, actor, entity, entity_id, project_id, op, field, old, new
         FROM change_feed WHERE seq > ?1 AND device != ?3 AND (?4 = '' OR lower(actor) != ?4) ORDER BY seq LIMIT ?2",
    )?;
    let rows = statement.query_map(params![since, limit, skip_device, skip_actor], |row| {
        let seq: i64 = row.get(0)?;
        let origin: String = row.get(1)?;
        let device: String = row.get(4)?;
        let value = |text: String| serde_json::from_str::<Value>(&text).unwrap_or(Value::Null);
        let mut line = json!({
            "id": if origin.is_empty() { format!("{device}:{seq}") } else { origin.clone() },
            "seq": seq,
            "clock": row.get::<_, String>(2)?,
            "at": row.get::<_, i64>(3)?,
            "device": device,
            "actor": row.get::<_, String>(5)?,
            "origin": origin,
            "entity": row.get::<_, String>(6)?,
            "entity_id": row.get::<_, String>(7)?,
            "project_id": row.get::<_, String>(8)?,
            "op": row.get::<_, String>(9)?,
        });
        let field: String = row.get(10)?;
        if !field.is_empty() {
            line["field"] = json!(field);
        }
        let (old, new) = (value(row.get(11)?), value(row.get(12)?));
        let op = line["op"].as_str().unwrap_or_default().to_string();
        if op == "set" || op == "order" {
            line["old"] = old;
        }
        if op == "set" || op == "order" || op == "create" {
            line["new"] = new;
        }
        Ok(line)
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AgentSession, Priority, TaskItem, TaskKind, TaskStatus};
    use crate::store::{IN_MEMORY, ProjectStore};

    #[test]
    fn concurrent_stores_keep_independent_actors_and_clear_on_drop() {
        let store_a = ProjectStore::open(IN_MEMORY.into()).unwrap();
        let store_b = ProjectStore::open(IN_MEMORY.into()).unwrap();
        store_a.set_actor("claude");
        store_b.set_actor("codex");

        let key_a = conn_key(&store_a.tests_connection());
        let key_b = conn_key(&store_b.tests_connection());
        assert_ne!(key_a, key_b);

        store_a.create_project("A".into()).unwrap();
        store_b.create_project("B".into()).unwrap();

        let feed_a = store_a.changes_since(0, 100).unwrap();
        let feed_b = store_b.changes_since(0, 100).unwrap();
        assert!(feed_a.iter().all(|row| row["actor"] == "claude"));
        assert!(feed_b.iter().all(|row| row["actor"] == "codex"));

        drop(store_a);
        assert!(!actors().lock().unwrap().contains_key(&key_a));
        assert_eq!(actors().lock().unwrap().get(&key_b).map(String::as_str), Some("codex"));
    }

    #[test]
    fn prepare_clears_stale_session_before_running_migrations() {
        let conn = Connection::open_in_memory().unwrap();
        set_actor(&conn, "stale-actor").unwrap();
        assert_eq!(actor(&conn).as_deref(), Some("stale-actor"));

        db::prepare(&conn).unwrap();
        assert_eq!(actor(&conn).as_deref(), Some(""));
        let rows: i64 = conn.query_row("SELECT COUNT(*) FROM change_feed", [], |row| row.get(0)).unwrap();
        assert_eq!(rows, 0);
        clear_session(&conn);
    }

    #[test]
    fn raw_connection_drop_clears_session_via_sqlite_destructor() {
        let key = {
            let conn = Connection::open_in_memory().unwrap();
            set_actor(&conn, "raw-agent").unwrap();
            assert_eq!(actor(&conn).as_deref(), Some("raw-agent"));
            conn_key(&conn)
        };
        assert!(!actors().lock().unwrap_or_else(|e| e.into_inner()).contains_key(&key));
    }

    #[test]
    fn poisoned_store_drop_still_clears_session() {
        let store = ProjectStore::open(IN_MEMORY.into()).unwrap();
        store.set_actor("poisoned-agent");
        let key = conn_key(&store.tests_connection());

        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = store.tests_connection();
            panic!("poison connection mutex");
        }));
        assert!(result.is_err());

        drop(store);
        assert!(!actors().lock().unwrap_or_else(|e| e.into_inner()).contains_key(&key));
    }

    #[test]
    fn task_create_and_diff_emit_identical_feed_payloads_to_record_row() {
        let store_fast = ProjectStore::open(IN_MEMORY.into()).unwrap();
        let store_ref = ProjectStore::open(IN_MEMORY.into()).unwrap();
        let target = Target { entity: "task", id: "t-1", project_id: "p-1" };

        let mut base = TaskItem {
            id: "t-1".into(),
            project_id: "p-1".into(),
            lane_id: "l-1".into(),
            number: 1,
            title: "Original".into(),
            notes: "Initial notes".into(),
            status: TaskStatus::Todo,
            priority: Priority::Low,
            due_date: None,
            sort_order: 1,
            created_at: 1_700_000_000_000,
            completed_at: None,
            commit_id: None,
            commit_date: None,
            label_ids: vec!["lbl-1".into()],
            kind: TaskKind::Task,
            cycle_id: None,
            module_id: None,
            archived_at: None,
            agent: "claude".into(),
            agent_session: AgentSession::Working,
            agent_claim: "secret-claim".into(),
            parent_id: None,
        };
        let mut updated = base.clone();
        updated.title = "Updated".into();
        updated.priority = Priority::Urgent;
        updated.due_date = Some("2026-12-31".into());
        updated.parent_id = Some("t-0".into());
        updated.sort_order = 9; // apart
        updated.label_ids = vec!["lbl-2".into()]; // apart
        updated.agent = "codex".into(); // local-only
        updated.agent_session = AgentSession::Blocked; // local-only

        let mut archived = updated.clone();
        archived.archived_at = Some(1_700_000_123_000);

        let restored = updated.clone();

        {
            let c1 = store_fast.tests_connection();
            let c2 = store_ref.tests_connection();
            record_task_create(&c1, &target, &base).unwrap();
            record_row(&c2, &target, None, &base, &["sort_order", "label_ids"]).unwrap();

            // Local-only claim change emits zero rows in both.
            let mut claim_only = base.clone();
            claim_only.agent = "other".into();
            record_task_diff(&c1, &target, &base, &claim_only).unwrap();
            record_row(&c2, &target, Some(&base), &claim_only, &["sort_order", "label_ids"]).unwrap();
            base = claim_only;

            record_task_diff(&c1, &target, &base, &updated).unwrap();
            record_row(&c2, &target, Some(&base), &updated, &["sort_order", "label_ids"]).unwrap();

            record_task_diff(&c1, &target, &updated, &archived).unwrap();
            record_row(&c2, &target, Some(&updated), &archived, &["sort_order", "label_ids"]).unwrap();

            record_task_diff(&c1, &target, &archived, &restored).unwrap();
            record_row(&c2, &target, Some(&archived), &restored, &["sort_order", "label_ids"]).unwrap();
        }

        let normalize = |rows: Vec<Value>| -> Vec<(String, String, Value, Value)> {
            let mut out: Vec<_> = rows
                .into_iter()
                .map(|r| {
                    (
                        r["op"].as_str().unwrap_or("").to_string(),
                        r.get("field").and_then(Value::as_str).unwrap_or("").to_string(),
                        r.get("old").cloned().unwrap_or(Value::Null),
                        r.get("new").cloned().unwrap_or(Value::Null),
                    )
                })
                .collect();
            out.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
            out
        };

        assert_eq!(
            normalize(store_fast.changes_since(0, 100).unwrap()),
            normalize(store_ref.changes_since(0, 100).unwrap())
        );
    }
}
