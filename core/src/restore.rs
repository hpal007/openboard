//! Restoring a History entry: the value it set becomes the value again, as a new local edit.
//!
//! Every write goes through the store's own methods, so the usual checks apply (a label of the
//! task's project, a lane that still exists) and the restore is in the change feed with a fresh
//! clock: newer than anything other devices have, so it wins there too. Entries recorded before raw
//! values were kept are read back from what History shows (a lane or label by its name).

use rusqlite::{OptionalExtension, params};
use serde_json::Value;

use crate::apply::{from_value, to_map, with_field};
use crate::db;
use crate::error::CoreError;
use crate::feed::{self, Target};
use crate::model::{
    Cycle, ItemLink, Lane, Module, OutsideLink, Pin, Priority, Project, TaskItem, TaskKind, TaskLabel, TaskStatus,
    TimeEntry,
};
use crate::store::ProjectStore;

struct Entry {
    field: String,
    shown: String,
    raw: Value,
    old_raw: Value,
}

fn raw(text: String) -> Value {
    if text.is_empty() { Value::Null } else { serde_json::from_str(&text).unwrap_or(Value::Null) }
}

pub(crate) fn restore(store: &ProjectStore, change: &str) -> Result<(), CoreError> {
    let refused = || CoreError::invalid(format!("'{change}' isn't a History entry (t12 or e12)."));
    let seq: i64 = change.get(1..).and_then(|seq| seq.parse().ok()).ok_or_else(refused)?;
    match change.chars().next() {
        Some('t') => restore_task_entry(store, seq),
        Some('e') => restore_item_entry(store, seq),
        _ => Err(refused()),
    }
}

fn restore_task_entry(store: &ProjectStore, seq: i64) -> Result<(), CoreError> {
    let found = store
        .connection()
        .query_row("SELECT task_id, field, new_value, new_raw FROM task_change WHERE seq = ?1", [seq], |row| {
            Ok((row.get::<_, String>(0)?, row.get(1)?, row.get(2)?, row.get::<_, String>(3)?))
        })
        .optional()?;
    let (task_id, field, shown, new_raw) = found.ok_or_else(|| CoreError::not_found(&format!("t{seq}")))?;
    let entry = Entry { field, shown, raw: raw(new_raw), old_raw: Value::Null };
    let task = db::task(&store.connection(), &task_id)?;
    let text = || entry.raw.as_str().map(str::to_string).unwrap_or_else(|| entry.shown.clone());
    let optional = || Some(text()).filter(|text| !text.is_empty());
    match entry.field.as_str() {
        "title" => edit(store, TaskItem { title: text(), ..task }),
        "notes" => edit(store, TaskItem { notes: text(), ..task }),
        "due date" => edit(store, TaskItem { due_date: optional(), ..task }),
        "commit ID" => edit(store, TaskItem { commit_id: optional(), ..task }),
        "type" => edit(store, TaskItem { kind: kind(&entry)?, ..task }),
        "priority" => edit(store, TaskItem { priority: priority(&entry)?, ..task }),
        "module" => {
            let module_id = named_id(store, &entry, &task.project_id, "module")?;
            edit(store, TaskItem { module_id, ..task })
        }
        "cycle" => {
            let cycle_id = named_id(store, &entry, &task.project_id, "cycle")?;
            edit(store, TaskItem { cycle_id, ..task })
        }
        "parent" => {
            let parent_id = parent_id(store, &entry, &task.project_id)?;
            edit(store, TaskItem { parent_id, ..task })
        }
        "status" => {
            let lane = named_id(store, &entry, &task.project_id, "lane")?
                .ok_or_else(|| CoreError::invalid("That lane isn't here any more."))?;
            store.move_task(task.id, lane, 0).map(drop)
        }
        "labels" => {
            let ids: Vec<String> = match &entry.raw {
                Value::Array(_) => from_value(entry.raw.clone(), "list of labels")?,
                _ => {
                    let labels = store.labels(task.project_id.clone())?;
                    let names: Vec<&str> = entry.shown.split(", ").filter(|name| !name.is_empty()).collect();
                    labels.into_iter().filter(|label| names.contains(&label.name.as_str())).map(|l| l.id).collect()
                }
            };
            let here: Vec<String> = store.labels(task.project_id.clone())?.into_iter().map(|label| label.id).collect();
            store.set_task_labels(task.id, ids.into_iter().filter(|id| here.contains(id)).collect()).map(drop)
        }
        "archived" => store.archive_task(task.id).map(drop),
        "restored" => store.restore_task(task.id).map(drop),
        // A task another device deleted is kept here archived: restoring brings it back, there too.
        "deleted" => bring_back_task(store, task),
        other => Err(CoreError::invalid(format!("A '{other}' entry has nothing to restore."))),
    }
}

fn edit(store: &ProjectStore, task: TaskItem) -> Result<(), CoreError> {
    store.update_task(task).map(drop)
}

fn kind(entry: &Entry) -> Result<TaskKind, CoreError> {
    if let Ok(kind) = serde_json::from_value(entry.raw.clone()) {
        return Ok(kind);
    }
    [TaskKind::Task, TaskKind::Bug, TaskKind::Feature, TaskKind::Improvement]
        .into_iter()
        .find(|kind| kind.display() == entry.shown)
        .ok_or_else(|| CoreError::invalid(format!("'{}' isn't a type.", entry.shown)))
}

fn priority(entry: &Entry) -> Result<Priority, CoreError> {
    if let Ok(priority) = serde_json::from_value(entry.raw.clone()) {
        return Ok(priority);
    }
    [Priority::NoPriority, Priority::Low, Priority::Medium, Priority::High, Priority::Urgent]
        .into_iter()
        .find(|priority| priority.display() == entry.shown)
        .ok_or_else(|| CoreError::invalid(format!("'{}' isn't a priority.", entry.shown)))
}

/// A lane, module, or cycle of the project: by its id when the entry kept one, otherwise by the
/// name History shows. `None` for an entry that cleared it.
fn named_id(store: &ProjectStore, entry: &Entry, project_id: &str, entity: &str) -> Result<Option<String>, CoreError> {
    let connection = store.connection();
    let id = match &entry.raw {
        Value::String(id) => Some(id.clone()),
        _ if entry.shown.is_empty() => return Ok(None),
        _ => connection
            .query_row(
                &format!("SELECT id FROM {entity} WHERE project_id = ?1 AND name = ?2 ORDER BY sort_order LIMIT 1"),
                params![project_id, entry.shown],
                |row| row.get(0),
            )
            .optional()?,
    };
    let Some(id) = id else { return Err(CoreError::invalid(format!("That {entity} isn't here any more."))) };
    let here: Option<String> = connection
        .query_row(&format!("SELECT project_id FROM {entity} WHERE id = ?1"), [&id], |row| row.get(0))
        .optional()?;
    match here {
        Some(project) if project == project_id => Ok(Some(id)),
        _ => Err(CoreError::invalid(format!("That {entity} isn't here any more."))),
    }
}

/// The parent an entry set, by its id. `None` for an entry that cleared it.
fn parent_id(store: &ProjectStore, entry: &Entry, project_id: &str) -> Result<Option<String>, CoreError> {
    let Value::String(id) = &entry.raw else { return Ok(None) };
    match db::task(&store.connection(), id) {
        Ok(parent) if parent.project_id == project_id => Ok(Some(id.clone())),
        _ => Err(CoreError::invalid("That parent isn't here any more.")),
    }
}

fn restore_item_entry(store: &ProjectStore, seq: i64) -> Result<(), CoreError> {
    let found = store
        .connection()
        .query_row(
            "SELECT entity, entity_id, field, new_value, new_raw, old_raw FROM entity_change WHERE seq = ?1",
            [seq],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                ))
            },
        )
        .optional()?;
    let (entity, id, field, shown, new_raw, old_raw) = found.ok_or_else(|| CoreError::not_found(&format!("e{seq}")))?;
    let entry = Entry { field, shown, raw: raw(new_raw), old_raw: raw(old_raw) };
    let exists = !to_map_of(store, &entity, &id).is_empty();
    match (entity.as_str(), entry.field.as_str()) {
        ("project", "archived") => store.set_project_archived(id, true).map(drop),
        ("project", "restored") if exists => store.set_project_archived(id, false).map(drop),
        ("module", "archived" | "restored") if exists => {
            store.set_module_archived(id, entry.field == "archived").map(drop)
        }
        ("project", "deleted") if exists => bring_back_project(store, &id),
        (_, "deleted") if exists => Err(CoreError::invalid(format!("That {entity} is here already."))),
        ("project" | "task", "deleted") => {
            Err(CoreError::invalid(format!("A {entity} deleted here is gone for good; archiving keeps them.")))
        }
        (_, "deleted") => recreate(store, &entity, entry.old_raw),
        _ if !exists => Err(CoreError::invalid(format!("That {entity} isn't here any more."))),
        (_, field) => set_field(store, &entity, &id, field, &entry.raw),
    }
}

fn to_map_of(store: &ProjectStore, entity: &str, id: &str) -> serde_json::Map<String, Value> {
    let connection = store.connection();
    match entity {
        "project" => db::project(&connection, id).map(|row| to_map(&row)),
        "lane" => db::lane(&connection, id).map(|row| to_map(&row)),
        "label" => db::label(&connection, id).map(|row| to_map(&row)),
        "cycle" => db::cycle(&connection, id).map(|row| to_map(&row)),
        "module" => db::module(&connection, id).map(|row| to_map(&row)),
        "task" => db::task(&connection, id).map(|row| to_map(&row)),
        "link" => db::item_link(&connection, id).map(|row| to_map(&row)),
        "outside" => db::outside_link(&connection, id).map(|row| to_map(&row)),
        "time" => db::time_entry(&connection, id).map(|row| to_map(&row)),
        _ => db::pins(&connection, None)
            .map(|pins| pins.into_iter().find(|pin| pin.id == id).map(|pin| to_map(&pin)).unwrap_or_default()),
    }
    .unwrap_or_default()
}

/// A field of a project, lane, label, cycle, or module, through the method the apps use for it.
fn set_field(store: &ProjectStore, entity: &str, id: &str, field: &str, value: &Value) -> Result<(), CoreError> {
    let connection = store.connection();
    match entity {
        "project" => {
            let project: Project = with_field(&db::project(&connection, id)?, field, value, "project")?;
            drop(connection);
            store.update_project(project).map(drop)
        }
        "lane" => {
            let lane: Lane = with_field(&db::lane(&connection, id)?, field, value, "lane")?;
            let saved = db::lane(&connection, id)?;
            drop(connection);
            if lane.status != saved.status {
                store.set_lane_status(lane.id.clone(), lane.status)?;
            }
            store.rename_lane(lane.id, lane.name).map(drop)
        }
        "label" => {
            let label: TaskLabel = with_field(&db::label(&connection, id)?, field, value, "label")?;
            drop(connection);
            store.update_label(label).map(drop)
        }
        "cycle" => {
            let cycle: Cycle = with_field(&db::cycle(&connection, id)?, field, value, "cycle")?;
            drop(connection);
            store.update_cycle(cycle).map(drop)
        }
        "module" => {
            let module: Module = with_field(&db::module(&connection, id)?, field, value, "module")?;
            drop(connection);
            store.update_module(module).map(drop)
        }
        "time" => {
            let entry: TimeEntry = with_field(&db::time_entry(&connection, id)?, field, value, "time")?;
            if entry.ended_at.is_none() || entry.seconds <= 0 {
                return Err(CoreError::invalid("Time entry must be finished with positive duration."));
            }
            db::upsert_time_entry(&connection, &entry)
        }
        other => Err(CoreError::invalid(format!("A {other}'s '{field}' has nothing to restore."))),
    }
}

/// A lane, label, cycle, module, pin, link, or time entry deleted here, from the copy its History entry kept.
fn recreate(store: &ProjectStore, entity: &str, row: Value) -> Result<(), CoreError> {
    if row.is_null() {
        return Err(CoreError::invalid("This entry kept no copy to bring back."));
    }
    let connection = store.connection();
    // A link belongs to its task's project.
    let task_id = row["task_id"].as_str().or(row["source_item"].as_str());
    let project_id = match task_id {
        Some(task_id) => {
            db::task(&connection, task_id)
                .map_err(|_| CoreError::invalid("Its work item isn't here any more."))?
                .project_id
        }
        None => row["project_id"].as_str().unwrap_or_default().to_string(),
    };
    if db::project(&connection, &project_id).is_err() {
        return Err(CoreError::invalid("Its project isn't here any more."));
    }
    match entity {
        "lane" => {
            let lane: Lane = from_value(row, "lane")?;
            if lane.status == TaskStatus::Backlog {
                return Err(CoreError::invalid("A project has one backlog."));
            }
            db::upsert_lane(&connection, &lane)
        }
        "label" => db::upsert_label(&connection, &from_value::<TaskLabel>(row, "label")?),
        "cycle" => db::upsert_cycle(&connection, &from_value::<Cycle>(row, "cycle")?),
        "module" => db::upsert_module(&connection, &from_value::<Module>(row, "module")?),
        "pin" => {
            let pin: Pin = from_value(row, "pin")?;
            drop(connection);
            store.pin_item(pin.kind, pin.item_id).map(drop)
        }
        "link" => {
            let link: ItemLink = from_value(row, "link")?;
            crate::store::check_new_link(&connection, &link)?;
            db::upsert_item_link(&connection, &link)
        }
        "outside" => {
            let link: OutsideLink = from_value(row, "outside link")?;
            drop(connection);
            store.reconnect(link)
        }
        "time" => db::upsert_time_entry(&connection, &from_value::<TimeEntry>(row, "time entry")?),
        other => Err(CoreError::invalid(format!("A deleted {other} can't come back."))),
    }
}

/// A task that another device deleted for good comes back there too: its whole row goes out as a
/// new `create` (with its labels), which that device takes as a new item and a device that kept it
/// takes field by field. Then it leaves the archive here, as a new edit.
fn bring_back_task(store: &ProjectStore, task: TaskItem) -> Result<(), CoreError> {
    let actor = store.current_actor();
    let connection = store.connection();
    db::in_write(&connection, || {
        let restored = TaskItem { archived_at: None, ..task.clone() };
        resend_task(&connection, &restored)?;
        resend_links(&connection, &[&restored.id])?;
        db::upsert_task(&connection, &restored)?;
        let change = crate::model::TaskChange {
            task_id: task.id.clone(),
            at: db::now_millis(),
            field: "restored".into(),
            old_value: String::new(),
            new_value: String::new(),
            actor: actor.clone(),
            outcome: String::new(),
            seq: 0,
        };
        db::record_change(&connection, &change, true)
    })
}

fn resend_task(connection: &rusqlite::Connection, task: &TaskItem) -> Result<(), CoreError> {
    let target = Target { entity: "task", id: &task.id, project_id: &task.project_id };
    feed::record_row(connection, &target, None, task, &[])?;
    feed::record_labels(connection, &target, Vec::new(), task.label_ids.clone())
}

/// Links and logged time of `task_ids` went with them there; they go out after the tasks, so both ends are there.
fn resend_links(connection: &rusqlite::Connection, task_ids: &[&str]) -> Result<(), CoreError> {
    let mut sent = std::collections::HashSet::new();
    let links = task_ids.iter().map(|id| db::item_links(connection, Some(id))).collect::<Result<Vec<_>, _>>()?;
    for link in links.into_iter().flatten().filter(|link| sent.insert(link.id.clone())) {
        let project_id = db::task(connection, &link.source_item)?.project_id;
        let target = Target { entity: "link", id: &link.id, project_id: &project_id };
        feed::record_row(connection, &target, None, &link, &[])?;
    }
    for id in task_ids {
        for link in db::outside_links(connection, Some(id), None)? {
            let project_id = db::task(connection, id)?.project_id;
            let target = Target { entity: "outside", id: &link.id, project_id: &project_id };
            feed::record_row(connection, &target, None, &link, &[])?;
        }
        for entry in db::time_entries(connection, Some(id))?.iter().filter(|entry| entry.ended_at.is_some()) {
            let project_id = db::task(connection, id)?.project_id;
            let target = Target { entity: "time", id: &entry.id, project_id: &project_id };
            feed::record_row(connection, &target, None, entry, &[])?;
        }
    }
    Ok(())
}

/// A project another device deleted (and with it its lanes, labels, modules, and tasks) comes back
/// there whole, the same way as a task.
fn bring_back_project(store: &ProjectStore, id: &str) -> Result<(), CoreError> {
    let connection = store.connection();
    db::in_write(&connection, || {
        let project = Project { archived: false, ..db::project(&connection, id)? };
        fn target<'a>(entity: &'a str, item_id: &'a str, project_id: &'a str) -> Target<'a> {
            Target { entity, id: item_id, project_id }
        }
        feed::record_row(&connection, &target("project", id, id), None, &project, &[])?;
        for lane in db::lanes(&connection, id)? {
            feed::record_row(&connection, &target("lane", &lane.id, id), None, &lane, &[])?;
        }
        for label in db::labels(&connection, id)? {
            feed::record_row(&connection, &target("label", &label.id, id), None, &label, &[])?;
        }
        for cycle in db::cycles(&connection, Some(id))? {
            feed::record_row(&connection, &target("cycle", &cycle.id, id), None, &cycle, &[])?;
        }
        for module in db::modules(&connection, Some(id))? {
            feed::record_row(&connection, &target("module", &module.id, id), None, &module, &[])?;
        }
        let tasks: Vec<TaskItem> =
            db::all_tasks(&connection)?.into_iter().filter(|task| task.project_id == id).collect();
        for task in &tasks {
            resend_task(&connection, task)?;
        }
        resend_links(&connection, &tasks.iter().map(|task| task.id.as_str()).collect::<Vec<_>>())?;
        for pin in db::pins(&connection, Some(id))? {
            feed::record_row(&connection, &target("pin", &pin.id, id), None, &pin, &[])?;
        }
        db::upsert_project(&connection, &project)
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;

    use super::*;
    use crate::store::IN_MEMORY;

    fn store() -> Arc<ProjectStore> {
        ProjectStore::open(IN_MEMORY.into()).unwrap()
    }

    fn sync(from: &ProjectStore, to: &ProjectStore) -> crate::apply::Summary {
        let lines = from.changes_for(0, 100_000, &to.device().unwrap(), "").unwrap();
        to.apply_changes(&lines).unwrap()
    }

    fn lane(store: &ProjectStore, project: &Project, status: TaskStatus) -> Lane {
        store.lanes(project.id.clone()).unwrap().into_iter().find(|lane| lane.status == status).unwrap()
    }

    fn tick() {
        std::thread::sleep(std::time::Duration::from_millis(3));
    }

    fn entry(store: &ProjectStore, task_id: &str, field: &str, new: &str) -> String {
        let change = store
            .task_history(task_id.into())
            .unwrap()
            .into_iter()
            .find(|change| change.field == field && change.new_value == new)
            .unwrap_or_else(|| panic!("no {field} entry to {new:?}"));
        format!("t{}", change.seq)
    }

    fn task(store: &ProjectStore, id: &str) -> TaskItem {
        db::task(&store.connection(), id).unwrap()
    }

    #[test]
    fn a_losing_edit_is_restored_and_wins_on_both_devices() {
        let (a, b) = (store(), store());
        let project = a.create_project("Web".into()).unwrap();
        let made = a.create_task(lane(&a, &project, TaskStatus::Todo).id, "Ship".into(), false).unwrap();
        sync(&a, &b);
        tick();
        a.update_task(TaskItem { title: "From A".into(), ..task(&a, &made.id) }).unwrap();
        tick();
        b.update_task(TaskItem { title: "From B".into(), ..task(&b, &made.id) }).unwrap();
        sync(&a, &b);
        sync(&b, &a);
        assert_eq!(task(&b, &made.id).title, "From B");

        // B kept A's title as `older`; restoring it is a new edit, newer than both.
        b.restore_change(entry(&b, &made.id, "title", "From A")).unwrap();
        sync(&b, &a);
        for store in [&a, &b] {
            assert_eq!(task(store, &made.id).title, "From A");
        }
        assert!(a.restore_change("t999999".into()).is_err());
        assert!(a.restore_change("x1".into()).is_err());
    }

    #[test]
    fn a_parent_can_be_set_back_and_cleared_again() {
        let a = store();
        let project = a.create_project("Web".into()).unwrap();
        let todo = lane(&a, &project, TaskStatus::Todo);
        let parent = a.create_task(todo.id.clone(), "Parent".into(), false).unwrap();
        let child = a.create_task(todo.id, "Child".into(), false).unwrap();
        a.update_task(TaskItem { parent_id: Some(parent.id.clone()), ..task(&a, &child.id) }).unwrap();
        a.update_task(TaskItem { parent_id: None, ..task(&a, &child.id) }).unwrap();

        a.restore_change(entry(&a, &child.id, "parent", "WEB-1")).unwrap();
        assert_eq!(task(&a, &child.id).parent_id.as_ref(), Some(&parent.id));
        a.restore_change(entry(&a, &child.id, "parent", "")).unwrap();
        assert_eq!(task(&a, &child.id).parent_id, None);

        let set = entry(&a, &child.id, "parent", "WEB-1");
        a.delete_task(parent.id).unwrap();
        assert!(a.restore_change(set).unwrap_err().to_string().contains("parent isn't here"));
    }

    #[test]
    fn restoring_a_lane_or_labels_still_works_after_they_are_renamed() {
        let a = store();
        let project = a.create_project("Web".into()).unwrap();
        let todo = lane(&a, &project, TaskStatus::Todo);
        let doing = lane(&a, &project, TaskStatus::Doing);
        let made = a.create_task(todo.id.clone(), "Ship".into(), false).unwrap();
        let bug = a.create_label(project.id.clone(), "Bug".into(), "red".into()).unwrap();
        a.set_task_labels(made.id.clone(), vec![bug.id.clone()]).unwrap();
        a.move_task(made.id.clone(), doing.id.clone(), 0).unwrap();
        a.set_task_labels(made.id.clone(), Vec::new()).unwrap();
        a.update_task(TaskItem { priority: Priority::High, ..task(&a, &made.id) }).unwrap();
        a.update_task(TaskItem { priority: Priority::Low, ..task(&a, &made.id) }).unwrap();

        a.rename_lane(doing.id.clone(), "Building".into()).unwrap();
        a.update_label(TaskLabel { name: "Defect".into(), ..bug.clone() }).unwrap();
        a.move_task(made.id.clone(), todo.id.clone(), 0).unwrap();

        a.restore_change(entry(&a, &made.id, "status", &doing.name)).unwrap();
        a.restore_change(entry(&a, &made.id, "labels", "Bug")).unwrap();
        a.restore_change(entry(&a, &made.id, "priority", "High")).unwrap();
        let restored = task(&a, &made.id);
        assert_eq!(restored.lane_id, doing.id);
        assert_eq!(restored.label_ids, [bug.id]);
        assert_eq!(restored.priority, Priority::High);
    }

    #[test]
    fn a_task_deleted_on_another_device_comes_back_with_labels_and_history_on_both() {
        let (a, b) = (store(), store());
        let project = a.create_project("Web".into()).unwrap();
        let made = a.create_task(lane(&a, &project, TaskStatus::Todo).id, "Ship".into(), false).unwrap();
        let bug = a.create_label(project.id.clone(), "Bug".into(), "red".into()).unwrap();
        a.set_task_labels(made.id.clone(), vec![bug.id.clone()]).unwrap();
        sync(&a, &b);
        tick();
        a.delete_task(made.id.clone()).unwrap();
        sync(&a, &b);
        assert_eq!(b.archived_tasks(project.id.clone()).unwrap().len(), 1);

        tick();
        b.restore_change(entry(&b, &made.id, "deleted", "")).unwrap();
        let back = task(&b, &made.id);
        assert_eq!((back.archived_at, &back.label_ids), (None, &vec![bug.id.clone()]));
        assert!(b.task_history(made.id.clone()).unwrap().iter().any(|change| change.field == "labels"));

        let summary = sync(&b, &a);
        assert_eq!(summary.refused, 0, "{summary:?}");
        let on_a = task(&a, &made.id);
        assert_eq!((on_a.title.as_str(), on_a.archived_at, &on_a.label_ids), ("Ship", None, &vec![bug.id]));
        assert_eq!(on_a.number, made.number);
    }

    #[test]
    fn a_project_deleted_on_another_device_comes_back_whole() {
        let (a, b) = (store(), store());
        let project = a.create_project("Web".into()).unwrap();
        let made = a.create_task(lane(&a, &project, TaskStatus::Todo).id, "Ship".into(), false).unwrap();
        let first = a.create_task(lane(&a, &project, TaskStatus::Todo).id, "First".into(), false).unwrap();
        // A link between two of its tasks goes out after both tasks.
        a.create_item_link(made.id.clone(), crate::model::LinkKind::Relates, Some(first.id.clone()), None).unwrap();
        a.create_label(project.id.clone(), "Bug".into(), "red".into()).unwrap();
        sync(&a, &b);
        tick();
        a.delete_project(project.id.clone()).unwrap();
        sync(&a, &b);
        assert!(db::project(&b.connection(), &project.id).unwrap().archived);

        let deleted: i64 = b
            .connection()
            .query_row("SELECT seq FROM entity_change WHERE entity = 'project' AND field = 'deleted'", [], |row| {
                row.get(0)
            })
            .unwrap();
        tick();
        b.restore_change(format!("e{deleted}")).unwrap();
        let summary = sync(&b, &a);
        assert_eq!(summary.refused, 0, "{summary:?}");
        for store in [&a, &b] {
            assert_eq!(store.item_links(None).unwrap().len(), 1, "the link between its tasks came back");
            assert!(!db::project(&store.connection(), &project.id).unwrap().archived);
            assert_eq!(store.labels(project.id.clone()).unwrap().len(), 1);
            assert_eq!(task(store, &made.id).title, "Ship");
        }
    }

    #[test]
    fn a_renamed_or_deleted_label_comes_back() {
        let a = store();
        let project = a.create_project("Web".into()).unwrap();
        let bug = a.create_label(project.id.clone(), "Bug".into(), "red".into()).unwrap();
        a.set_actor("tester");
        a.update_label(TaskLabel { name: "Defect".into(), ..bug.clone() }).unwrap();
        a.delete_label(bug.id.clone()).unwrap();
        let history = crate::agent::call(&a, "get_history", &json!({ "id": project.key, "actor": "tester" })).unwrap();
        let deleted = history["history"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["item"] == "label" && entry["field"] == "deleted")
            .unwrap()["change"]
            .as_str()
            .unwrap()
            .to_string();
        crate::agent::call(&a, "restore_change", &json!({ "change": deleted })).unwrap();
        assert_eq!(a.labels(project.id.clone()).unwrap()[0].name, "Defect");
        assert!(a.restore_change(deleted).is_err(), "it is here already");
    }

    #[test]
    fn an_edited_time_entry_field_comes_back() {
        let (a, b) = (store(), store());
        let project = a.create_project("Web".into()).unwrap();
        let todo = lane(&a, &project, TaskStatus::Todo);
        let task = a.create_task(todo.id, "Work".into(), false).unwrap();
        let _entry = a.log_time(task.id.clone(), 600, "Initial note".into()).unwrap();
        sync(&a, &b);

        // Overwrite the note via a merge import on b, then sync to a so a records an entity_change for `note`.
        let mut exported: serde_json::Value = serde_json::from_str(&b.export_json().unwrap()).unwrap();
        exported["time_entries"][0]["note"] = json!("Changed note");
        tick();
        b.import_json(exported.to_string(), crate::ImportMode::Merge).unwrap();
        sync(&b, &a);
        assert_eq!(a.time_entries(task.id.clone()).unwrap()[0].note, "Changed note");

        let history = crate::agent::call(&a, "get_history", &json!({ "id": project.key })).unwrap();
        let note_edit = history["history"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["item"] == "time" && row["field"] == "note")
            .unwrap()["change"]
            .as_str()
            .unwrap()
            .to_string();

        // Change note again on b and sync to a, then restore the earlier History entry on a.
        exported["time_entries"][0]["note"] = json!("Latest note");
        tick();
        b.import_json(exported.to_string(), crate::ImportMode::Merge).unwrap();
        sync(&b, &a);
        assert_eq!(a.time_entries(task.id.clone()).unwrap()[0].note, "Latest note");

        crate::agent::call(&a, "restore_change", &json!({ "change": note_edit })).unwrap();
        assert_eq!(a.time_entries(task.id).unwrap()[0].note, "Changed note");
    }
}
