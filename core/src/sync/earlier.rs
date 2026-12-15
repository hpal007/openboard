//! Stores from builds that kept their own sync record (our builds up to December 2026).
//!
//! Those builds put three migrations of their own in the middle of the list, so their schema numbers
//! mean something else than the same numbers here: opened as they are, steps would be left out.

use super::*;

/// The schema those builds shared with this one, and how many steps of their own came right after.
const SHARED: i64 = 8;
const THEIRS: i64 = 3;
/// The newest schema any of those builds had.
const NEWEST: i64 = 15;

/// Before the migrations run: turns a store from such a build into one that this build's migrations
/// take further. Keeps the sync key, the addresses, and when each row was last edited or deleted (for
/// `seed`); the old record goes. All of it happens in one transaction, or none.
pub(crate) fn adopt_earlier_build(conn: &Connection) -> Result<(), CoreError> {
    if !table_exists(conn, "sync_cell")? {
        return Ok(());
    }
    keep_copy(conn)?;
    db::in_write(conn, || {
        // The app and the command can open the store at once; the other one may have done it.
        if !table_exists(conn, "sync_cell")? {
            return Ok(());
        }
        let version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if !(SHARED + 1..=NEWEST).contains(&version) {
            return Err(storage(format!(
                "The data file has a sync record this OpenBoard can't read (schema {version})."
            )));
        }
        let triggers: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'trigger' AND name LIKE 'sync\\_%' ESCAPE '\\'")?
            .query_map([], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        for trigger in triggers {
            conn.execute_batch(&format!("DROP TRIGGER \"{trigger}\""))?;
        }
        // Their clocks were microseconds. A label put on or taken off counts as an edit of the task.
        conn.execute_batch(
            "CREATE TABLE sync_earlier AS
             SELECT CASE tbl WHEN 'task_label' THEN 'task' ELSE tbl END AS entity,
                    CASE tbl WHEN 'task_label' THEN substr(row_id, 1, instr(row_id, char(31)) - 1) ELSE row_id END AS id,
                    max(hlc) / 1000 AS wall,
                    max(tbl != 'task_label' AND col = '_del' AND value = 1) AS deleted
             FROM sync_cell GROUP BY 1, 2;
             DROP TABLE sync_cell;
             DROP TABLE IF EXISTS sync_device;
             DROP TABLE IF EXISTS sync_clock;
             DELETE FROM sync_meta WHERE key IN ('device', 'triggers') OR key LIKE 'peer:%';",
        )?;
        let ours = if version <= SHARED + THEIRS { SHARED } else { version - THEIRS };
        conn.pragma_update(None, "user_version", ours)?;
        Ok(())
    })
}

/// Copies the data file beside itself first: builds from before can't open it afterwards.
fn keep_copy(conn: &Connection) -> Result<(), CoreError> {
    let Some(path) = conn.path().filter(|path| !path.is_empty()) else { return Ok(()) };
    let copy = std::path::Path::new(path).with_extension("before-update.sqlite");
    if !copy.exists() {
        conn.execute("VACUUM INTO ?1", [copy.to_string_lossy()])?;
    }
    Ok(())
}

/// By kind and id: the newest edit (ms), and whether that deleted the row.
pub(super) type Clocks = HashMap<(String, String), (i64, bool)>;

/// When each row was last edited (ms) and whether that deleted it, by kind and id.
pub(super) fn clocks(conn: &Connection) -> Result<Clocks, CoreError> {
    if !table_exists(conn, "sync_earlier")? {
        return Ok(HashMap::new());
    }
    // A clock that ran ahead counts as now.
    Ok(conn
        .prepare("SELECT entity, id, min(wall, ?1), deleted FROM sync_earlier")?
        .query_map([db::now_millis()], |row| Ok(((row.get(0)?, row.get(1)?), (row.get(2)?, row.get(3)?))))?
        .collect::<Result<_, _>>()?)
}

pub(super) fn forget(conn: &Connection) -> Result<(), CoreError> {
    if table_exists(conn, "sync_earlier")? {
        conn.execute_batch("DROP TABLE sync_earlier")?;
    }
    Ok(())
}
