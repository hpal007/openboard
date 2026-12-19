use std::collections::HashSet;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::db;
use crate::error::CoreError;
use crate::model::{
    AgentSession, Cycle, DEFAULT_PROJECT_ICON, ItemLink, Lane, LinkKind, Module, OutsideLink, PROJECT_COLORS, Pin,
    Project, TaskChange, TaskItem, TaskLabel, TaskStatus, normalize_agent, normalized_key, normalized_theme_colors,
    required_text, suggested_key, validate_cycle_dates, validate_date,
};

const FORMAT: &str = "openboard";
/// Version 2 added lanes, version 3 project keys, task numbers, labels, and five priorities,
/// version 4 task types, cycles, and modules, version 5 project themes, version 6 sidebar pins, version 7 task history, version 8 archived tasks,
/// version 9 the agent that holds a task, version 10 commit metadata, version 11 history actor, version 12 work item links,
/// version 13 History outcomes and outside links, version 14 archived modules.
/// Older files still import:
/// tasks land in lanes by status and get keys and numbers on the way in, and projects get the
/// default theme.
const VERSION: u32 = 14;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "lowercase")]
pub enum ImportMode {
    /// Deletes everything in the store, then loads the file.
    Replace,
    /// Adds items from the file and overwrites items that have the same id.
    Merge,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct ImportSummary {
    pub projects: u32,
    pub tasks: u32,
}

#[derive(Serialize, Deserialize)]
struct ExportFile {
    format: String,
    version: u32,
    exported_at: i64,
    projects: Vec<Project>,
    #[serde(default)]
    lanes: Vec<Lane>,
    #[serde(default)]
    labels: Vec<TaskLabel>,
    #[serde(default)]
    cycles: Vec<Cycle>,
    #[serde(default)]
    modules: Vec<Module>,
    tasks: Vec<TaskItem>,
    #[serde(default)]
    pins: Vec<Pin>,
    #[serde(default)]
    history: Vec<TaskChange>,
    #[serde(default)]
    links: Vec<ItemLink>,
    /// Version 13: tasks' links to items outside OpenBoard, made by connectors.
    #[serde(default)]
    outside_links: Vec<OutsideLink>,
}

pub(crate) fn export(connection: &Connection) -> Result<String, CoreError> {
    export_projects(connection, None)
}

/// Writes the same file shape with only `project_id` in it, so it imports like any other export.
pub(crate) fn export_project(connection: &Connection, project_id: &str) -> Result<String, CoreError> {
    db::project(connection, project_id)?;
    export_projects(connection, Some(project_id))
}

fn export_projects(connection: &Connection, only: Option<&str>) -> Result<String, CoreError> {
    let keep = |id: &str| only.is_none_or(|only| only == id);
    let exported_tasks: Vec<TaskItem> =
        db::all_tasks(connection)?.into_iter().filter(|t| keep(&t.project_id)).collect();
    let exported_task_ids: HashSet<&str> = exported_tasks.iter().map(|t| t.id.as_str()).collect();
    let history = db::task_changes(connection, None)?
        .into_iter()
        .filter(|c| exported_task_ids.contains(c.task_id.as_str()))
        // Entry numbers belong to this store; the file leaves them out.
        .map(|c| TaskChange { seq: 0, ..c })
        .collect();
    let links = db::item_links(connection, None)?
        .into_iter()
        .filter(|l| {
            exported_task_ids.contains(l.source_item.as_str())
                && l.target_item.as_deref().is_none_or(|t| exported_task_ids.contains(t))
        })
        .collect();
    let outside_links = db::outside_links(connection, None, None)?
        .into_iter()
        .filter(|l| exported_task_ids.contains(l.task_id.as_str()))
        .collect();
    let file = ExportFile {
        format: FORMAT.into(),
        version: VERSION,
        exported_at: db::now_millis(),
        projects: db::projects(connection, true)?.into_iter().filter(|p| keep(&p.id)).collect(),
        lanes: db::all_lanes(connection)?.into_iter().filter(|l| keep(&l.project_id)).collect(),
        labels: db::all_labels(connection)?.into_iter().filter(|l| keep(&l.project_id)).collect(),
        cycles: db::cycles(connection, only)?,
        modules: db::modules(connection, only)?,
        tasks: exported_tasks,
        pins: db::pins(connection, only)?,
        history,
        links,
        outside_links,
    };
    serde_json::to_string_pretty(&file).map_err(|error| CoreError::Storage { message: error.to_string() })
}

/// Before a replace empties the store: everything the file doesn't have is deleted, so the change feed
/// says so. A project's deletion covers its lanes, labels, cycles, modules, tasks, and pins.
fn record_replaced(connection: &Connection, file: &ExportFile) -> Result<(), CoreError> {
    let kept: HashSet<&str> = file
        .projects
        .iter()
        .map(|item| item.id.as_str())
        .chain(file.lanes.iter().map(|item| item.id.as_str()))
        .chain(file.labels.iter().map(|item| item.id.as_str()))
        .chain(file.cycles.iter().map(|item| item.id.as_str()))
        .chain(file.modules.iter().map(|item| item.id.as_str()))
        .chain(file.tasks.iter().map(|item| item.id.as_str()))
        .chain(file.pins.iter().map(|item| item.id.as_str()))
        .chain(file.links.iter().map(|item| item.id.as_str()))
        .chain(file.outside_links.iter().map(|item| item.id.as_str()))
        .collect();
    let kept_projects: HashSet<&str> = file.projects.iter().map(|project| project.id.as_str()).collect();
    for entity in ["project", "outside_link", "link", "pin", "task", "label", "cycle", "module", "lane"] {
        let sql = match entity {
            "project" => "SELECT id, id FROM project".to_string(),
            "link" => {
                "SELECT item_link.id, task.project_id FROM item_link JOIN task ON task.id = item_link.source_item"
                    .to_string()
            }
            "outside_link" => {
                "SELECT outside_link.id, task.project_id FROM outside_link JOIN task ON task.id = outside_link.task_id"
                    .to_string()
            }
            _ => format!("SELECT id, project_id FROM {entity}"),
        };
        let rows: Vec<(String, String)> =
            connection.prepare(&sql)?.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<Result<_, _>>()?;
        for (id, project_id) in rows {
            // Rows of a project that goes are covered by the project's own delete.
            if kept.contains(id.as_str()) || (entity != "project" && !kept_projects.contains(project_id.as_str())) {
                continue;
            }
            db::delete_row(connection, if entity == "outside_link" { "outside" } else { entity }, &id)?;
        }
    }
    Ok(())
}

pub(crate) fn import(connection: &mut Connection, json: &str, mode: ImportMode) -> Result<ImportSummary, CoreError> {
    let file: ExportFile = serde_json::from_str(json)
        .map_err(|error| CoreError::import(format!("This is not an OpenBoard export file ({error}).")))?;
    validate(&file)?;

    let transaction = db::write(connection)?;
    if mode == ImportMode::Replace {
        record_replaced(&transaction, &file)?;
        transaction.execute_batch(
            "DELETE FROM outside_link; DELETE FROM item_link; DELETE FROM task_change; DELETE FROM pin; DELETE FROM task; DELETE FROM label; \
             DELETE FROM cycle; DELETE FROM module; DELETE FROM lane; DELETE FROM project;",
        )?;
    }
    for (index, project) in file.projects.iter().enumerate() {
        let wanted = normalized_key(&project.key).unwrap_or_else(|_| suggested_key(&project.name));
        let placed = Project {
            key: db::unique_key(&transaction, &wanted, &project.id)?,
            // Version 8 files can mean no icon by an empty one; older ones never left it empty on purpose.
            icon: if file.version >= 8 {
                project.icon.trim().to_string()
            } else {
                non_empty_or(&project.icon, DEFAULT_PROJECT_ICON)
            },
            color: non_empty_or(&project.color, PROJECT_COLORS[index % PROJECT_COLORS.len()]),
            theme_colors: normalized_theme_colors(&project.theme_colors)
                .map_err(|_| CoreError::import(format!("Project '{}' has an invalid theme.", project.name)))?,
            theme_intensity: project.theme_intensity.clamp(0, 100),
            theme_grain: project.theme_grain.clamp(0, 100),
            ..project.clone()
        };
        db::upsert_project(&transaction, &placed)?;
    }
    for lane in &file.lanes {
        if !db::project_exists(&transaction, &lane.project_id)? {
            return Err(CoreError::import(format!(
                "Lane '{}' belongs to a project that is not in the file.",
                lane.name
            )));
        }
        db::upsert_lane(&transaction, lane)?;
    }
    for label in &file.labels {
        if !db::project_exists(&transaction, &label.project_id)? {
            return Err(CoreError::import(format!(
                "Label '{}' belongs to a project that is not in the file.",
                label.name
            )));
        }
        db::upsert_label(&transaction, label)?;
    }
    for cycle in &file.cycles {
        if !db::project_exists(&transaction, &cycle.project_id)? {
            return Err(CoreError::import(format!(
                "Cycle '{}' belongs to a project that is not in the file.",
                cycle.name
            )));
        }
        db::upsert_cycle(&transaction, cycle)?;
    }
    for module in &file.modules {
        if !db::project_exists(&transaction, &module.project_id)? {
            return Err(CoreError::import(format!(
                "Module '{}' belongs to a project that is not in the file.",
                module.name
            )));
        }
        db::upsert_module(&transaction, module)?;
    }
    for project in &file.projects {
        if db::lanes(&transaction, &project.id)?.is_empty() {
            db::insert_default_lanes(&transaction, &project.id)?;
        }
    }

    // Numbered tasks first, so tasks from older files get numbers above every number already in use.
    let (numbered, unnumbered): (Vec<&TaskItem>, Vec<&TaskItem>) = file.tasks.iter().partition(|t| t.number > 0);
    for task in &numbered {
        place_task(&transaction, task, task.number, file.version)?;
    }
    let project_ids: HashSet<&str> = file.tasks.iter().map(|task| task.project_id.as_str()).collect();
    for project_id in &project_ids {
        db::sync_next_number(&transaction, project_id)?;
    }
    for task in &unnumbered {
        let number = db::take_task_number(&transaction, &task.project_id)?;
        place_task(&transaction, task, number, file.version)?;
    }
    // A lane the file retypes to Done can finish tasks only the store had: their claims end too.
    transaction.execute(
        "UPDATE task SET agent_session = '', agent_claim = '' WHERE agent_session != '' AND (archived_at IS NOT NULL OR status = 'done' \
         OR lane_id IN (SELECT id FROM lane WHERE status = 'done'))",
        [],
    )?;
    // History of tasks in the file replaces what the store had for them.
    let with_history: HashSet<&str> = file.history.iter().map(|change| change.task_id.as_str()).collect();
    for task_id in &with_history {
        if db::task(&transaction, task_id).is_ok() {
            transaction.execute("DELETE FROM task_change WHERE task_id = ?1", [task_id])?;
        }
    }
    for change in &file.history {
        if with_history.contains(change.task_id.as_str()) && db::task(&transaction, &change.task_id).is_ok() {
            db::record_change(&transaction, change, false)?;
        }
    }
    // A pin whose item is missing or in another project is dropped, not an error. A pin for an item
    // that already has one replaces it.
    for pin in &file.pins {
        if db::project_of_item(&transaction, pin.kind, &pin.item_id).is_ok_and(|project| project == pin.project_id) {
            if let Some(existing) = db::pin_for_item(&transaction, pin.kind, &pin.item_id)?
                && existing.id != pin.id
            {
                db::delete_pin_for_item(&transaction, pin.kind, &pin.item_id)?;
            }
            db::upsert_pin(&transaction, pin)?;
        }
    }
    // Links whose source or target task is missing (or malformed) are dropped, not an error.
    for link in &file.links {
        if db::task(&transaction, &link.source_item).is_err() {
            continue;
        }
        let valid = match link.kind {
            LinkKind::Blocks | LinkKind::Relates => {
                link.target_ref.is_none()
                    && link
                        .target_item
                        .as_deref()
                        .is_some_and(|target| target != link.source_item && db::task(&transaction, target).is_ok())
            }
            LinkKind::Evidence => {
                link.target_item.is_none() && link.target_ref.as_deref().is_some_and(|r| !r.trim().is_empty())
            }
        };
        if valid {
            db::upsert_item_link(&transaction, link)?;
        }
    }
    // An outside link goes with its task; one whose task or outside item is taken here is dropped.
    for link in &file.outside_links {
        let Ok(connector) = normalize_agent(&link.connector) else { continue };
        let link = OutsideLink { connector, ..link.clone() };
        let saved = db::outside_link_by(&transaction, &link.connector, Some(&link.outside_id), Some(&link.task_id))?;
        let clash = saved.is_some_and(|saved| saved.id != link.id);
        if !clash && !link.outside_id.trim().is_empty() && db::task(&transaction, &link.task_id).is_ok() {
            db::upsert_outside_link(&transaction, &link)?;
        }
    }
    transaction.commit()?;

    Ok(ImportSummary { projects: file.projects.len() as u32, tasks: file.tasks.len() as u32 })
}

fn place_task(connection: &Connection, task: &TaskItem, number: i64, version: u32) -> Result<(), CoreError> {
    if !db::project_exists(connection, &task.project_id)? {
        return Err(CoreError::import(format!(
            "Task '{}' belongs to a project that is not in the file or the store.",
            task.title
        )));
    }
    let lane = lane_for(connection, task)?;
    let in_project = |project_id: &str| project_id == task.project_id;
    let cycle_id =
        task.cycle_id.clone().filter(|id| db::cycle(connection, id).is_ok_and(|c| in_project(&c.project_id)));
    let module_id =
        task.module_id.clone().filter(|id| db::module(connection, id).is_ok_and(|m| in_project(&m.project_id)));
    let mut placed =
        TaskItem { lane_id: lane.id, number, cycle_id, module_id, ..task.clone() }.with_status(lane.status);
    let existing = db::task(connection, &placed.id).ok();
    let live_claim = existing.as_ref().is_some_and(|saved| saved.agent_session.holds());
    // An older export cannot express an intentional unlink.
    if version < 10
        && let Some(saved) = existing
    {
        placed.commit_id = saved.commit_id;
        placed.commit_date = saved.commit_date;
    }
    db::upsert_task(connection, &placed)?;
    // `upsert_task` leaves the agent fields of a task already in the store alone. A claim live in the
    // store stays: the agent holding it is still at work. Otherwise the file's agent comes in, but no
    // longer working: a claim in a file is stale by nature, so it arrives handed back (idle).
    // Files before version 9 know nothing of agents: a task already in the store keeps its own.
    if !live_claim && version >= 9 {
        let (agent, session) = imported_claim(&placed);
        db::set_task_agent(connection, &placed.id, &agent, session, "")?;
    }
    let label_ids: Vec<String> = task
        .label_ids
        .iter()
        .filter(|id| db::label(connection, id).is_ok_and(|label| label.project_id == task.project_id))
        .cloned()
        .collect();
    db::set_task_labels(connection, &task.id, &label_ids)
}

/// The agent fields a task from a file may bring: a valid name, and a session that holds nothing.
fn imported_claim(task: &TaskItem) -> (String, AgentSession) {
    let Ok(agent) = normalize_agent(&task.agent) else { return (String::new(), AgentSession::None) };
    let finished = task.status == TaskStatus::Done || task.archived_at.is_some();
    let session = match task.agent_session {
        _ if finished => AgentSession::None,
        AgentSession::Working | AgentSession::Blocked => AgentSession::Idle,
        session => session,
    };
    (agent, session)
}

fn non_empty_or(value: &str, fallback: &str) -> String {
    if value.trim().is_empty() { fallback.to_string() } else { value.to_string() }
}

/// The task's own lane when it exists in the same project, else the first lane with the task's status.
fn lane_for(connection: &Connection, task: &TaskItem) -> Result<Lane, CoreError> {
    if let Ok(lane) = db::lane(connection, &task.lane_id)
        && lane.project_id == task.project_id
    {
        return Ok(lane);
    }
    if let Some(lane) = db::first_lane_with_status(connection, &task.project_id, task.status)? {
        return Ok(lane);
    }
    let lanes = match db::lanes(connection, &task.project_id)? {
        lanes if lanes.is_empty() => db::insert_default_lanes(connection, &task.project_id)?,
        lanes => lanes,
    };
    let fallback = lanes.iter().find(|lane| lane.status == task.status).unwrap_or(&lanes[0]);
    Ok(fallback.clone())
}

fn validate(file: &ExportFile) -> Result<(), CoreError> {
    if file.format != FORMAT {
        return Err(CoreError::import(format!("Unknown file format '{}'.", file.format)));
    }
    if file.version > VERSION {
        return Err(CoreError::import(format!(
            "This file was exported by a newer OpenBoard (format version {}).",
            file.version
        )));
    }
    let mut project_ids = HashSet::new();
    for project in &file.projects {
        required_text(&project.name, "Project name").map_err(as_import_error)?;
        if !project_ids.insert(project.id.as_str()) {
            return Err(CoreError::import(format!("Project id {} appears twice.", project.id)));
        }
    }
    let mut lane_ids = HashSet::new();
    for lane in &file.lanes {
        required_text(&lane.name, "Lane name").map_err(as_import_error)?;
        if !lane_ids.insert(lane.id.as_str()) {
            return Err(CoreError::import(format!("Lane id {} appears twice.", lane.id)));
        }
    }
    let mut label_ids = HashSet::new();
    for label in &file.labels {
        required_text(&label.name, "Label name").map_err(as_import_error)?;
        if !label_ids.insert(label.id.as_str()) {
            return Err(CoreError::import(format!("Label id {} appears twice.", label.id)));
        }
    }
    for cycle in &file.cycles {
        required_text(&cycle.name, "Cycle name").map_err(as_import_error)?;
        validate_cycle_dates(&cycle.start_date, &cycle.end_date).map_err(as_import_error)?;
    }
    for module in &file.modules {
        required_text(&module.name, "Module name").map_err(as_import_error)?;
    }
    let mut task_ids = HashSet::new();
    for task in &file.tasks {
        crate::model::validate_commit_metadata(task.commit_id.as_deref(), task.commit_date.as_deref())
            .map_err(as_import_error)?;
        required_text(&task.title, "Task title").map_err(as_import_error)?;
        if let Some(due_date) = &task.due_date {
            validate_date(due_date).map_err(as_import_error)?;
        }
        if !task_ids.insert(task.id.as_str()) {
            return Err(CoreError::import(format!("Task id {} appears twice.", task.id)));
        }
    }
    Ok(())
}

fn as_import_error(error: CoreError) -> CoreError {
    CoreError::import(error.to_string())
}

#[cfg(test)]
mod tests {
    use crate::model::{Priority, TaskStatus};
    use crate::store::{IN_MEMORY, ProjectStore};

    use super::*;

    fn lane(store: &ProjectStore, project_id: &str, status: TaskStatus) -> Lane {
        store.lanes(project_id.into()).unwrap().into_iter().find(|lane| lane.status == status).unwrap()
    }

    fn seeded_store() -> std::sync::Arc<ProjectStore> {
        let store = ProjectStore::open(IN_MEMORY.into()).unwrap();
        let website = store.create_project("Website".into()).unwrap();
        let book = store.create_project("Book".into()).unwrap();
        let review = store.create_lane(website.id.clone(), "Review".into(), TaskStatus::Doing).unwrap();
        let task = store.create_task(review.id, "Draft homepage".into(), true).unwrap();
        let label = store.create_label(website.id.clone(), "Design".into(), "pink".into()).unwrap();
        let task = store.set_task_labels(task.id, vec![label.id]).unwrap();
        store
            .update_task(TaskItem {
                notes: "Hero and pricing".into(),
                priority: Priority::High,
                due_date: Some("2026-11-20".into()),
                ..task
            })
            .unwrap();
        let cycle = store
            .create_cycle(website.id.clone(), "Sprint 1".into(), "2026-11-16".into(), "2026-11-29".into())
            .unwrap();
        let module = store.create_module(website.id.clone(), "Launch".into(), "First release".into()).unwrap();
        let module = store.set_module_archived(module.id, true).unwrap();
        let homepage = store.tasks(website.id.clone()).unwrap().remove(0);
        store.update_task(TaskItem { cycle_id: Some(cycle.id), module_id: Some(module.id), ..homepage }).unwrap();
        store.create_task(lane(&store, &book.id, TaskStatus::Done).id, "Outline".into(), true).unwrap();
        store.set_project_archived(book.id, true).unwrap();
        store
    }

    type Snapshot = (Vec<Project>, Vec<Lane>, Vec<TaskLabel>, Vec<Cycle>, Vec<Module>, Vec<TaskItem>);

    fn snapshot(store: &ProjectStore) -> Snapshot {
        let projects = store.projects(true).unwrap();
        let ids: Vec<String> = projects.iter().map(|project| project.id.clone()).collect();
        let lanes = ids.iter().flat_map(|id| store.lanes(id.clone()).unwrap()).collect();
        let labels = ids.iter().flat_map(|id| store.labels(id.clone()).unwrap()).collect();
        let cycles = ids.iter().flat_map(|id| store.cycles(id.clone()).unwrap()).collect();
        let modules = ids.iter().flat_map(|id| store.modules(id.clone()).unwrap()).collect();
        let tasks = ids.iter().flat_map(|id| store.tasks(id.clone()).unwrap()).collect();
        (projects, lanes, labels, cycles, modules, tasks)
    }

    #[test]
    fn export_then_replace_import_round_trips_everything() {
        let source = seeded_store();
        let target = ProjectStore::open(IN_MEMORY.into()).unwrap();
        target.create_project("Will be replaced".into()).unwrap();

        let summary = target.import_json(source.export_json().unwrap(), ImportMode::Replace).unwrap();

        assert_eq!(summary, ImportSummary { projects: 2, tasks: 2 });
        assert_eq!(snapshot(&target), snapshot(&source));
    }

    #[test]
    fn merge_overwrites_same_ids_and_keeps_the_rest() {
        let source = seeded_store();
        let target = ProjectStore::open(IN_MEMORY.into()).unwrap();
        let local = target.create_project("Local only".into()).unwrap();
        target.import_json(source.export_json().unwrap(), ImportMode::Merge).unwrap();

        let website = source.projects(false).unwrap().remove(0);
        source.rename_project(website.id.clone(), "Website v2".into()).unwrap();
        target.import_json(source.export_json().unwrap(), ImportMode::Merge).unwrap();

        let names: Vec<_> = target.projects(true).unwrap().into_iter().map(|p| p.name).collect();
        assert_eq!(names.len(), 3);
        assert!(names.contains(&local.name));
        assert!(names.contains(&"Website v2".to_string()));
        assert!(!names.contains(&"Website".to_string()));
    }

    #[test]
    fn bundled_sample_data_imports() {
        let store = ProjectStore::open(IN_MEMORY.into()).unwrap();
        let json = include_str!("../../samples/sample-data.json");
        let summary = store.import_json(json.into(), ImportMode::Replace).unwrap();
        assert_eq!(summary, ImportSummary { projects: 5, tasks: 56 });
        let keys: Vec<_> = store.projects(false).unwrap().into_iter().map(|p| p.key).collect();
        assert_eq!(keys, ["OB", "WEB", "HOME", "JP"]);
        let app = store.projects(false).unwrap().remove(0);
        let lane_names: Vec<_> = store.lanes(app.id.clone()).unwrap().into_iter().map(|l| l.name).collect();
        assert_eq!(lane_names, ["Backlog", "To Do", "In Progress", "Review", "Done"]);
        assert_eq!(store.labels(app.id.clone()).unwrap().len(), 5);
        assert_eq!(store.cycles(app.id.clone()).unwrap().len(), 3);
        let modules = store.modules(app.id.clone()).unwrap();
        assert_eq!(modules.len(), 3);
        assert!(modules.iter().all(|module| !module.archived));
        let tasks = store.tasks(app.id.clone()).unwrap();
        assert!(tasks.iter().any(|t| t.kind == crate::model::TaskKind::Bug));
        assert!(tasks.iter().filter(|t| t.cycle_id.is_some()).count() >= 5);
        let next = store.create_task(store.lanes(app.id).unwrap()[1].id.clone(), "New".into(), true).unwrap();
        assert_eq!(next.number, 23);
    }

    #[test]
    fn files_of_another_format_are_refused() {
        let source = ProjectStore::open(IN_MEMORY.into()).unwrap();
        source.import_json(include_str!("../../samples/sample-data.json").into(), ImportMode::Replace).unwrap();
        let store = ProjectStore::open(IN_MEMORY.into()).unwrap();
        let other = source.export_json().unwrap().replacen("\"openboard\"", "\"somethingelse\"", 1);
        assert!(store.import_json(other, ImportMode::Replace).is_err());
    }

    #[test]
    fn version_one_files_import_into_lanes_by_status() {
        let json = r#"{
            "format": "openboard", "version": 1, "exported_at": 1,
            "projects": [{"id": "p1", "name": "Old", "sort_order": 1, "created_at": 1}],
            "tasks": [
                {"id": "t1", "project_id": "p1", "title": "Build", "status": "doing", "priority": "high",
                 "sort_order": 1, "created_at": 1},
                {"id": "t2", "project_id": "p1", "title": "Ship", "status": "done", "priority": "normal",
                 "sort_order": 2, "created_at": 1, "completed_at": 7}
            ]
        }"#;
        let store = ProjectStore::open(IN_MEMORY.into()).unwrap();
        store.import_json(json.into(), ImportMode::Replace).unwrap();

        let tasks = store.tasks("p1".into()).unwrap();
        let build = tasks.iter().find(|t| t.id == "t1").unwrap();
        let ship = tasks.iter().find(|t| t.id == "t2").unwrap();
        assert_eq!(build.lane_id, lane(&store, "p1", TaskStatus::Doing).id);
        assert_eq!((ship.status, ship.completed_at), (TaskStatus::Done, Some(7)));
        assert_eq!(store.lanes("p1".into()).unwrap().len(), 4);
        assert_eq!((build.number, ship.number), (1, 2));
        assert_eq!(ship.priority, Priority::NoPriority);
        assert_eq!(store.projects(false).unwrap()[0].key, "OLD");
        let project = store.projects(false).unwrap().remove(0);
        assert!(project.theme_colors.is_empty());
        assert_eq!(
            (project.theme_mode, project.theme_intensity, project.theme_grain),
            (crate::model::ThemeMode::Auto, 50, 0)
        );
    }

    #[test]
    fn rejected_files_change_nothing() {
        let store = seeded_store();
        let before = snapshot(&store);
        let exported = store.export_json().unwrap();
        let bad_files = [
            "not json".to_string(),
            exported.replace("\"openboard\"", "\"other\""),
            exported.replace(&format!("\"version\": {VERSION}"), "\"version\": 99"),
            exported.replace("2026-11-20", "2026-11-31"),
            exported.replace("\"Review\"", "\"  \""),
        ];
        for bad in bad_files {
            let result = store.import_json(bad, ImportMode::Replace);
            assert!(matches!(result, Err(CoreError::Import { .. })), "{result:?}");
            assert_eq!(snapshot(&store), before);
        }
    }

    #[test]
    fn task_with_unknown_project_rolls_back_the_whole_import() {
        let store = seeded_store();
        let before = snapshot(&store);
        let website_id = store.projects(true).unwrap()[0].id.clone();
        let orphaned = store.export_json().unwrap().replacen(&website_id, "missing-project", 1);
        let result = store.import_json(orphaned, ImportMode::Replace);
        assert!(matches!(result, Err(CoreError::Import { .. })), "{result:?}");
        assert_eq!(snapshot(&store), before);
    }

    #[test]
    fn one_project_exports_alone_and_imports_back() {
        let source = ProjectStore::open(IN_MEMORY.into()).unwrap();
        source.import_json(include_str!("../../samples/sample-data.json").into(), ImportMode::Replace).unwrap();
        let projects = source.projects(true).unwrap();
        let chosen = &projects[1];
        let json = source.export_project_json(chosen.id.clone()).unwrap();

        let target = ProjectStore::open(IN_MEMORY.into()).unwrap();
        let summary = target.import_json(json, ImportMode::Merge).unwrap();
        let imported = target.projects(true).unwrap();
        assert_eq!(imported.len(), 1);
        assert_eq!((imported[0].id.as_str(), imported[0].name.as_str()), (chosen.id.as_str(), chosen.name.as_str()));
        assert_eq!(target.tasks(chosen.id.clone()).unwrap().len(), source.tasks(chosen.id.clone()).unwrap().len());
        assert_eq!(target.lanes(chosen.id.clone()).unwrap().len(), source.lanes(chosen.id.clone()).unwrap().len());
        assert_eq!(summary.projects, 1);
        assert!(source.export_project_json("missing".into()).is_err());
    }

    #[test]
    fn history_actor_round_trips_and_older_exports_default_to_empty() {
        let source = ProjectStore::open(IN_MEMORY.into()).unwrap();
        let project = source.create_project("Web".into()).unwrap();
        let todo = source.lanes(project.id).unwrap().into_iter().find(|l| l.status == TaskStatus::Todo).unwrap();
        source.set_actor("claude-code");
        let task = source.create_task(todo.id, "Track actor".into(), false).unwrap();

        let exported = source.export_json().unwrap();
        let target = ProjectStore::open(IN_MEMORY.into()).unwrap();
        target.import_json(exported, ImportMode::Replace).unwrap();
        let history = target.task_history(task.id.clone()).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].actor, "claude-code");

        // Version 8 export without actor field still imports cleanly with actor = "".
        let legacy = r#"{
            "format": "openboard", "version": 8, "exported_at": 1,
            "projects": [{"id": "p1", "name": "Old", "key": "OLD", "sort_order": 1, "created_at": 1}],
            "lanes": [{"id": "l1", "project_id": "p1", "name": "To Do", "status": "todo", "sort_order": 0}],
            "tasks": [{"id": "t1", "project_id": "p1", "lane_id": "l1", "number": 1, "title": "A", "status": "todo", "priority": "none", "sort_order": 0, "created_at": 1}],
            "history": [{"task_id": "t1", "at": 2, "field": "created", "old_value": "", "new_value": "To Do"}]
        }"#;
        let legacy_store = ProjectStore::open(IN_MEMORY.into()).unwrap();
        legacy_store.import_json(legacy.into(), ImportMode::Replace).unwrap();
        let legacy_history = legacy_store.task_history("t1".into()).unwrap();
        assert_eq!(legacy_history.len(), 1);
        assert_eq!(legacy_history[0].actor, "");
    }
}
