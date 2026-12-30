//! `openboard discard-changes --after SEQ`: takes back this device's own changes after `SEQ` that
//! were never sent anywhere, as if they hadn't been made.
//!
//! A sync connector uses it when a device comes back after a while away (its connector removed or
//! reset) and the person would rather keep the shared board than send what they did here meanwhile.
//! The lines leave the feed, so they're never sent and no clock counts them. What they changed is
//! put back: a field gets its old value, a new item goes, an archive is undone. What they deleted
//! is built again from the feed's other lines: a task with its pins, links, and logged time, or, for a project,
//! lane, label, module, or cycle, the whole project (the database took more than one row with it).
//! Each discarded change stays in History as `discarded`.

use std::collections::BTreeSet;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::Value;

use crate::apply::{self, Line, Quiet, Shown, Summary};
use crate::db;
use crate::error::CoreError;
use crate::feed;

#[derive(Debug, Default, Serialize, PartialEq, Eq)]
pub struct Discarded {
    /// Changes taken back.
    pub discarded: u32,
    /// Deleted items built again.
    pub restored: u32,
    /// Changes or items that couldn't be put back (an item older than the feed, say).
    pub not_restored: u32,
}

const REASON: &str = "Made here while this device wasn't syncing; discarded instead of sent.";

pub(crate) fn discard(conn: &Connection, after: i64) -> Result<Discarded, CoreError> {
    db::in_write(conn, || {
        let device = db::device_id(conn)?;
        let ours = lines(conn, "seq > ?1 AND origin = '' AND device = ?2 ORDER BY seq", params![after, device])?;
        let Some(first) = ours.first().map(|(seq, _)| *seq) else { return Ok(Discarded::default()) };
        let came_in: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM change_feed WHERE seq > ?1 AND origin != '')",
            [first],
            |row| row.get(0),
        )?;
        if came_in {
            return Err(CoreError::invalid(
                "Changes from other devices came in after these, so they can't be discarded here.",
            ));
        }
        conn.execute_batch("PRAGMA defer_foreign_keys = ON")?;

        // What gets built again rather than undone change by change.
        let mut projects = BTreeSet::new();
        let mut items = BTreeSet::new();
        for (_, line) in &ours {
            if line.op != "delete" {
                continue;
            }
            match line.entity.as_str() {
                "project" => {
                    projects.insert(line.entity_id.clone());
                }
                "task" | "pin" | "link" | "outside" | "time" => {
                    items.insert((line.entity.clone(), line.entity_id.clone()));
                }
                _ => {
                    projects.insert(line.project_id.clone());
                }
            }
        }
        let tasks: Vec<String> =
            items.iter().filter(|(entity, _)| entity == "task").map(|(_, id)| id.clone()).collect();
        for task in &tasks {
            let mut statement = conn.prepare(
                "SELECT DISTINCT entity, entity_id FROM change_feed
                 WHERE entity IN ('pin', 'link', 'outside', 'time') AND op = 'create' AND instr(new, ?1) > 0",
            )?;
            for row in statement.query_map([task], |row| Ok((row.get(0)?, row.get(1)?)))? {
                items.insert(row?);
            }
        }
        for project in &projects {
            if let Some(name) = older_than_feed(conn, project)? {
                return Err(CoreError::invalid(format!(
                    "{name} was here before this device kept a change log, so its project can't be built again \
                     safely. Send the changes instead."
                )));
            }
        }

        // A project that's still here is built again whole: keep its tasks' History, files, and running
        // timer (which the feed doesn't have) for after.
        conn.execute_batch(
            "DROP TABLE IF EXISTS temp.rebuilt; CREATE TEMP TABLE rebuilt (id TEXT PRIMARY KEY);
             DROP TABLE IF EXISTS temp.kept_history; DROP TABLE IF EXISTS temp.kept_attachments;
             DROP TABLE IF EXISTS temp.kept_timer;",
        )?;
        for project in &projects {
            conn.execute("INSERT OR IGNORE INTO temp.rebuilt (id) VALUES (?1)", [project])?;
        }
        conn.execute_batch(
            "CREATE TEMP TABLE kept_history AS SELECT * FROM task_change
             WHERE task_id IN (SELECT id FROM task WHERE project_id IN (SELECT id FROM temp.rebuilt));
             CREATE TEMP TABLE kept_timer AS SELECT * FROM task_time_entry WHERE ended_at IS NULL
             AND task_id IN (SELECT id FROM task WHERE project_id IN (SELECT id FROM temp.rebuilt));
             CREATE TEMP TABLE kept_attachments AS SELECT * FROM attachment
             WHERE task_id IN (SELECT id FROM task WHERE project_id IN (SELECT id FROM temp.rebuilt));",
        )?;

        conn.execute("DELETE FROM change_feed WHERE seq > ?1 AND origin = '' AND device = ?2", params![after, device])?;
        let mut result = Discarded { discarded: ours.len() as u32, ..Discarded::default() };
        let mut touched: BTreeSet<(String, String)> = BTreeSet::new();
        {
            let _quiet = Quiet::start();
            let rebuilt = |line: &Line| {
                projects.contains(&line.project_id)
                    || (line.entity == "project" && projects.contains(&line.entity_id))
                    || items.contains(&(line.entity.clone(), line.entity_id.clone()))
            };
            let take_back = |line: &Line, result: &mut Discarded| -> Result<(), CoreError> {
                conn.execute_batch("SAVEPOINT discard_line")?;
                match undo(conn, line) {
                    Ok(()) => conn.execute_batch("RELEASE discard_line")?,
                    Err(CoreError::InvalidInput { .. } | CoreError::NotFound { .. } | CoreError::Import { .. }) => {
                        conn.execute_batch("ROLLBACK TO discard_line; RELEASE discard_line")?;
                        result.not_restored += 1;
                    }
                    Err(error) => return Err(error),
                }
                Ok(())
            };
            // A parent can be one of the items built again below, so parents wait for them.
            let (parents, others): (Vec<_>, Vec<_>) = ours
                .iter()
                .rev()
                .map(|(_, line)| line)
                .filter(|line| !rebuilt(line))
                .partition(|line| line.entity == "task" && line.op == "set" && line.field == "parent_id");
            let removed_tasks: std::collections::HashSet<&str> = others
                .iter()
                .filter(|line| line.entity == "task" && line.op == "create")
                .map(|line| line.entity_id.as_str())
                .collect();
            for line in others {
                take_back(line, &mut result)?;
                touched.insert((line.entity.clone(), line.entity_id.clone()));
            }

            // Built again from what's left in the feed, oldest clock first.
            for project in &projects {
                conn.execute("DELETE FROM project WHERE id = ?1", [project])?;
            }
            for (entity, id) in &items {
                conn.execute(&format!("DELETE FROM {} WHERE id = ?1", apply::table(entity)?), [id])?;
            }
            let mut again = lines(
                conn,
                "(project_id IN (SELECT id FROM temp.rebuilt) OR (entity = 'project' AND entity_id IN (SELECT id FROM temp.rebuilt)))
                 AND NOT (op = 'order' AND entity_id = '') ORDER BY clock",
                params![],
            )?;
            for (entity, id) in &items {
                again.extend(lines(conn, "entity = ?1 AND entity_id = ?2 ORDER BY clock", params![entity, id])?);
            }
            again.sort_by(|a, b| a.1.clock.cmp(&b.1.clock));
            for (_, line) in &again {
                conn.execute(
                    "DELETE FROM field_clock WHERE entity = ?1 AND entity_id = ?2",
                    params![line.entity, line.entity_id],
                )?;
            }
            let mut summary = Summary::default();
            for (_, line) in &again {
                conn.execute_batch("SAVEPOINT rebuild_line")?;
                match apply::apply_line(conn, line, &mut summary) {
                    Ok(_) => conn.execute_batch("RELEASE rebuild_line")?,
                    Err(CoreError::InvalidInput { .. } | CoreError::NotFound { .. } | CoreError::Import { .. }) => {
                        conn.execute_batch("ROLLBACK TO rebuild_line; RELEASE rebuild_line")?;
                    }
                    Err(error) => return Err(error),
                }
                touched.insert((line.entity.clone(), line.entity_id.clone()));
            }
            for line in parents {
                if removed_tasks.contains(line.entity_id.as_str()) {
                    continue;
                }
                take_back(line, &mut result)?;
                touched.insert((line.entity.clone(), line.entity_id.clone()));
            }
            // A task built again on its own takes its place in its lane from the lane's last order.
            for (_, id) in items.iter().filter(|(entity, _)| entity == "task") {
                let Some(lane) = conn
                    .query_row("SELECT lane_id FROM task WHERE id = ?1", [id], |row| row.get::<_, String>(0))
                    .optional()?
                else {
                    continue;
                };
                let order = lines(
                    conn,
                    "entity = 'lane' AND entity_id = ?1 AND op = 'order' AND field = 'tasks' ORDER BY clock DESC LIMIT 1",
                    [&lane],
                )?;
                if let Some((_, line)) = order.first() {
                    apply::order(conn, line)?;
                }
            }
            for project in &projects {
                tally(conn, "project", project, &mut result)?;
            }
            for (entity, id) in &items {
                tally(conn, entity, id, &mut result)?;
            }
        }
        conn.execute_batch(
            "DELETE FROM task_change WHERE task_id IN (SELECT task_id FROM temp.kept_history);
             INSERT INTO task_change SELECT * FROM temp.kept_history WHERE task_id IN (SELECT id FROM task);
             DELETE FROM attachment WHERE task_id IN (SELECT task_id FROM temp.kept_attachments);
             INSERT INTO attachment SELECT * FROM temp.kept_attachments WHERE task_id IN (SELECT id FROM task);
             INSERT INTO task_time_entry SELECT * FROM temp.kept_timer WHERE task_id IN
             (SELECT id FROM task WHERE status != 'done' AND archived_at IS NULL);
             DROP TABLE temp.kept_timer; DROP TABLE temp.kept_attachments; DROP TABLE temp.kept_history; DROP TABLE temp.rebuilt;",
        )?;

        // Every clock the discarded lines moved goes back to what the feed still holds.
        for (entity, id) in &touched {
            conn.execute("DELETE FROM field_clock WHERE entity = ?1 AND entity_id = ?2", params![entity, id])?;
            let mut statement =
                conn.prepare("SELECT op, field, clock FROM change_feed WHERE entity = ?1 AND entity_id = ?2")?;
            let rows: Vec<(String, String, String)> = statement
                .query_map(params![entity, id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                .collect::<Result<_, _>>()?;
            for (op, field, clock) in rows {
                feed::bump_clock(conn, entity, id, &feed::clock_key(&op, &field), &clock)?;
            }
        }

        for (_, line) in &ours {
            let shown = match line.op.as_str() {
                "create" => Shown::text("created", "", ""),
                "delete" => Shown::text("deleted", "", ""),
                "set" => apply::shown(conn, line).unwrap_or_else(|_| Shown::raw(line)),
                _ => Shown::raw(line),
            };
            apply::record(conn, line, "discarded", shown, REASON)?;
        }
        Ok(result)
    })
}

/// Puts back what one change did.
fn undo(conn: &Connection, line: &Line) -> Result<(), CoreError> {
    let back = Line { old: line.new.clone(), new: line.old.clone(), ..line.clone() };
    match line.op.as_str() {
        // A task's status follows its lane, which has its own line.
        "set" if line.entity == "task" && line.field == "status" => Ok(()),
        "set" => apply::set(conn, &back, &mut Summary::default()),
        "order" => apply::order(conn, &back),
        "archive" | "restore" => apply::archive(conn, line, line.op == "restore"),
        "create" => {
            conn.execute(&format!("DELETE FROM {} WHERE id = ?1", apply::table(&line.entity)?), [&line.entity_id])?;
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Counts a deleted item as built again, or not.
fn tally(conn: &Connection, entity: &str, id: &str, result: &mut Discarded) -> Result<(), CoreError> {
    if apply::exists(conn, entity, id)? {
        result.restored += 1;
    } else {
        result.not_restored += 1;
    }
    Ok(())
}

/// The name of something in a project still here that the feed has no create for: it can't be built
/// again from the feed, so the project isn't taken down to try.
fn older_than_feed(conn: &Connection, project: &str) -> Result<Option<String>, CoreError> {
    let created = |entity: &str, id: &str| -> Result<bool, CoreError> {
        Ok(conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM change_feed WHERE entity = ?1 AND entity_id = ?2 AND op = 'create')",
            params![entity, id],
            |row| row.get(0),
        )?)
    };
    let Some(name) = conn
        .query_row("SELECT name FROM project WHERE id = ?1", [project], |row| row.get::<_, String>(0))
        .optional()?
    else {
        return Ok(None);
    };
    if !created("project", project)? {
        return Ok(Some(format!("Project {name}")));
    }
    for (entity, sql) in [
        ("lane", "SELECT id, name FROM lane WHERE project_id = ?1"),
        ("label", "SELECT id, name FROM label WHERE project_id = ?1"),
        ("module", "SELECT id, name FROM module WHERE project_id = ?1"),
        ("cycle", "SELECT id, name FROM cycle WHERE project_id = ?1"),
        ("task", "SELECT id, title FROM task WHERE project_id = ?1"),
    ] {
        let mut statement = conn.prepare(sql)?;
        let rows: Vec<(String, String)> =
            statement.query_map([project], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<Result<_, _>>()?;
        for (id, name) in rows {
            if !created(entity, &id)? {
                return Ok(Some(format!("{} {name}", if entity == "task" { "Work item" } else { entity })));
            }
        }
    }
    Ok(None)
}

/// Feed rows as change lines, with their `seq`.
fn lines(conn: &Connection, filter: &str, values: impl rusqlite::Params) -> Result<Vec<(i64, Line)>, CoreError> {
    let sql = format!(
        "SELECT seq, origin, clock, at, device, actor, entity, entity_id, project_id, op, field, old, new
         FROM change_feed WHERE {filter}"
    );
    let mut statement = conn.prepare(&sql)?;
    let rows = statement.query_map(values, |row| {
        let seq: i64 = row.get(0)?;
        let origin: String = row.get(1)?;
        let device: String = row.get(4)?;
        let value = |text: String| serde_json::from_str::<Value>(&text).unwrap_or(Value::Null);
        Ok((
            seq,
            Line {
                id: if origin.is_empty() { format!("{device}:{seq}") } else { origin },
                clock: row.get(2)?,
                at: row.get(3)?,
                device,
                actor: row.get(5)?,
                entity: row.get(6)?,
                entity_id: row.get(7)?,
                project_id: row.get(8)?,
                op: row.get(9)?,
                field: row.get(10)?,
                old: value(row.get(11)?),
                new: value(row.get(12)?),
            },
        ))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate::model::{PinKind, TaskItem, TaskStatus};
    use crate::store::{IN_MEMORY, ProjectStore};

    fn store() -> Arc<ProjectStore> {
        let store = ProjectStore::open(IN_MEMORY.into()).unwrap();
        store.set_actor("cli");
        store
    }

    fn sync(from: &ProjectStore, to: &ProjectStore) -> crate::apply::Summary {
        let lines = from.changes_for(0, 100_000, &to.device().unwrap(), "").unwrap();
        to.apply_changes(&lines).unwrap()
    }

    /// The newest change number in a store's feed.
    fn end(store: &ProjectStore) -> i64 {
        store.changes_for(0, 100_000, "", "").unwrap().iter().filter_map(|line| line["seq"].as_i64()).max().unwrap_or(0)
    }

    fn tick() {
        std::thread::sleep(std::time::Duration::from_millis(3));
    }

    fn lane(store: &ProjectStore, project_id: &str, status: TaskStatus) -> String {
        store.lanes(project_id.into()).unwrap().into_iter().find(|lane| lane.status == status).unwrap().id
    }

    fn tasks(store: &ProjectStore, project_id: &str) -> Vec<TaskItem> {
        store.tasks(project_id.into()).unwrap()
    }

    fn outcomes(store: &ProjectStore, task_id: &str) -> Vec<String> {
        let connection = store.tests_connection();
        let mut statement =
            connection.prepare("SELECT outcome FROM task_change WHERE task_id = ?1 ORDER BY seq").unwrap();
        statement.query_map([task_id], |row| row.get(0)).unwrap().map(Result::unwrap).collect()
    }

    /// A board on A, copied to B by a sync.
    fn shared() -> (Arc<ProjectStore>, Arc<ProjectStore>, String) {
        let (a, b) = (store(), store());
        let project = a.create_project("Web".into()).unwrap();
        let bug = a.create_label(project.id.clone(), "Bug".into(), "red".into()).unwrap();
        let todo = lane(&a, &project.id, TaskStatus::Todo);
        let first = a.create_task(todo.clone(), "First".into(), false).unwrap();
        a.create_task(todo, "Second".into(), false).unwrap();
        a.set_task_labels(first.id.clone(), vec![bug.id]).unwrap();
        a.pin_item(PinKind::Task, first.id).unwrap();
        sync(&a, &b);
        assert_eq!(tasks(&a, &project.id), tasks(&b, &project.id));
        (a, b, project.id)
    }

    #[test]
    fn edits_made_away_are_taken_back_and_never_sent() {
        let (a, b, project) = shared();
        let after = end(&b);
        tick();
        let mut first = tasks(&b, &project)[0].clone();
        let id = first.id.clone();
        first.title = "Renamed away".into();
        b.update_task(first).unwrap();
        b.move_task(id.clone(), lane(&b, &project, TaskStatus::Doing), 0).unwrap();
        b.set_task_labels(id.clone(), vec![]).unwrap();
        b.archive_task(tasks(&b, &project)[1].id.clone()).unwrap();
        b.create_task(lane(&b, &project, TaskStatus::Todo), "New away".into(), false).unwrap();
        assert_ne!(tasks(&a, &project), tasks(&b, &project));

        let result = b.discard_changes(after).unwrap();
        assert_eq!((result.not_restored, result.restored), (0, 0), "{result:?}");
        assert!(result.discarded >= 5, "{result:?}");
        assert_eq!(tasks(&a, &project), tasks(&b, &project));
        assert_eq!(end(&b), after, "nothing of it is left to send");
        assert!(sync(&b, &a).applied == 0);
        assert!(outcomes(&b, &id).iter().any(|outcome| outcome == "discarded"));

        // The clocks went back too: A's next edit of the same field lands on B.
        tick();
        let mut first = tasks(&a, &project).into_iter().find(|task| task.id == id).unwrap();
        first.title = "Renamed on A".into();
        a.update_task(first).unwrap();
        let summary = sync(&a, &b);
        assert_eq!((summary.applied, summary.older), (1, 0), "{summary:?}");
        assert_eq!(tasks(&a, &project), tasks(&b, &project));
    }

    #[test]
    fn a_parent_deleted_away_comes_back_with_its_children() {
        let (a, b, project) = shared();
        let [first, second] = &tasks(&a, &project)[..] else { panic!() };
        tick();
        a.update_task(TaskItem { parent_id: Some(first.id.clone()), ..second.clone() }).unwrap();
        sync(&a, &b);
        let after = end(&b);
        tick();
        b.delete_task(first.id.clone()).unwrap();
        assert_eq!(tasks(&b, &project)[0].parent_id, None);

        let result = b.discard_changes(after).unwrap();
        assert_eq!(result.not_restored, 0, "{result:?}");
        assert_eq!(tasks(&a, &project), tasks(&b, &project));
    }

    #[test]
    fn discarding_a_new_task_that_later_set_its_parent_leaves_no_unrestored_lines() {
        let (a, b, project) = shared();
        let parent = tasks(&b, &project)[0].clone();
        let after = end(&b);
        tick();
        let child = b.create_task(parent.lane_id.clone(), "New child".into(), false).unwrap();
        tick();
        b.update_task(TaskItem { parent_id: Some(parent.id.clone()), ..child }).unwrap();

        let result = b.discard_changes(after).unwrap();
        assert_eq!(result.not_restored, 0, "{result:?}");
        let remaining: Vec<_> = tasks(&b, &project).into_iter().map(|t| (t.id, t.title, t.parent_id)).collect();
        let expected: Vec<_> = tasks(&a, &project).into_iter().map(|t| (t.id, t.title, t.parent_id)).collect();
        assert_eq!(remaining, expected);
    }

    #[test]
    fn logged_time_goes_and_comes_back_with_its_task() {
        let (a, b, project) = shared();
        let ids: Vec<String> = tasks(&a, &project).into_iter().map(|task| task.id).collect();
        a.log_time(ids[0].clone(), 60, String::new()).unwrap();
        sync(&a, &b);
        let after = end(&b);
        let kept = b.time_entries(ids[0].clone()).unwrap();
        tick();
        b.start_timer(ids[1].clone(), String::new()).unwrap();
        b.log_time(ids[0].clone(), 5, String::new()).unwrap();
        b.delete_task(ids[0].clone()).unwrap();
        // Deleting a label too builds the whole project again, under the running timer.
        b.delete_label(b.labels(project.clone()).unwrap()[0].id.clone()).unwrap();

        b.discard_changes(after).unwrap();
        assert_eq!(b.time_entries(ids[0].clone()).unwrap(), kept);
        assert!(b.time_entries(ids[1].clone()).unwrap()[0].ended_at.is_none());
    }

    #[test]
    fn a_project_deleted_away_comes_back_whole() {
        let (a, b, project) = shared();
        let after = end(&b);
        tick();
        b.delete_project(project.clone()).unwrap();
        assert!(b.projects(true).unwrap().is_empty());

        let result = b.discard_changes(after).unwrap();
        assert_eq!((result.discarded, result.restored, result.not_restored), (1, 1, 0), "{result:?}");
        assert_eq!(a.projects(true).unwrap(), b.projects(true).unwrap());
        assert_eq!(tasks(&a, &project), tasks(&b, &project));
        assert_eq!(a.labels(project.clone()).unwrap(), b.labels(project.clone()).unwrap());
        assert_eq!(b.pins(project.clone()).unwrap().len(), 1);
        assert_eq!(end(&b), after);

        tick();
        let mut second = tasks(&a, &project)[1].clone();
        second.title = "Edited on A".into();
        a.update_task(second).unwrap();
        let summary = sync(&a, &b);
        assert_eq!((summary.applied, summary.older, summary.refused), (1, 0, 0), "{summary:?}");
        assert_eq!(tasks(&a, &project), tasks(&b, &project));
    }

    #[test]
    fn a_task_deleted_away_comes_back_with_its_pin() {
        let (a, b, project) = shared();
        let after = end(&b);
        let first = tasks(&b, &project)[0].id.clone();
        tick();
        b.delete_task(first.clone()).unwrap();
        let result = b.discard_changes(after).unwrap();
        assert_eq!((result.restored, result.not_restored), (2, 0), "{result:?}");
        assert_eq!(tasks(&a, &project), tasks(&b, &project));
        assert_eq!(b.pins(project).unwrap().len(), 1);
    }

    #[test]
    fn a_lane_deleted_away_rebuilds_its_project_and_keeps_history() {
        let (a, b, project) = shared();
        let review = a.create_lane(project.clone(), "Review".into(), TaskStatus::Doing).unwrap();
        sync(&a, &b);
        let first = tasks(&b, &project)[0].id.clone();
        let before = outcomes(&b, &first).len();
        let after = end(&b);
        tick();
        b.delete_lane(review.id.clone(), lane(&b, &project, TaskStatus::Todo)).unwrap();
        let result = b.discard_changes(after).unwrap();
        assert_eq!((result.restored, result.not_restored), (1, 0), "{result:?}");
        assert_eq!(a.lanes(project.clone()).unwrap(), b.lanes(project.clone()).unwrap());
        assert_eq!(tasks(&a, &project), tasks(&b, &project));
        assert_eq!(outcomes(&b, &first).len(), before, "its History stays");
    }

    #[test]
    fn it_refuses_once_other_devices_changes_came_in_after() {
        let (a, b, project) = shared();
        let after = end(&b);
        tick();
        let mut first = tasks(&b, &project)[0].clone();
        first.title = "Away".into();
        b.update_task(first).unwrap();
        tick();
        let mut second = tasks(&a, &project)[1].clone();
        second.title = "On A".into();
        a.update_task(second).unwrap();
        sync(&a, &b);
        let error = b.discard_changes(after).unwrap_err().to_string();
        assert!(error.contains("came in after"), "{error}");
        assert_eq!(b.discard_changes(end(&b)).unwrap().discarded, 0, "nothing after the end");
    }
}
